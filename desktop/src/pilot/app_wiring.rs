//! The closed pilot's release window: `--desktop-pilot` opens the existing `AppWindow` (pages, navigation,
//! theme and components of `desktop/ui/app.slint`) and drives it from one modular session.
//!
//! The legacy controller in `src/app/` is not started, so no second connection is opened and the legacy release
//! path is untouched. The window presents the same catalog the previous selector did ([`devices::Catalog`]): the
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
//! was not confirmed ("its current value is unknown"). The pages this milestone does not wire are not offered:
//! unsupported actions are hidden through `AppState.pilot-limited` instead of looking functional.
//!
//! The saved-record path runs without Bluetooth in debug builds through `OPENSCL4_PILOT_TEST_OPENER`: the test opener
//! answers every entry with the virtual Liberty 4 Pro and the catalog gains one saved record, so the UI Automation
//! scenario can select the saved card and connect it without hardware. A release build ignores the variable.
//!
//! Saved presentation settings (theme, accent, content scale and card order) are **not** wired by this module: #273
//! owns the `presentation` module, and the integrator's AppWindow wiring must replace the local theme/scale/overview
//! helpers below with `presentation::resolve`/`apply`/`apply_title_bar`/`apply_overview`. This pilot backend only
//! seeds a working window; it does not claim the saved presentation settings are applied.
//!
//! The release default launch stays with #278; this module only provides the `--desktop-pilot` backend. Tray, saved
//! equalizer profiles, import/export, migration, the device's presets and the remaining settings pages are later
//! integration work on top of this backend (see the PR's integration-only list).

use std::{sync::Arc, time::Duration};

use openscl4_models::{DeviceState, ModelDriver, SoundMode, SoundModeSetting};
use openscl4_session::{ConnectionState, SessionCommand, SessionError, SessionView};
use openscl4_transport::{RedactedMac, TransportError};
use openscq30_lib::{
    DeviceModel,
    client::{
        battery::{BatteryLabel, DeviceBattery, with_missing_earbud},
        sound_mode::{ambient_mode, ambient_mode_label, scale_mode},
    },
};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{
    CLOSE_TIMEOUT, Dispatch, Event,
    app_eq::EqBinding,
    app_session::SessionRef,
    banner::{self, BannerBinding, CommandToken, RetryAction, tone_of_outcome},
    build_runtime,
    devices::{self, Catalog, DeviceEntry},
    lifecycle::{self, Lifecycle, OPEN_ATTEMPT_TIMEOUT, OpenError, PlatformOpener, SessionOpener},
};
use crate::{
    Actions, AppState, AppWindow, Battery, Connection as ConnectionView, DeviceCard, FailureKind,
    Page, Theme,
    config::{Accent, AppTheme, Config},
    equalizer::Numbers,
    model::device_art::{EarbudsColor, art_color},
};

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

/// Opens the existing release window on the modular session and runs it until the window is closed.
pub(super) fn run() -> anyhow::Result<()> {
    let config_dir = crate::config_directory()?;
    let config = Config::load(config_dir.join("openscl4-config.toml"));
    let runtime = build_runtime()?;
    // Same startup order as the release window in `lib.rs::run`: window chrome and Linux scale before the window.
    crate::window_chrome::init(crate::app::keep_title_bar)?;
    #[cfg(target_os = "linux")]
    crate::linux_scale::init();
    let window = AppWindow::new()?;
    // The bundled translation can only be selected once the first Slint component exists.
    let language = crate::model::languages::apply(config.settings.language.as_deref());
    let numbers = Numbers {
        comma: crate::model::languages::find(language)
            .is_some_and(|language| language.decimal_comma),
    };
    let dark = match config.settings.theme {
        AppTheme::Dark => true,
        AppTheme::Light => false,
        AppTheme::System => crate::window_chrome::system_prefers_dark(),
    };
    // The card and the device art follow the chosen colour, or the theme when the user chose none.
    let color = art_color(dark, config.settings.earbuds_color);
    apply_theme(&window, &config, dark);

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
        },
    )?;

    window.window().on_close_requested(|| {
        if let Err(error) = slint::quit_event_loop() {
            tracing::warn!("could not end the pilot event loop: {error}");
        }
        slint::CloseRequestResponse::HideWindow
    });

    let result = (|| -> anyhow::Result<()> {
        window.show()?;
        slint::run_event_loop()?;
        Ok(())
    })();
    stop();
    result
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
    let lifecycle = Lifecycle::spawn(runtime.handle(), opener, dispatch, open_timeout);
    let devices = AppDevices::new(catalog);
    let backend = Backend {
        window: window.as_weak(),
        devices,
        session,
        eq: eq.clone(),
        banner,
        generation: 0,
        epoch: 0,
        runtime,
        lifecycle,
        color,
    };
    BACKEND.with(|cell| *cell.borrow_mut() = Some(backend));
    install_actions(window);
    eq.install(window);
    with_backend(|backend| backend.begin());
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
        // The banner and the equalizer page belong to the session that is being replaced.
        self.banner.dismiss(&window);
        self.eq.reset_for_open(&window);
        clear_confirmed(&window);
        window
            .global::<AppState>()
            .set_connection(ConnectionView::Connecting);
        self.devices.publish(&window, self.color);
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
            }
            Event::ViewChanged { epoch, view } => {
                if epoch == self.epoch {
                    self.publish(&view);
                }
            }
            // The release-window backend submits the actions this milestone supports; the previous pilot window's
            // reports belong to its own binding and are not shown here.
            Event::AudioFinished { .. } | Event::EqSettled { .. } => {}
        }
    }

    /// Publishes one session snapshot: connection, confirmed values, device cards, equalizer page and the banner's
    /// generation.
    fn publish(&mut self, view: &SessionView) {
        let Some(window) = self.window() else {
            return;
        };
        self.generation = view.generation;
        self.devices.confirmed = view.last_confirmed;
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
        self.banner.apply_generation(&window, view.generation);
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
            return;
        };
        match token.action() {
            RetryAction::Mode(setting) => self.submit_mode(setting, Some(token)),
            RetryAction::Equalizer(setting) => self.eq.retry(&window, setting, token),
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

    fn shutdown(self) {
        if let Some(window) = self.window() {
            self.banner.dismiss(&window);
            self.eq.stop();
            window
                .global::<AppState>()
                .set_connection(ConnectionView::Off);
        }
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

    {
        let weak = window.as_weak();
        actions.on_navigate(move |page| {
            if let Some(window) = weak.upgrade() {
                window.global::<AppState>().set_page(page);
            }
        });
    }
    actions.on_dismiss_error(|| with_backend(Backend::dismiss_error));
    actions.on_set_scale(|position| with_backend(|backend| backend.set_scale(position)));
    actions.on_retry(|| with_backend(Backend::retry));
    actions.on_connect(|mac| with_backend(|backend| backend.connect(mac.as_str())));
}

/// Applies the config's own theme to the window.
///
/// TODO(#273): the presentation module owns this; the integrator's AppWindow wiring replaces this helper and
/// [`seed_state`] with `presentation::resolve`/`apply`/`apply_title_bar`/`apply_overview` so the saved theme, content
/// scale and card order reach the pilot. Until then this backend must not be described as applying them.
fn apply_theme(window: &AppWindow, config: &Config, dark: bool) {
    let theme = window.global::<Theme>();
    theme.set_dark(dark);
    theme.set_content_scale(config.settings.content_scale.factor());
    theme.set_palette(match config.settings.accent {
        Accent::Purple => crate::PaletteChoice::Purple,
        Accent::Sage => crate::PaletteChoice::Sage,
        Accent::Rose => crate::PaletteChoice::Rose,
    });
}

/// What is known before the first snapshot: the window's own defaults, the scale the pilot's model uses, and the
/// fact that the pages this milestone does not wire are not offered.
///
/// TODO(#273): the fixed overview rows are a seed for this backend; the integrator's AppWindow wiring replaces them
/// with `presentation::apply_overview` (and the theme/scale helpers with the rest of the `presentation` module).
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
    // The equalizer page is the one sound page this milestone wires; its bands come from the confirmed snapshot.
    state.set_sound_pages(ModelRc::new(VecModel::from(vec![Page::Equalizer])));
    state.set_device_pages(ModelRc::new(VecModel::default()));
    state.set_overview_rows(ModelRc::new(VecModel::from(vec![crate::OverviewRow {
        shortcuts: false,
        blocks: ModelRc::new(VecModel::from(vec![crate::OverviewBlockData {
            kind: crate::BlockKind::SoundMode,
            page: Page::Overview,
            number: 0,
            total: 0,
            text: String::new().into(),
            on: true,
            has_mode_cycle: false,
        }])),
    }])));
    state.set_quick_toggles(ModelRc::new(VecModel::default()));
    state.set_all_toggles(ModelRc::new(VecModel::default()));
    state.set_eq_available(false);
    state.set_eq_pending(false);
    state.set_has_saved_profiles(false);
    state.set_error_label("".into());
    state.set_error_unconfirmed(false);
    state.set_linux(cfg!(target_os = "linux"));
    state.set_app_version(env!("CARGO_PKG_VERSION").into());
    state.set_app_language(0);
    state.set_one_earbud(false);
    state.set_connection_reason("".into());
    state.set_failure_kind(FailureKind::None);
    state.set_failure_text("".into());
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
///
/// The release window reads them from the legacy settings snapshot's localized options; the modular state reports only
/// the current value, so the shared [`ambient_mode_label`] rule supplies the same words from the same catalog. The
/// scale's mode text and its three labels stay empty only before the first confirmed snapshot.
fn publish_mode_labels(state: &AppState<'_>) {
    let label = |mode: &str| ambient_mode_label(mode).unwrap_or_default();
    state.set_normal_label(label(ambient_mode::NORMAL).into());
    state.set_transparency_label(label(ambient_mode::TRANSPARENCY).into());
    state.set_noise_canceling_label(label(ambient_mode::NOISE_CANCELING).into());
    state.set_airplane_label(label(ambient_mode::AIRPLANE).into());
    // The pilot cannot select airplane mode: the only typed sound-mode command positions the 1-11 scale, whose
    // positions are Normal, Transparency and Noise canceling, and the core has no positioned airplane write. The
    // scale therefore keeps the airplane chip hidden (`airplane-index` -1) instead of offering a control that would
    // not reach the device; the airplane words above still name the mode when the device reports it.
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
fn firmware_text(state: &DeviceState) -> String {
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
fn storage_model(driver: ModelDriver) -> Option<DeviceModel> {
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
            // The window's own localized "changes are paused until the device is back" text is used; a debug
            // form of the session error is never shown.
            state.set_connection(ConnectionView::Recovering);
        }
        ConnectionState::Unidentified(unidentified) => {
            // A device that is not this release's model is a typed failure with its own cause, not a generic
            // connection error and not a debug dump of the state.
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    use openscl4_models::ModelDriver;
    use openscl4_protocol::FrameDecoder;
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, SessionError, SessionHandle, SessionView,
    };
    use openscq30_i18n::Translate;
    use openscq30_lib::{client::sound_mode::SCALE_NORMAL, settings::SettingId};

    use slint::{ComponentHandle, Model};

    use super::*;
    use crate::ConnectionActions;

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

    /// Starts the backend on the window and returns the event channel its worker dispatches into.
    fn start_for_test(
        window: &AppWindow,
        opener: Arc<VirtualTestOpener>,
    ) -> std::sync::mpsc::Receiver<Event> {
        let runtime = build_runtime().expect("the pilot runtime starts");
        let (sender, events) = std::sync::mpsc::channel();
        start(
            window,
            runtime,
            test_catalog(),
            opener,
            Arc::new(move |event| {
                let _ = sender.send(event);
            }),
            Setup {
                numbers: Numbers::default(),
                color: EarbudsColor::Silver,
                open_timeout: OPEN_ATTEMPT_TIMEOUT,
            },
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
        let events = start_for_test(&window, Arc::clone(&opener));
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
            banner.fail(&window, token, banner::FailureTone::Refused);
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
            banner.fail(&window, token, banner::FailureTone::Unconfirmed);
            assert!(
                window.global::<AppState>().get_error_unconfirmed(),
                "an unconfirmed write does not claim the device kept its previous value"
            );
            assert_eq!(
                Some(token.action()),
                banner.retry(1).map(CommandToken::action)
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
}
