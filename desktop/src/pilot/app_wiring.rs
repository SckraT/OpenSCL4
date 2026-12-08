//! The closed pilot's release window: `--desktop-pilot` opens the existing `AppWindow` (pages, navigation,
//! theme and components of `desktop/ui/app.slint`) and drives it from one modular session.
//!
//! The legacy controller in `src/app/` is not started, so no second connection is opened and the legacy release
//! path is untouched. The window presents the same catalog the release clients present ([`devices::Catalog`]): the
//! virtual Liberty 4 Pro used by the reproducible contract tests, then the saved Liberty 4 Pro records of the
//! release client. A card's Connect opens that entry through one serialized [`Lifecycle`] worker, which closes the
//! previous session and waits for its transport release before starting the next one; there is one `SessionRunner`,
//! one `SessionHandle` and one snapshot subscription at a time ([`SessionRef`]). The device cards, the connection
//! state and the confirmed values are published from the session's own snapshots.
//!
//! Only confirmed session snapshots reach `AppState`: a requested sound-mode scale position is submitted as a typed
//! `SessionCommand`, and the scale, the mode text, the batteries, the firmware and the device card change when a fresh
//! confirmed snapshot reports them. A typed failure is shown by the existing error banner, whose Retry re-submits the
//! exact typed request the banner belongs to ([`BannerBinding`]): a result of another command or of a connection the
//! window no longer shows cannot replace the banner or make Retry repeat a different request. The banner separates a
//! refusal before any frame ("the device kept its previous value") from a write that may have reached the device but
//! was not confirmed ("its current value is unknown").
//!
//! The rest of the window is the release window's own surface, wired to the same one session:
//!
//! - [`app_settings`] fills the existing Controls, Connections, Case and Sound and effects pages from the confirmed
//!   state and its capabilities (gestures and the button reset, LDAC with the shared read-only reason, the charging
//!   case's features and prompt language, multipoint and the remembered sources, the About page's firmware), and
//!   [`app_diagnostics`] adds the local diagnostics panel with its opt-in capture and sanitized ZIP export.
//! - [`app_library`] fills the existing Equalizer page's saved profiles and the Quick presets page and overview block
//!   from the versioned `ProfileStore` the first-start 1.x import wrote, applying an entry through the same
//!   `ApplyQuickPreset` command as the rest of the window.
//! - [`presentation`](crate::presentation) applies the saved theme, accent, content scale and card order, so an update
//!   from OpenSCL4 1.x keeps the window the user saved (#139, #273). The overview's blocks follow that saved order.
//! - The notification area's binding ([`crate::app::tray`]) keeps the app in the tray while a host shows the icon and
//!   `closeToTray` is on: closing the window hides it without touching the session, Open/Connect show it again
//!   without a second connection, Quit ends the session after the event loop returns, and losing the host brings back
//!   only a window the user closed into the tray. The same rule is the closed pilot window's (#268).
//!
//! The saved-record path runs without Bluetooth in debug builds through `OPENSCL4_PILOT_TEST_OPENER`: the test opener
//! answers every entry with the virtual Liberty 4 Pro and the catalog gains one saved record, so the UI Automation
//! scenario can select the saved card and connect it without hardware. A release build ignores the variable.
//!
//! The release default launch stays with #278; this module only provides the `--desktop-pilot` backend. The previous
//! pilot window (`ui/pilot.slint`, behind `OPENSCL4_PILOT_WINDOW`) stays only as the comparison stand for its own
//! tests.

use std::{path::Path, sync::Arc, time::Duration};

use openscl4_models::{DeviceState, ModelDriver, SoundMode, SoundModeSetting};
use openscl4_session::{ConnectionState, SessionCommand, SessionError, SessionView};
use openscl4_transport::{RedactedMac, TransportError};
use openscq30_i18n::Translate;
use openscq30_lib::{
    DeviceModel,
    client::{
        battery::{BatteryLabel, DeviceBattery, with_missing_earbud},
        sound_mode::{ambient_mode, ambient_mode_label, scale_mode},
    },
    settings::SettingId,
};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::{
    CLOSE_TIMEOUT, Dispatch, Event,
    app_diagnostics::{self, DiagnosticsBinding},
    app_eq::EqBinding,
    app_library::LibraryBinding,
    app_session::SessionRef,
    app_settings::{CaseFeature, SettingsBinding},
    app_transfer,
    banner::{self, BannerBinding, CommandToken, RetryAction, tone_of_outcome},
    build_runtime,
    devices::{self, Catalog, DeviceEntry},
    lifecycle::{self, Lifecycle, OPEN_ATTEMPT_TIMEOUT, OpenError, PlatformOpener, SessionOpener},
};
use crate::{
    Actions, AppState, AppWindow, Battery, BlockKind, Connection as ConnectionView, ControlSide,
    DeviceCard, FailureKind, LayoutBlock, OverviewBlockData, OverviewRow, Page, SettingsPanel,
    app::tray::{TrayBinding, TrayHandlers, TraySession},
    config::Config,
    equalizer::Numbers,
    model::{
        device_art::{EarbudsColor, art_color},
        overview::{OverviewBlock, OverviewLayout, OverviewPreset},
    },
    presentation::Presentation,
};

/// Which interface `--desktop-pilot` opens.
///
/// The normal entry opens the existing OpenSCL4 window. The previous separate pilot window is reachable only when a
/// developer asks for it explicitly, so a start without that variable never presents the retired surface; the
/// comparison stand keeps its own headless tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Interface {
    /// The existing OpenSCL4 window on the modular session.
    Window,
    /// The previous pilot window (`ui/pilot.slint`), kept only as a developer comparison.
    Stand,
}

/// The interface this start opens, from the environment. Only the exact developer opt-in selects the stand.
pub(super) fn interface() -> Interface {
    interface_from(std::env::var_os("OPENSCL4_PILOT_WINDOW").is_some())
}

/// The interface selection itself, so a test can prove a start without the developer variable opens the existing
/// window without depending on the process environment.
pub(super) fn interface_from(stand_requested: bool) -> Interface {
    if stand_requested {
        Interface::Stand
    } else {
        Interface::Window
    }
}

thread_local! {
    static BACKEND: std::cell::RefCell<Option<Backend>> = const { std::cell::RefCell::new(None) };
}

/// Runs `f` with the backend, unless it is already busy (a callback while it updates the window) or gone.
fn with_backend(f: impl FnOnce(&mut Backend)) {
    BACKEND.with(|cell| match cell.try_borrow_mut() {
        Ok(mut slot) => {
            if let Some(backend) = slot.as_mut() {
                f(backend);
            }
        }
        Err(_) => tracing::warn!("ignored a nested call into the pilot backend"),
    });
}

/// Opens the existing release window on the modular session and runs it until the app leaves.
pub(super) fn run() -> anyhow::Result<()> {
    let config_dir = crate::config_directory()?;
    let config = Config::load(config_dir.join("openscl4-config.toml"));
    let runtime = build_runtime()?;
    // Same startup order as the release window in `lib.rs::run`: window chrome and Linux scale before the window.
    #[cfg(target_os = "linux")]
    crate::linux_scale::init();
    crate::window_chrome::init(crate::app::keep_title_bar)?;
    let window = AppWindow::new()?;
    // The bundled translation can only be selected once the first Slint component exists.
    let language = crate::model::languages::apply(config.settings.language.as_deref());
    let numbers = Numbers {
        comma: crate::model::languages::find(language)
            .is_some_and(|language| language.decimal_comma),
    };
    let presentation =
        Presentation::resolve(&config.settings, crate::window_chrome::system_prefers_dark);
    presentation.apply(&window);
    let mut title_bar = crate::window_chrome::TitleBar::default();
    presentation.apply_title_bar(&window, &mut title_bar);
    let color = art_color(presentation.dark(), config.settings.earbuds_color);

    // One app for one config folder, and only that app writes the first-start import: a later start asks the running
    // window to show and ends before it opens the store or the migration marker, so the single writer rule of #268
    // and #273 holds. The claim therefore comes before `open_library`; the migration itself still runs before the
    // catalog opens the same database.
    #[cfg(windows)]
    crate::single_instance::hold_setup_mutex();
    let Some(library) = claim_and_import(&config_dir, || {
        crate::single_instance::claim(&config_dir, show_from_elsewhere)
    }) else {
        return Ok(());
    };
    let mut catalog = runtime.block_on(devices::load(&config_dir));
    let opener: Arc<dyn SessionOpener> = if test_opener_enabled() {
        // Debug-only UI Automation seam: a saved record opens through the virtual responder, so the saved-record
        // scenario needs no Bluetooth. The synthetic record makes that path reachable in a fresh config directory.
        catalog = catalog.with_saved(DeviceEntry::saved_a3954(
            "Liberty 4 Pro · test".to_owned(),
            RedactedMac::from_octets([0, 0, 0, 0, 0, 1]),
        ));
        Arc::new(lifecycle::VirtualOpener)
    } else {
        Arc::new(PlatformOpener)
    };
    // The notification area for the saved settings. Whether a host shows the icon is asked before the window may
    // hide; the platform's answer stays in the tray binding.
    let tray = TrayBinding::platform(
        &config.settings,
        TrayHandlers {
            open: Box::new(show_from_elsewhere),
            quit: Box::new(quit_from_tray),
            connect: Some(Box::new(reconnect_from_tray)),
        },
    );
    let mut watching = None;
    if config.settings.tray {
        watching = crate::app::tray::watch_host(runtime.handle(), move |status| {
            dispatch_to_ui(Event::TrayStatus(status));
        });
    }

    start(
        &window,
        runtime,
        catalog,
        opener,
        Arc::new(dispatch_to_ui),
        Setup {
            numbers,
            color,
            open_timeout: OPEN_ATTEMPT_TIMEOUT,
            presentation: presentation.clone(),
            tray,
            library,
            transfer: app_transfer::Setup::platform(),
            diagnostics: app_diagnostics::Setup {
                chooser: Arc::new(app_diagnostics::choose_path),
            },
            end_event_loop: Box::new(end_event_loop),
            present: Box::new(present_window),
        },
    )?;

    // Closing the window keeps the app, and the one open session, in the notification area while a host shows the
    // icon; without one it ends the app, and `stop` closes the session once the event loop returns.
    window.window().on_close_requested(|| {
        with_backend(Backend::close_requested);
        slint::CloseRequestResponse::HideWindow
    });

    let result = (|| -> anyhow::Result<()> {
        window.show()?;
        slint::run_event_loop()?;
        Ok(())
    })();
    stop();
    drop(watching.take());
    let _ = title_bar;
    result
}

/// Claims the one app for the config folder and, only when the claim is won, opens the versioned profile and preset
/// library that the first-start 1.x import writes.
///
/// A later start loses the claim and returns `None` without touching `profiles.json` or the completion marker, so it
/// can neither run the merge nor write the marker of the app that owns the folder. The claim runs before the import
/// and the first start runs the import before the catalog opens the same database.
fn claim_and_import(
    config_dir: &Path,
    claim: impl FnOnce() -> bool,
) -> Option<super::profiles::Store> {
    if !claim() {
        return None;
    }
    Some(super::open_library(config_dir))
}

/// Whether the debug-only test opener is asked for by the UI Automation scenario.
fn test_opener_enabled() -> bool {
    cfg!(debug_assertions) && std::env::var_os("OPENSCL4_PILOT_TEST_OPENER").is_some()
}

/// The values the window backend needs that do not come from the catalog or the session.
struct Setup {
    numbers: Numbers,
    color: EarbudsColor,
    /// The bound on each transport-open attempt, so a hung discovery cannot block the worker's queue.
    open_timeout: Duration,
    /// The saved window presentation: theme, accent, content scale and overview card order.
    presentation: Presentation,
    /// The notification area, with its menu wired to this module's handlers.
    tray: TrayBinding,
    /// The profile and preset library the first-start import wrote.
    library: super::profiles::Store,
    /// The platform dialogs and clipboard of the equalizer page's import and export panels.
    transfer: app_transfer::Setup,
    /// The local diagnostics panel's save-dialog seam.
    diagnostics: app_diagnostics::Setup,
    /// Ends the Slint event loop when the app quits.
    end_event_loop: Box<dyn Fn()>,
    /// Shows and raises the window when the app restores it from the notification area.
    present: Box<dyn Fn(&AppWindow)>,
}

/// Opens the release window against a loaded device catalog and `opener`. `dispatch` is called from the worker's
/// runtime threads. The first catalog entry is opened immediately, so the window always starts on the reproducible
/// virtual device.
fn start(
    window: &AppWindow,
    runtime: tokio::runtime::Runtime,
    catalog: Catalog,
    opener: Arc<dyn SessionOpener>,
    dispatch: Dispatch,
    setup: Setup,
) -> anyhow::Result<()> {
    let Setup {
        numbers,
        color,
        open_timeout,
        presentation,
        tray,
        library,
        transfer,
        diagnostics: diagnostics_setup,
        end_event_loop,
        present,
    } = setup;
    seed_state(window, color);
    let session = SessionRef::new();
    let banner = BannerBinding::new();
    let eq = EqBinding::new(
        session.clone(),
        runtime.handle().clone(),
        numbers,
        banner.clone(),
    );
    let settings = SettingsBinding::new(
        session.clone(),
        runtime.handle().clone(),
        dispatch.clone(),
        banner.clone(),
    );
    let library = LibraryBinding::new(
        library,
        session.clone(),
        runtime.handle().clone(),
        dispatch.clone(),
        banner.clone(),
        transfer,
    );
    let diagnostics = DiagnosticsBinding::new(
        session.clone(),
        runtime.handle().clone(),
        dispatch.clone(),
        diagnostics_setup,
    );
    let lifecycle = Lifecycle::spawn(runtime.handle(), opener, dispatch, open_timeout);
    let devices = AppDevices::new(catalog);
    let backend = Backend {
        window: window.as_weak(),
        devices,
        session: session.clone(),
        eq: eq.clone(),
        banner,
        settings,
        library,
        diagnostics,
        layout: presentation.layout().clone(),
        overview_fingerprint: String::new(),
        panels_fingerprint: String::new(),
        tray,
        end_event_loop,
        present,
        exiting: false,
        hidden_to_tray: false,
        generation: 0,
        epoch: 0,
        runtime,
        lifecycle,
        color,
    };
    BACKEND.with(|cell| *cell.borrow_mut() = Some(backend));
    install_actions(window);
    eq.install(window);
    with_backend(Backend::begin);
    Ok(())
}

/// Releases the session and stops the background runtime. Called once the window is gone.
pub(super) fn stop() {
    let backend = BACKEND.with(|cell| cell.borrow_mut().take());
    if let Some(backend) = backend {
        backend.shutdown();
    }
}

fn dispatch(event: Event) {
    with_backend(|backend| backend.on_event(event));
}

fn dispatch_to_ui(event: Event) {
    if slint::invoke_from_event_loop(move || dispatch(event)).is_err() {
        tracing::debug!("the release window is gone");
    }
}

/// Shows the window when the notification area asks for it or a second start of the app asks the running one to
/// show itself. Restoring shows the session that is already open: it never opens another connection.
fn show_from_elsewhere() {
    with_backend(Backend::show_window);
}

/// Ends the app from the notification area's Quit item. [`stop`] closes the session once the event loop returns.
fn quit_from_tray() {
    with_backend(Backend::quit);
}

/// Opens the selected session again from the notification area's Connect item, after the link was lost.
fn reconnect_from_tray() {
    with_backend(Backend::reopen);
}

/// Ends the Slint event loop once the app leaves: a close without a hosted notification area and the tray's Quit
/// both ask for it. The run returns from `run_event_loop` and [`stop`] closes the session.
fn end_event_loop() {
    if let Err(error) = slint::quit_event_loop() {
        tracing::warn!("could not end the pilot event loop: {error}");
    }
}

/// Presents the window after the app hid it into the notification area: shows it, un-minimizes it and gives it the
/// focus, so the tray's Open item, a second start and a lost tray host bring it back to the user.
fn present_window(window: &AppWindow) {
    if let Err(error) = window.show() {
        tracing::warn!("could not show the pilot window: {error}");
        return;
    }
    use slint::winit_030::WinitWindowAccessor;
    window.window().with_winit_window(|window| {
        window.set_minimized(false);
        window.focus_window();
    });
    window.window().request_redraw();
}

/// The catalog behind the device cards and the active entry.
struct AppDevices {
    entries: Vec<DeviceEntry>,
    /// The entry the session is being opened for, or is open for.
    active: Option<usize>,
    /// The last confirmed snapshot, for the active card's firmware.
    confirmed: Option<DeviceState>,
}

impl AppDevices {
    fn new(catalog: Catalog) -> Self {
        Self {
            entries: catalog.entries().to_vec(),
            active: None,
            confirmed: None,
        }
    }

    fn first(&self) -> Option<DeviceEntry> {
        self.entries.first().cloned()
    }

    fn entry(&self, id: usize) -> Option<DeviceEntry> {
        self.entries.get(id).cloned()
    }

    /// The catalog entry a card's opaque `mac` field names.
    ///
    /// The release window puts the device's address there; the pilot puts the entry's position instead, so no
    /// address reaches the window and the card still identifies exactly one catalog entry.
    fn entry_for_card(&self, mac: &str) -> Option<DeviceEntry> {
        let id = mac.parse::<usize>().ok()?;
        self.entry(id)
    }

    fn active_model(&self) -> Option<ModelDriver> {
        self.active
            .and_then(|id| self.entries.get(id))
            .map(|entry| entry.model)
    }

    fn active_entry(&self) -> Option<DeviceEntry> {
        self.active.and_then(|id| self.entries.get(id)).cloned()
    }

    fn opening(&mut self, id: usize) {
        self.active = Some(id);
        self.confirmed = None;
    }

    fn publish(&self, window: &AppWindow, color: EarbudsColor) {
        let cards = self
            .entries
            .iter()
            .map(|entry| {
                let storage = storage_model(entry.model);
                let firmware = if Some(entry.id) == self.active {
                    self.confirmed
                        .as_ref()
                        .map(firmware_text)
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                DeviceCard {
                    mac: entry.id.to_string().into(),
                    name: storage
                        .map_or_else(|| entry.label.clone(), crate::view::model_name)
                        .into(),
                    code: storage
                        .map_or_else(|| entry.model.code().to_string(), crate::view::model_code)
                        .into(),
                    firmware: firmware.into(),
                    art: storage.map_or_else(
                        || {
                            crate::art::image(
                                crate::model::device_art::DeviceArt::Headphones,
                                color,
                            )
                        },
                        |model| crate::view::art_image(model, color),
                    ),
                    current: Some(entry.id) == self.active,
                    demo: entry.demo,
                }
            })
            .collect::<Vec<_>>();
        window
            .global::<AppState>()
            .set_devices(ModelRc::new(VecModel::from(cards)));
    }
}

/// Everything the release-window backend keeps between callbacks; it lives on the UI thread.
struct Backend {
    window: slint::Weak<AppWindow>,
    devices: AppDevices,
    session: SessionRef,
    eq: EqBinding,
    banner: BannerBinding,
    settings: SettingsBinding,
    library: LibraryBinding,
    diagnostics: DiagnosticsBinding,
    /// The saved overview card order and visibility.
    layout: OverviewLayout,
    /// The shape of the overview models last published, so a confirmed snapshot that changes nothing visible does
    /// not rebuild them: rebuilding takes the keyboard focus out of the scale's slider on every confirmation.
    overview_fingerprint: String,
    /// The shape of the panels last published, for the same reason: a row keeps its focus while a write confirms.
    panels_fingerprint: String,
    /// The notification area: whether closing the window may leave the app there, and what its menu asks for.
    tray: TrayBinding,
    /// Ends the Slint event loop. The production one calls `slint::quit_event_loop`; the tests record the request.
    end_event_loop: Box<dyn Fn()>,
    /// Shows and raises the window once the app restores it from the notification area.
    present: Box<dyn Fn(&AppWindow)>,
    /// The event loop has been asked to end; a late tray report must not show the window again.
    exiting: bool,
    /// Whether the window is off screen because the user closed it while a notification-area host showed the icon.
    hidden_to_tray: bool,
    /// The connection generation of the shown snapshot; a result of another generation is stale.
    generation: u64,
    /// The open attempt the window currently shows; events of any other attempt are stale.
    epoch: u64,
    runtime: tokio::runtime::Runtime,
    lifecycle: Lifecycle,
    color: EarbudsColor,
}

impl Backend {
    fn window(&self) -> Option<AppWindow> {
        self.window.upgrade()
    }

    /// Publishes the catalog and opens the first entry.
    fn begin(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        window
            .global::<AppState>()
            .set_connection(ConnectionView::Connecting);
        self.devices.publish(&window, self.color);
        if let Some(entry) = self.devices.first() {
            self.open(entry);
        }
    }

    /// Starts one catalog entry through the serialized worker, which closes the previous session first.
    fn open(&mut self, entry: DeviceEntry) {
        let Some(window) = self.window() else {
            return;
        };
        self.epoch += 1;
        self.generation = 0;
        self.session.clear();
        self.devices.opening(entry.id);
        // The banner, the equalizer page and the library marks belong to the session that is being replaced.
        self.banner.dismiss(&window);
        self.eq.reset_for_open(&window);
        self.settings.detach();
        self.library.detach(&window);
        self.diagnostics.detach();
        clear_confirmed(&window);
        window
            .global::<AppState>()
            .set_connection(ConnectionView::Connecting);
        self.devices.publish(&window, self.color);
        self.publish_overview();
        self.publish_panels();
        self.render_tray();
        self.lifecycle.open(self.epoch, entry);
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Opening { epoch, entry } => {
                if epoch == self.epoch
                    && let Some(window) = self.window()
                {
                    self.devices.opening(entry.id);
                    self.devices.publish(&window, self.color);
                    self.publish_overview();
                }
            }
            Event::Opened {
                epoch,
                entry,
                handle,
            } => {
                if epoch == self.epoch {
                    self.session.set(handle);
                    self.devices.opening(entry.id);
                    self.settings.attach(epoch);
                    self.library.attach(epoch);
                    self.diagnostics.attach();
                }
            }
            Event::OpenFailed {
                epoch,
                entry,
                error,
            } => {
                if epoch != self.epoch {
                    return;
                }
                self.session.clear();
                let Some(window) = self.window() else {
                    return;
                };
                self.devices.opening(entry.id);
                self.devices.publish(&window, self.color);
                let state = window.global::<AppState>();
                state.set_connection(ConnectionView::Failed);
                state.set_failure_kind(failure_kind_for_open(error));
                state.set_failure_text("".into());
                self.publish_overview();
                self.publish_panels();
            }
            Event::ViewChanged { epoch, view } => {
                if epoch == self.epoch {
                    self.publish(&view);
                }
            }
            // The library applies a saved profile or preset through the same typed command as the rest of the
            // window; a result without a pending library command belongs to the equalizer page and is ignored here.
            Event::AudioFinished { epoch, report } => {
                if epoch == self.epoch
                    && let Some(window) = self.window()
                {
                    self.library.apply_report(&window, report);
                    self.publish_overview();
                }
            }
            Event::SettingsFinished { epoch, report } => {
                if epoch == self.epoch
                    && let Some(window) = self.window()
                {
                    self.settings.apply_report(&window, report);
                    self.publish_panels();
                }
            }
            Event::DiagnosticsFinished { report } => {
                self.diagnostics.apply_report(report);
                self.publish_panels();
            }
            // A profile import or export the local transfer panels submitted. A result of a superseded open
            // attempt is dropped, exactly like a session result of that attempt.
            Event::ProfileTransferFinished { epoch, report } => {
                if epoch == self.epoch
                    && let Some(window) = self.window()
                {
                    self.library.transfer_report(&window, report);
                    self.publish_overview();
                }
            }
            Event::EqSettled { .. } => {}
            // The shell stopped showing the icon: only a window the pilot hid into the notification area has nowhere
            // to come back from, so only that window is shown again. A visible, background or hand-minimized window
            // keeps its state and focus. The session is not touched, so the restore never opens a second connection.
            Event::TrayStatus(status) => {
                let lost = self.tray.apply(status);
                if lost && self.hidden_to_tray && !self.exiting {
                    self.show_window();
                }
            }
        }
        self.render_tray();
    }

    /// Publishes one session snapshot: connection, confirmed values, device cards, equalizer page, the saved
    /// library, the settlement pages, the overview's blocks and the banner's generation.
    fn publish(&mut self, view: &SessionView) {
        let Some(window) = self.window() else {
            return;
        };
        self.generation = view.generation;
        self.devices.confirmed = view.last_confirmed;
        let profile_ready = matches!(
            &view.connection,
            ConnectionState::Ready(device) if Some(device.model) == self.devices.active_model()
        );
        {
            let state = window.global::<AppState>();
            let expected = self.devices.active_model();
            match &view.connection {
                ConnectionState::Ready(device) if Some(device.model) != expected => {
                    // The entry was opened on a device of another model: the session is not the selected profile,
                    // so the card cannot present its values as this entry's confirmed state.
                    state.set_connection(ConnectionView::Failed);
                    state.set_failure_kind(FailureKind::Unidentified);
                    state.set_failure_text("".into());
                }
                connection => publish_connection(&state, connection),
            }
            if let Some(confirmed) = view.last_confirmed.as_ref()
                && Some(confirmed.model) == expected
            {
                publish_confirmed(&state, confirmed, self.color);
            }
        }
        self.devices.publish(&window, self.color);
        self.eq.publish(&window, view);
        self.settings.apply_view(&window, view, profile_ready);
        self.library.apply_view(&window, view, profile_ready);
        self.publish_overview();
        self.publish_panels();
        self.banner.apply_generation(&window, view.generation);
    }

    /// The confirmation a release action may read: only a confirmed state from the shown connection.
    fn window_state(&self) -> Option<AppWindow> {
        self.window()
    }

    /// Publishes the panels of the page the window shows, unless their shape did not change since the last publish.
    fn publish_panels(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        let state = window.global::<AppState>();
        let page = state.get_page();
        let mut panels = self.settings.panels(&window, page);
        if page == Page::About {
            panels.push(self.diagnostics.panel(&window));
        }
        let fingerprint = panels_fingerprint(&panels);
        if fingerprint != self.panels_fingerprint {
            self.panels_fingerprint = fingerprint;
            state.set_panels(ModelRc::new(VecModel::from(panels)));
        }
    }

    /// Publishes the overview's blocks in the saved order, keeping only the blocks this backend fills.
    ///
    /// The models are rebuilt only when their shape changes: a confirmed snapshot that leaves the overview as it was
    /// must not replace the scale's slider, because the replaced element would lose the keyboard focus a user is
    /// holding while a write is confirmed.
    fn publish_overview(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        let state = window.global::<AppState>();
        let confirmed = self.devices.confirmed;
        let supported =
            |block: OverviewBlock| block_supported(block, confirmed.as_ref(), self.library_ready());
        let blocks: Vec<OverviewBlock> = self
            .layout
            .visible_blocks()
            .into_iter()
            .filter(|block| supported(*block))
            .collect();
        let rows = overview_rows(&blocks, confirmed.as_ref());
        let layout: Vec<LayoutBlock> = self
            .layout
            .blocks
            .iter()
            .filter(|(block, _)| supported(*block))
            .map(|(block, visible)| LayoutBlock {
                kind: block_kind(*block),
                visible: *visible,
            })
            .collect();
        let preset = self
            .layout
            .preset()
            .and_then(|preset| {
                OverviewPreset::ALL
                    .iter()
                    .position(|known| *known == preset)
            })
            .map_or(-1, |index| index as i32);
        let fingerprint = overview_fingerprint(&rows, &layout, preset, &state);
        if fingerprint == self.overview_fingerprint {
            return;
        }
        self.overview_fingerprint = fingerprint;
        state.set_overview_rows(ModelRc::new(VecModel::from(rows)));
        state.set_layout_blocks(ModelRc::new(VecModel::from(layout)));
        state.set_layout_preset(preset);
    }

    /// Whether the saved library can back the presets block and page.
    fn library_ready(&self) -> bool {
        self.window()
            .is_some_and(|window| window.global::<AppState>().get_has_saved_profiles())
    }

    /// Submits one scale position as a typed sound-mode command and shows its typed result in the existing banner.
    fn set_scale(&mut self, position: i32) {
        let Some(setting) = scale_setting(position) else {
            return;
        };
        self.submit_mode(setting, None);
    }

    /// Dismisses the shown banner; the request it belonged to is abandoned.
    fn dismiss_error(&mut self) {
        if let Some(window) = self.window() {
            self.banner.dismiss(&window);
        }
    }

    /// Repeats the command the shown banner belongs to, while it is still relevant to the shown connection.
    fn retry(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        if window.global::<AppState>().get_connection() != ConnectionView::Connected {
            return;
        }
        let Some(token) = self.banner.retry(self.generation) else {
            // Without a failed command the window's Retry reopens the shown device, as the release window does.
            self.reopen();
            return;
        };
        match token.action() {
            RetryAction::Mode(setting) => self.submit_mode(setting, Some(token)),
            RetryAction::Equalizer(setting) => self.eq.retry(&window, setting, token),
            RetryAction::Setting(request) => self.settings.retry(&window, request, token),
            RetryAction::Preset(name) => self.library.retry(
                &window,
                super::app_library::LibraryRequest::Preset(name),
                token,
            ),
            RetryAction::Profile(name) => self.library.retry(
                &window,
                super::app_library::LibraryRequest::Profile(name),
                token,
            ),
        }
    }

    /// Opens the catalog entry a card names. The worker closes the current session before the new one opens.
    fn connect(&mut self, mac: &str) {
        let Some(entry) = self.devices.entry_for_card(mac) else {
            return;
        };
        // A live card offers Open, not Connect; a repeated Connect from a stale tree is a no-op, not a reconnect.
        if self.devices.active == Some(entry.id)
            && self.window().is_some_and(|window| {
                window.global::<AppState>().get_connection() == ConnectionView::Connected
            })
        {
            return;
        }
        self.open(entry);
    }

    /// Opens the active entry again, or the first one when nothing is selected.
    fn reopen(&mut self) {
        let Some(entry) = self.devices.active_entry().or_else(|| self.devices.first()) else {
            return;
        };
        self.open(entry);
    }

    /// A device page's toggle: the local capture flag or a typed device setting.
    fn set_toggle(&mut self, id: &str, on: bool) {
        let Some(window) = self.window() else {
            return;
        };
        match id {
            "pilotCaptureFrames" => self.diagnostics.set_capturing(on),
            "ldac" => self.settings.set_ldac(&window, on),
            "atmospheric" => {
                self.settings
                    .set_case_feature(&window, CaseFeature::Atmospheric, on);
            }
            "remoteCamera" => {
                self.settings
                    .set_case_feature(&window, CaseFeature::RemoteCamera, on);
            }
            "findDevice" => {
                self.settings
                    .set_case_feature(&window, CaseFeature::FindDevice, on);
            }
            "caseSpatialAudio" | "spatialAudio" => {
                self.settings
                    .set_case_feature(&window, CaseFeature::CaseSpatialAudio, on);
            }
            "dualConnections" => self.settings.set_dual_connections(&window, on),
            _ => return,
        }
        self.publish_panels();
    }

    /// A device page's select row.
    fn set_option(&mut self, id: &str, index: i32) {
        let Some(window) = self.window() else {
            return;
        };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        if id == "caseLanguage" {
            self.settings.set_case_language(&window, index);
        } else {
            self.settings.set_button(&window, id, index);
        }
        self.publish_panels();
    }

    /// A device page's action row or a remembered source's Forget button.
    fn press(&mut self, id: &str) {
        let Some(window) = self.window() else {
            return;
        };
        match id {
            "pilotExportDiagnostics" => self.diagnostics.export(),
            "resetButtonsToDefault" => self.settings.reset_buttons(&window),
            _ => return,
        }
        self.publish_panels();
    }

    /// The Forget button of one remembered source, by its position in the published list.
    fn remove_item(&mut self, id: &str, index: i32) {
        let peers: &'static str = SettingId::DualConnectionsDevices.into();
        if id != peers {
            return;
        }
        let Some(window) = self.window() else {
            return;
        };
        self.settings.forget_source(&window, index);
        self.publish_panels();
    }

    /// The Controls page's earbud side.
    fn set_side(&mut self, side: ControlSide) {
        let Some(window) = self.window() else {
            return;
        };
        window.global::<AppState>().set_controls_side(side);
        self.publish_panels();
    }

    /// Shows a saved page and fills its panels.
    fn navigate(&mut self, page: Page) {
        let Some(window) = self.window() else {
            return;
        };
        window.global::<AppState>().set_page(page);
        self.publish_panels();
    }

    fn library(&mut self) -> &mut LibraryBinding {
        &mut self.library
    }

    fn submit_mode(&mut self, setting: SoundModeSetting, retry: Option<CommandToken>) {
        let Some(window) = self.window() else {
            return;
        };
        let Some(handle) = self.session.handle() else {
            return;
        };
        let generation = self.generation;
        let token =
            retry.unwrap_or_else(|| self.banner.submit(generation, RetryAction::Mode(setting)));
        match handle.dispatch_in_generation(SessionCommand::SetSoundMode(setting), generation) {
            Ok(pending) => {
                let banner = self.banner.clone();
                let weak = window.as_weak();
                self.runtime.spawn(async move {
                    let (result, _revision) = pending.wait_with_admission_and_revision().await;
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            match tone_of_outcome(&result) {
                                None => banner.succeed(&window, token),
                                Some(tone) => banner.fail(&window, token, tone),
                            }
                        }
                    });
                });
            }
            Err(error) => {
                self.banner
                    .fail(&window, token, banner::tone_of_dispatch_error(&error));
                tracing::debug!("the pilot refused the sound-mode command: {error:?}");
            }
        }
    }

    /// The user closed the window. While the notification area hosts the icon the app and its session stay there;
    /// otherwise the app ends and [`stop`] closes the session once the event loop returns.
    fn close_requested(&mut self) {
        if self.tray.can_hide() {
            // Only a window the platform actually hid is in the notification area. A failed hide leaves the app on
            // screen, and a tray report has nothing to restore.
            if self.hide_window() {
                self.hidden_to_tray = true;
            }
        } else {
            self.quit();
        }
    }

    /// Takes the window off screen without touching the session. Returns whether the platform hid it.
    fn hide_window(&self) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        match window.hide() {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!("could not hide the pilot window: {error}");
                false
            }
        }
    }

    /// Shows the window on the last confirmed snapshot the bindings published, without opening a connection.
    fn show_window(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        self.hidden_to_tray = false;
        (self.present)(&window);
    }

    /// Publishes the confirmed session to the notification area's menu. A confirmed model makes it a device menu
    /// instead of "no devices"; the connection stage is shown while a session is opened or recovered.
    fn render_tray(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        let state = window.global::<AppState>();
        let connecting = matches!(
            state.get_connection(),
            ConnectionView::Connecting | ConnectionView::Recovering
        );
        let session = TraySession::from_connection(
            state.get_device_name().as_str(),
            state.get_connection() == ConnectionView::Connected,
            connecting,
        );
        self.tray.show_session(session);
    }

    /// Ends the app from the notification area's Quit item: the icon goes, then the event loop, after which [`stop`]
    /// closes the session and waits for the transport to be released. An explicit quit is not a hide into the
    /// notification area, so a late tray report cannot bring the window back.
    fn quit(&mut self) {
        if self.exiting {
            return;
        }
        self.exiting = true;
        self.hidden_to_tray = false;
        self.tray.remove();
        self.hide_window();
        (self.end_event_loop)();
    }

    fn shutdown(mut self) {
        if let Some(window) = self.window() {
            self.banner.dismiss(&window);
            self.eq.stop();
            self.settings.stop();
            self.library.stop();
            self.diagnostics.stop();
            window
                .global::<AppState>()
                .set_connection(ConnectionView::Off);
        }
        self.tray.remove();
        self.session.clear();
        // The lifecycle worker closes the session and waits for its transport release; the window's runtime stops
        // after it, so no session task outlives the process's window.
        self.lifecycle.shutdown(&self.runtime);
        self.runtime.shutdown_timeout(CLOSE_TIMEOUT);
    }
}

/// Answers the window's callbacks from the backend.
fn install_actions(window: &AppWindow) {
    let actions = window.global::<Actions>();

    actions.on_navigate(|page| with_backend(|backend| backend.navigate(page)));
    {
        let weak = window.as_weak();
        actions.on_set_side(move |side| {
            let _ = weak;
            with_backend(|backend| backend.set_side(side));
        });
    }
    actions.on_dismiss_error(|| with_backend(Backend::dismiss_error));
    actions.on_set_scale(|position| with_backend(|backend| backend.set_scale(position)));
    actions.on_retry(|| with_backend(Backend::retry));
    actions.on_connect(|mac| with_backend(|backend| backend.connect(mac.as_str())));
    actions.on_set_toggle(|id, on| with_backend(|backend| backend.set_toggle(id.as_str(), on)));
    actions.on_set_option(|id, index| {
        with_backend(|backend| backend.set_option(id.as_str(), index));
    });
    actions.on_press(|id| with_backend(|backend| backend.press(id.as_str())));
    actions.on_remove_item(|id, index| {
        with_backend(|backend| backend.remove_item(id.as_str(), index));
    });
    actions.on_apply_preset(|name| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().apply_preset(&window, name.as_str());
            }
        });
    });
    actions.on_preset_create(|name, replace| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend
                    .library()
                    .create_preset(&window, name.as_str(), replace);
            }
        });
    });
    actions.on_preset_delete(|name| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().delete_preset(&window, name.as_str());
            }
        });
    });
    actions.on_eq_save(|name, replace| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend
                    .library()
                    .save_profile(&window, name.as_str(), replace);
            }
        });
    });
    actions.on_eq_delete(|name| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().delete_profile(&window, name.as_str());
            }
        });
    });
    actions.on_eq_apply(|name| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().apply_profile(&window, name.as_str());
            }
        });
    });
    actions.on_eq_import_file(|| {
        with_backend(|backend| backend.library().import_file());
    });
    actions.on_eq_import_paste(|| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().import_paste(&window);
            }
        });
    });
    actions.on_eq_import(|| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().confirm_import(&window);
            }
        });
    });
    actions.on_eq_export_choose(|name, chosen| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend
                    .library()
                    .export_choose(&window, name.as_str(), chosen);
            }
        });
    });
    actions.on_eq_export_file(|| {
        with_backend(|backend| backend.library().export_file());
    });
    actions.on_eq_export_one(|name| {
        with_backend(|backend| backend.library().export_one(name.as_str()));
    });
    actions.on_eq_export_copy(|| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().export_copy(&window);
            }
        });
    });
    actions.on_preset_edit(|name| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().edit_preset(&window, name.as_str());
            }
        });
    });
    actions.on_preset_toggle(|name, id, enabled| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend
                    .library()
                    .toggle_preset_field(&window, name.as_str(), id.as_str(), enabled);
            }
        });
    });
    actions.on_preset_load(|name| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().load_preset(&window, name.as_str());
            }
        });
    });
}

/// What is known before the first snapshot: the window's own defaults, the scale the pilot's model uses, and the
/// fact that the pages this backend does not fill are not offered.
fn seed_state(window: &AppWindow, color: EarbudsColor) {
    let state = window.global::<AppState>();
    state.set_page(Page::Devices);
    state.set_connection(ConnectionView::Connecting);
    state.set_device_name("".into());
    state.set_device_code("".into());
    state.set_device_firmware("".into());
    state.set_device_art(crate::art::image(
        crate::model::device_art::DeviceArt::Headphones,
        color,
    ));
    state.set_device_is_speaker(false);
    state.set_devices(ModelRc::new(VecModel::default()));
    state.set_modes(ModelRc::new(VecModel::default()));
    state.set_mode_index(-1);
    // The A3954 reports one 1–11 scale, exactly like the release client shows it.
    state.set_mode_scale(true);
    state.set_scale_position(-1);
    state.set_mode_rows(ModelRc::new(VecModel::default()));
    state.set_batteries(ModelRc::new(VecModel::default()));
    state.set_sound_pages(ModelRc::new(VecModel::from(vec![Page::Equalizer])));
    state.set_device_pages(ModelRc::new(VecModel::default()));
    state.set_overview_rows(ModelRc::new(VecModel::default()));
    state.set_layout_blocks(ModelRc::new(VecModel::default()));
    state.set_quick_toggles(ModelRc::new(VecModel::default()));
    state.set_all_toggles(ModelRc::new(VecModel::default()));
    state.set_panels(ModelRc::new(VecModel::default()));
    state.set_eq_available(false);
    state.set_eq_pending(false);
    state.set_has_saved_profiles(false);
    state.set_preset_cards(ModelRc::new(VecModel::default()));
    state.set_presets(ModelRc::new(VecModel::default()));
    state.set_presets_need_both_earbuds(false);
    state.set_preset_skipped(0);
    state.set_preset_partial(false);
    state.set_preset_confirmed("".into());
    state.set_transfer_note(crate::TransferNote::None);
    state.set_transfer_count(0);
    state.set_import_items(ModelRc::new(VecModel::default()));
    state.set_importing(false);
    state.set_import_blocked(false);
    state.set_toast(crate::ToastKind::None);
    state.set_error_label("".into());
    state.set_error_unconfirmed(false);
    state.set_linux(cfg!(target_os = "linux"));
    state.set_app_version(env!("CARGO_PKG_VERSION").into());
    state.set_app_language(0);
    state.set_one_earbud(false);
    state.set_connection_reason("".into());
    state.set_failure_kind(FailureKind::None);
    state.set_failure_text("".into());
    // The release app's Settings page (appearance, language, tray, logs) is not this backend's surface: it stays
    // hidden rather than presenting controls the pilot does not answer.
    state.set_pilot_limited(true);
}

/// Clears the confirmed values of the previous entry while the next session opens.
fn clear_confirmed(window: &AppWindow) {
    let state = window.global::<AppState>();
    state.set_device_name("".into());
    state.set_device_code("".into());
    state.set_device_firmware("".into());
    state.set_batteries(ModelRc::new(VecModel::default()));
    state.set_scale_position(-1);
    state.set_one_earbud(false);
    state.set_failure_kind(FailureKind::None);
    state.set_failure_text("".into());
}

/// The typed failure tone of the existing failure banner for a session error.
fn failure_kind_for(error: &SessionError) -> FailureKind {
    match error {
        SessionError::Timeout(_) => FailureKind::TimedOut,
        SessionError::Transport {
            error: TransportError::DeviceNotFound,
            ..
        } => FailureKind::NotFound,
        _ => FailureKind::Other,
    }
}

/// The typed failure tone of the existing failure banner for an opener error.
fn failure_kind_for_open(error: OpenError) -> FailureKind {
    match error {
        OpenError::Timeout => FailureKind::TimedOut,
        OpenError::Transport(TransportError::DeviceNotFound) => FailureKind::NotFound,
        OpenError::ProfileMismatch { .. } | OpenError::ProfileUnconfirmed(_) => {
            FailureKind::Unidentified
        }
        OpenError::Session(SessionError::Timeout(_)) => FailureKind::TimedOut,
        _ => FailureKind::Other,
    }
}

/// The sound-mode setting for a scale position, using the shared 1–11 rule from `lib/src/client/sound_mode.rs`.
fn scale_setting(position: i32) -> Option<SoundModeSetting> {
    let (mode, _strength) = scale_mode(position)?;
    let mode = match mode {
        "NoiseCanceling" => SoundMode::NoiseCanceling,
        "Transparency" => SoundMode::Transparency,
        "Normal" => SoundMode::Normal,
        _ => return None,
    };
    Some(SoundModeSetting {
        mode,
        position: u8::try_from(position.clamp(1, 11)).ok()?,
    })
}

/// The confirmed scale position of a snapshot.
///
/// Airplane mode is not a position on the 1-11 scale, and the release window's `ModeView.position` is `0` while the
/// device is in a mode the scale does not show. The measured device keeps its last slider position while in airplane
/// mode, so the raw position must not be published as if the scale still applied.
fn confirmed_scale_position(state: &DeviceState) -> i32 {
    if state.sound_mode == Some(SoundMode::AirplaneMode) {
        return 0;
    }
    state
        .sound_mode_setting()
        .map_or(-1, |setting| i32::from(setting.position))
}

/// The window's own words for the sound modes, from the shared catalog the release window translates them with.
fn publish_mode_labels(state: &AppState<'_>) {
    let label = |mode: &str| ambient_mode_label(mode).unwrap_or_default();
    state.set_normal_label(label(ambient_mode::NORMAL).into());
    state.set_transparency_label(label(ambient_mode::TRANSPARENCY).into());
    state.set_noise_canceling_label(label(ambient_mode::NOISE_CANCELING).into());
    state.set_airplane_label(label(ambient_mode::AIRPLANE).into());
    // The pilot cannot select airplane mode: the only typed sound-mode command positions the 1-11 scale, whose
    // positions are Normal, Transparency and Noise canceling, and the core has no positioned airplane write. The
    // scale therefore keeps the airplane chip hidden instead of offering a control that would not reach the device.
    state.set_airplane_index(-1);
}

/// The battery tiles of a confirmed snapshot, with the missing-earbud dash rule from `lib/src/client/battery.rs`.
fn battery_tiles(state: &DeviceState) -> Vec<Battery> {
    let one_earbud = state.tws_connected == Some(false);
    let report = |label: BatteryLabel, percent: Option<u8>| {
        percent.map(|percent| DeviceBattery {
            label,
            value: format!("{percent}%"),
            progress: Some(f32::from(percent) / 100.0),
        })
    };
    let batteries: Vec<DeviceBattery> = [
        report(BatteryLabel::Left, state.battery.left),
        report(BatteryLabel::Right, state.battery.right),
        report(BatteryLabel::Case, state.battery.case),
        report(BatteryLabel::Battery, state.battery.device),
    ]
    .into_iter()
    .flatten()
    .collect();
    with_missing_earbud(batteries, one_earbud)
        .into_iter()
        .map(|battery| Battery {
            label: match battery.label {
                BatteryLabel::Left => 0,
                BatteryLabel::Right => 1,
                BatteryLabel::Case => 2,
                BatteryLabel::Battery => 3,
            },
            value: battery.value.into(),
            progress: battery.progress.unwrap_or_default(),
            known: battery.progress.is_some(),
        })
        .collect()
}

/// The confirmed firmware versions in the card's order.
pub(super) fn firmware_text(state: &DeviceState) -> String {
    [
        state.firmware_left,
        state.firmware_right,
        state.firmware_case,
        state.firmware_device,
    ]
    .into_iter()
    .flatten()
    .map(|version| version.to_string())
    .collect::<Vec<_>>()
    .join(" / ")
}

/// The element of `DeviceModel` for a pilot driver, for the release window's name, code and art helpers.
pub(super) fn storage_model(driver: ModelDriver) -> Option<DeviceModel> {
    match driver {
        ModelDriver::A3954 => Some(DeviceModel::SoundcoreA3954),
        _ => None,
    }
}

/// Publishes a session snapshot's connection state into the existing `AppState`.
fn publish_connection(state: &AppState<'_>, connection: &ConnectionState) {
    state.set_failure_text("".into());
    match connection {
        ConnectionState::Connecting
        | ConnectionState::ProbingIdentity
        | ConnectionState::ProbingState(_)
        | ConnectionState::SyncingLdac(_)
        | ConnectionState::SyncingState(_) => state.set_connection(ConnectionView::Connecting),
        ConnectionState::Ready(_) => state.set_connection(ConnectionView::Connected),
        ConnectionState::Reconnecting { .. } => {
            state.set_connection(ConnectionView::Recovering);
        }
        ConnectionState::Unidentified(unidentified) => {
            state.set_connection(ConnectionView::Failed);
            state.set_failure_kind(FailureKind::Unidentified);
            tracing::debug!("the pilot session is read-only: {:?}", unidentified.reason);
        }
        ConnectionState::Failed(error) => {
            state.set_connection(ConnectionView::Failed);
            state.set_failure_kind(failure_kind_for(error));
        }
        ConnectionState::PoweringOff | ConnectionState::PoweredOff | ConnectionState::Closed => {
            state.set_connection(ConnectionView::Off);
        }
    }
}

fn publish_confirmed(state: &AppState<'_>, confirmed: &DeviceState, color: EarbudsColor) {
    let Some(model) = storage_model(confirmed.model) else {
        return;
    };
    state.set_device_name(crate::view::model_name(model).into());
    state.set_device_code(crate::view::model_code(model).into());
    state.set_device_art(crate::view::art_image(model, color));
    state.set_device_is_speaker(crate::view::is_speaker(model));
    state.set_device_firmware(firmware_text(confirmed).into());
    state.set_batteries(ModelRc::new(VecModel::from(battery_tiles(confirmed))));
    publish_mode_labels(state);
    state.set_scale_position(confirmed_scale_position(confirmed));
    state.set_one_earbud(confirmed.tws_connected == Some(false));
}

/// The window's block kind of a saved overview block.
fn block_kind(block: OverviewBlock) -> BlockKind {
    match block {
        OverviewBlock::SoundMode => BlockKind::SoundMode,
        OverviewBlock::Equalizer => BlockKind::Equalizer,
        OverviewBlock::QuickPresets => BlockKind::QuickPresets,
        OverviewBlock::Controls => BlockKind::Controls,
        OverviewBlock::Comfort => BlockKind::Comfort,
        OverviewBlock::Spatial => BlockKind::Spatial,
        OverviewBlock::Power => BlockKind::Power,
        OverviewBlock::Connections => BlockKind::Connections,
        OverviewBlock::Case => BlockKind::Case,
    }
}

/// The page a saved overview block opens.
fn block_page(block: OverviewBlock) -> Page {
    match block {
        OverviewBlock::SoundMode => Page::SoundModes,
        OverviewBlock::Equalizer => Page::Equalizer,
        OverviewBlock::QuickPresets => Page::Presets,
        OverviewBlock::Controls => Page::Controls,
        OverviewBlock::Comfort => Page::Comfort,
        OverviewBlock::Spatial => Page::Effects,
        OverviewBlock::Power => Page::Power,
        OverviewBlock::Connections => Page::Connections,
        OverviewBlock::Case => Page::Case,
    }
}

/// Whether this backend fills the block from the confirmed state and the pages it offers.
fn block_supported(
    block: OverviewBlock,
    confirmed: Option<&DeviceState>,
    library_ready: bool,
) -> bool {
    let Some(confirmed) = confirmed else {
        return false;
    };
    let capabilities = confirmed.model.capabilities();
    match block {
        OverviewBlock::SoundMode => {
            capabilities.positioned_sound_mode_write && confirmed.sound_mode_setting().is_some()
        }
        OverviewBlock::Equalizer => {
            capabilities.equalizer_write
                && confirmed.equalizer.or(confirmed.equalizer_left).is_some()
        }
        OverviewBlock::QuickPresets => library_ready,
        OverviewBlock::Controls => {
            capabilities.button_configuration_write || capabilities.button_double_press_write
        }
        OverviewBlock::Connections => {
            capabilities.dual_connections_write && confirmed.dual_connections_enabled().is_some()
        }
        OverviewBlock::Case => {
            capabilities.case_features_write && confirmed.case_features.is_some()
        }
        OverviewBlock::Spatial => capabilities.ldac_write && confirmed.ldac_enabled().is_some(),
        // The comfort and power pages are not this backend's surface; their blocks stay out of the saved order
        // instead of opening a page with nothing on it.
        OverviewBlock::Comfort | OverviewBlock::Power => false,
    }
}

/// The visible blocks in saved order: the larger blocks two to a row, the shortcuts together.
fn overview_rows(blocks: &[OverviewBlock], confirmed: Option<&DeviceState>) -> Vec<OverviewRow> {
    let panel = |block: OverviewBlock| {
        matches!(
            block,
            OverviewBlock::SoundMode | OverviewBlock::Equalizer | OverviewBlock::QuickPresets
        )
    };
    let mut rows: Vec<(bool, Vec<OverviewBlockData>)> = Vec::new();
    for block in blocks {
        let shortcut = !panel(*block);
        let data = overview_summary(*block, confirmed);
        match rows.last_mut() {
            Some((is_shortcut, items))
                if *is_shortcut == shortcut && (shortcut || items.len() < 2) =>
            {
                items.push(data);
            }
            _ => rows.push((shortcut, vec![data])),
        }
    }
    rows.into_iter()
        .map(|(shortcuts, blocks)| OverviewRow {
            shortcuts,
            blocks: ModelRc::new(VecModel::from(blocks)),
        })
        .collect()
}

/// What a shortcut says about its section, in numbers and names the window puts into words.
fn overview_summary(block: OverviewBlock, confirmed: Option<&DeviceState>) -> OverviewBlockData {
    let mut data = OverviewBlockData {
        kind: block_kind(block),
        page: block_page(block),
        ..OverviewBlockData::default()
    };
    let Some(confirmed) = confirmed else {
        return data;
    };
    match block {
        OverviewBlock::Controls => data.on = confirmed.family_buttons.is_some(),
        OverviewBlock::Connections => {
            data.on = confirmed.dual_connections_enabled() == Some(true);
        }
        OverviewBlock::Spatial => {
            data.text = SettingId::Ldac.translate().into();
            data.on = confirmed.ldac_enabled().unwrap_or(false);
        }
        OverviewBlock::Case => {
            data.text = confirmed
                .battery
                .case
                .map_or_else(String::new, |percent| format!("{percent}%"))
                .into();
        }
        _ => {}
    }
    data
}

/// The path of `desktop/src/pilot/app_wiring.rs`'s library on disk, for the first-start import; the store itself is
/// opened by the caller.
fn _library_path(config_dir: &Path) -> std::path::PathBuf {
    super::migration::destination(config_dir)
}

/// The shape of a set of settings panels, so publishing the same rows again is skipped instead of replacing the
/// elements a user may be focusing.
fn panels_fingerprint(panels: &[SettingsPanel]) -> String {
    let mut out = String::new();
    for panel in panels {
        out.push_str(&format!("[{panel_kind:?}]", panel_kind = panel.kind));
        for row in panel.rows.iter() {
            out.push_str(&format!(
                "|{id}:{kind:?}:{label}:{enabled}:{reason}:{checked}:{options}:{index}:{minimum}:{maximum}:{step}:{value}:{text}",
                id = row.id,
                kind = row.kind,
                label = row.label,
                enabled = row.enabled,
                reason = row.reason,
                checked = row.checked,
                options = row
                    .options
                    .iter()
                    .map(|option| option.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
                index = row.index,
                minimum = row.minimum,
                maximum = row.maximum,
                step = row.step,
                value = row.value,
                text = row.text,
            ));
        }
    }
    out
}

/// The shape of the overview models plus the preset rows they read, so a snapshot that leaves them unchanged does
/// not rebuild the scale's slider.
fn overview_fingerprint(
    rows: &[OverviewRow],
    layout: &[LayoutBlock],
    preset: i32,
    state: &AppState<'_>,
) -> String {
    let mut out = format!("preset={preset};layout=");
    for block in layout {
        out.push_str(&format!(
            "{kind:?}:{visible},",
            kind = block.kind,
            visible = block.visible
        ));
    }
    out.push_str("rows=");
    for row in rows {
        out.push_str(&format!("[{}:", row.shortcuts));
        for block in row.blocks.iter() {
            out.push_str(&format!(
                "{kind:?}:{page:?}:{number}:{total}:{text}:{on}:{cycle},",
                kind = block.kind,
                page = block.page,
                number = block.number,
                total = block.total,
                text = block.text,
                on = block.on,
                cycle = block.has_mode_cycle,
            ));
        }
        out.push(']');
    }
    out.push_str("presets=");
    for item in state.get_presets().iter() {
        out.push_str(&format!(
            "{}:{}:{},",
            item.name, item.status, item.enabled_count
        ));
    }
    out.push_str(&format!(
        "eq={},{}",
        state.get_eq_name(),
        state.get_eq_curve()
    ));
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    use openscl4_models::ModelDriver;
    use openscl4_protocol::FrameDecoder;
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, ReconnectPolicy, SessionError,
        SessionHandle, SessionRunner, SessionView,
    };
    use openscl4_transport::ConnectTarget;
    use openscl4_transport_mock::VirtualSoundcoreDevice;
    use openscq30_i18n::Translate;
    use openscq30_lib::{client::sound_mode::SCALE_NORMAL, settings::SettingId};

    use slint::{ComponentHandle, Model};

    use super::*;
    use crate::ConnectionActions;
    use crate::TransferNote;
    use crate::pilot::migration::fixture::{PRESET, PRESET_GAINS, PROFILE};

    /// The measured virtual Liberty 4 Pro state from `core/data`, decoded by its own driver.
    fn a3954_state() -> DeviceState {
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/data/a3954-pilot-state.bin"
        ));
        let mut decoder = FrameDecoder::default();
        decoder.push(bytes);
        let frame = decoder
            .next_frame()
            .expect("the fixture frame decodes")
            .expect("a complete frame");
        ModelDriver::A3954
            .decode_state(&frame.body)
            .expect("the measured state is valid for the A3954 driver")
    }

    /// The measured virtual Soundcore A3062 state from `core/data`, decoded by its own driver.
    fn a3062_state() -> DeviceState {
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/data/a3062-pilot-state.bin"
        ));
        let mut decoder = FrameDecoder::default();
        decoder.push(bytes);
        let frame = decoder
            .next_frame()
            .expect("the fixture frame decodes")
            .expect("a complete frame");
        ModelDriver::A3062
            .decode_state(&frame.body)
            .expect("the measured state is valid for the A3062 driver")
    }

    /// An AppWindow started through the production first-start path with the migrated 1.x library and the virtual
    /// A3954 already connected. The temporary directory is returned so the configuration and store outlive the test.
    fn migrated_window() -> (
        tempfile::TempDir,
        AppWindow,
        std::sync::mpsc::Receiver<Event>,
        Arc<VirtualTestOpener>,
    ) {
        let opener = Arc::new(VirtualTestOpener::new());
        let (directory, window, events) = migrated_window_with(
            silent_transfer(),
            Arc::clone(&opener) as Arc<dyn SessionOpener>,
        );
        (directory, window, events, opener)
    }

    /// An AppWindow on the production first-start library, the virtual A3954 already connected, with the caller's
    /// own opener and transfer seams.
    fn migrated_window_with(
        transfer: app_transfer::Setup,
        opener: Arc<dyn SessionOpener>,
    ) -> (
        tempfile::TempDir,
        AppWindow,
        std::sync::mpsc::Receiver<Event>,
    ) {
        use crate::pilot::migration::{DATABASE_FILE, fixture::legacy_database};

        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));
        let library = crate::pilot::open_library(directory.path());
        let window = headless_window();
        let events = start_for_test_with(
            &window,
            opener,
            TestSeams::default().setup_with_transfer(
                TrayBinding::presence(false, false, true),
                Presentation::resolve(&crate::config::Settings::default(), || false),
                library,
                transfer,
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        (directory, window, events)
    }

    fn view(connection: ConnectionState, last_confirmed: Option<DeviceState>) -> SessionView {
        SessionView {
            revision: 1,
            generation: 1,
            connection,
            last_confirmed,
            peers: None,
        }
    }

    /// Publishes the window from a snapshot without opening a session; the equalizer page reads its own state the
    /// same way the live publication does.
    fn publish_for_test(window: &AppWindow, view: &SessionView) {
        {
            let state = window.global::<AppState>();
            publish_connection(&state, &view.connection);
            if let Some(confirmed) = view.last_confirmed.as_ref() {
                publish_confirmed(&state, confirmed, EarbudsColor::Silver);
            }
        }
        crate::pilot::app_eq::publish_snapshot(window, view, Numbers::default());
    }

    /// An opener that answers every entry with the virtual Liberty 4 Pro and records what it opened.
    struct VirtualTestOpener {
        opens: AtomicUsize,
        handles: Mutex<Vec<SessionHandle>>,
    }

    impl VirtualTestOpener {
        fn new() -> Self {
            Self {
                opens: AtomicUsize::new(0),
                handles: Mutex::new(Vec::new()),
            }
        }

        fn opens(&self) -> usize {
            self.opens.load(SeqCst)
        }

        fn handles(&self) -> Vec<SessionHandle> {
            self.handles
                .lock()
                .expect("the handles are not poisoned")
                .clone()
        }
    }

    impl SessionOpener for VirtualTestOpener {
        fn open(&self, _entry: &DeviceEntry) -> lifecycle::OpenFuture {
            self.opens.fetch_add(1, SeqCst);
            let handle = lifecycle::start_virtual();
            self.handles
                .lock()
                .expect("the handles are not poisoned")
                .push(handle.clone());
            Box::pin(async move { Ok(handle) })
        }
    }

    /// A saved record the catalog offers next to the virtual device. Its address is made up and reaches no window.
    fn saved_entry() -> DeviceEntry {
        DeviceEntry::saved_a3954(
            "Liberty 4 Pro · saved".to_owned(),
            RedactedMac::from_octets([0, 0, 0, 0, 0, 1]),
        )
    }

    fn test_catalog() -> Catalog {
        Catalog::new(vec![saved_entry()], None)
    }

    /// The card the window shows, by the position the catalog gave it.
    fn card(window: &AppWindow, index: usize) -> DeviceCard {
        window
            .global::<AppState>()
            .get_devices()
            .row_data(index)
            .expect("the card exists")
    }

    /// Applies queued background events until `ready` holds for the window.
    fn wait(
        window: &AppWindow,
        events: &std::sync::mpsc::Receiver<Event>,
        description: &str,
        ready: impl Fn(&AppWindow) -> bool,
    ) {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            if ready(window) {
                return;
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let event = events
                .recv_timeout(remaining)
                .unwrap_or_else(|error| panic!("waiting for {description}: {error}"));
            dispatch(event);
        }
    }

    fn wait_for_connected(window: &AppWindow, events: &std::sync::mpsc::Receiver<Event>) {
        wait(window, events, "the connected Liberty 4 Pro", |window| {
            window.global::<AppState>().get_connection() == ConnectionView::Connected
        });
    }

    /// An empty profile library in a temporary file, so the tests never touch the user's saved entries.
    fn test_library() -> super::super::profiles::Store {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "openscl4-app-wiring-profiles-{}-{}.json",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_file(&path);
        super::super::profiles::Store::open(openscl4_profiles::ProfileStore::new(path))
    }

    /// Transfer seams that open no dialog and read an empty clipboard, for the tests that do not use them.
    fn silent_transfer() -> app_transfer::Setup {
        app_transfer::Setup {
            open: Arc::new(|| None),
            save: Arc::new(|| None),
            clipboard_text: Arc::new(|| None),
            set_clipboard_text: Arc::new(|_text| {}),
        }
    }
    /// The test seams of a backend started without a display: the event-loop end and the window presentation are
    /// recorded instead of reaching a platform window manager, so the tray lifecycle is observable headlessly.
    #[derive(Default)]
    struct TestSeams {
        end_requests: Arc<std::sync::atomic::AtomicUsize>,
        presentations: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl TestSeams {
        fn end_requests(&self) -> usize {
            self.end_requests.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn presentations(&self) -> usize {
            self.presentations.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn setup(
            &self,
            tray: TrayBinding,
            presentation: Presentation,
            library: super::super::profiles::Store,
            diagnostics: app_diagnostics::Setup,
        ) -> Setup {
            self.setup_with_transfer(tray, presentation, library, silent_transfer(), diagnostics)
        }

        /// The setup of a test that reads or writes profile files: the dialogs and clipboard are its own seams.
        fn setup_with_transfer(
            &self,
            tray: TrayBinding,
            presentation: Presentation,
            library: super::super::profiles::Store,
            transfer: app_transfer::Setup,
            diagnostics: app_diagnostics::Setup,
        ) -> Setup {
            Setup {
                numbers: Numbers::default(),
                color: EarbudsColor::Silver,
                open_timeout: OPEN_ATTEMPT_TIMEOUT,
                presentation,
                tray,
                library,
                transfer,
                diagnostics,
                end_event_loop: {
                    let requests = Arc::clone(&self.end_requests);
                    Box::new(move || {
                        requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    })
                },
                present: {
                    let presentations = Arc::clone(&self.presentations);
                    Box::new(move |_window: &AppWindow| {
                        presentations.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    })
                },
            }
        }
    }

    /// The setup every test starts with: no notification-area host, the default presentation, an empty library and
    /// a diagnostics save dialog that writes nowhere.
    fn test_setup() -> Setup {
        TestSeams::default().setup(
            TrayBinding::presence(false, false, true),
            Presentation::resolve(&crate::config::Settings::default(), || false),
            test_library(),
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        )
    }

    /// Starts the backend on the window and returns the event channel its worker dispatches into.
    fn start_for_test(
        window: &AppWindow,
        opener: Arc<dyn SessionOpener>,
    ) -> std::sync::mpsc::Receiver<Event> {
        start_for_test_with(window, opener, test_setup())
    }

    /// Starts the backend with an explicit setup, for a test of the tray, presentation, library or diagnostics
    /// wiring.
    fn start_for_test_with(
        window: &AppWindow,
        opener: Arc<dyn SessionOpener>,
        setup: Setup,
    ) -> std::sync::mpsc::Receiver<Event> {
        start_for_test_with_catalog(window, opener, test_catalog(), setup)
    }

    /// Starts the backend with an explicit catalog, for a scenario whose entry is not the virtual Liberty 4 Pro.
    fn start_for_test_with_catalog(
        window: &AppWindow,
        opener: Arc<dyn SessionOpener>,
        catalog: Catalog,
        setup: Setup,
    ) -> std::sync::mpsc::Receiver<Event> {
        let runtime = build_runtime().expect("the pilot runtime starts");
        let (sender, events) = std::sync::mpsc::channel();
        start(
            window,
            runtime,
            catalog,
            opener,
            Arc::new(move |event| {
                let _ = sender.send(event);
            }),
            setup,
        )
        .expect("the pilot backend starts");
        events
    }

    #[test]
    fn a_scale_position_uses_the_shared_scale_rule() {
        assert_eq!(
            6,
            <i32 as From<u8>>::from(SoundModeSetting::NORMAL.position)
        );
        assert_eq!(
            Some(SoundMode::NoiseCanceling),
            scale_setting(11).map(|setting| setting.mode)
        );
        assert_eq!(
            Some(SoundMode::Normal),
            scale_setting(SCALE_NORMAL).map(|setting| setting.mode)
        );
        assert_eq!(
            Some(SoundMode::Transparency),
            scale_setting(1).map(|setting| setting.mode)
        );
        assert_eq!(None, scale_setting(0));
        assert_eq!(None, scale_setting(12));
    }

    #[test]
    fn the_release_window_shows_confirmed_values_and_the_saved_record_path() {
        // A window needs a display; the Linux CI runner has none, and the Windows CI job runs this test. A headless
        // version would need its own test binary: Slint's platform is process-wide, and the headless pilot tests
        // already install the software platform in this test process. The session wiring itself is covered headless
        // by `pilot::tests` and the equalizer tests; this is a documented limitation, not a passing stand-in.
        if cfg!(target_os = "linux")
            && std::env::var_os("DISPLAY").is_none()
            && std::env::var_os("WAYLAND_DISPLAY").is_none()
        {
            eprintln!("skipping the window test: no display");
            return;
        }
        let window = AppWindow::new().expect("the release window opens in tests");
        seed_state(&window, EarbudsColor::Silver);
        let state = a3954_state();

        // A snapshot without a confirmed snapshot carries no device values, and the equalizer page has nothing to
        // show. This part does not need the session worker.
        publish_for_test(&window, &view(ConnectionState::Connecting, None));
        {
            let app = window.global::<AppState>();
            assert_eq!("", app.get_device_name().as_str());
            assert_eq!("", app.get_device_firmware().as_str());
            assert_eq!(0, app.get_batteries().row_count());
            assert_eq!(-1, app.get_scale_position());
            assert_eq!(ConnectionView::Connecting, app.get_connection());
            assert!(!app.get_eq_available());
            assert_eq!(0, app.get_eq_bands().row_count());
        }

        // The window offers Connect on a card it can open; a live card offers Open instead. Cancel is a pilot-only
        // hidden action because the pilot has no cancellation the window could ask for.
        {
            let gates = window.global::<ConnectionActions>();
            assert!(gates.invoke_offers_connect(false));
            assert!(!gates.invoke_offers_connect(true));
            for connection in [
                ConnectionView::Connecting,
                ConnectionView::Recovering,
                ConnectionView::Lost,
                ConnectionView::Failed,
                ConnectionView::Connected,
            ] {
                assert!(
                    !gates.invoke_offers_cancel(connection, true),
                    "the pilot offers no Cancel action in {connection:?}"
                );
            }
            assert!(gates.invoke_offers_cancel(ConnectionView::Connecting, false));
            assert!(gates.invoke_offers_cancel(ConnectionView::Recovering, false));
            assert!(!gates.invoke_offers_cancel(ConnectionView::Lost, false));
            assert!(!gates.invoke_offers_cancel(ConnectionView::Connected, false));
        }

        // The confirmed snapshot publishes the release window's values.
        publish_for_test(&window, &view(ConnectionState::Ready(state), Some(state)));
        {
            let app = window.global::<AppState>();
            assert_eq!("Liberty 4 Pro", app.get_device_name().as_str());
            assert_eq!("A3954", app.get_device_code().as_str());
            assert_eq!(firmware_text(&state), app.get_device_firmware().to_string());
            assert_eq!(3, app.get_batteries().row_count());
            assert_eq!(confirmed_scale_position(&state), app.get_scale_position());
            // The confirmed snapshot names the scale in the window's own words, not with an empty label.
            for (mode, label) in [
                (ambient_mode::NORMAL, app.get_normal_label()),
                (ambient_mode::TRANSPARENCY, app.get_transparency_label()),
                (
                    ambient_mode::NOISE_CANCELING,
                    app.get_noise_canceling_label(),
                ),
                (ambient_mode::AIRPLANE, app.get_airplane_label()),
            ] {
                assert_eq!(
                    openscq30_lib::client::sound_mode::ambient_mode_label(mode).as_deref(),
                    Some(label.as_str()),
                    "{mode}"
                );
            }
            assert_eq!(
                -1,
                app.get_airplane_index(),
                "the pilot has no typed airplane write, so it offers no airplane chip"
            );
            assert!(app.get_mode_scale());
            assert!(app.get_pilot_limited());
            assert_eq!(
                vec![Page::Equalizer],
                (0..app.get_sound_pages().row_count())
                    .map(|index| app.get_sound_pages().row_data(index).expect("the page"))
                    .collect::<Vec<_>>()
            );
        }

        // The equalizer page is the confirmed curve in the measured visible bands, not a requested value.
        {
            let app = window.global::<AppState>();
            assert!(
                app.get_eq_available(),
                "the confirmed A3954 state reports a curve"
            );
            assert!(
                !app.get_eq_read_only(),
                "the confirmed state admits an equalizer write"
            );
            assert_eq!(crate::EqOutcome::None, app.get_eq_outcome());
            let bands = app.get_eq_bands();
            assert_eq!(
                8,
                bands.row_count(),
                "the page shows the measured visible bands"
            );
            let confirmed = state
                .equalizer
                .or(state.equalizer_left)
                .expect("the confirmed first channel");
            for index in 0..8 {
                let band = bands.row_data(index).expect("the band exists");
                assert_eq!(
                    confirmed.volume_adjustments[index] as i32, band.value,
                    "the band shows the confirmed gain"
                );
            }
            assert_eq!(-120, app.get_eq_min());
            assert_eq!(134, app.get_eq_max());
            assert_eq!("\u{2212}12.0", app.get_eq_min_text().as_str());
            assert_eq!("+13.4", app.get_eq_max_text().as_str());
            assert!(!app.get_eq_chart_line().is_empty());
            assert!(!app.get_eq_chart_area().is_empty());
            assert_eq!(8, app.get_eq_band_count());
            assert_eq!(0, app.get_eq_presets().row_count());
            assert!(!app.get_has_saved_profiles());
            assert_eq!(0, app.get_eq_profiles().row_count());
        }

        // An unidentified device is a typed cause, without a debug dump of the internal state.
        let unidentified = openscl4_session::UnidentifiedState {
            model: None,
            reason: openscl4_session::UnidentifiedReason::UnknownIdentity,
        };
        publish_for_test(
            &window,
            &view(ConnectionState::Unidentified(unidentified), None),
        );
        {
            let app = window.global::<AppState>();
            assert_eq!(ConnectionView::Failed, app.get_connection());
            assert_eq!(FailureKind::Unidentified, app.get_failure_kind());
            assert_eq!("", app.get_failure_text().as_str());
        }

        // A timeout keeps a typed failure kind and no debug text.
        publish_for_test(
            &window,
            &view(
                ConnectionState::Failed(SessionError::Timeout(openscl4_session::IoStage::Receive)),
                None,
            ),
        );
        {
            let app = window.global::<AppState>();
            assert_eq!(FailureKind::TimedOut, app.get_failure_kind());
            assert_eq!("", app.get_failure_text().as_str());
        }

        // The live backend starts on the virtual entry; the catalog also publishes the saved record, which the
        // window offers to connect. The worker opens exactly one session at a time.
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, Arc::clone(&opener) as Arc<dyn SessionOpener>);
        wait_for_connected(&window, &events);
        {
            let app = window.global::<AppState>();
            assert_eq!(2, app.get_devices().row_count());
            assert_eq!("Liberty 4 Pro", app.get_device_name().as_str());
            assert_ne!("", app.get_device_firmware().as_str());
            let virtual_card = card(&window, 0);
            assert_eq!("0", virtual_card.mac.as_str());
            assert!(virtual_card.current);
            assert!(virtual_card.demo);
            let saved = card(&window, 1);
            assert_eq!("1", saved.mac.as_str());
            assert!(!saved.current);
            assert!(!saved.demo);
        }
        assert_eq!(1, opener.opens());
        assert!(matches!(
            opener.handles()[0].subscribe().borrow().connection,
            ConnectionState::Ready(_)
        ));

        // Selecting the saved record through the existing card opens it through the test opener: one owner, the
        // previous session released first, and the confirmed snapshot of the new session on the card.
        window
            .global::<Actions>()
            .invoke_connect("1".to_string().into());
        wait(&window, &events, "the saved record connected", |window| {
            let app = window.global::<AppState>();
            app.get_connection() == ConnectionView::Connected
                && card(window, 1).current
                && !card(window, 1).firmware.is_empty()
        });
        assert_eq!(2, opener.opens(), "one session per selection");
        assert!(
            opener.handles()[0]
                .subscribe()
                .borrow()
                .connection
                .is_terminal(),
            "the previous session is released before the next one opens"
        );
        assert_eq!(
            "Liberty 4 Pro",
            window.global::<AppState>().get_device_name().as_str()
        );

        // A scale step is submitted as a typed command; the scale changes only when a fresh confirmed snapshot
        // reports the requested position.
        window.global::<Actions>().invoke_set_scale(5);
        wait(&window, &events, "the confirmed scale position", |window| {
            window.global::<AppState>().get_scale_position() == 5
        });
        assert_eq!(5, window.global::<AppState>().get_scale_position());

        // The release window's banner separates a refusal before a frame from a write that was not confirmed, and
        // its Retry repeats the exact command the banner names.
        {
            let banner = BannerBinding::new();
            banner.apply_generation(&window, 1);
            let token = banner.submit(1, RetryAction::Mode(SoundModeSetting::NORMAL));
            assert_eq!(None, banner.retry(1), "nothing failed yet");
            banner.fail(&window, token.clone(), banner::FailureTone::Refused);
            let app = window.global::<AppState>();
            assert_eq!(
                SettingId::AmbientSoundMode.translate(),
                app.get_error_label().to_string(),
                "the banner names the setting the refused command changes"
            );
            assert!(
                !app.get_error_unconfirmed(),
                "a refusal before a frame says the device kept its previous value"
            );
            banner.fail(&window, token.clone(), banner::FailureTone::Unconfirmed);
            assert!(
                window.global::<AppState>().get_error_unconfirmed(),
                "an unconfirmed write does not claim the device kept its previous value"
            );
            assert_eq!(
                Some(token.action()),
                banner.retry(1).map(|token| token.action())
            );
            banner.dismiss(&window);
            assert_eq!("", window.global::<AppState>().get_error_label().as_str());
        }

        // An unconfirmed equalizer write keeps the last confirmed curve on the page and reports the write as
        // unconfirmed; the pending position is not a confirmation.
        crate::pilot::app_eq::publish_unconfirmed_snapshot(
            &window,
            &view(ConnectionState::Ready(state), Some(state)),
            Numbers::default(),
        );
        {
            let app = window.global::<AppState>();
            assert_eq!(crate::EqOutcome::Unconfirmed, app.get_eq_outcome());
            assert!(!app.get_eq_pending());
            assert_eq!(
                8,
                app.get_eq_bands().row_count(),
                "the confirmed curve stays shown separately"
            );
            assert_eq!(
                5,
                app.get_scale_position(),
                "the equalizer's unconfirmed write does not alter the confirmed mode scale"
            );
        }

        // Leaving the window releases both sessions the worker opened.
        super::stop();
        for handle in opener.handles() {
            assert!(
                handle.subscribe().borrow().connection.is_terminal(),
                "the session is released when the window leaves"
            );
        }
    }

    #[test]
    fn an_airplane_mode_snapshot_is_off_the_scale() {
        let mut state = a3954_state();
        let measured = i32::from(
            state
                .sound_mode_setting()
                .expect("the measured position")
                .position,
        );
        state.sound_mode = Some(SoundMode::AirplaneMode);
        assert_eq!(
            0,
            confirmed_scale_position(&state),
            "the release window has no position for airplane mode"
        );
        state.sound_mode = Some(SoundMode::Normal);
        assert_eq!(measured, confirmed_scale_position(&state));
    }

    #[test]
    fn a_non_timeout_failure_keeps_a_typed_cause() {
        // The device the transport did not find keeps the window's own "not found" words; every other cause is the
        // typed `Other`, which the window describes with its generic connection advice instead of empty text.
        assert_eq!(
            FailureKind::NotFound,
            failure_kind_for(&SessionError::Transport {
                stage: openscl4_session::IoStage::Connect,
                error: TransportError::DeviceNotFound,
            })
        );
        assert_eq!(
            FailureKind::Other,
            failure_kind_for(&SessionError::Transport {
                stage: openscl4_session::IoStage::Send,
                error: TransportError::Io,
            })
        );
        assert_eq!(FailureKind::Other, failure_kind_for(&SessionError::Closed));
        assert_eq!(
            FailureKind::TimedOut,
            failure_kind_for(&SessionError::Timeout(openscl4_session::IoStage::Receive))
        );
    }

    #[test]
    fn a_mode_result_is_only_a_failure_when_the_session_does_not_confirm_it() {
        let state = a3954_state();
        assert_eq!(None, tone_of_outcome(&Ok(CommandOutcome::Applied(state))));
        assert_eq!(
            Some(banner::FailureTone::Refused),
            tone_of_outcome(&Err(CommandError::QueueTimeout))
        );
    }
    /// A window on the software platform, so the backend tests need no display and no window manager.
    fn headless_window() -> AppWindow {
        use slint::platform::{
            Platform, PlatformError, WindowAdapter,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        };
        struct Headless;
        impl Platform for Headless {
            fn create_window_adapter(
                &self,
            ) -> Result<std::rc::Rc<dyn WindowAdapter>, PlatformError> {
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
        }
        slint::platform::set_platform(Box::new(Headless))
            .expect("this test thread's Slint context is free");
        let window = AppWindow::new().expect("the release window opens in tests");
        seed_state(&window, EarbudsColor::Silver);
        window
    }

    #[test]
    fn the_developer_opt_in_is_the_only_way_to_the_previous_pilot_window() {
        assert_eq!(
            Interface::Window,
            interface_from(false),
            "a normal start opens the existing OpenSCL4 window"
        );
        assert_eq!(
            Interface::Stand,
            interface_from(true),
            "the previous pilot window is reachable only through the explicit developer opt-in"
        );
    }

    #[test]
    fn the_saved_presentation_reaches_the_appwindow_and_its_overview_order() {
        let window = headless_window();
        let settings = crate::config::Settings {
            theme: crate::config::AppTheme::Dark,
            accent: crate::config::Accent::Rose,
            content_scale: crate::config::ContentScale::Percent125,
            overview_layout: Some("equalizer,soundMode,!quickPresets".to_owned()),
            ..crate::config::Settings::default()
        };
        let presentation = Presentation::resolve(&settings, || false);
        presentation.apply(&window);
        {
            let theme = window.global::<crate::Theme>();
            assert!(theme.get_dark(), "the saved dark theme reaches the window");
            assert_eq!(
                1.25,
                theme.get_content_scale(),
                "the saved content scale reaches the window"
            );
            assert_eq!(crate::PaletteChoice::Rose, theme.get_palette());
        }

        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener,
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                presentation,
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let state = window.global::<AppState>();
        let rows = state.get_overview_rows();
        let first: Vec<BlockKind> = rows
            .row_data(0)
            .expect("the overview row")
            .blocks
            .iter()
            .map(|block| block.kind)
            .collect();
        assert_eq!(
            vec![BlockKind::Equalizer, BlockKind::SoundMode],
            first,
            "the saved card order puts the equalizer before the sound mode"
        );
        let layout = state.get_layout_blocks();
        let hidden: Vec<(BlockKind, bool)> = layout
            .iter()
            .map(|block| (block.kind, block.visible))
            .collect();
        assert!(
            hidden.contains(&(BlockKind::QuickPresets, false)),
            "the saved layout hides the quick-preset card: {hidden:?}"
        );
        assert_eq!(
            Some(0),
            layout
                .iter()
                .position(|block| block.kind == BlockKind::Equalizer),
            "the equalizer is the first saved block"
        );
        super::stop();
    }

    #[test]
    fn the_device_settings_pages_are_filled_from_the_confirmed_state() {
        let window = headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();

        assert!(
            window
                .global::<AppState>()
                .get_device_pages()
                .iter()
                .any(|page| page == Page::Controls),
            "the confirmed model offers its gesture page"
        );

        actions.invoke_navigate(Page::Controls);
        let panels = window.global::<AppState>().get_panels();
        let presses = panels.row_data(0).expect("the gestures panel");
        assert_eq!(crate::PanelKind::Presses, presses.kind);
        let rows: Vec<crate::SettingRow> = presses.rows.iter().collect();
        assert!(!rows.is_empty(), "the reported gestures are listed");
        for row in &rows {
            assert!(row.kind == crate::RowKind::Select);
            assert!(!row.label.is_empty());
            assert!(row.options.row_count() > 1, "the action choices are listed");
        }
        let first_ids: Vec<String> = rows.iter().map(|row| row.id.to_string()).collect();
        assert!(
            first_ids.iter().all(|id| id.starts_with("left")),
            "the left side is the page's first choice: {first_ids:?}"
        );
        // Choosing the right earbud refuses the same page for that side.
        actions.invoke_set_side(ControlSide::Right);
        let panels = window.global::<AppState>().get_panels();
        let presses = panels.row_data(0).expect("the gestures panel");
        let ids: Vec<String> = presses.rows.iter().map(|row| row.id.to_string()).collect();
        assert!(
            ids.iter().all(|id| id.starts_with("right")),
            "the right side's gestures follow the side choice: {ids:?}"
        );

        actions.invoke_navigate(Page::Connections);
        let panels = window.global::<AppState>().get_panels();
        let panel = panels.row_data(0).expect("the connections panel");
        assert_eq!(crate::PanelKind::DualDevices, panel.kind);
        let ids: Vec<String> = panel.rows.iter().map(|row| row.id.to_string()).collect();
        assert!(ids.iter().any(|id| id == "dualConnections"));
        assert!(ids.iter().any(|id| id == "dualConnectionsDevices"));

        actions.invoke_navigate(Page::Case);
        let panels = window.global::<AppState>().get_panels();
        let panel = panels.row_data(0).expect("the case panel");
        assert_eq!(crate::PanelKind::CaseScreen, panel.kind);
        let ids: Vec<String> = panel.rows.iter().map(|row| row.id.to_string()).collect();
        for id in ["atmospheric", "remoteCamera", "findDevice", "spatialAudio"] {
            assert!(
                ids.iter().any(|known| known == id),
                "{id} is listed: {ids:?}"
            );
        }
        let language = panel
            .rows
            .iter()
            .find(|row| row.id == "caseLanguage")
            .expect("the prompt language row");
        assert_eq!(3, language.options.row_count());
        for label in language.options.iter() {
            assert!(!label.is_empty(), "the prompt language is named");
        }

        actions.invoke_navigate(Page::Effects);
        let panels = window.global::<AppState>().get_panels();
        let panel = panels.row_data(0).expect("the effects panel");
        let ldac = panel
            .rows
            .iter()
            .find(|row| row.id == "ldac")
            .expect("the LDAC row");
        assert!(ldac.checked, "the confirmed LDAC value is published");

        actions.invoke_navigate(Page::About);
        let panels = window.global::<AppState>().get_panels();
        let info = panels.row_data(0).expect("the identity panel");
        let firmware = info
            .rows
            .iter()
            .find(|row| row.id == "firmwareVersion")
            .expect("the firmware row");
        assert!(
            !firmware.text.is_empty(),
            "the confirmed firmware is published"
        );
        let diagnostics = panels.row_data(1).expect("the diagnostics panel");
        let ids: Vec<String> = diagnostics
            .rows
            .iter()
            .map(|row| row.id.to_string())
            .collect();
        assert_eq!(
            vec![
                "pilotCaptureFrames".to_string(),
                "pilotExportDiagnostics".to_string(),
                "pilotDiagnosticsResult".to_string()
            ],
            ids
        );
        super::stop();
    }

    #[test]
    fn a_devices_button_write_goes_through_the_one_session() {
        let window = headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();
        actions.invoke_navigate(Page::Controls);
        // The first gesture's first action is the reported current one; move it one step and wait for the
        // confirmed state to report the changed action, not the requested one.
        let row = window
            .global::<AppState>()
            .get_panels()
            .row_data(0)
            .expect("the gestures panel")
            .rows
            .row_data(0)
            .expect("the first gesture");
        let before = row.index;
        let Some(next) = (row.index + 1).checked_rem(row.options.row_count() as i32) else {
            return;
        };
        actions.invoke_set_option(row.id.to_string().into(), next);
        wait(&window, &events, "the confirmed gesture action", |window| {
            let panels = window.global::<AppState>().get_panels();
            panels
                .row_data(0)
                .and_then(|panel| panel.rows.row_data(0))
                .is_some_and(|row| row.index != before)
        });
        assert_eq!(
            1,
            opener.opens(),
            "the settings page uses the one session already open"
        );
        super::stop();
    }

    #[test]
    fn the_about_page_exports_a_sanitized_archive_with_the_test_chooser() {
        let window = headless_window();
        let directory = tempfile::tempdir().expect("temporary export directory");
        let export = directory.path().join("diagnostics.zip");
        let chosen = export.clone();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener,
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                Presentation::resolve(&crate::config::Settings::default(), || false),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(move || Some(chosen.clone())),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();
        actions.invoke_navigate(Page::About);
        actions.invoke_set_toggle("pilotCaptureFrames".into(), true);
        // a write with its read-back gives the capture something to record
        actions.invoke_set_scale(SCALE_NORMAL);
        wait(&window, &events, "the confirmed scale position", |window| {
            window.global::<AppState>().get_scale_position() == SCALE_NORMAL
        });
        actions.invoke_press("pilotExportDiagnostics".into());
        wait(&window, &events, "the exported archive", |window| {
            window
                .global::<AppState>()
                .get_panels()
                .row_data(1)
                .and_then(|panel| panel.rows.row_data(2))
                .is_some_and(|row| row.text.as_str() == export.to_string_lossy())
        });

        let bytes = std::fs::read(&export).expect("the export wrote the archive");
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).expect("the archive reads");
        let mut names = Vec::new();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).expect("the archive entry");
            let mut content = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut content).expect("the entry reads");
            names.push(
                entry
                    .name()
                    .expect("the archive entry has a name")
                    .into_owned(),
            );
            if entry.name().expect("the archive entry has a name") == "frames.jsonl" {
                assert!(
                    !content.is_empty(),
                    "the captured frames are in the archive"
                );
            }
        }
        assert!(names.iter().any(|name| name == "manifest.json"));
        assert!(names.iter().any(|name| name == "frames.jsonl"));
        let haystack = String::from_utf8_lossy(&bytes);
        assert!(!haystack.contains("Liberty 4 Pro \u{b7} test"));
        assert!(!haystack.contains("00:00:00:00:00:01"));
        super::stop();
    }

    #[test]
    fn a_migrated_preset_is_applied_on_the_virtual_a3954_through_the_appwindow() {
        use crate::pilot::migration::fixture::{PRESET, PRESET_GAINS, PROFILE, legacy_database};

        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory
            .path()
            .join(crate::pilot::migration::DATABASE_FILE);
        drop(legacy_database(&source));
        // the production first-start path: the import runs before the window opens the store
        let library = crate::pilot::open_library(directory.path());
        let window = headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener.clone(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                Presentation::resolve(&crate::config::Settings::default(), || false),
                library,
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        {
            let state = window.global::<AppState>();
            let profiles: Vec<String> = state
                .get_eq_profiles()
                .iter()
                .map(|profile| profile.name.to_string())
                .collect();
            assert_eq!(vec![PROFILE.to_string()], profiles);
            let presets: Vec<String> = state
                .get_preset_cards()
                .iter()
                .map(|preset| preset.name.to_string())
                .collect();
            assert_eq!(vec![PRESET.to_string()], presets);
        }
        window
            .global::<Actions>()
            .invoke_apply_preset(PRESET.into());
        wait(&window, &events, "the migrated preset applied", |window| {
            let state = window.global::<AppState>();
            state
                .get_preset_cards()
                .row_data(0)
                .is_some_and(|card| card.status == 2)
                && state.get_scale_position() == SCALE_NORMAL
                && !state.get_eq_curve().is_empty()
        });
        {
            let state = window.global::<AppState>();
            let shown: Vec<i32> = state.get_eq_bands().iter().map(|band| band.value).collect();
            assert!(
                shown
                    .iter()
                    .any(|value| PRESET_GAINS.iter().any(|gain| i32::from(*gain) == *value)),
                "the confirmed curve carries the migrated preset's gains: {shown:?}"
            );
        }
        // Applying a preset confirms a mode and a curve, which must not clear the saved library that EqBinding does
        // not own. The migrated profile is still the one row the library published before the preset was applied.
        {
            let state = window.global::<AppState>();
            assert!(
                state.get_has_saved_profiles(),
                "the preset result keeps the saved-profile panel available"
            );
            let profiles: Vec<String> = state
                .get_eq_profiles()
                .iter()
                .map(|profile| profile.name.to_string())
                .collect();
            assert_eq!(
                vec![PROFILE.to_string()],
                profiles,
                "applying the migrated preset keeps the saved profile row"
            );
        }
        // The migrated profile itself still applies and marks itself in effect: the library rows and the matched
        // name are republished by LibraryBinding from the new confirmed curve instead of being owned by EqBinding.
        window.global::<Actions>().invoke_eq_apply(PROFILE.into());
        wait(&window, &events, "the migrated profile applied", |window| {
            let state = window.global::<AppState>();
            state.get_eq_name().as_str() == PROFILE
                && state
                    .get_eq_profiles()
                    .row_data(0)
                    .is_some_and(|profile| profile.in_effect)
        });
        {
            let state = window.global::<AppState>();
            assert_eq!(PROFILE, state.get_eq_name().as_str());
            assert!(
                state
                    .get_eq_profiles()
                    .row_data(0)
                    .is_some_and(|profile| profile.in_effect),
                "the applied profile is marked in effect"
            );
        }
        assert_eq!(1, opener.opens(), "the preset uses the one open session");
        super::stop();
    }

    /// A live equalizer value is published by EqBinding alone; the rows of the saved library that LibraryBinding
    /// owns must survive both the immediate pending publication and the confirmed snapshot.
    #[test]
    fn a_live_equalizer_move_keeps_the_saved_profiles() {
        let (_directory, window, events, opener) = migrated_window();
        let (current, gain) = {
            let app = window.global::<AppState>();
            let band = app.get_eq_bands().row_data(0).expect("the first band");
            let gain = if band.value < app.get_eq_max() - 10 {
                band.value + 10
            } else {
                band.value - 10
            };
            (band.value, gain)
        };
        window.global::<Actions>().invoke_eq_preview(0, gain);
        {
            let app = window.global::<AppState>();
            assert_ne!(current, gain);
            assert!(
                app.get_has_saved_profiles(),
                "a pending equalizer value keeps the saved-profile panel available"
            );
            let rows: Vec<String> = app
                .get_eq_profiles()
                .iter()
                .map(|profile| profile.name.to_string())
                .collect();
            assert_eq!(
                vec![PROFILE.to_string()],
                rows,
                "the immediate publication of a live value keeps the saved row"
            );
            assert!(
                app.get_eq_pending(),
                "the live value is queued until a confirmed snapshot reports it"
            );
        }
        wait(
            &window,
            &events,
            "the live equalizer value confirmed",
            |window| {
                let app = window.global::<AppState>();
                !app.get_eq_pending()
                    && app
                        .get_eq_bands()
                        .row_data(0)
                        .is_some_and(|band| band.value == gain)
            },
        );
        {
            let app = window.global::<AppState>();
            assert!(app.get_has_saved_profiles());
            let rows: Vec<String> = app
                .get_eq_profiles()
                .iter()
                .map(|profile| profile.name.to_string())
                .collect();
            assert_eq!(
                vec![PROFILE.to_string()],
                rows,
                "the confirmed snapshot does not clear the saved row"
            );
        }
        assert_eq!(
            1,
            opener.opens(),
            "the live value uses the one open session"
        );
        super::stop();
    }

    /// An acknowledgement-only write settles without a confirmation; that publication belongs to EqBinding and must
    /// leave the library fields LibraryBinding owns untouched.
    #[test]
    fn an_unconfirmed_equalizer_write_keeps_the_saved_profiles() {
        let (_directory, window, _events, opener) = migrated_window();
        let (name_before, rows_before) = {
            let app = window.global::<AppState>();
            (
                app.get_eq_name().to_string(),
                app.get_eq_profiles().row_count(),
            )
        };
        assert!(rows_before > 0, "the migrated library published a row");
        let confirmed = a3954_state();
        crate::pilot::app_eq::publish_unconfirmed_snapshot(
            &window,
            &view(ConnectionState::Ready(confirmed), Some(confirmed)),
            Numbers::default(),
        );
        {
            let app = window.global::<AppState>();
            assert_eq!(crate::EqOutcome::Unconfirmed, app.get_eq_outcome());
            assert!(
                !app.get_eq_pending(),
                "the settle dropped the pending position"
            );
            assert!(
                app.get_has_saved_profiles(),
                "an unconfirmed write keeps the saved-profile panel available"
            );
            let rows: Vec<String> = app
                .get_eq_profiles()
                .iter()
                .map(|profile| profile.name.to_string())
                .collect();
            assert_eq!(vec![PROFILE.to_string()], rows);
            assert_eq!(
                name_before,
                app.get_eq_name().to_string(),
                "the equalizer result does not clear or replace the matched profile name"
            );
        }
        assert_eq!(
            1,
            opener.opens(),
            "the unconfirmed write uses the one open session"
        );
        super::stop();
    }

    /// The opposite control: on a session change, LibraryBinding still clears the entries of the replaced model and
    /// publishes the entries of the new one.
    #[test]
    fn the_library_clears_the_old_model_and_publishes_the_new_one() {
        let (_directory, window, _events, opener) = migrated_window();
        let old_curve = {
            let app = window.global::<AppState>();
            app.get_eq_profiles()
                .row_data(0)
                .expect("the migrated profile row")
                .curve
                .to_string()
        };
        with_backend(|backend| backend.library.detach(&window));
        {
            let app = window.global::<AppState>();
            assert!(
                !app.get_has_saved_profiles(),
                "a replaced session clears the library panel"
            );
            assert_eq!(0, app.get_eq_profiles().row_count());
        }
        let confirmed = a3062_state();
        let next = view(ConnectionState::Ready(confirmed), Some(confirmed));
        with_backend(|backend| backend.library.apply_view(&window, &next, true));
        {
            let app = window.global::<AppState>();
            assert!(
                app.get_has_saved_profiles(),
                "the new model publishes its library panel"
            );
            assert_eq!(1, app.get_eq_profiles().row_count());
            let row = app
                .get_eq_profiles()
                .row_data(0)
                .expect("the A3062 profile row");
            assert_eq!(PROFILE, row.name.as_str());
            assert_ne!(
                old_curve,
                row.curve.to_string(),
                "the row is the new model's entry, not the replaced model's entry"
            );
        }
        assert_eq!(1, opener.opens(), "the session change used the one session");
        super::stop();
    }

    /// Reopening the same model must publish the same library again after the old models were cleared.
    #[test]
    fn the_library_republishes_an_unchanged_model_after_a_session_change() {
        use crate::pilot::migration::fixture::PRESET;

        let (_directory, window, _events, opener) = migrated_window();
        with_backend(|backend| backend.library.detach(&window));
        {
            let app = window.global::<AppState>();
            assert_eq!(0, app.get_eq_profiles().row_count());
            assert_eq!(0, app.get_preset_cards().row_count());
            assert_eq!(0, app.get_presets().row_count());
        }
        let confirmed = a3954_state();
        let next = view(ConnectionState::Ready(confirmed), Some(confirmed));
        with_backend(|backend| backend.library.apply_view(&window, &next, true));
        {
            let app = window.global::<AppState>();
            assert!(app.get_has_saved_profiles());
            assert_eq!(1, app.get_eq_profiles().row_count());
            assert_eq!(
                PROFILE,
                app.get_eq_profiles()
                    .row_data(0)
                    .expect("the unchanged profile is published again")
                    .name
                    .as_str()
            );
            assert_eq!(1, app.get_preset_cards().row_count());
            assert_eq!(
                PRESET,
                app.get_preset_cards()
                    .row_data(0)
                    .expect("the unchanged preset card is published again")
                    .name
                    .as_str()
            );
            assert_eq!(1, app.get_presets().row_count());
            assert_eq!(
                PRESET,
                app.get_presets()
                    .row_data(0)
                    .expect("the unchanged overview preset is published again")
                    .name
                    .as_str()
            );
        }
        assert_eq!(1, opener.opens(), "the session change used the one session");
        super::stop();
    }

    #[test]
    fn closing_the_appwindow_with_a_hosted_tray_hides_it_and_restores_without_a_second_session() {
        let window = headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let seams = TestSeams::default();
        let events = start_for_test_with(
            &window,
            opener.clone(),
            seams.setup(
                TrayBinding::presence(true, true, true),
                Presentation::resolve(&crate::config::Settings::default(), || false),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        assert_eq!(1, opener.opens());

        // Closing the window keeps the app and its one session in the notification area.
        with_backend(Backend::close_requested);
        assert_eq!(0, seams.end_requests(), "a hosted tray keeps the app");
        assert_eq!(1, opener.opens(), "closing does not open a second session");
        // Losing the tray host brings the hidden window back, still on the same session.
        with_backend(|backend| {
            backend.on_event(Event::TrayStatus(crate::app::tray::TrayStatus {
                host: false,
                registered: false,
            }));
        });
        assert_eq!(
            1,
            seams.presentations(),
            "only the window hidden into the tray is shown again"
        );
        assert_eq!(1, opener.opens(), "the restore opens no second connection");
        // Without a host the next close ends the app, and leaving releases the session.
        with_backend(Backend::close_requested);
        assert_eq!(
            1,
            seams.end_requests(),
            "the app asks the event loop to end"
        );
        super::stop();
        for handle in opener.handles() {
            assert!(
                handle.subscribe().borrow().connection.is_terminal(),
                "leaving the app released its session"
            );
        }
    }

    /// The row of a published panel page, after navigating there.
    fn setting_row(window: &AppWindow, page: Page, id: &str) -> Option<crate::SettingRow> {
        window.global::<Actions>().invoke_navigate(page);
        let panels = window.global::<AppState>().get_panels();
        for panel in panels.iter() {
            for row in panel.rows.iter() {
                if row.id.as_str() == id {
                    return Some(row);
                }
            }
        }
        None
    }

    /// The rows of one panel page, after navigating there.
    fn page_rows(window: &AppWindow, page: Page) -> Vec<crate::SettingRow> {
        window.global::<Actions>().invoke_navigate(page);
        window
            .global::<AppState>()
            .get_panels()
            .iter()
            .flat_map(|panel| panel.rows.iter().collect::<Vec<_>>())
            .collect()
    }

    #[test]
    fn a_later_start_imports_nothing_after_the_claim() {
        use crate::pilot::migration::{
            DATABASE_FILE, MARKER_FILE, STORE_FILE, fixture::legacy_database,
        };

        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));
        let marker = directory.path().join(MARKER_FILE);
        let store = directory.path().join(STORE_FILE);

        // A later start loses the one-app claim before it opens the store or runs the import: it writes neither the
        // marker nor the store of the app that owns the folder.
        assert!(
            claim_and_import(directory.path(), || false).is_none(),
            "a later start opens no library"
        );
        assert!(!store.exists(), "a later start writes no store");
        assert!(
            !marker.exists(),
            "a later start writes no completion marker"
        );

        // The first start claims the folder first and only then imports the 1.x data.
        assert!(
            claim_and_import(directory.path(), || true).is_some(),
            "the first start opens the imported library"
        );
        assert!(store.exists(), "the first start publishes the store");
        assert!(
            marker.exists(),
            "the first start records the completed import"
        );
    }

    #[test]
    fn an_ldac_write_and_a_case_feature_write_are_confirmed_through_the_appwindow() {
        let window = headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);

        let ldac = setting_row(&window, Page::Effects, "ldac").expect("the LDAC row");
        let target = !ldac.checked;
        window
            .global::<Actions>()
            .invoke_set_toggle("ldac".into(), target);
        wait(&window, &events, "the confirmed LDAC value", |window| {
            setting_row(window, Page::Effects, "ldac")
                .is_some_and(|row| row.checked == target && row.enabled)
        });

        let atmospheric =
            setting_row(&window, Page::Case, "atmospheric").expect("the atmospheric row");
        let target = !atmospheric.checked;
        window
            .global::<Actions>()
            .invoke_set_toggle("atmospheric".into(), target);
        wait(
            &window,
            &events,
            "the confirmed charging-case feature",
            |window| {
                setting_row(window, Page::Case, "atmospheric")
                    .is_some_and(|row| row.checked == target && row.enabled)
            },
        );

        assert_eq!(
            1,
            opener.opens(),
            "the settings writes use the one session already open"
        );
        super::stop();
    }

    #[test]
    fn the_case_language_select_writes_through_the_one_session() {
        let window = headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);

        let row =
            setting_row(&window, Page::Case, "caseLanguage").expect("the prompt language row");
        assert_eq!(3, row.options.row_count());
        let target = (row.index + 1).rem_euclid(3);
        window
            .global::<Actions>()
            .invoke_set_option("caseLanguage".into(), target);
        wait(
            &window,
            &events,
            "the confirmed prompt language",
            |window| {
                setting_row(window, Page::Case, "caseLanguage")
                    .is_some_and(|row| row.index == target)
            },
        );
        assert_eq!(1, opener.opens());
        super::stop();
    }

    #[test]
    fn a_remembered_source_action_reaches_the_one_session() {
        let window = headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);

        let sources = setting_row(&window, Page::Connections, "dualConnectionsDevices")
            .expect("the remembered sources row");
        let before = sources.options.row_count();
        if before > 0 {
            window
                .global::<Actions>()
                .invoke_remove_item("dualConnectionsDevices".into(), 0);
            wait(&window, &events, "the confirmed source list", |window| {
                setting_row(window, Page::Connections, "dualConnectionsDevices")
                    .is_some_and(|row| row.options.row_count() < before)
            });
        } else {
            // A confirmed multipoint-off state has no list; the multipoint flag itself is still a typed write.
            let row = setting_row(&window, Page::Connections, "dualConnections")
                .expect("the multipoint row");
            let target = !row.checked;
            window
                .global::<Actions>()
                .invoke_set_toggle("dualConnections".into(), target);
            wait(
                &window,
                &events,
                "the confirmed multipoint flag",
                |window| {
                    setting_row(window, Page::Connections, "dualConnections")
                        .is_some_and(|row| row.checked == target)
                },
            );
        }
        assert_eq!(1, opener.opens());
        super::stop();
    }

    #[test]
    fn a_lost_link_keeps_the_confirmed_rows_visible_and_disables_their_inputs() {
        let window = headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);

        let confirmed = a3954_state();
        let recovering = view(
            ConnectionState::Reconnecting {
                last_confirmed: confirmed,
                reason: SessionError::Closed,
            },
            Some(confirmed),
        );
        with_backend(|backend| backend.publish(&recovering));

        let rows = page_rows(&window, Page::Case);
        assert!(!rows.is_empty(), "the confirmed case rows stay published");
        assert!(
            rows.iter().all(|row| !row.enabled),
            "a recovering link disables the settings inputs instead of emptying the page"
        );
        assert!(
            rows.iter().any(|row| row.checked),
            "the confirmed values stay visible while the link recovers"
        );
        let ldac = setting_row(&window, Page::Effects, "ldac").expect("the LDAC row");
        assert!(!ldac.enabled, "the LDAC input is closed");
        assert_eq!(
            a3954_state().ldac_enabled(),
            Some(ldac.checked),
            "the confirmed LDAC value is still shown"
        );
        super::stop();
    }

    #[test]
    fn a_settings_write_on_a_stale_generation_is_refused_before_a_frame() {
        let window = headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);

        // A snapshot from a connection generation the live session no longer has: admission must refuse the write
        // before any frame, and the banner must name the typed refusal.
        let confirmed = a3954_state();
        let stale = SessionView {
            revision: 9,
            generation: 99,
            connection: ConnectionState::Ready(confirmed),
            last_confirmed: Some(confirmed),
            peers: None,
        };
        with_backend(|backend| backend.publish(&stale));
        let row = setting_row(&window, Page::Effects, "ldac").expect("the LDAC row");
        let target = !row.checked;
        window
            .global::<Actions>()
            .invoke_set_toggle("ldac".into(), target);
        let state = window.global::<AppState>();
        assert_eq!(
            SettingId::Ldac.translate(),
            state.get_error_label().to_string(),
            "the refusal is a typed banner for the changed setting"
        );
        assert!(
            !state.get_error_unconfirmed(),
            "an admission refusal before a frame says the device kept its previous value"
        );
        let row = setting_row(&window, Page::Effects, "ldac").expect("the LDAC row");
        assert_eq!(
            confirmed.ldac_enabled(),
            Some(row.checked),
            "the refused request never becomes the confirmed value"
        );
        super::stop();
    }

    /// The transfer panels' test seams: the chosen import path, the chosen export path and an in-memory clipboard.
    struct TransferSeams {
        import: Arc<Mutex<Option<std::path::PathBuf>>>,
        export: std::path::PathBuf,
        clipboard: Arc<Mutex<Option<String>>>,
    }

    impl TransferSeams {
        fn new(directory: &std::path::Path) -> Self {
            Self {
                import: Arc::new(Mutex::new(None)),
                export: directory.join("export.json"),
                clipboard: Arc::new(Mutex::new(None)),
            }
        }

        fn choose_import(&self, path: impl Into<std::path::PathBuf>) {
            *self.import.lock().expect("the import path is not poisoned") = Some(path.into());
        }

        fn export_path(&self) -> &std::path::Path {
            &self.export
        }

        fn setup(&self) -> app_transfer::Setup {
            let import = Arc::clone(&self.import);
            let export = self.export.clone();
            let clipboard_read = Arc::clone(&self.clipboard);
            let clipboard_write = Arc::clone(&self.clipboard);
            app_transfer::Setup {
                open: Arc::new(move || {
                    import
                        .lock()
                        .expect("the import path is not poisoned")
                        .clone()
                }),
                save: Arc::new(move || Some(export.clone())),
                clipboard_text: Arc::new(move || {
                    clipboard_read
                        .lock()
                        .expect("the clipboard is not poisoned")
                        .clone()
                }),
                set_clipboard_text: Arc::new(move |text: &str| {
                    *clipboard_write
                        .lock()
                        .expect("the clipboard is not poisoned") = Some(text.to_owned());
                }),
            }
        }
    }

    /// An opener that answers with the virtual A3954 whose first sound-mode write is acknowledged but not applied;
    /// the equalizer writes are never applied either, so one application stops at a field while the link is up.
    struct MismatchOpener;

    impl SessionOpener for MismatchOpener {
        fn open(&self, _entry: &DeviceEntry) -> lifecycle::OpenFuture {
            Box::pin(async {
                Ok(SessionRunner::start_with_policy(
                    VirtualSoundcoreDevice::with_first_sound_mode_mismatch(
                        SoundModeSetting {
                            mode: SoundMode::NoiseCanceling,
                            position: 10,
                        },
                        SoundModeSetting {
                            mode: SoundMode::NoiseCanceling,
                            position: 8,
                        },
                    ),
                    ConnectTarget {
                        mac: RedactedMac::from_octets([0; 6]),
                        service: None,
                    },
                    ReconnectPolicy::Internal,
                ))
            })
        }
    }

    /// The names of the saved profiles the window publishes.
    fn saved_profile_names(window: &AppWindow) -> Vec<String> {
        window
            .global::<AppState>()
            .get_eq_profiles()
            .iter()
            .map(|profile| profile.name.to_string())
            .collect()
    }

    /// The published preset cards as their names and marks.
    fn preset_marks(window: &AppWindow) -> Vec<(String, i32)> {
        window
            .global::<AppState>()
            .get_preset_cards()
            .iter()
            .map(|card| (card.name.to_string(), card.status))
            .collect()
    }

    #[test]
    fn a_profiles_file_imports_exports_and_survives_reopening_through_the_appwindow() {
        use crate::pilot::migration::{DATABASE_FILE, destination, fixture::legacy_database};
        use openscl4_profiles::ProfileStore;
        use openscq30_lib::client::equalizer::{TransferProfile, parse_profiles, profiles_json};

        // The ordinary start opens the existing OpenSCL4 window; no developer variable selects the old pilot window.
        assert_eq!(Interface::Window, interface_from(false));

        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));
        let seams = TransferSeams::new(directory.path());
        let import_path = directory.path().join("import.json");
        let corrupt_path = directory.path().join("corrupt.json");
        let imported = TransferProfile {
            name: "Импорт".to_owned(),
            volume_adjustments: vec![-12.0, 0.0, 13.4, 0.0, 0.0, 0.0, 0.0, 0.0],
        };
        std::fs::write(&import_path, profiles_json(std::slice::from_ref(&imported)))
            .expect("the test writes the profiles file");
        std::fs::write(&corrupt_path, "not a profiles file")
            .expect("the test writes the corrupt file");
        seams.choose_import(&import_path);

        // The production first-start path: the 1.x import runs before the window opens the store.
        let library = crate::pilot::open_library(directory.path());
        let window = headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener,
            TestSeams::default().setup_with_transfer(
                TrayBinding::presence(false, false, true),
                Presentation::resolve(&crate::config::Settings::default(), || false),
                library,
                seams.setup(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();
        assert_eq!(vec![PROFILE.to_owned()], saved_profile_names(&window));
        assert_eq!(
            1,
            window.global::<AppState>().get_eq_export_count(),
            "the migrated profile starts selected for export"
        );

        // A live equalizer value is published by EqBinding alone; its republish must not reset the user's export
        // selection (that regression is why the export count belongs to LibraryBinding alone).
        let gain = {
            let app = window.global::<AppState>();
            let band = app.get_eq_bands().row_data(0).expect("the first band");
            if band.value < app.get_eq_max() - 10 {
                band.value + 10
            } else {
                band.value - 10
            }
        };
        actions.invoke_eq_preview(0, gain);
        assert_eq!(
            1,
            window.global::<AppState>().get_eq_export_count(),
            "the live equalizer publication keeps the export selection"
        );
        wait(
            &window,
            &events,
            "the live equalizer value confirmed",
            |window| {
                let app = window.global::<AppState>();
                !app.get_eq_pending()
                    && app
                        .get_eq_bands()
                        .row_data(0)
                        .is_some_and(|band| band.value == gain)
            },
        );
        assert_eq!(
            1,
            window.global::<AppState>().get_eq_export_count(),
            "a confirmed snapshot keeps the export selection too"
        );

        // Import the file: the preview names the profile, and confirming writes it to the versioned store.
        actions.invoke_eq_import_file();
        wait(&window, &events, "the import preview", |window| {
            let app = window.global::<AppState>();
            app.get_importing() && app.get_import_items().row_count() == 1
        });
        {
            let app = window.global::<AppState>();
            let item = app
                .get_import_items()
                .row_data(0)
                .expect("the preview item");
            assert_eq!(0, item.status, "a new profile of the measured bands");
            assert!(!app.get_import_blocked());
        }
        actions.invoke_eq_import();
        wait(&window, &events, "the imported profile", |window| {
            let app = window.global::<AppState>();
            app.get_eq_profiles().row_count() == 2
                && app.get_transfer_note() == TransferNote::Imported
                && app.get_transfer_count() == 1
        });
        assert_eq!(
            vec![PROFILE.to_owned(), "Импорт".to_owned()],
            saved_profile_names(&window)
        );
        // The committed store already holds the imported profile, before any restart.
        let snapshot = ProfileStore::new(destination(directory.path()))
            .load()
            .expect("the store reads")
            .expect("the store exists");
        assert_eq!(
            vec![-120, 0, 134, 0, 0, 0, 0, 0],
            snapshot
                .equalizer_profile("A3954", "Импорт")
                .expect("the imported profile is stored")
                .volume_adjustments
        );

        // Export the selection; the file is the client's own format and carries the same decibels.
        actions.invoke_eq_export_file();
        wait(&window, &events, "the exported file", |window| {
            window.global::<AppState>().get_transfer_note() == TransferNote::FileSaved
        });
        let exported =
            std::fs::read_to_string(seams.export_path()).expect("the export wrote its file");
        let exported_profiles = parse_profiles(&exported).expect("the export is a profiles file");
        assert_eq!(2, exported_profiles.len());
        assert_eq!(
            Some(imported),
            exported_profiles
                .iter()
                .find(|profile| profile.name == "Импорт")
                .cloned()
        );
        assert!(
            exported_profiles
                .iter()
                .any(|profile| profile.name == PROFILE)
        );

        // Re-importing the file the window exported leaves one record per name instead of duplicating them.
        seams.choose_import(seams.export_path());
        actions.invoke_eq_import_file();
        wait(&window, &events, "the re-import preview", |window| {
            let app = window.global::<AppState>();
            app.get_importing() && app.get_import_items().row_count() == 2
        });
        actions.invoke_eq_import();
        wait(&window, &events, "the re-imported profiles", |window| {
            let app = window.global::<AppState>();
            app.get_eq_profiles().row_count() == 2
                && app.get_transfer_note() == TransferNote::Imported
                && app.get_transfer_count() == 2
        });

        // A file that is not a profiles file is a typed note and leaves the library as it was.
        seams.choose_import(&corrupt_path);
        actions.invoke_eq_import_file();
        wait(&window, &events, "the not-a-profiles-file note", |window| {
            window.global::<AppState>().get_transfer_note() == TransferNote::NotProfiles
        });
        assert_eq!(
            vec![PROFILE.to_owned(), "Импорт".to_owned()],
            saved_profile_names(&window),
            "a bad file changes no saved profile"
        );

        super::stop();
        let reopened = ProfileStore::new(destination(directory.path()))
            .load()
            .expect("the reopened store reads")
            .expect("the reopened store exists");
        let names: Vec<&str> = reopened
            .equalizer_profiles
            .iter()
            .filter(|profile| profile.key.model == "A3954")
            .map(|profile| profile.key.name.as_str())
            .collect();
        assert_eq!(vec![PROFILE, "Импорт"], {
            let mut names = names.clone();
            names.sort_unstable();
            names
        });
        assert!(
            reopened.equalizer_profile("A3954", "Импорт").is_some(),
            "the imported profile is still there after the window left"
        );
    }

    #[test]
    fn the_preset_editor_saves_its_flags_and_the_applied_mark_clears_when_values_change() {
        let (_directory, window, events, opener) = migrated_window();
        let actions = window.global::<Actions>();
        assert_eq!(
            1,
            window.global::<AppState>().get_preset_cards().row_count()
        );
        assert!(
            preset_marks(&window).iter().all(|(_, status)| *status != 2),
            "nothing was applied on this connection yet"
        );

        // The editor lists the migrated preset's stored fields with their enabled flags.
        actions.invoke_preset_edit(PRESET.into());
        assert_eq!(
            PRESET,
            window.global::<AppState>().get_editing_preset().as_str()
        );
        let rows: Vec<crate::PresetFieldRow> = window
            .global::<AppState>()
            .get_preset_groups()
            .iter()
            .flat_map(|group| group.fields.iter().collect::<Vec<_>>())
            .collect();
        let ids: Vec<String> = rows.iter().map(|row| row.id.to_string()).collect();
        for id in [
            "ambientSoundMode",
            "manualNoiseCanceling",
            "volumeAdjustments",
        ] {
            assert!(
                ids.iter().any(|known| known == id),
                "{id} is editable: {ids:?}"
            );
        }
        assert!(
            rows.iter().all(|row| row.enabled),
            "the migrated fields start enabled"
        );
        // The stored level has no place in the confirmed Normal mode, so applying it leaves that field out.
        assert_eq!(
            1,
            window.global::<AppState>().get_preset_skipped(),
            "the editor names the field the application would skip"
        );

        // The user's choice is saved immediately and is part of the preset the session would apply.
        actions.invoke_preset_toggle(PRESET.into(), "manualNoiseCanceling".into(), false);
        assert_eq!(0, window.global::<AppState>().get_preset_skipped());
        let rows: Vec<crate::PresetFieldRow> = window
            .global::<AppState>()
            .get_preset_groups()
            .iter()
            .flat_map(|group| group.fields.iter().collect::<Vec<_>>())
            .collect();
        assert!(
            rows.iter()
                .any(|row| row.id == "manualNoiseCanceling" && !row.enabled),
            "the cleared field is published as cleared"
        );

        // "Load current settings" takes the confirmed values and keeps the choice of fields.
        actions.invoke_preset_load(PRESET.into());
        actions.invoke_preset_edit("".into());
        assert_eq!(
            "",
            window.global::<AppState>().get_editing_preset().as_str()
        );

        // Applying the preset confirms its mode and curve through the one session.
        actions.invoke_apply_preset(PRESET.into());
        wait(&window, &events, "the applied preset", |window| {
            preset_marks(window)
                .iter()
                .any(|(name, status)| name == PRESET && *status == 2)
        });

        // A preset created from the confirmed values matches them without having been applied: one mark each.
        actions.invoke_preset_create("Второй".into(), false);
        wait(&window, &events, "the second preset card", |window| {
            window.global::<AppState>().get_preset_cards().row_count() == 2
        });
        let marks = preset_marks(&window);
        assert!(
            marks.contains(&(PRESET.to_owned(), 2)),
            "the applied preset is marked applied: {marks:?}"
        );
        assert!(
            marks.contains(&("Второй".to_owned(), 1)),
            "the preset with the same values matches without being applied: {marks:?}"
        );

        // Changing a value the applied preset wrote clears its applied mark: it no longer matches the device.
        let gain = {
            let app = window.global::<AppState>();
            let band = app.get_eq_bands().row_data(0).expect("the first band");
            if band.value < app.get_eq_max() - 10 {
                band.value + 10
            } else {
                band.value - 10
            }
        };
        actions.invoke_eq_preview(0, gain);
        wait(
            &window,
            &events,
            "the changed curve clears the applied mark",
            |window| {
                let app = window.global::<AppState>();
                !app.get_eq_pending() && preset_marks(window).iter().all(|(_, status)| *status != 2)
            },
        );
        assert_eq!(
            1,
            opener.opens(),
            "the editor and the application use the one open session"
        );

        // The editor's flags are committed to the versioned store.
        super::stop();
        drop(window);
        let reopened = crate::pilot::open_library(_directory.path());
        let stored = reopened
            .library
            .preset(ModelDriver::A3954, PRESET)
            .expect("the edited preset was committed");
        assert!(
            stored
                .fields
                .iter()
                .any(|field| field.setting_id == "manualNoiseCanceling" && !field.is_enabled),
            "the cleared field is still cleared after the restart"
        );
        assert!(
            stored
                .fields
                .iter()
                .any(|field| field.setting_id == "volumeAdjustments" && field.is_enabled),
            "the other fields keep their flags"
        );
    }

    #[test]
    fn a_partial_preset_application_is_visible_and_is_not_the_applied_mark() {
        let (_directory, window, events) =
            migrated_window_with(silent_transfer(), Arc::new(MismatchOpener));
        let actions = window.global::<Actions>();
        assert_eq!(
            10,
            window.global::<AppState>().get_scale_position(),
            "the virtual device confirms noise canceling at position 10"
        );
        assert!(
            preset_marks(&window).iter().all(|(_, status)| *status != 2),
            "nothing was applied on this connection yet"
        );

        // The preset asks for the normal mode; the device acknowledges the write but reports noise canceling at
        // another position, so the session reports the field it could not confirm.
        actions.invoke_apply_preset(PRESET.into());
        wait(&window, &events, "the partial preset result", |window| {
            window.global::<AppState>().get_preset_partial()
        });
        {
            let app = window.global::<AppState>();
            assert_eq!(
                SettingId::AmbientSoundMode.translate(),
                app.get_error_label().to_string(),
                "the banner names the field that was not confirmed"
            );
            assert!(
                app.get_error_unconfirmed(),
                "the write was sent and not confirmed, so its current value is unknown"
            );
            assert_eq!(
                1,
                app.get_preset_skipped(),
                "the stored level the pilot cannot write stays reported as skipped"
            );
            assert!(
                preset_marks(&window).iter().all(|(_, status)| *status != 2),
                "a partial application is not the applied mark"
            );
            assert!(
                app.get_eq_bands()
                    .row_data(0)
                    .is_some_and(|band| band.value != i32::from(PRESET_GAINS[0])),
                "the unconfirmed curve is not published as confirmed"
            );
        }
        super::stop();
    }

    /// Applies queued background events until `ready` holds and collects every confirmed snapshot a published view
    /// carried, so a test can assert a partial application against the device state the session confirmed.
    fn wait_with_confirmed_views(
        window: &AppWindow,
        events: &std::sync::mpsc::Receiver<Event>,
        description: &str,
        ready: impl Fn(&AppWindow) -> bool,
    ) -> Vec<DeviceState> {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut confirmed = Vec::new();
        loop {
            if ready(window) {
                return confirmed;
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let event = events
                .recv_timeout(remaining)
                .unwrap_or_else(|error| panic!("waiting for {description}: {error}"));
            if let Event::ViewChanged { view, .. } = &event
                && let Some(state) = &view.last_confirmed
            {
                confirmed.push(*state);
            }
            dispatch(event);
        }
    }

    /// The catalog of the partial-application regression: the virtual Liberty 4 Pro and a saved P30i. The
    /// regression needs the A3936 driver, whose mode write the virtual device applies while its curve write is
    /// acknowledged but not applied.
    fn p30i_catalog() -> Catalog {
        Catalog::new(
            vec![DeviceEntry {
                id: 0,
                label: "P30i".to_owned(),
                model: ModelDriver::A3936,
                demo: false,
                source: devices::DeviceSource::Virtual,
            }],
            None,
        )
    }

    /// An opener that answers the catalog's entries with their models' virtual devices.
    struct ModelsOpener;

    impl SessionOpener for ModelsOpener {
        fn open(&self, entry: &DeviceEntry) -> lifecycle::OpenFuture {
            let handle = if entry.model == ModelDriver::A3936 {
                SessionRunner::start_with_policy(
                    openscl4_transport_mock::VirtualA3936,
                    ConnectTarget {
                        mac: RedactedMac::from_octets([0; 6]),
                        service: None,
                    },
                    ReconnectPolicy::Internal,
                )
            } else {
                lifecycle::start_virtual()
            };
            Box::pin(async move { Ok(handle) })
        }
    }

    /// The stored P30i preset and its store path. The preset's mode is not the fixture's Normal state, so the mode
    /// write has to be confirmed before the curve write stops the application.
    fn p30i_library(
        directory: &std::path::Path,
    ) -> (super::super::profiles::Store, std::path::PathBuf) {
        use openscl4_profiles::{
            PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, QuickPreset, QuickPresetField,
        };

        let path = directory.join("p30i-profiles.json");
        let preset = QuickPreset {
            key: ProfileKey {
                model: "A3936".to_owned(),
                name: "Работа".to_owned(),
            },
            fields: vec![
                QuickPresetField {
                    setting_id: "ambientSoundMode".to_owned(),
                    value: PresetValue::String("NoiseCanceling".to_owned()),
                    is_enabled: true,
                },
                QuickPresetField {
                    setting_id: "volumeAdjustments".to_owned(),
                    value: PresetValue::I16Vec(vec![-120, 0, 134, 0, 0, 0, 0, 0, 0, 0]),
                    is_enabled: true,
                },
            ],
        };
        ProfileStore::new(path.clone())
            .replace(&ProfileSnapshot {
                quick_presets: vec![preset],
                ..ProfileSnapshot::default()
            })
            .expect("the test stores the P30i preset");
        (
            super::super::profiles::Store::open(ProfileStore::new(path.clone())),
            path,
        )
    }

    /// A file whose profiles were parsed but cannot be used with the confirmed model is a typed note, and the
    /// import writes nothing even though it was confirmed.
    #[test]
    fn a_file_with_profiles_the_device_cannot_use_is_a_typed_note_and_keeps_the_library() {
        use crate::pilot::migration::{DATABASE_FILE, destination, fixture::legacy_database};
        use openscl4_profiles::ProfileStore;
        use openscq30_lib::client::equalizer::{TransferProfile, profiles_json};

        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));
        let seams = TransferSeams::new(directory.path());
        let library = crate::pilot::open_library(directory.path());
        let window = headless_window();
        let events = start_for_test_with(
            &window,
            Arc::new(VirtualTestOpener::new()),
            TestSeams::default().setup_with_transfer(
                TrayBinding::presence(false, false, true),
                Presentation::resolve(&crate::config::Settings::default(), || false),
                library,
                seams.setup(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let store_path = destination(directory.path());
        let before = ProfileStore::new(store_path.clone())
            .load()
            .expect("the migrated store reads")
            .expect("the migrated store exists");
        assert_eq!(vec![PROFILE.to_owned()], saved_profile_names(&window));

        for (name, gains) in [
            ("Чужие полосы", vec![1.0, 2.0]),
            (
                "Вне диапазона",
                vec![20.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            ),
        ] {
            let path = directory.path().join(format!("{name}.json"));
            std::fs::write(
                &path,
                profiles_json(&[TransferProfile {
                    name: name.to_owned(),
                    volume_adjustments: gains,
                }]),
            )
            .expect("the test writes the profiles file");
            seams.choose_import(&path);
            window.global::<Actions>().invoke_eq_import_file();
            wait(&window, &events, "the blocked import preview", |window| {
                let app = window.global::<AppState>();
                app.get_importing()
                    && app.get_import_blocked()
                    && app.get_import_items().row_count() == 1
            });
            // The dialog disables its Import button for a blocked file; confirming it anyway must still be a
            // typed cause and must not write the parseable profiles of the file.
            window
                .global::<AppState>()
                .set_transfer_note(TransferNote::None);
            window.global::<Actions>().invoke_eq_import();
            wait(&window, &events, "the blocked-file note", |window| {
                window.global::<AppState>().get_transfer_note()
                    == TransferNote::IncompatibleProfiles
            });
            assert_eq!(
                vec![PROFILE.to_owned()],
                saved_profile_names(&window),
                "a blocked file adds no profile"
            );
        }

        let after = ProfileStore::new(store_path)
            .load()
            .expect("the store still reads")
            .expect("the store still exists");
        assert_eq!(before, after, "a blocked import changes no stored record");
        super::stop();
    }

    /// A store refusal is a localized transfer note, not the device error banner, and the store keeps its records.
    #[test]
    fn a_store_refusal_is_a_transfer_note_and_not_a_device_error() {
        let (_directory, window, _events, _opener) = migrated_window();
        assert_eq!("", window.global::<AppState>().get_error_label().as_str());

        window
            .global::<Actions>()
            .invoke_eq_save("   ".into(), false);

        {
            let app = window.global::<AppState>();
            assert_eq!(
                TransferNote::StoreFailed,
                app.get_transfer_note(),
                "the refused save is a typed transfer note"
            );
            assert_eq!(
                "",
                app.get_error_label().as_str(),
                "a store refusal is not shown as a device write"
            );
            assert!(
                !app.get_error_unconfirmed(),
                "a store refusal leaves the device untouched"
            );
        }
        assert_eq!(
            vec![PROFILE.to_owned()],
            saved_profile_names(&window),
            "the store keeps its saved profile"
        );
        super::stop();
    }

    /// A preset that stops at its curve still reports the mode field the confirmed device state carries, and the
    /// confirmed names are derived from that snapshot rather than from re-reading the saved preset.
    #[test]
    fn a_partial_preset_names_the_fields_its_confirmed_snapshot_carries() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let (library, store_path) = p30i_library(directory.path());
        let window = headless_window();
        let events = start_for_test_with_catalog(
            &window,
            Arc::new(ModelsOpener),
            p30i_catalog(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                Presentation::resolve(&crate::config::Settings::default(), || false),
                library,
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        // The window starts on the virtual Liberty 4 Pro; the P30i is the saved card beside it.
        wait_for_connected(&window, &events);
        window.global::<Actions>().invoke_connect("1".into());
        wait(&window, &events, "the P30i session", |window| {
            let app = window.global::<AppState>();
            app.get_connection() == ConnectionView::Connected
                && app.get_preset_cards().row_count() == 1
        });

        window
            .global::<Actions>()
            .invoke_apply_preset("Работа".into());
        let confirmed = wait_with_confirmed_views(
            &window,
            &events,
            "the partially applied P30i preset",
            |window| window.global::<AppState>().get_preset_partial(),
        );

        // The mode write was confirmed before the curve write stopped the application; the curve stays the
        // device's own, so the confirmed fields are derived from this device state.
        let state = confirmed
            .iter()
            .rev()
            .find(|state| state.sound_mode == Some(SoundMode::NoiseCanceling))
            .copied()
            .expect("the confirmed device state carries the requested mode");
        let requested_curve =
            openscq30_lib::client::saved_presets::saved_curve(&[-120, 0, 134, 0, 0, 0, 0, 0, 0, 0]);
        assert!(
            state.equalizer_left != Some(requested_curve)
                && state.equalizer_right != Some(requested_curve),
            "the unconfirmed curve stays the device's own"
        );
        let mut expected = Vec::new();
        if state.sound_mode == Some(SoundMode::NoiseCanceling) {
            expected.push(SettingId::AmbientSoundMode.translate());
        }
        if state.equalizer_left == Some(requested_curve)
            && state.equalizer_right == Some(requested_curve)
        {
            expected.push(SettingId::VolumeAdjustments.translate());
        }
        {
            let app = window.global::<AppState>();
            assert_eq!(
                expected.join(", "),
                app.get_preset_confirmed().to_string(),
                "the published fields are the ones the confirmed snapshot carries"
            );
            assert_eq!(
                SettingId::AmbientSoundMode.translate(),
                app.get_preset_confirmed().to_string(),
                "the confirmed mode is named and the unconfirmed curve is not"
            );
            assert!(
                preset_marks(&window).iter().all(|(_, status)| *status != 2),
                "a partial application is not the applied mark"
            );
        }

        // Nothing was confirmed as applied, and the saved preset stays in the library and in the store.
        assert_eq!(
            1,
            window.global::<AppState>().get_preset_cards().row_count()
        );
        let stored = openscl4_profiles::ProfileStore::new(store_path)
            .load()
            .expect("the store still reads")
            .expect("the store still exists");
        assert!(
            stored.quick_preset("A3936", "Работа").is_some(),
            "the saved preset survives a partial application"
        );
        super::stop();
    }
}
