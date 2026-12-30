//! The default desktop and its `--desktop-pilot` alias open the existing
//! `AppWindow` with one modular session.
//!
//! The window presents the saved and virtual devices in [`devices::Catalog`]:
//! virtual Liberty 4 Pro used by the reproducible contract tests, then every saved record of the release client whose
//! model the modular core implements (all forty registered codes, mapped through the shared registry). A saved record
//! without a driver is a card that names its unavailability instead of disappearing. A card's Connect opens that
//! entry through one serialized [`Lifecycle`] worker, which closes the previous session and waits for its transport
//! release before starting the next one; there is one `SessionRunner`, one `SessionHandle` and one snapshot
//! subscription at a time ([`SessionRef`]). The device cards, the connection state and the confirmed values are
//! published from the session's own snapshots.
//!
//! The session, not the saved record, confirms the model: the snapshot of an attempt belongs to the record only when
//! the session identified that record's public code. A session that answers as another model is not the saved
//! device, so the record stays blocked (its card says which models did not match), none of that session's state is
//! published under the record, and the worker closes the session and waits for its transport release. Only a later
//! attempt for the same record can clear the block. A snapshot of an attempt the window already replaced belongs to
//! its own epoch and is ignored, so a late result of a previous selection never changes the shown record's state.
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
//! - [`app_modes`] fills the existing Sound mode page from the confirmed state and the model's capabilities: the
//!   A3954 keeps the release window's one 1-11 scale, a model without a position scale is drawn as tiles of the
//!   ambient modes it offers (written with `SetAmbientSoundMode`), and the shared ambient family's noise-canceling
//!   and transparency sub-modes become rows of the page. The known core limits (the A3951's unselectable sub-modes,
//!   the D1202 family's private block, the packed manual levels and the extended/dual/A3959 sub-mode families) are
//!   named in that module.
//! - [`app_eq`] fills the existing Equalizer page with the confirmed curve, the saved profiles and the device's own
//!   factory presets: the A3949's 22 presets and the Motion+'s six are chips, the confirmed preset id selects one, a
//!   chip sends the typed `ApplyQuickPreset` preset command, and a model without a custom preset (the A3949) shows
//!   its curve read-only instead of an editor that could not reach the device.
//! - [`app_settings`] fills the existing device pages from the confirmed state and its capabilities (gestures and
//!   the button reset, LDAC with the shared read-only reason, the charging case's features, prompt language and
//!   status, multipoint and the remembered sources, the About page's firmware), and from the shared settings
//!   catalog where the pages carry settings beyond those handlers: Comfort, Power, Sleep, Lights, Alarms and Other,
//!   including the D1301 alarm list and auto-stop timer read through their own reports. [`app_diagnostics`] owns the
//!   diagnostics page: the three read-only probes with their progress, the review with the optional note, the local
//!   archive save and the prefilled issue that only its own button opens.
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
//! The saved-record path runs without Bluetooth in debug builds through `OPENSCL4_PILOT_TEST_OPENER`: `virtual` (or
//! any other value) answers every entry with the virtual responder of its own model (the Liberty 4 Pro, the Space
//! One Pro, the P20i/P25i/R50i, the two P31i/R60i family codes and the D1301, A3876, A3953, A3955 and A3116
//! families the settings pages cover) and writes the three saved records the UI Automation scenario drives
//! (Liberty 4 Pro · test, Space One Pro · test, P20i / P25i / R50i · test) into the app's own saved-device store,
//! so it can select, connect and forget each saved card without hardware. The opener requires an isolated
//! configuration directory, which keeps the fixture records between launches. `virtual-one-earbud` makes the A3949 record
//! answer with the one-earbud responder;
//! `virtual-fault` makes the A3954 record controllable through the fault directory described on [`TestOpenerKind`].
//! A model without a virtual responder is a typed refusal, never another model answering for it. A release build
//! ignores the variable.
//!
//! The default launch and its `--desktop-pilot` alias share this backend. The previous
//! pilot window (`ui/pilot.slint`, behind `OPENSCL4_PILOT_WINDOW`) stays only as the comparison stand for its own
//! tests.

use std::{io::ErrorKind, path::Path, sync::Arc, time::Duration};

use anyhow::{Context, ensure};
use openscl4_models::{DeviceState, ModelDriver, SoundMode, SoundModeSetting};
use openscl4_session::{ConnectionState, SessionError};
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
    Dispatch, Event,
    app_catalog::{self, CatalogPath},
    app_diagnostics::{self, DiagnosticsBinding},
    app_eq::EqBinding,
    app_library::{self, LibraryBinding},
    app_modes::{self, ModesBinding},
    app_preferences::{Preferences, TrayFactory},
    app_session::SessionRef,
    app_settings::SettingsBinding,
    app_transfer,
    banner::BannerBinding,
    build_runtime,
    devices::{self, Catalog, DeviceEntry},
    lifecycle::{self, Lifecycle, OPEN_ATTEMPT_TIMEOUT, OpenError, PlatformOpener, SessionOpener},
};
use crate::{
    AppState, AppWindow, Battery, BlockKind, Connection as ConnectionView, DeviceCard,
    DeviceUnavailable, FailureKind, LayoutBlock, LocalizedText, OverviewBlockData, OverviewRow,
    Page, QuickToggle, SettingsPanel,
    app::{
        tray::{TrayBinding, TrayHandlers, TrayNoticeClock, TrayPanelConnection},
        tray_panel_host::TrayPanelHost,
    },
    config::Config,
    equalizer::Numbers,
    model::{device_art::EarbudsColor, overview::OverviewBlock},
    window_chrome::TitleBar,
};

#[path = "app_wiring_backend.rs"]
mod backend;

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

/// The debug-only UI Automation seam's saved records, in the order the scenario drives them: one per model whose
/// page it opens, each with the seam's own label and a made-up address that reaches no window. The storage model is
/// the record's own model, so a later start of the same configuration directory reads the same record back.
fn test_seam_records() -> Vec<(DeviceEntry, DeviceModel)> {
    vec![
        (
            DeviceEntry::saved_a3954(
                "Liberty 4 Pro · test".to_owned(),
                RedactedMac::from_octets([0, 0, 0, 0, 0, 1]),
            ),
            DeviceModel::SoundcoreA3954,
        ),
        (
            DeviceEntry::saved(
                ModelDriver::A3062,
                "Space One Pro · test".to_owned(),
                RedactedMac::from_octets([0, 0, 0, 0, 0, 2]),
            ),
            DeviceModel::SoundcoreA3062,
        ),
        (
            DeviceEntry::saved(
                ModelDriver::A3949,
                "P20i / P25i / R50i · test".to_owned(),
                RedactedMac::from_octets([0, 0, 0, 0, 0, 3]),
            ),
            DeviceModel::SoundcoreA3949,
        ),
    ]
}

/// Writes the debug-only seam's records into the app's own saved-device store and offers them next to the loaded
/// catalog.
///
/// The records are real saved records: the saved-record scenario forgets one through the catalog, and the catalog
/// removes a record from the store, so a record that only lived in memory could not be forgotten. A configuration
/// directory that already holds them offers each of them once, under the seam's own labels. Other records keep
/// their data and their catalog entries.
fn seed_test_records(
    runtime: &tokio::runtime::Runtime,
    database: &Path,
    library: &super::profiles::Store,
    catalog: Catalog,
) -> anyhow::Result<Catalog> {
    ensure!(
        library.error.is_none(),
        "the test opener requires a successful profile import"
    );
    ensure!(
        catalog.error_code().is_empty(),
        "the test opener requires a readable saved-device catalog"
    );
    let store = runtime
        .block_on(openscq30_lib::storage::SqliteDatabase::new_file(
            database.into(),
        ))
        .context("the test opener could not open the isolated device database")?;
    let mut catalog = catalog;
    for (entry, model) in test_seam_records() {
        let mac = entry
            .saved_mac()
            .expect("the seam's records are saved records");
        let record = openscq30_lib::storage::PairedDevice {
            mac_address: macaddr::MacAddr6::from(mac.octets()),
            model,
            is_demo: false,
        };
        match runtime
            .block_on(store.fetch_paired_device(record.mac_address))
            .context("the test opener could not read a saved record")?
        {
            Some(saved) if saved != record => continue,
            Some(_) => (),
            None => runtime
                .block_on(store.insert_paired_device(record))
                .context("the test opener could not insert a saved record")?,
        }
        catalog = catalog.without_saved(mac).with_saved(entry);
    }
    Ok(catalog)
}

/// Opens the existing release window on the modular session and runs it until the app leaves.
pub(super) fn run() -> anyhow::Result<()> {
    let config_dir = crate::config_directory()?;
    let test_opener = test_opener_kind();
    let database = config_dir.join(devices::DATABASE_FILE);
    if test_opener.is_some() {
        // SQLite files must belong to this isolated directory before the import can open any of them.
        for suffix in ["", "-journal", "-wal", "-shm"] {
            let file = config_dir.join(format!("{}{suffix}", devices::DATABASE_FILE));
            match std::fs::symlink_metadata(file) {
                Ok(metadata) => ensure!(
                    metadata.is_file(),
                    "the test opener requires regular SQLite files in its configuration directory"
                ),
                Err(error) if error.kind() == ErrorKind::NotFound => (),
                Err(error) => {
                    return Err(error).context("the test opener could not check its SQLite files");
                }
            }
        }
    }
    let config = Config::load(config_dir.join("openscl4-config.toml"));
    let runtime = build_runtime()?;
    // Same startup order as the release window in `lib.rs::run`: window chrome and Linux scale before the window.
    #[cfg(target_os = "linux")]
    crate::linux_scale::init();
    crate::window_chrome::init(keep_title_bar)?;
    let window = AppWindow::new()?;
    // The bundled translation can only be selected once the first Slint component exists.
    let language = crate::model::languages::apply(config.settings.language.as_deref());
    let numbers = Numbers {
        comma: crate::model::languages::find(language)
            .is_some_and(|language| language.decimal_comma),
    };

    // One app for one config folder, and only that app writes the first-start import: a later start asks the running
    // window to show and ends before it opens the store or the migration marker, so the single writer rule of #268
    // and #273 holds. The claim therefore comes before `open_library`; the migration itself still runs before the
    // catalog opens the same database.
    #[cfg(windows)]
    crate::single_instance::hold_setup_mutex();
    let Some((library, mut catalog)) = claim_and_import(&runtime, &config_dir, || {
        crate::single_instance::claim(&config_dir, show_from_elsewhere)
    }) else {
        return Ok(());
    };
    let opener: Arc<dyn SessionOpener> = if let Some(test_opener) = test_opener {
        // Debug-only UI Automation seam: a saved record opens through the virtual responder of its own model, so the
        // saved-record scenario needs no Bluetooth. The synthetic records make that path reachable in a fresh config
        // directory, one per model whose page the scenario drives.
        catalog = seed_test_records(&runtime, &database, &library, catalog)?;
        match test_opener {
            TestOpenerKind::Virtual => Arc::new(lifecycle::VirtualOpener),
            TestOpenerKind::OneEarbud => Arc::new(lifecycle::VirtualOneEarbudOpener),
            TestOpenerKind::Fault => Arc::new(lifecycle::VirtualFaultOpener::from_env()),
        }
    } else {
        Arc::new(PlatformOpener)
    };
    // The notification area for the saved settings. Whether a host shows the icon is asked before the window may
    // hide; the platform's answer stays in the tray binding. The Settings page can turn the icon on or take it away
    // while the window runs, so the factory rebuilds the same binding from the new settings.
    let make_tray: TrayFactory = Box::new(|settings| {
        TrayBinding::platform(
            settings,
            || TrayHandlers {
                open: Box::new(show_from_elsewhere),
                toggle: Box::new(toggle_tray_from_click),
                quit: Box::new(quit_from_tray),
                connect: Some(Box::new(reconnect_from_tray)),
                choose_mode: Some(Box::new(tray_choose_menu_mode)),
                apply_stored_quick_preset: Some(Box::new(tray_apply_stored_quick_preset_menu)),
                set_ldac: Some(Box::new(tray_set_ldac_menu)),
            },
            #[cfg(windows)]
            |check| with_backend(|backend| backend.poll_windows_tray(check)),
        )
    });
    let tray = make_tray(&config.settings);
    // The host's reports are always watched: the icon can be turned on in the Settings page at any time, and the
    // binding needs the platform's answer then to decide what closing the window means.
    let watching = crate::app::tray::watch_host(runtime.handle(), move |status| {
        dispatch_to_ui(Event::TrayStatus(status));
    });

    #[cfg(target_os = "linux")]
    runtime.spawn(crate::linux_appearance::watch(|dark| {
        let _ = slint::invoke_from_event_loop(move || {
            with_backend(|backend| backend.system_theme_changed(dark));
            // X11 may let Slint reset the native title bar after the portal report.
            slint::Timer::single_shot(Duration::from_millis(500), || {
                with_backend(Backend::refresh_appearance);
            });
        });
    }));

    start(
        &window,
        runtime,
        catalog,
        opener,
        Arc::new(dispatch_to_ui),
        Setup {
            numbers,
            open_timeout: OPEN_ATTEMPT_TIMEOUT,
            config,
            title_bar: TitleBar::default(),
            tray,
            make_tray,
            library,
            transfer: app_transfer::Setup::platform(),
            catalog: Arc::new(app_catalog::ModularCatalog::new(database)),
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
        #[cfg(windows)]
        {
            use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};
            window.window().on_winit_window_event(|_, event| {
                if matches!(event, WindowEvent::ThemeChanged(_)) {
                    let _ = slint::invoke_from_event_loop(|| {
                        with_backend(|backend| {
                            backend
                                .system_theme_changed(crate::window_chrome::system_prefers_dark());
                        });
                    });
                }
                EventResult::Propagate
            });
        }
        slint::run_event_loop()?;
        Ok(())
    })();
    stop();
    drop(watching);
    result
}

/// Claims the one app for the config folder and, only when the claim is won, opens the versioned profile and preset
/// library that the first-start 1.x import writes.
///
/// A later start loses the claim and returns `None` without touching `profiles.json` or the completion marker, so it
/// can neither run the merge nor write the marker of the app that owns the folder. The claim runs before the import
/// and the first start runs the import before the catalog opens the same database.
fn claim_and_import(
    runtime: &tokio::runtime::Runtime,
    config_dir: &Path,
    claim: impl FnOnce() -> bool,
) -> Option<(super::profiles::Store, devices::Catalog)> {
    if !claim() {
        return None;
    }
    Some(runtime.block_on(devices::load_startup(config_dir)))
}

/// The debug-only UI Automation opener selected by `OPENSCL4_PILOT_TEST_OPENER`.
///
/// A release build never selects one. Any non-empty value other than the variants below keeps the original
/// virtual opener (`virtual`, and the scenario's historic values). `virtual-one-earbud` additionally answers an
/// A3949 record as the one-earbud virtual responder. `virtual-fault` answers A3954 through the controllable fault
/// responder and watches `OPENSCL4_PILOT_TEST_FAULT_DIR` (default: the system temp directory's
/// `openscl4-pilot-fault` folder): writing `drop` there drops the current link and refuses connects, writing
/// `recover` allows the same session to reconnect; both files are consumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TestOpenerKind {
    Virtual,
    OneEarbud,
    Fault,
}

fn test_opener_kind() -> Option<TestOpenerKind> {
    if !cfg!(debug_assertions) {
        return None;
    }
    test_opener_kind_for_value(std::env::var_os("OPENSCL4_PILOT_TEST_OPENER").as_deref())
}

fn test_opener_kind_for_value(value: Option<&std::ffi::OsStr>) -> Option<TestOpenerKind> {
    let value = value?;
    Some(match value.to_str() {
        Some("virtual-one-earbud") => TestOpenerKind::OneEarbud,
        Some("virtual-fault") => TestOpenerKind::Fault,
        _ => TestOpenerKind::Virtual,
    })
}

/// The values the window backend needs that do not come from the catalog or the session.
struct Setup {
    numbers: Numbers,
    /// The bound on each transport-open attempt, so a hung discovery cannot block the worker's queue.
    open_timeout: Duration,
    /// The app's own saved settings, which the window's Settings page shows, changes and saves.
    config: Config,
    /// The system title bar's theme, kept while the window runs.
    title_bar: TitleBar,
    /// The notification area, with its menu wired to this module's handlers.
    tray: TrayBinding,
    /// Builds the notification area again from the settings when the page changes the icon or `closeToTray`.
    make_tray: TrayFactory,
    /// The profile and preset library the first-start import wrote.
    library: super::profiles::Store,
    /// The platform dialogs and clipboard of the equalizer page's import and export panels.
    transfer: app_transfer::Setup,
    /// The modular catalog path: the Add dialog's discovery and the saved-record writes.
    catalog: Arc<dyn CatalogPath>,
    /// The diagnostics page's save-dialog seam.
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
    device_catalog: Catalog,
    opener: Arc<dyn SessionOpener>,
    dispatch: Dispatch,
    setup: Setup,
) -> anyhow::Result<()> {
    let Setup {
        numbers,
        open_timeout,
        config,
        title_bar,
        tray,
        make_tray,
        library,
        transfer,
        catalog,
        diagnostics: diagnostics_setup,
        end_event_loop,
        present,
    } = setup;
    let mut preferences = Preferences::new(config, title_bar, tray, make_tray);
    seed_state(window, preferences.color());
    // The saved appearance reaches the window before its first snapshot, so an update from OpenSCL4 1.x opens the
    // window the user saved rather than the defaults of a fresh one (#139, #273).
    preferences.start(window);
    let session = SessionRef::new();
    // One clock stamps both tray notice producers: the sound-mode notice and the preset progress.
    let notice_clock = TrayNoticeClock::default();
    let banner = BannerBinding::new();
    let eq = EqBinding::new(
        session.clone(),
        runtime.handle().clone(),
        numbers,
        banner.clone(),
        dispatch.clone(),
    );
    let modes = ModesBinding::new(
        session.clone(),
        runtime.handle().clone(),
        banner.clone(),
        dispatch.clone(),
        notice_clock.clone(),
    );
    let settings = SettingsBinding::new(
        session.clone(),
        runtime.handle().clone(),
        dispatch.clone(),
        banner.clone(),
    );
    let clipboard = transfer.set_clipboard_text.clone();
    let library = LibraryBinding::new(
        app_library::Setup {
            store: library,
            transfer,
        },
        session.clone(),
        runtime.handle().clone(),
        dispatch.clone(),
        banner.clone(),
        eq.clone(),
        notice_clock,
    );
    let diagnostics = DiagnosticsBinding::new(
        session.clone(),
        runtime.handle().clone(),
        dispatch.clone(),
        diagnostics_setup,
    );
    let lifecycle = Lifecycle::spawn(runtime.handle(), opener, dispatch.clone(), open_timeout);
    let catalog =
        app_catalog::CatalogBinding::new(catalog, dispatch.clone(), runtime.handle().clone());
    let devices = AppDevices::new(device_catalog);
    let backend = Backend {
        window: window.as_weak(),
        devices,
        session: session.clone(),
        eq: eq.clone(),
        modes,
        banner,
        settings,
        library,
        catalog,
        diagnostics,
        preferences,
        overview_fingerprint: String::new(),
        panels_fingerprint: String::new(),
        end_event_loop,
        present,
        exiting: false,
        hidden_to_tray: false,
        tray_connection: TrayPanelConnection::NoDevice,
        generation: 0,
        snapshot_revision: 0,
        tray_panel: None,
        tray_menu_modes: Vec::new(),
        #[cfg(test)]
        tray_menu_presets: Vec::new(),
        epoch: 0,
        attempt_rejected: false,
        pending_forget: None,
        dispatch,
        runtime,
        lifecycle,
    };
    BACKEND.with(|cell| *cell.borrow_mut() = Some(backend));
    backend::install_actions(window, clipboard);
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
    with_backend(Backend::tray_menu_connect);
}

/// A left click on the icon: the Windows panel toggle, or the previous open behaviour on every other platform.
fn toggle_tray_from_click() {
    if crate::config::TrayPlatform::current() == crate::config::TrayPlatform::Windows {
        with_backend(Backend::toggle_tray_panel);
    } else {
        with_backend(Backend::show_window);
    }
}

fn tray_choose_menu_mode(index: i32) {
    with_backend(|backend| backend.tray_menu_choose_mode(index));
}

fn tray_apply_stored_quick_preset_menu(name: &str) {
    with_backend(|backend| backend.tray_menu_apply_stored_quick_preset(name));
}

fn tray_set_ldac_menu(on: bool) {
    with_backend(|backend| backend.tray_menu_set_ldac(on));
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
    /// Saved records the modular core cannot open; they stay visible as cards with their reason.
    unavailable: Vec<devices::UnavailableRecord>,
    /// The entry the session is being opened for, or is open for.
    active: Option<usize>,
    /// The last confirmed snapshot of the active entry, for the active card's firmware.
    confirmed: Option<DeviceState>,
    /// Saved records whose address answered as another model. The record stays blocked until it is opened again.
    blocked: Vec<(usize, ProfileMismatch)>,
    /// The handle the next appended entry gets; handles are assigned once and never shift when a card leaves.
    next_id: usize,
}

/// A session identified another model at a saved record's address, so the record cannot be confirmed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ProfileMismatch {
    /// The saved record's driver.
    expected: ModelDriver,
    /// The model the session confirmed instead.
    actual: ModelDriver,
}

impl AppDevices {
    fn new(catalog: Catalog) -> Self {
        let entries: Vec<DeviceEntry> = catalog.entries().to_vec();
        Self {
            next_id: entries.len(),
            entries,
            unavailable: catalog.unavailable().to_vec(),
            active: None,
            confirmed: None,
            blocked: Vec::new(),
        }
    }

    fn first(&self) -> Option<DeviceEntry> {
        self.entries.first().cloned()
    }

    /// The entry a card handle names. Handles are stable: removing another card neither renames nor shifts this one.
    fn entry(&self, id: usize) -> Option<DeviceEntry> {
        self.entries.iter().find(|entry| entry.id == id).cloned()
    }

    /// The catalog entry a card's opaque `mac` field names.
    ///
    /// The release window puts the device's address there; the pilot puts the entry's handle instead, so no
    /// address reaches the window and the card still identifies exactly one catalog entry. A card of an
    /// unavailable record has no handle to parse, so its Connect action opens nothing.
    fn entry_for_card(&self, mac: &str) -> Option<DeviceEntry> {
        let id = mac.parse::<usize>().ok()?;
        self.entry(id)
    }

    fn active_model(&self) -> Option<ModelDriver> {
        self.active
            .and_then(|id| self.entry(id))
            .map(|entry| entry.model)
    }

    fn active_entry(&self) -> Option<DeviceEntry> {
        let id = self.active?;
        self.entry(id)
    }

    /// Starts a new attempt: the previous confirmed state is dropped and this record is no longer blocked.
    fn opening(&mut self, id: usize) {
        self.active = Some(id);
        self.confirmed = None;
        // A new attempt with the selected record is the way out of a blocked record.
        self.blocked.retain(|(blocked, _)| *blocked != id);
    }

    /// Blocks the record: its address answered as another model, so its session is not the saved device.
    fn block(&mut self, id: usize, expected: ModelDriver, actual: ModelDriver) {
        self.active = None;
        self.confirmed = None;
        let mismatch = ProfileMismatch { expected, actual };
        match self.blocked.iter_mut().find(|(blocked, _)| *blocked == id) {
            Some((_, blocked)) => *blocked = mismatch,
            None => self.blocked.push((id, mismatch)),
        }
    }

    /// Why a record stays blocked, if it does.
    fn blocked(&self, id: usize) -> Option<ProfileMismatch> {
        self.blocked
            .iter()
            .find(|(blocked, _)| *blocked == id)
            .map(|(_, mismatch)| *mismatch)
    }

    fn publish(&self, window: &AppWindow, color: EarbudsColor) {
        let mut cards = self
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
                let block = self.blocked(entry.id);
                DeviceCard {
                    // The stable catalog handle, never the transport address: the window passes it back for Forget.
                    mac: entry.id.to_string().into(),
                    // The catalog's label carries the model name and, for duplicate records, the ordinal that keeps
                    // two saved records of one model apart. It is never an identifier.
                    name: entry.label.clone().into(),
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
                    forgettable: entry.forgettable(),
                    unavailable: block.map_or(DeviceUnavailable::None, |_| {
                        DeviceUnavailable::ProfileMismatch
                    }),
                    unavailable_saved: block
                        .map_or_else(String::new, |mismatch| mismatch.expected.code().to_owned())
                        .into(),
                    unavailable_detected: block
                        .map_or_else(String::new, |mismatch| mismatch.actual.code().to_owned())
                        .into(),
                }
            })
            .collect::<Vec<_>>();
        cards.extend(
            self.unavailable
                .iter()
                .enumerate()
                .map(|(position, record)| DeviceCard {
                    // Not a selectable position: the card's Connect action resolves no catalog entry.
                    mac: format!("{UNAVAILABLE_CARD}{position}").into(),
                    name: crate::view::model_name(record.model).into(),
                    code: crate::view::model_code(record.model).into(),
                    firmware: "".into(),
                    art: crate::view::art_image(record.model, color),
                    current: false,
                    demo: false,
                    // a saved record without a driver is still in the app's catalog, so it can be forgotten
                    forgettable: true,
                    unavailable: DeviceUnavailable::UnsupportedModel,
                    unavailable_saved: "".into(),
                    unavailable_detected: "".into(),
                }),
        );
        window
            .global::<AppState>()
            .set_devices(ModelRc::new(VecModel::from(cards)));
    }

    /// The record a card's opaque `mac` field names for the Forget action.
    ///
    /// Selectable entries use their catalog handle, saved records without a driver use `unavailable:<position>`;
    /// neither is an address.
    fn target_for_card(&self, mac: &str) -> Option<CardTarget> {
        if let Some(position) = mac.strip_prefix(UNAVAILABLE_CARD) {
            let position = position.parse::<usize>().ok()?;
            return (position < self.unavailable.len())
                .then_some(CardTarget::Unavailable(position));
        }
        let id = mac.parse::<usize>().ok()?;
        self.entry(id).map(|_| CardTarget::Entry(id))
    }

    /// The saved record a target names, when the app's catalog still holds it.
    fn saved_mac(&self, target: CardTarget) -> Option<RedactedMac> {
        match target {
            CardTarget::Entry(id) => self.entry(id)?.saved_mac(),
            CardTarget::Unavailable(position) => {
                self.unavailable.get(position).map(|record| record.mac)
            }
        }
    }

    /// Whether the session worker owns this record's connection: the active entry's attempt or session.
    fn owns_session(&self, target: CardTarget) -> bool {
        matches!(target, CardTarget::Entry(id) if self.active == Some(id))
    }

    /// Appends the record the catalog path stored and returns the handle of its selectable entry.
    ///
    /// A record of a model the modular core does not implement is still in the app's catalog: it is appended as an
    /// unavailable card with its reason instead of disappearing, exactly as the startup load maps it.
    fn add_record(&mut self, record: &openscq30_lib::storage::PairedDevice) -> Option<usize> {
        match devices::SavedRecord::of(record) {
            devices::SavedRecord::Entry(entry) => Some(self.add_entry(entry)),
            devices::SavedRecord::Unavailable(unavailable) => {
                self.unavailable.push(unavailable);
                None
            }
        }
    }

    /// Appends one selectable entry and returns the stable handle its card names.
    fn add_entry(&mut self, mut entry: DeviceEntry) -> usize {
        entry.id = self.next_id;
        self.next_id += 1;
        let id = entry.id;
        self.entries.push(entry);
        devices::normalize_labels(&mut self.entries);
        id
    }

    /// Removes the saved record `mac` names and returns the card it was, if the catalog held it.
    fn remove_by_mac(&mut self, mac: RedactedMac) -> Option<CardTarget> {
        if let Some(position) = self
            .entries
            .iter()
            .position(|entry| entry.saved_mac() == Some(mac))
        {
            let removed = self.entries.remove(position);
            self.forget_removed(removed.id);
            devices::normalize_labels(&mut self.entries);
            return Some(CardTarget::Entry(removed.id));
        }
        let position = self
            .unavailable
            .iter()
            .position(|record| record.mac == mac)?;
        self.unavailable.remove(position);
        Some(CardTarget::Unavailable(position))
    }

    /// Drops the removed entry's selection and block; every other handle stays the same, so nothing shifts.
    fn forget_removed(&mut self, removed: usize) {
        if self.active == Some(removed) {
            self.active = None;
        }
        if self.active.is_none() {
            self.confirmed = None;
        }
        self.blocked.retain(|(blocked, _)| *blocked != removed);
    }
}

/// The prefix of an unavailable record's card handle; the rest is its position in that list.
const UNAVAILABLE_CARD: &str = "unavailable:";

/// What a device card's handle names in the app's catalog.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CardTarget {
    /// A selectable entry of the catalog, by its stable handle.
    Entry(usize),
    /// A saved record the modular core cannot open, by its position.
    Unavailable(usize),
}

#[cfg(test)]
type TrayMenuPresetSnapshot = (String, bool, bool);

/// Everything the release-window backend keeps between callbacks; it lives on the UI thread.
struct Backend {
    window: slint::Weak<AppWindow>,
    devices: AppDevices,
    session: SessionRef,
    eq: EqBinding,
    modes: ModesBinding,
    banner: BannerBinding,
    settings: SettingsBinding,
    library: LibraryBinding,
    /// The Add device dialog and the modular catalog path behind it.
    catalog: app_catalog::CatalogBinding,
    diagnostics: DiagnosticsBinding,
    /// The app's own settings page: the saved appearance, card order, language and notification area, and the
    /// handlers its choices call.
    preferences: Preferences,
    /// The shape of the overview models last published, so a confirmed snapshot that changes nothing visible does
    /// not rebuild them: rebuilding takes the keyboard focus out of the scale's slider on every confirmation.
    overview_fingerprint: String,
    /// The shape of the panels last published, for the same reason: a row keeps its focus while a write confirms.
    panels_fingerprint: String,
    /// Ends the Slint event loop. The production one calls `slint::quit_event_loop`; the tests record the request.
    end_event_loop: Box<dyn Fn()>,
    /// Shows and raises the window once the app restores it from the notification area.
    present: Box<dyn Fn(&AppWindow)>,
    /// The event loop has been asked to end; a late tray report must not show the window again.
    exiting: bool,
    /// Whether the window is off screen because the user closed it while a notification-area host showed the icon.
    hidden_to_tray: bool,
    /// The tray panel's connection stage of the active target; the confirmed data comes from
    /// [`AppDevices::confirmed`] and the presets from the library.
    tray_connection: TrayPanelConnection,
    /// The one tray panel window host, created from the first hosted Windows tray icon (before the first click, so
    /// its layout is settled) and reused for the lifetime of the backend. Tests inject a headless host.
    tray_panel: Option<TrayPanelHost>,
    /// The stable mode keys the native menu last offered, in menu order. A menu click resolves its index through
    /// this snapshot and admits the resolved key from a fresh view, so a changed list never picks another mode by an
    /// old position.
    tray_menu_modes: Vec<String>,
    /// Test-only snapshot of the preset names, enabled flags and applied marks the native menu last published.
    #[cfg(test)]
    tray_menu_presets: Vec<TrayMenuPresetSnapshot>,
    /// The connection generation of the shown snapshot; a result of another generation is stale.
    generation: u64,
    /// The revision of the newest session state this window accepted (from a displayed snapshot or
    /// a typed completion). Older watcher snapshots are stale even when the generation is unchanged.
    snapshot_revision: u64,
    /// The open attempt the window currently shows; events of any other attempt are stale.
    epoch: u64,
    /// The attempt's session identified another model than the selected record, so the record is blocked and the
    /// rest of this attempt's snapshots are ignored.
    attempt_rejected: bool,
    /// The saved record whose session the worker is releasing before its catalog write; the record is removed from
    /// the catalog only when the worker confirms the release.
    pending_forget: Option<RedactedMac>,
    /// Delivers worker and binding completions to the backend on the event-loop thread.
    dispatch: Dispatch,
    runtime: tokio::runtime::Runtime,
    lifecycle: Lifecycle,
}

/// Keeps the closed pilot window's system title bar on the saved theme; `window_chrome` calls this after each round
/// of events on the platform that lets Slint set the desktop's own.
fn keep_title_bar() {
    with_backend(Backend::keep_title_bar);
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
    state.set_quick_toggle_note("".into());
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
    state.set_error_message(crate::messages::empty());
    state.set_linux(cfg!(target_os = "linux"));
    state.set_app_version(env!("CARGO_PKG_VERSION").into());
    state.set_app_language(0);
    state.set_one_earbud(false);
    state.set_connection_message(crate::messages::empty());
    state.set_failure_message(crate::messages::empty());
    // The device pages and actions this backend does not fill or install stay hidden behind this limit. The release
    // window's own Settings page is this backend's surface (`app_preferences`), so the sidebar entry, the
    // home-screen editor and that page's controls are not gated by it.
    state.set_pilot_limited(true);
    // This is the modular window: its diagnostics page and the page's sidebar entry belong to this backend (#320).
    state.set_modular(true);
    state.set_diagnostic_step(crate::DiagnosticStep::Device);
    state.set_diagnostic_busy(false);
    state.set_diagnostic_available(false);
    state.set_diagnostic_probes(ModelRc::new(VecModel::default()));
    state.set_diagnostic_completed(0);
    state.set_diagnostic_failure(crate::DiagnosticFailure::None);
    state.set_diagnostic_demo(false);
    state.set_diagnostic_report(false);
    state.set_diagnostic_capture_only(false);
    state.set_diagnostic_frame_count(-1);
    state.set_diagnostic_note("".into());
    state.set_diagnostic_saved_name("".into());
    state.set_diagnostic_saved_bytes(-1);
    // The Add dialog is the release window's own; its demo mode is the one part this catalog path cannot offer
    // (#298, #301), and its fields start as the release window starts them.
    state.set_add_demo_unavailable(true);
    state.set_adding(false);
    state.set_add_step(0);
    state.set_models(ModelRc::new(VecModel::default()));
    state.set_model_query("".into());
    state.set_model_kind(0);
    state.set_add_demo(false);
    state.set_add_loading(false);
    state.set_paired_options(ModelRc::new(VecModel::default()));
    state.set_add_failure_kind(FailureKind::None);
    state.set_add_error_message(crate::messages::empty());
    state.set_add_bluetooth_off(false);
    state.set_confirm_forget_mac("".into());
    state.set_confirm_forget_name("".into());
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
    state.set_one_earbud_badge_applies(false);
    state.set_failure_message(crate::messages::empty());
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

/// The window's own words for the sound modes, from the window's localization catalogue by the mode's protocol
/// code; the library's own label is the fallback for a code the catalogue does not know.
fn publish_mode_labels(state: &AppState<'_>, localized: &LocalizedText) {
    let label = |mode: &str| {
        localized.invoke_mode_label(
            mode.into(),
            ambient_mode_label(mode).unwrap_or_default().into(),
        )
    };
    state.set_normal_label(label(ambient_mode::NORMAL));
    state.set_transparency_label(label(ambient_mode::TRANSPARENCY));
    state.set_noise_canceling_label(label(ambient_mode::NOISE_CANCELING));
    state.set_airplane_label(label(ambient_mode::AIRPLANE));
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
///
/// The storage enum and the core's driver list name the same forty public codes, so the mapping is the code the
/// registry gave the driver rather than a second table. An unknown code maps to no storage model instead of
/// panicking; the card then falls back to the driver's own code.
pub(super) fn storage_model(driver: ModelDriver) -> Option<DeviceModel> {
    crate::app::tray_panel::device_model(driver)
}

/// Publishes a session snapshot's connection state into the existing `AppState`.
///
/// The state carries the phrase as a catalog message with keys and part keys only; the window renders it through
/// `Messages.text`, so a phrase belongs to the model as a key instead of a sentence (#317, #319). `speaker` is the
/// chosen catalog entry's kind, which picks the generic connection failure's advice.
fn publish_connection(state: &AppState<'_>, connection: &ConnectionState, speaker: bool) {
    state.set_failure_message(crate::messages::empty());
    state.set_connection_message(crate::messages::empty());
    match connection {
        ConnectionState::Connecting
        | ConnectionState::ProbingIdentity
        | ConnectionState::ProbingState(_)
        | ConnectionState::SyncingLdac(_)
        | ConnectionState::SyncingState(_) => state.set_connection(ConnectionView::Connecting),
        ConnectionState::Ready(_) => state.set_connection(ConnectionView::Connected),
        ConnectionState::Reconnecting { reason, .. } => {
            state.set_connection(ConnectionView::Recovering);
            state.set_connection_message(crate::messages::connect_recovering(
                connection_reason_key(reason),
            ));
        }
        ConnectionState::Unidentified(unidentified) => {
            state.set_connection(ConnectionView::Failed);
            state.set_failure_message(crate::messages::connect_unidentified());
            tracing::debug!("the pilot session is read-only: {:?}", unidentified.reason);
        }
        ConnectionState::Failed(error) => {
            state.set_connection(ConnectionView::Failed);
            let kind = failure_kind_for(error);
            state.set_failure_message(failure_message(kind, speaker));
        }
        ConnectionState::PoweringOff | ConnectionState::PoweredOff | ConnectionState::Closed => {
            state.set_connection(ConnectionView::Off);
        }
    }
}

/// The message for a typed failure. A cause the window has no sentence for gets its advice for the device kind the
/// chosen catalog entry names, so every failed attempt has translated words (#319).
fn failure_message(kind: FailureKind, speaker: bool) -> crate::UiMessage {
    match kind {
        FailureKind::NotFound => crate::messages::connect_not_found(),
        FailureKind::TimedOut => crate::messages::connect_timed_out(),
        FailureKind::Unidentified => crate::messages::connect_unidentified(),
        FailureKind::None | FailureKind::Other => crate::messages::connect_failed(speaker),
    }
}

/// The catalog key of the typed cause a link started recovering from, so the message quotes the reason as a word.
fn connection_reason_key(error: &SessionError) -> &'static str {
    match error {
        SessionError::Timeout(_) => crate::messages::REASON_NO_ANSWER,
        SessionError::Transport {
            error: TransportError::Disconnected | TransportError::Closed,
            ..
        } => crate::messages::REASON_CONNECTION_LOST,
        SessionError::Transport {
            error: TransportError::DeviceNotFound,
            ..
        } => crate::messages::REASON_DEVICE_NOT_FOUND,
        SessionError::Transport { .. } => crate::messages::REASON_CONNECTION_FAILED,
        SessionError::Encode(_) | SessionError::Model(_) | SessionError::Closed => {
            crate::messages::REASON_UNREADABLE_ANSWER
        }
    }
}

fn publish_confirmed(window: &AppWindow, confirmed: &DeviceState, color: EarbudsColor) {
    let state = window.global::<AppState>();
    let localized = window.global::<LocalizedText>();
    let Some(model) = storage_model(confirmed.model) else {
        return;
    };
    state.set_device_name(crate::view::model_name(model).into());
    state.set_device_code(crate::view::model_code(model).into());
    state.set_device_art(crate::view::art_image(model, color));
    state.set_device_is_speaker(crate::view::is_speaker(model));
    state.set_device_firmware(firmware_text(confirmed).into());
    state.set_batteries(ModelRc::new(VecModel::from(battery_tiles(confirmed))));
    publish_mode_labels(&state, &localized);
    state.set_scale_position(confirmed_scale_position(confirmed));
    state.set_one_earbud(confirmed.tws_connected == Some(false));
    // Only a pair of earbuds can be down to one of them, so the badge choice is offered for those alone.
    state.set_one_earbud_badge_applies(confirmed.tws_connected.is_some());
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
    wired: &[Page],
) -> bool {
    let Some(confirmed) = confirmed else {
        return false;
    };
    let capabilities = confirmed.model.capabilities();
    match block {
        OverviewBlock::SoundMode => app_modes::page_supported(Some(confirmed)),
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
        OverviewBlock::Comfort | OverviewBlock::Power => wired.contains(&block_page(block)),
    }
}

/// The visible blocks in saved order: the larger blocks two to a row, the shortcuts together.
///
/// `wired` names the pages this backend fills, so a bar block can say whether its "Customize" shortcut leads to a
/// real page in this window.
fn overview_rows(
    blocks: &[OverviewBlock],
    confirmed: Option<&DeviceState>,
    wired: &[Page],
    settings: &SettingsBinding,
) -> Vec<OverviewRow> {
    let panel = |block: OverviewBlock| {
        matches!(
            block,
            OverviewBlock::SoundMode | OverviewBlock::Equalizer | OverviewBlock::QuickPresets
        )
    };
    let mut rows: Vec<(bool, Vec<OverviewBlockData>)> = Vec::new();
    for block in blocks {
        let shortcut = !panel(*block);
        let mut data = overview_summary(*block, confirmed, wired);
        settings.fill_shortcut(&mut data);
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
fn overview_summary(
    block: OverviewBlock,
    confirmed: Option<&DeviceState>,
    wired: &[Page],
) -> OverviewBlockData {
    let mut data = OverviewBlockData {
        kind: block_kind(block),
        page: block_page(block),
        wired: wired.contains(&block_page(block)),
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

/// The shape of the overview models plus the preset rows and quick toggles they read, so a snapshot that leaves
/// them unchanged does not rebuild the scale's slider.
fn overview_fingerprint(
    rows: &[OverviewRow],
    layout: &[LayoutBlock],
    preset: i32,
    state: &AppState<'_>,
    quick: &(Vec<QuickToggle>, Vec<QuickToggle>),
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
    out.push_str("quick=");
    for (shown, all) in [(false, &quick.0), (true, &quick.1)] {
        out.push_str(&format!("[{shown}:"));
        for toggle in all {
            out.push_str(&format!(
                "{}:{}:{}:{}:{},",
                toggle.id, toggle.label, toggle.on, toggle.enabled, toggle.reason
            ));
        }
        out.push(']');
    }
    out.push_str(&format!(
        "eq={},{}",
        state.get_eq_name(),
        state.get_eq_curve()
    ));
    out
}

#[cfg(test)]
#[path = "../bindings/tests"]
mod tests {
    mod acceptance;
    mod dialogs;
    mod sidebar;

    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_models::{
        BUTTON_CONFIGURATION_COMMAND, BUTTON_ENABLED_COMMAND, D1202_SERVICE_ID, D1202C_SERVICE_ID,
        EQUALIZER_COMMAND, ModelDriver, SOUND_MODE_COMMAND, STATE_COMMAND,
    };
    use openscl4_protocol::{FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, EqualizerSetting, QuickPresetValues,
        ReconnectPolicy, SessionCommand, SessionError, SessionHandle, SessionRunner, SessionView,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::{
        VirtualA3004, VirtualA3005, VirtualA3027, VirtualA3028, VirtualA3029, VirtualA3030,
        VirtualA3031, VirtualA3033, VirtualA3035, VirtualA3040, VirtualA3062, VirtualA3116,
        VirtualA3330, VirtualA3388, VirtualA3876, VirtualA3909, VirtualA3926, VirtualA3930,
        VirtualA3931, VirtualA3933, VirtualA3935, VirtualA3936, VirtualA3939, VirtualA3944,
        VirtualA3945, VirtualA3947, VirtualA3948, VirtualA3949, VirtualA3951, VirtualA3952,
        VirtualA3953, VirtualA3955, VirtualA3957, VirtualA3959, VirtualA3968, VirtualD1101,
        VirtualD1202, VirtualD1202C, VirtualD1301, VirtualSoundcoreDevice,
    };
    use openscq30_i18n::Translate;
    use openscq30_lib::{client::sound_mode::SCALE_NORMAL, settings::SettingId};

    use slint::{ComponentHandle, Model};

    use super::*;
    use crate::Actions;
    use crate::ConnectionActions;
    use crate::ControlSide;
    use crate::LocalizedText;
    use crate::PilotText;
    use crate::app::tray::{
        TrayBatterySlot, TrayPanelAction, TrayPanelBattery, TrayPanelNotice, TrayPanelNoticeOwner,
        TrayPanelRequest, TrayPanelView, TrayPresetState, TrayPresetStopReason,
    };
    use crate::pilot::banner::{self, RetryAction, tone_of_outcome};
    use crate::pilot::migration::fixture::{PRESET, PRESET_GAINS, PROFILE};
    use crate::pilot::test_fixtures::{a3949_state, a3954_state, state_from_fixture};
    use crate::test_window::hold_window;
    use crate::{ProfileSaveState, TransferNote};

    /// The measured virtual Soundcore A3062 state from `core/data`, decoded by its own driver.
    fn a3062_state() -> DeviceState {
        state_from_fixture(
            ModelDriver::A3062,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../core/data/a3062-state.bin"
            )),
        )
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
        migrated_window_on(seeded_headless_window(), transfer, opener)
    }

    fn migrated_window_on(
        window: AppWindow,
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
        let events = start_for_test_with(
            &window,
            opener,
            TestSeams::default().setup_with_transfer(
                TrayBinding::presence(false, false, true),
                test_config(),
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
            peer_read_requires_reconnect: false,
        }
    }

    /// Publishes the window from a snapshot without opening a session; the equalizer page reads its own state the
    /// same way the live publication does.
    ///
    /// A window created without the backend has Slint's system-locale translation selected, while the library still
    /// speaks its fallback language. The tests that publish through this seam assert the English words, so both
    /// select English first, as a backend start does for its saved language.
    fn publish_for_test(window: &AppWindow, view: &SessionView) {
        crate::model::languages::apply(Some("en"));
        let speaker = view
            .last_confirmed
            .as_ref()
            .and_then(|confirmed| storage_model(confirmed.model))
            .is_some_and(crate::view::is_speaker);
        {
            let state = window.global::<AppState>();
            publish_connection(&state, &view.connection, speaker);
            if let Some(confirmed) = view.last_confirmed.as_ref() {
                publish_confirmed(window, confirmed, EarbudsColor::Silver);
            }
        }
        crate::pilot::app_eq::publish_snapshot(window, view, Numbers::default());
        crate::pilot::app_modes::publish_snapshot(window, view);
    }

    /// An opener that answers every entry with the virtual responder for the entry's model, records what it opened
    /// and lets a test make one entry answer as another model (a mismatch the window must block). A test can also
    /// hold the next attempt at its gate, so the Connecting stage (and the window's Cancel action) is reachable.
    struct VirtualTestOpener {
        opens: AtomicUsize,
        handles: Arc<Mutex<Vec<SessionHandle>>>,
        answers: Mutex<std::collections::HashMap<usize, ModelDriver>>,
        /// When set, the next open waits for this gate before it starts its session.
        gate: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    }

    impl VirtualTestOpener {
        fn new() -> Self {
            Self {
                opens: AtomicUsize::new(0),
                handles: Arc::new(Mutex::new(Vec::new())),
                answers: Mutex::new(std::collections::HashMap::new()),
                gate: Mutex::new(None),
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

        /// Makes the next open attempt wait; drop or send on the returned sender to let it continue.
        fn hold_next_open(&self) -> tokio::sync::oneshot::Sender<()> {
            let (release, held) = tokio::sync::oneshot::channel();
            *self.gate.lock().expect("the gate is not poisoned") = Some(held);
            release
        }

        /// Makes the entry at `id` answer as `model` instead of its saved model.
        fn answer_as(&self, id: usize, model: ModelDriver) {
            self.answers
                .lock()
                .expect("the answers are not poisoned")
                .insert(id, model);
        }

        /// Restores the entry's own model as its answer.
        fn answer_as_saved(&self, id: usize) {
            self.answers
                .lock()
                .expect("the answers are not poisoned")
                .remove(&id);
        }

        fn answer(&self, entry: &DeviceEntry) -> ModelDriver {
            self.answers
                .lock()
                .expect("the answers are not poisoned")
                .get(&entry.id)
                .copied()
                .unwrap_or(entry.model)
        }
    }

    impl SessionOpener for VirtualTestOpener {
        fn open(&self, entry: &DeviceEntry) -> lifecycle::OpenFuture {
            self.opens.fetch_add(1, SeqCst);
            let answer = self.answer(entry);
            let gate = self.gate.lock().expect("the gate is not poisoned").take();
            // The same responder set the debug-only seam uses, so the test window and the UI Automation scenario
            // open a record's model through one mapping.
            let handles = self.shared_handles();
            Box::pin(async move {
                if let Some(gate) = gate {
                    let _ = gate.await;
                }
                let result = lifecycle::start_virtual_session(answer);
                if let Ok(handle) = &result {
                    handles
                        .lock()
                        .expect("the handles are not poisoned")
                        .push(handle.clone());
                }
                result
            })
        }
    }

    impl VirtualTestOpener {
        /// The handle list as a shared pointer, for the deferred open attempt.
        fn shared_handles(&self) -> Arc<Mutex<Vec<SessionHandle>>> {
            Arc::clone(&self.handles)
        }
    }

    /// One saved record the catalog offers next to the virtual device. Its address is made up and reaches no window.
    fn saved_entry(model: ModelDriver, label: &str, last: u8) -> DeviceEntry {
        DeviceEntry::saved(
            model,
            label.to_owned(),
            RedactedMac::from_octets([0, 0, 0, 0, 0, last]),
        )
    }

    /// The records the window starts next to the virtual device: the three models the virtual scenario opens.
    fn test_catalog() -> Catalog {
        Catalog::new(
            vec![
                saved_entry(ModelDriver::A3954, "Liberty 4 Pro · saved", 1),
                saved_entry(ModelDriver::A3062, "Space One Pro · saved", 2),
                saved_entry(ModelDriver::A3949, "P20i / P25i / R50i · saved", 3),
            ],
            None,
        )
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

    /// A path for one test's `openscl4-config.toml`, so a settings write never touches the user's own file.
    fn test_config_path() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        std::env::temp_dir().join(format!(
            "openscl4-app-wiring-config-{}-{}.toml",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ))
    }

    /// A fresh path the Add dialog's default catalog path writes to; a test that exercises the dialog replaces it
    /// with its own isolated database.
    fn test_catalog_path() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "openscl4-app-wiring-catalog-{}-{}.sqlite",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    /// The settings a fresh app starts with, in the window's own language so the words a test reads are stable.
    fn test_config() -> Config {
        let path = test_config_path();
        let _ = std::fs::remove_file(&path);
        std::fs::write(&path, "language = \"en\"\n").expect("the test settings are writable");
        Config::load(path)
    }

    /// A configuration a saved file gives, as an update from OpenSCL4 1.x leaves it.
    fn saved_config(text: &str) -> Config {
        let path = test_config_path();
        std::fs::write(&path, text).expect("the saved settings are writable");
        Config::load(path)
    }

    /// Transfer seams that open no dialog and read an empty clipboard, for the tests that do not use them.
    fn silent_transfer() -> app_transfer::Setup {
        app_transfer::Setup {
            open: Arc::new(|| None),
            save: Arc::new(|| None),
            clipboard_text: Arc::new(|| None),
            set_clipboard_text: Arc::new(|_text| false),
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
            config: Config,
            library: super::super::profiles::Store,
            diagnostics: app_diagnostics::Setup,
        ) -> Setup {
            self.setup_with_transfer(tray, config, library, silent_transfer(), diagnostics)
        }

        /// The setup of a test that reads or writes profile files: the dialogs and clipboard are its own seams.
        fn setup_with_transfer(
            &self,
            tray: TrayBinding,
            config: Config,
            library: super::super::profiles::Store,
            transfer: app_transfer::Setup,
            diagnostics: app_diagnostics::Setup,
        ) -> Setup {
            Setup {
                numbers: Numbers::default(),
                open_timeout: OPEN_ATTEMPT_TIMEOUT,
                config,
                title_bar: TitleBar::default(),
                tray,
                // A settings test that turns the notification area on or off sees a binding of its own, which
                // carries the saved `closeToTray` the close rule reads.
                make_tray: Box::new(|settings| {
                    TrayBinding::presence(false, false, settings.close_to_tray)
                }),
                library,
                transfer,
                catalog: Arc::new(app_catalog::ModularCatalog::new(test_catalog_path())),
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

    /// The setup every test starts with: no notification-area host, the default settings, an empty library and a
    /// diagnostics save dialog that writes nowhere.
    fn test_setup() -> Setup {
        TestSeams::default().setup(
            TrayBinding::presence(false, false, true),
            test_config(),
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

    /// Starts the backend on an explicit catalog, for a test of the unavailable or blocked cards. `opener` is the
    /// seam under test: the recording [`VirtualTestOpener`], or the debug-only [`lifecycle::VirtualOpener`] the UI
    /// Automation scenario selects.
    fn start_for_test_catalog_with(
        window: &AppWindow,
        catalog: Catalog,
        opener: Arc<dyn SessionOpener>,
        setup: Setup,
    ) -> std::sync::mpsc::Receiver<Event> {
        start_for_test_with_catalog(window, opener, catalog, setup)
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

    /// The open attempt the window currently shows.
    fn current_epoch() -> u64 {
        BACKEND.with(|cell| {
            cell.borrow()
                .as_ref()
                .expect("the pilot backend runs")
                .epoch
        })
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
        hold_window();
        let window = AppWindow::new().expect("the release window opens in tests");
        // This fixture skips Preferences::start, so select the default scale explicitly.
        window.global::<AppState>().set_app_mode_view(1);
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

        // The window offers Connect on a card it can open; a live card offers Open instead, a blocked
        // profile-mismatch record offers the retry of its own card, and a model the core cannot open offers nothing.
        // Cancel is a pilot-only hidden action because the pilot has no cancellation the window could ask for.
        {
            let gates = window.global::<ConnectionActions>();
            assert!(gates.invoke_offers_connect(false, DeviceUnavailable::None));
            assert!(!gates.invoke_offers_connect(true, DeviceUnavailable::None));
            assert!(gates.invoke_offers_connect(false, DeviceUnavailable::ProfileMismatch));
            assert!(!gates.invoke_offers_connect(false, DeviceUnavailable::UnsupportedModel));
            for connection in [
                ConnectionView::Connecting,
                ConnectionView::Recovering,
                ConnectionView::Lost,
                ConnectionView::Failed,
                ConnectionView::Connected,
            ] {
                let offered = matches!(
                    connection,
                    ConnectionView::Connecting | ConnectionView::Recovering
                );
                assert_eq!(
                    offered,
                    gates.invoke_offers_cancel(connection),
                    "Cancel is offered exactly while the connection is being opened or recovered, in the \
                     release window and the pilot alike: {connection:?}"
                );
            }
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
                vec![
                    Page::SoundModes,
                    Page::Equalizer,
                    Page::Effects,
                    Page::Presets
                ],
                (0..app.get_sound_pages().row_count())
                    .map(|index| app.get_sound_pages().row_data(index).expect("the page"))
                    .collect::<Vec<_>>(),
                "the SOUND section is the release window's: Sound and effects and Quick presets are in it"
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
            assert_eq!(
                0.0625,
                app.get_eq_chart_inset(),
                "the guides share the eight-band plot's half-column margin (#344)"
            );
            assert_eq!(8, app.get_eq_band_count());
            assert_eq!(
                8,
                app.get_eq_presets().row_count(),
                "the collapsed factory chips of the A3954's legacy table"
            );
            assert_eq!(22, app.get_eq_preset_count(), "the whole type-2 table");
            assert_eq!(
                "",
                app.get_eq_preset().as_str(),
                "the confirmed curve is the user's own, not a factory preset"
            );
            assert!(!app.get_has_saved_profiles());
            assert_eq!(0, app.get_eq_profiles().row_count());
        }

        // An unidentified device is a typed cause, carried as a catalog phrase without a debug dump of the internals.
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
            // The model carries the catalog key, not the sentence the window words itself (#317, #319).
            assert_eq!(
                crate::messages::CONNECT_UNIDENTIFIED,
                app.get_failure_message().key.as_str()
            );
            assert_eq!(
                "",
                app.get_connection_message().key.as_str(),
                "a failed attempt is no longer recovering"
            );
        }

        // A timeout keeps its typed cause as a catalog phrase and no debug text.
        publish_for_test(
            &window,
            &view(
                ConnectionState::Failed(SessionError::Timeout(openscl4_session::IoStage::Receive)),
                None,
            ),
        );
        {
            let app = window.global::<AppState>();
            assert_eq!(
                crate::messages::CONNECT_TIMED_OUT,
                app.get_failure_message().key.as_str()
            );
        }

        // A recovering link names the reason it started as another key, which the catalog resolves to the word the
        // sentence quotes (#317, #319).
        publish_for_test(
            &window,
            &view(
                ConnectionState::Reconnecting {
                    last_confirmed: a3954_state(),
                    reason: SessionError::Timeout(openscl4_session::IoStage::Receive),
                },
                Some(a3954_state()),
            ),
        );
        {
            let app = window.global::<AppState>();
            assert_eq!(ConnectionView::Recovering, app.get_connection());
            assert_eq!(
                crate::messages::CONNECT_RECOVERING,
                app.get_connection_message().key.as_str()
            );
            assert_eq!(
                crate::messages::REASON_NO_ANSWER,
                app.get_connection_message().arg0.as_str(),
                "the reason is an argument key, not a sentence"
            );
            assert_eq!(
                "",
                app.get_failure_message().key.as_str(),
                "a recovering link has not failed"
            );
        }

        // The live backend starts on the virtual entry; the catalog also publishes the saved records, which the
        // window offers to connect. The worker opens exactly one session at a time.
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, Arc::clone(&opener) as Arc<dyn SessionOpener>);
        wait_for_connected(&window, &events);
        {
            let app = window.global::<AppState>();
            assert_eq!(4, app.get_devices().row_count());
            assert_eq!("Liberty 4 Pro", app.get_device_name().as_str());
            assert_ne!("", app.get_device_firmware().as_str());
            let virtual_card = card(&window, 0);
            assert_eq!("0", virtual_card.mac.as_str());
            assert!(virtual_card.current);
            assert!(virtual_card.demo);
            for index in 1..4 {
                let saved = card(&window, index);
                assert_eq!(index.to_string(), saved.mac.as_str());
                assert!(!saved.current);
                assert!(!saved.demo);
                assert_eq!(DeviceUnavailable::None, saved.unavailable);
            }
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
                crate::messages::ERROR_SETTING_WRITE,
                app.get_error_message().key.as_str(),
                "a refusal before a frame says the device kept its previous value"
            );
            assert_eq!(
                crate::messages::SUBJECT_SOUND_MODE,
                app.get_error_message().arg0.as_str(),
                "the banner names the noun the refused command changes, not its sentence"
            );
            banner.fail(&window, token.clone(), banner::FailureTone::Unconfirmed);
            assert_eq!(
                crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
                window.global::<AppState>().get_error_message().key.as_str(),
                "an unconfirmed write does not claim the device kept its previous value"
            );
            assert_eq!(
                Some(token.action()),
                banner.retry(1).map(|token| token.action())
            );
            banner.dismiss(&window);
            assert_eq!(
                "",
                window.global::<AppState>().get_error_message().key.as_str()
            );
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
    fn the_a3062_sound_modes_page_writes_the_ambient_mode_through_the_one_session() {
        hold_window();
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        window
            .global::<Actions>()
            .invoke_connect("2".to_string().into());
        wait(&window, &events, "the Space One Pro record", |window| {
            let app = window.global::<AppState>();
            app.get_connection() == ConnectionView::Connected
                && app.get_device_code().as_str() == "A3062"
        });
        {
            let app = window.global::<AppState>();
            assert!(
                !app.get_mode_scale(),
                "an ambient model is drawn as tiles, not the release scale"
            );
            assert_eq!(3, app.get_modes().row_count());
            let values: Vec<String> = (0..app.get_modes().row_count())
                .map(|index| {
                    app.get_modes()
                        .row_data(index)
                        .expect("a tile")
                        .value
                        .to_string()
                })
                .collect();
            assert_eq!(vec!["NoiseCanceling", "Transparency", "Normal"], values);
            assert_eq!(2, app.get_mode_index(), "the confirmed Normal mode");
            assert_eq!(
                vec![
                    Page::SoundModes,
                    Page::Equalizer,
                    Page::Effects,
                    Page::Presets
                ],
                (0..app.get_sound_pages().row_count())
                    .map(|index| app.get_sound_pages().row_data(index).expect("the page"))
                    .collect::<Vec<_>>(),
                "the pages this model fills are listed in the shared SOUND order"
            );
        }

        // A tile sends the typed ambient-mode command; the confirmed tile moves only when a fresh snapshot reports it.
        window.global::<Actions>().invoke_set_sound_mode(0);
        wait(
            &window,
            &events,
            "the confirmed noise canceling mode",
            |window| {
                let app = window.global::<AppState>();
                app.get_device_code().as_str() == "A3062" && app.get_mode_index() == 0
            },
        );
        assert_eq!(
            "",
            window.global::<AppState>().get_error_message().key.as_str(),
            "a confirmed mode change needs no error banner"
        );
        // Exactly one session is open behind the window.
        assert_eq!(2, opener.opens(), "the record switch opened one session");
        super::stop();
    }

    #[test]
    fn the_a3949_equalizer_page_offers_factory_presets_and_a_read_only_curve() {
        hold_window();
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        window
            .global::<Actions>()
            .invoke_connect("3".to_string().into());
        wait(&window, &events, "the P20i record", |window| {
            let app = window.global::<AppState>();
            app.get_connection() == ConnectionView::Connected
                && app.get_device_code().as_str() == "A3949"
        });
        {
            let app = window.global::<AppState>();
            assert!(app.get_eq_available(), "the measured state reports a curve");
            assert!(
                app.get_eq_read_only(),
                "the A3949 has no custom preset, so the page shows the curve read-only"
            );
            assert_eq!(
                8,
                app.get_eq_presets().row_count(),
                "the collapsed chip list"
            );
            assert_eq!(22, app.get_eq_preset_count(), "the whole factory table");
            assert_eq!("SoundcoreSignature", app.get_eq_preset().as_str());
            assert_eq!(
                crate::pilot::app_eq::factory_preset_label_for_test("SoundcoreSignature"),
                app.get_eq_name().to_string(),
                "the overview and the page name the confirmed factory preset"
            );
        }

        // A chip sends the typed factory-preset command; the confirmed selection moves when the read-back reports it.
        window
            .global::<Actions>()
            .invoke_apply_factory_equalizer_preset("Piano".into());
        wait(&window, &events, "the confirmed Piano preset", |window| {
            window.global::<AppState>().get_eq_preset().as_str() == "Piano"
        });
        {
            let app = window.global::<AppState>();
            assert_eq!(
                crate::pilot::app_eq::factory_preset_label_for_test("Piano"),
                app.get_eq_name().to_string()
            );
            assert_eq!(
                "",
                app.get_error_message().key.as_str(),
                "the confirmed preset clears the banner"
            );
        }
        // The page's "All profiles" link expands the whole factory table without touching the session.
        window.global::<Actions>().invoke_eq_expand(true);
        assert_eq!(
            22,
            window.global::<AppState>().get_eq_presets().row_count(),
            "the expanded page lists every factory preset"
        );
        window.global::<Actions>().invoke_eq_expand(false);
        assert_eq!(
            9,
            window.global::<AppState>().get_eq_presets().row_count(),
            "the collapsed page keeps the first few presets and the confirmed one below the cut"
        );
        super::stop();
    }

    /// A factory-preset failure's Retry repeats the typed preset command, not a live equalizer value, and a confirmed
    /// read-back resolves the banner.
    #[test]
    fn the_banner_retry_repeats_a_factory_preset_through_the_typed_command() {
        hold_window();
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);
        let preset = openscl4_models::EqualizerSetting {
            preset_id: openscl4_models::LEGACY_CUSTOM_PRESET_ID,
            volume_adjustments: [30; openscl4_models::EQUALIZER_BANDS],
        };
        with_backend(|backend| {
            let token = backend
                .banner
                .submit(backend.generation, RetryAction::FactoryPreset(preset));
            backend
                .banner
                .fail(&window, token, banner::FailureTone::Refused);
        });
        assert_eq!(
            crate::messages::ERROR_SETTING_WRITE,
            window.global::<AppState>().get_error_message().key.as_str(),
            "the banner names the factory preset it will repeat by its catalog key"
        );
        assert_eq!(
            crate::messages::SUBJECT_EQUALIZER_PROFILE,
            window
                .global::<AppState>()
                .get_error_message()
                .arg0
                .as_str()
        );
        // Retry repeats the exact typed request; the fresh read-back confirms it and resolves the banner.
        window.global::<Actions>().invoke_retry();
        wait(&window, &events, "the confirmed preset retry", |window| {
            window
                .global::<AppState>()
                .get_error_message()
                .key
                .is_empty()
        });
        super::stop();
    }

    #[test]
    fn a_one_earbud_equalizer_keeps_the_confirmed_preset_and_shows_the_restriction() {
        hold_window();
        let window = seeded_headless_window();
        let mut state = a3949_state();
        state.tws_connected = Some(false);
        publish_for_test(&window, &view(ConnectionState::Ready(state), Some(state)));
        let app = window.global::<AppState>();
        assert!(
            app.get_one_earbud(),
            "the confirmed TWS state is one earbud"
        );
        assert!(
            !app.get_eq_available(),
            "the shared one-earbud rule removes the curve"
        );
        assert!(app.get_eq_read_only());
        assert_eq!(
            "SoundcoreSignature",
            app.get_eq_preset().as_str(),
            "the confirmed preset stays on the page"
        );
        assert_eq!(
            8,
            app.get_eq_presets().row_count(),
            "the chips stay listed, disabled by the page while one earbud is connected"
        );
        assert_eq!(
            vec![Page::Equalizer, Page::Effects, Page::Presets],
            (0..app.get_sound_pages().row_count())
                .map(|index| app.get_sound_pages().row_data(index).expect("the page"))
                .collect::<Vec<_>>(),
            "the A3949 has no sound-mode page; its gaming-mode page and Quick presets stay in SOUND"
        );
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

    /// Every typed failure the connection screen can show has catalog words, including the generic one whose advice
    /// depends on the device kind the chosen entry names (#319).
    #[test]
    fn every_connection_failure_kind_has_a_catalog_message() {
        assert_eq!(
            crate::messages::CONNECT_NOT_FOUND,
            failure_message(FailureKind::NotFound, false).key.as_str()
        );
        assert_eq!(
            crate::messages::CONNECT_TIMED_OUT,
            failure_message(FailureKind::TimedOut, true).key.as_str()
        );
        assert_eq!(
            crate::messages::CONNECT_UNIDENTIFIED,
            failure_message(FailureKind::Unidentified, false)
                .key
                .as_str()
        );
        assert_eq!(
            crate::messages::CONNECT_FAILED_HEADPHONES,
            failure_message(FailureKind::Other, false).key.as_str(),
            "a generic failure on a pair of headphones names its own advice"
        );
        assert_eq!(
            crate::messages::CONNECT_FAILED_SPEAKER,
            failure_message(FailureKind::Other, true).key.as_str(),
            "the same failure on a speaker names the speaker"
        );
        for kind in [FailureKind::None, FailureKind::Other] {
            assert!(!failure_message(kind, false).key.is_empty());
        }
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

    /// The release window on the shared headless platform, with the backend tests' default color seeded.
    fn seeded_headless_window() -> AppWindow {
        let window = crate::pilot::test_fixtures::headless_window();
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

    /// The configuration an update from OpenSCL4 1.x leaves in `openscl4-config.toml`: a dark, larger and
    /// accent-coloured window, a moved and hidden card, the app language, and a notification area the user turned
    /// off. The release window resolves the same file through `crate::presentation`, so both entries show it.
    const SAVED_1X_SETTINGS: &str = "theme = \"dark\"\n\
         accent = \"rose\"\n\
         contentScale = \"125\"\n\
         overviewLayout = \"equalizer,soundMode,!quickPresets\"\n\
         language = \"ru\"\n\
         tray = false\n\
         closeToTray = false\n\
         [trayItems]\n\
         battery = false\n\
         modes = true\n\
         presets = false\n\
         ldac = true\n";

    #[test]
    fn a_saved_1x_configuration_reaches_the_window_and_its_settings_page() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener.clone(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, false),
                saved_config(SAVED_1X_SETTINGS),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);

        // The saved appearance reaches the window itself: an update from 1.x opens the window the user saved.
        {
            let theme = window.global::<crate::Theme>();
            assert!(theme.get_dark(), "theme = \"dark\" reaches the window");
            assert_eq!(
                1.25,
                theme.get_content_scale(),
                "contentScale = \"125\" reaches the window"
            );
            assert_eq!(
                crate::PaletteChoice::Rose,
                theme.get_palette(),
                "accent = \"rose\" reaches the window"
            );
        }

        let state = window.global::<AppState>();
        // every choice the Settings page shows is the saved one
        assert_eq!(2, state.get_app_theme(), "the page shows the dark theme");
        assert_eq!(2, state.get_app_palette(), "the page shows the rose accent");
        assert_eq!(2, state.get_app_content_scale(), "the page shows 125%");
        let ru = crate::model::languages::LANGUAGES
            .iter()
            .position(|language| language.code == "ru")
            .expect("the bundled Russian translation") as i32
            + 1;
        assert_eq!(ru, state.get_app_language(), "the page shows Russian");
        assert_eq!(
            crate::model::languages::LANGUAGES.len() + 1,
            state.get_language_names().row_count(),
            "the system's language and every bundled one are offered by their own names"
        );
        assert_ne!(
            "Follow system",
            state
                .get_language_names()
                .row_data(0)
                .expect("the system's language")
                .as_str(),
            "the first choice is worded in the language the saved settings selected"
        );
        assert!(!state.get_app_tray(), "tray = false reaches the page");
        assert!(
            !state.get_app_tray_available(),
            "no hosted icon, so the close-to-tray choice is off"
        );
        assert!(!state.get_app_close_to_tray());
        assert!(!state.get_tray_battery());
        assert!(state.get_tray_modes());
        assert!(!state.get_tray_presets());
        assert!(state.get_tray_ldac());
        let windows_pilot =
            crate::config::TrayPlatform::current() == crate::config::TrayPlatform::Windows;
        assert_eq!(
            windows_pilot && crate::config::TrayPlatform::current().offers_ldac(),
            state.get_app_tray_ldac_available(),
            "only the Windows pilot menu wiring offers its tray switches; Linux keeps the previous hidden choices"
        );
        // W7 wires the Windows pilot tray menu's sections to the session; Linux keeps its previous
        // behaviour without optional menu composition switches.
        assert_eq!(windows_pilot, state.get_app_tray_items_available());
        assert!(state.get_app_mode_view_applies());
        assert!(
            state.get_one_earbud_badge_applies(),
            "the confirmed A3954 is a pair of earbuds, so the badge choice applies"
        );

        // The saved card order and visibility follow the same file.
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
        let blocks: Vec<(BlockKind, bool)> = layout
            .iter()
            .map(|block| (block.kind, block.visible))
            .collect();
        assert!(
            blocks.contains(&(BlockKind::QuickPresets, false)),
            "the saved layout hides the quick-preset card: {blocks:?}"
        );
        assert_eq!(
            Some(0),
            layout
                .iter()
                .position(|block| block.kind == BlockKind::Equalizer),
            "the equalizer is the first saved block"
        );
        assert_eq!(
            1,
            opener.opens(),
            "the saved settings opened the one session"
        );
        super::stop();
    }

    /// The overview's shortcut follows the page this backend actually fills: the device pages published from the
    /// catalog, the Equalizer page of the audio binding and the Presets page of the library binding carry their
    /// "Customize"/"All presets" link in the pilot, while the sound-mode block's page, which this backend does not
    /// fill, keeps its shortcut hidden instead of opening an empty page. The migrated 1.x library supplies the saved
    /// profiles the quick-presets block needs; a fresh empty library has no such block, so the UIA scenario's
    /// temporary configuration checks the Customize links only. The saved layout shows the quick-presets block here,
    /// because the default layout hides it.
    #[test]
    fn the_overview_shortcuts_follow_the_pages_the_pilot_fills() {
        use crate::pilot::migration::{DATABASE_FILE, fixture::legacy_database};

        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));
        let library = crate::pilot::open_library(directory.path());
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener,
            TestSeams::default().setup_with_transfer(
                TrayBinding::presence(false, false, true),
                saved_config(
                    "language = \"en\"\noverviewLayout = \"quickPresets,comfort,power\"\n",
                ),
                library,
                silent_transfer(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        wait(&window, &events, "the migrated profile library", |window| {
            window.global::<AppState>().get_has_saved_profiles()
        });

        let state = window.global::<AppState>();
        let device_pages: Vec<Page> = state.get_device_pages().iter().collect();
        let sound_pages: Vec<Page> = state.get_sound_pages().iter().collect();
        let rows = state.get_overview_rows();
        let blocks: Vec<OverviewBlockData> = rows
            .iter()
            .flat_map(|row| row.blocks.iter().collect::<Vec<_>>())
            .collect();
        assert!(
            !blocks.is_empty(),
            "the confirmed A3954 has overview blocks"
        );
        for block in &blocks {
            // The SOUND section also holds the pages this backend fills (Equalizer, Quick presets and the Sound
            // and effects page #358); the sound-mode block is the one whose page this window does not fill.
            let filled = device_pages.contains(&block.page) || sound_pages.contains(&block.page);
            let wired = block.kind != BlockKind::SoundMode && filled;
            assert_eq!(
                wired, block.wired,
                "the {:?} block's shortcut follows the {:?} page this backend fills",
                block.kind, block.page
            );
        }
        let shortcut = |kind, page| {
            blocks
                .iter()
                .find(|block| block.kind == kind && block.page == page && block.wired)
                .unwrap_or_else(|| panic!("missing {kind:?} shortcut for {device_pages:?}"))
        };
        let comfort = shortcut(BlockKind::Comfort, Page::Comfort);
        assert!(comfort.total > 0 && (0..=comfort.total).contains(&comfort.number));
        assert!(!shortcut(BlockKind::Power, Page::Power).text.is_empty());
        let presets = blocks
            .iter()
            .find(|block| block.kind == BlockKind::QuickPresets)
            .expect("the saved layout and the migrated library show the quick-presets block");
        assert!(
            presets.wired,
            "the Presets page of the library binding is a wired shortcut: {:?}",
            presets.page
        );
        assert!(
            blocks.iter().any(|block| block.wired),
            "the overview blocks include destinations this backend fills: {blocks:?}"
        );
        super::stop();
    }

    /// SOUND and DEVICE for the A3954 demo, recorded from the release window
    /// via release_navigation() at f058b716efb30bb132d1306fc4c917aa90b4d1bd (#358).
    /// Keep these ordered lists independent of the modular page builder.
    #[test]
    fn the_pilot_matches_the_recorded_liberty_4_pro_navigation() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);

        let state = window.global::<AppState>();
        let pilot_sound: Vec<Page> = state.get_sound_pages().iter().collect();
        let pilot_device: Vec<Page> = state.get_device_pages().iter().collect();

        assert_eq!(
            vec![
                Page::SoundModes,
                Page::Equalizer,
                Page::Effects,
                Page::Presets
            ],
            pilot_sound,
            "Sound and effects and Quick presets belong to SOUND"
        );
        assert_eq!(
            vec![
                Page::Controls,
                Page::Comfort,
                Page::Power,
                Page::Connections,
                Page::Case,
                Page::About
            ],
            pilot_device,
            "the remaining device pages belong to DEVICE"
        );
        super::stop();
    }

    /// The overview publishes the confirmed device's quick toggles: the shared default (LDAC) from the confirmed
    /// state, and the chooser's list of every on/off setting the device reports.
    #[test]
    fn the_overview_publishes_the_confirmed_quick_toggles() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);
        let state = window.global::<AppState>();

        let shown: Vec<QuickToggle> = state.get_quick_toggles().iter().collect();
        assert_eq!(
            vec!["ldac"],
            shown
                .iter()
                .map(|toggle| toggle.id.to_string())
                .collect::<Vec<_>>(),
            "the shared rule shows LDAC when nothing was chosen"
        );
        assert!(
            shown[0].on && shown[0].enabled,
            "the confirmed value is shown and changeable"
        );
        assert_eq!("LDAC", shown[0].label.to_string());

        let all: Vec<QuickToggle> = state.get_all_toggles().iter().collect();
        assert!(
            all.iter().any(|toggle| toggle.id == "ldac" && toggle.on),
            "the chooser marks the shown toggle: {:?}",
            all.iter()
                .map(|toggle| toggle.id.to_string())
                .collect::<Vec<_>>()
        );
        assert!(
            all.len() > 1,
            "the chooser lists the device's on/off settings"
        );
        assert_eq!(
            "",
            state.get_quick_toggle_note().to_string(),
            "a writable device has no reason note"
        );
        super::stop();
    }

    /// Choosing a quick toggle is saved in the settings document's own `quickToggles` entry, in the pick order,
    /// while the saved layout keeps its format and value.
    #[test]
    fn choosing_a_quick_toggle_saves_the_storage_format_both_cores_read() {
        let window = seeded_headless_window();
        let path = test_config_path();
        std::fs::write(
            &path,
            "language = \"en\"\noverviewLayout = \"equalizer,soundMode,!quickPresets\"\n",
        )
        .expect("the test settings are writable");
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener,
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                Config::load(path.clone()),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();

        actions.invoke_choose_toggle("wearingDetection".into(), true);
        let ids = || -> Vec<String> {
            state
                .get_quick_toggles()
                .iter()
                .map(|toggle| toggle.id.to_string())
                .collect()
        };
        assert_eq!(
            vec!["ldac", "wearingDetection"],
            ids(),
            "a chosen toggle joins the default one in the pick order"
        );

        // The storage is the document's own entry, with the layout untouched in its own shape.
        let saved = Config::load(path.clone()).settings;
        assert_eq!(
            Some(&vec!["ldac".to_string(), "wearingDetection".to_string()]),
            saved.quick_toggles.get("SoundcoreA3954"),
            "the choice is saved under the release client's model key"
        );
        assert_eq!(
            Some("equalizer,soundMode,!quickPresets"),
            saved.overview_layout.as_deref(),
            "choosing a toggle does not change the saved layout"
        );
        let document: toml::Value = toml::from_str(
            &std::fs::read_to_string(&path).expect("the settings document is readable"),
        )
        .expect("the settings document is TOML");
        let toggles = document
            .get("quickToggles")
            .and_then(|entry| entry.get("SoundcoreA3954"))
            .and_then(toml::Value::as_array)
            .expect("the document keeps the quickToggles table both cores read");
        assert_eq!(
            vec!["ldac", "wearingDetection"],
            toggles
                .iter()
                .filter_map(toml::Value::as_str)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            Some("equalizer,soundMode,!quickPresets"),
            document.get("overviewLayout").and_then(toml::Value::as_str),
            "the saved layout keeps its own stored form"
        );

        // A setting the confirmed device does not report is not saved, so the chooser cannot put a stale id in the
        // document.
        actions.invoke_choose_toggle("notARealQuickToggle".into(), true);
        assert_eq!(
            vec!["ldac", "wearingDetection"],
            ids(),
            "an unknown setting is not saved"
        );
        assert_eq!(
            Some(&vec!["ldac".to_string(), "wearingDetection".to_string()]),
            Config::load(path.clone())
                .settings
                .quick_toggles
                .get("SoundcoreA3954"),
            "an unknown setting does not reach the document"
        );
        // Taking the chosen toggle back leaves the default choice, still in the same entry.
        actions.invoke_choose_toggle("wearingDetection".into(), false);
        assert_eq!(vec!["ldac"], ids(), "a toggle can be taken back");
        assert_eq!(
            Some(&vec!["ldac".to_string()]),
            Config::load(path)
                .settings
                .quick_toggles
                .get("SoundcoreA3954"),
            "the document keeps the remaining choice"
        );
        super::stop();
    }

    /// A second window on the same headless platform, as the next start opens one after the previous one left.
    fn reopened_window() -> AppWindow {
        hold_window();
        let window = AppWindow::new().expect("the release window opens again");
        seed_state(&window, EarbudsColor::Silver);
        window
    }

    /// Dispatches one key press, as a user's keyboard gives it to the window.
    fn press_key(window: &AppWindow, text: &str) {
        window
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.into() });
    }

    #[test]
    fn the_settings_changes_apply_at_once_and_keep_the_one_session() {
        let window = seeded_headless_window();
        let path = test_config_path();
        let _ = std::fs::remove_file(&path);
        std::fs::write(&path, "language = \"en\"\n").expect("the test settings are writable");
        let opener = Arc::new(VirtualTestOpener::new());
        let mut setup = TestSeams::default().setup(
            TrayBinding::presence(false, false, true),
            Config::load(path.clone()),
            test_library(),
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        );
        // Record icon recreation while changing the notification-area settings headlessly.
        let made: Arc<std::sync::Mutex<Vec<(bool, bool)>>> =
            Arc::new(std::sync::Mutex::new(Vec::new()));
        let made_by_factory = Arc::clone(&made);
        setup.make_tray = Box::new(move |settings: &crate::config::Settings| {
            made_by_factory
                .lock()
                .expect("the factory's list")
                .push((settings.tray, settings.close_to_tray));
            TrayBinding::presence(false, false, settings.close_to_tray)
        });
        let events = start_for_test_with(&window, opener.clone(), setup);
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();
        assert_eq!(1, opener.opens());

        // Portal reports follow the system choice, never overwrite a fixed choice,
        // and remain current when the user switches back to the system theme.
        with_backend(|backend| backend.system_theme_changed(true));
        assert!(window.global::<crate::Theme>().get_dark());
        actions.invoke_set_app_theme(1);
        with_backend(|backend| backend.system_theme_changed(true));
        assert!(!window.global::<crate::Theme>().get_dark());
        actions.invoke_set_app_theme(0);
        assert!(window.global::<crate::Theme>().get_dark());
        // The theme: chosen in the window, dark on the window at once and saved with the release client's file.
        actions.invoke_set_app_theme(2);
        assert!(window.global::<crate::Theme>().get_dark());
        assert_eq!(2, state.get_app_theme());
        // The accent.
        actions.invoke_set_palette(2);
        assert_eq!(
            crate::PaletteChoice::Rose,
            window.global::<crate::Theme>().get_palette()
        );
        assert_eq!(2, state.get_app_palette());
        // The content scale.
        actions.invoke_set_content_scale(2);
        assert_eq!(1.25, window.global::<crate::Theme>().get_content_scale());
        assert_eq!(2, state.get_app_content_scale());
        assert!(state.get_mode_scale());
        actions.invoke_set_mode_view(0);
        assert!(!state.get_mode_scale());
        assert_eq!(
            crate::config::SoundModeView::Tiles,
            Config::load(path.clone()).settings.sound_mode_view
        );
        let normal = state
            .get_modes()
            .iter()
            .position(|option| option.value == "Normal")
            .expect("Normal tile") as i32;
        actions.invoke_set_sound_mode(normal);
        wait(&window, &events, "confirmed Normal tile", |window| {
            let state = window.global::<AppState>();
            state.get_mode_index() == normal && state.get_scale_position() == 6
        });
        actions.invoke_set_mode_view(1);
        assert!(state.get_mode_scale());
        assert_eq!(6, state.get_scale_position());
        assert_eq!(
            crate::config::SoundModeView::Scale,
            Config::load(path.clone()).settings.sound_mode_view
        );
        // The device colour in pictures.
        actions.invoke_set_device_color(2);
        assert_eq!(2, state.get_app_device_color());
        // The one-earbud badge.
        actions.invoke_set_badge(false);
        assert!(!state.get_show_one_earbud_badge());
        {
            let saved = Config::load(path.clone()).settings;
            assert_eq!(crate::config::AppTheme::Dark, saved.theme);
            assert_eq!(crate::config::Accent::Rose, saved.accent);
            assert_eq!(crate::config::ContentScale::Percent125, saved.content_scale);
            assert_eq!(Some(EarbudsColor::Black), saved.earbuds_color);
            assert!(!saved.one_earbud_badge);
        }

        // The notification-area setting rebuilds the icon, and the close rule updates independently.
        actions.invoke_set_tray(false);
        assert!(!state.get_app_tray());
        actions.invoke_set_close_to_tray(false);
        assert!(!state.get_app_close_to_tray());
        assert_eq!(
            1,
            made.lock().expect("the factory's list").len(),
            "changing the close rule does not recreate the icon"
        );
        assert_eq!(
            Some((false, true)),
            made.lock().expect("the factory's list").last().copied()
        );
        {
            let saved = Config::load(path.clone()).settings;
            assert!(!saved.tray);
            assert!(!saved.close_to_tray);
        }

        // The language is saved now and applied on the next start; the running window keeps its words.
        let ru = crate::model::languages::LANGUAGES
            .iter()
            .position(|language| language.code == "ru")
            .expect("the bundled Russian translation") as i32
            + 1;
        actions.invoke_set_language(ru);
        assert_eq!(ru, state.get_app_language());
        assert_eq!(
            Some("ru".to_owned()),
            Config::load(path.clone()).settings.language
        );
        assert_eq!(
            "Liberty 4 Pro",
            state.get_device_name().as_str(),
            "the running window keeps the language it started in"
        );

        // The home screen's order: the editor opens, a block moves and a hidden one is shown, and both are saved.
        // A row names the card it lists, so the first move swaps the first two listed cards.
        actions.invoke_edit_layout();
        assert!(state.get_editing_layout(), "the layout editor opens");
        let before: Vec<BlockKind> = state
            .get_layout_blocks()
            .iter()
            .map(|block| block.kind)
            .collect();
        assert_eq!(
            [BlockKind::SoundMode, BlockKind::Equalizer],
            [before[0], before[1]],
            "the dialog lists the sound mode before the equalizer"
        );
        actions.invoke_layout_move(0, 1);
        let moved: Vec<BlockKind> = state
            .get_layout_blocks()
            .iter()
            .map(|block| block.kind)
            .collect();
        assert_ne!(before, moved, "the moved block is published again");
        assert_eq!(
            [BlockKind::Equalizer, BlockKind::SoundMode],
            [moved[0], moved[1]],
            "the row moved its own card"
        );
        let hidden = state
            .get_layout_blocks()
            .iter()
            .position(|block| !block.visible);
        if let Some(index) = hidden {
            let kind = state
                .get_layout_blocks()
                .row_data(index)
                .expect("the block stays listed")
                .kind;
            actions.invoke_layout_visible(index as i32, true);
            let shown = state
                .get_layout_blocks()
                .row_data(index)
                .expect("the block stays listed");
            assert_eq!(kind, shown.kind, "the row kept its card");
            assert!(shown.visible, "a hidden block can be shown again");
        }
        {
            let saved = Config::load(path.clone())
                .settings
                .overview_layout
                .expect("the edited order is saved");
            assert!(
                saved.contains("soundMode") && saved.contains("equalizer"),
                "the saved order carries the edited blocks: {saved}"
            );
        }

        // Throughout, the window kept the one session it opened.
        assert_eq!(
            1,
            opener.opens(),
            "no settings change opened a second session"
        );
        assert_eq!(
            1,
            opener.handles().len(),
            "one SessionHandle owned the changes"
        );
        assert_eq!(ConnectionView::Connected, state.get_connection());
        super::stop();
    }

    /// The home-screen editor lists only the cards this device has, while the saved order also carries the blocks it
    /// does not (Comfort and Power). A row therefore acts on the block it lists, not on the full order's position with
    /// the same index: the dialog's rows 4-6 are the test device's Sound and effects, Connections and Case, and their
    /// saved positions are 5, 7 and 8.
    #[test]
    fn the_layout_editor_changes_the_card_it_lists() {
        let window = seeded_headless_window();
        let path = test_config_path();
        let _ = std::fs::remove_file(&path);
        std::fs::write(&path, "language = \"en\"\n").expect("the test settings are writable");
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener.clone(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                Config::load(path.clone()),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();
        actions.invoke_edit_layout();

        let listed = || -> Vec<BlockKind> {
            state
                .get_layout_blocks()
                .iter()
                .map(|block| block.kind)
                .collect()
        };
        assert_eq!(
            vec![
                BlockKind::SoundMode,
                BlockKind::Equalizer,
                BlockKind::QuickPresets,
                BlockKind::Controls,
                BlockKind::Comfort,
                BlockKind::Spatial,
                BlockKind::Power,
                BlockKind::Connections,
                BlockKind::Case,
            ],
            listed(),
            "the dialog lists the cards the device has"
        );
        let row = |kind: BlockKind| {
            listed()
                .iter()
                .position(|listed| *listed == kind)
                .expect("the card is listed")
        };
        let power = row(BlockKind::Power);
        let connections = row(BlockKind::Connections);
        actions.invoke_layout_visible(connections as i32, false);
        let published = |kind: BlockKind| {
            state
                .get_layout_blocks()
                .iter()
                .find(|block| block.kind == kind)
                .map(|block| block.visible)
        };
        assert_eq!(
            Some(false),
            published(BlockKind::Connections),
            "the Connections row hides Connections"
        );
        assert_eq!(
            Some(true),
            published(BlockKind::Spatial),
            "the Connections row leaves Sound and effects visible"
        );
        let saved = Config::load(path.clone())
            .settings
            .overview_layout
            .expect("the edited visibility is saved");
        let tokens: Vec<&str> = saved.split(',').collect();
        assert!(
            tokens.contains(&"!connections"),
            "the saved order hides Connections: {saved}"
        );
        assert!(
            tokens.contains(&"spatial") && !tokens.contains(&"!spatial"),
            "the saved order keeps Sound and effects visible: {saved}"
        );

        actions.invoke_layout_move(power as i32, 1);
        let saved = Config::load(path.clone())
            .settings
            .overview_layout
            .expect("the edited order is saved");
        assert_eq!(
            "soundMode,equalizer,!quickPresets,controls,comfort,spatial,!connections,!power,case",
            saved
        );
        assert_eq!((6, 7), (row(BlockKind::Connections), row(BlockKind::Power)));
        super::stop();
    }

    #[test]
    fn the_app_language_changes_live_in_the_same_window_and_session() {
        let window = seeded_headless_window();
        let path = test_config_path();
        let _ = std::fs::remove_file(&path);
        std::fs::write(&path, "language = \"en\"\n").expect("the test settings are writable");
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener.clone(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                Config::load(path.clone()),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();
        let strings = window.global::<crate::Strings>();
        let bundled = |code: &str| {
            crate::model::languages::LANGUAGES
                .iter()
                .position(|language| language.code == code)
                .expect("the bundled translation") as i32
                + 1
        };
        let ru = bundled("ru");
        let en = bundled("en");

        // The window starts in the saved English words: the confirmed mode labels, the page's own words and the rows
        // the device pages materialized from the library.
        assert_eq!("Normal", state.get_normal_label().as_str());
        assert_eq!("Settings", strings.invoke_title(Page::Settings).as_str());
        assert_eq!(
            "Follow system",
            state
                .get_language_names()
                .row_data(0)
                .expect("the system's language")
                .as_str()
        );
        // The Comfort page publishes the displayed values the shared settings catalog reports, not the protocol
        // codes, and the limiter's refresh rate and the Easy Chat wait time keep their own displayed values.
        let options = |window: &AppWindow, id: &str| {
            setting_row(window, Page::Comfort, id)
                .unwrap_or_else(|| panic!("the {id} row"))
                .options
                .iter()
                .map(|option| option.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            vec!["Every reading", "Every 10 seconds", "Every minute"],
            options(&window, "limitHighVolumeRefreshRate")
        );
        assert_eq!(
            vec!["5 seconds", "10 seconds", "15 seconds"],
            options(&window, "easyChatWaitTime")
        );
        assert_eq!(
            "Every 10 seconds",
            options(&window, "limitHighVolumeRefreshRate")[1],
            "the limiter's 10s reading is not the Easy Chat wait time"
        );
        actions.invoke_navigate(Page::About);
        assert_eq!(
            Some("Firmware Version".to_owned()),
            published_label(&window, "firmwareVersion")
        );

        // The handler the App language Select calls selects the bundled translation at once, publishes the page's
        // own values in it and fills every word the bindings materialized again.
        actions.invoke_set_language(ru);
        assert_eq!(ru, state.get_app_language());
        assert_eq!(
            "Обычный",
            state.get_normal_label().as_str(),
            "the confirmed mode label is published again in Russian"
        );
        assert_eq!(
            "Настройки",
            strings.invoke_title(Page::Settings).as_str(),
            "the page's own words are re-evaluated in Russian"
        );
        assert_eq!(
            "Как в системе",
            state
                .get_language_names()
                .row_data(0)
                .expect("the system's language")
                .as_str()
        );
        assert_eq!(
            vec!["При каждом измерении", "Каждые 10 секунд", "Каждую минуту"],
            options(&window, "limitHighVolumeRefreshRate"),
            "the rows the device pages materialized are filled again in Russian"
        );
        assert_eq!(
            vec!["5 секунд", "10 секунд", "15 секунд"],
            options(&window, "easyChatWaitTime"),
            "the Easy Chat wait time keeps its own Russian values"
        );
        assert_ne!(
            options(&window, "limitHighVolumeRefreshRate")[1],
            options(&window, "easyChatWaitTime")[1],
            "the two settings that share the 10s code do not collapse into one Russian value"
        );
        actions.invoke_navigate(Page::About);
        assert_eq!(
            Some("Версия прошивки".to_owned()),
            published_label(&window, "firmwareVersion"),
            "the rows the device pages materialized are filled again in Russian"
        );
        assert_eq!(
            Some("ru".to_owned()),
            Config::load(path.clone()).settings.language
        );
        // Only the words changed: the same window still shows the same one session and connection.
        assert_eq!(1, opener.opens());
        assert_eq!(1, opener.handles().len());
        assert_eq!(ConnectionView::Connected, state.get_connection());

        // Back to English through the same handler.
        actions.invoke_set_language(en);
        assert_eq!(en, state.get_app_language());
        assert_eq!("Normal", state.get_normal_label().as_str());
        assert_eq!("Settings", strings.invoke_title(Page::Settings).as_str());
        assert_eq!(
            vec!["Every reading", "Every 10 seconds", "Every minute"],
            options(&window, "limitHighVolumeRefreshRate"),
            "the displayed values are published again in the source language"
        );
        actions.invoke_navigate(Page::About);
        assert_eq!(
            Some("Firmware Version".to_owned()),
            published_label(&window, "firmwareVersion")
        );
        assert_eq!(
            Some("en".to_owned()),
            Config::load(path.clone()).settings.language
        );
        assert_eq!(
            1,
            opener.opens(),
            "the language change reused the one session"
        );
        super::stop();
    }

    /// The window's localization catalogue resolves the names and values the device model supplies: a setting
    /// label by its shared id with the model's own label as the fallback, an option value by the displayed English
    /// value the model publishes, and a sound-mode name by its protocol code. Protocol identifiers and product
    /// names have no branch and stay as they are. English is the source language, so an English window shows the
    /// source unchanged; the maintained Russian catalogue translates the same entries.
    #[test]
    fn the_localization_global_turns_model_names_and_values_into_window_words() {
        let window = seeded_headless_window();
        // The window's language is process-wide; the test starts in the source language and restores it, like every
        // test that selects a bundled translation.
        crate::model::languages::apply(Some("en"));
        let texts = window.global::<LocalizedText>();

        // English is the source language: the source itself is shown and a value the catalogue has no branch
        // for is returned unchanged.
        assert_eq!(
            "Firmware Version",
            texts
                .invoke_setting_label("firmwareVersion".into(), "fallback".into())
                .as_str()
        );
        assert_eq!(
            "Every 10 seconds",
            texts.invoke_option("Every 10 seconds".into()).as_str()
        );
        assert_eq!(
            "Noise Canceling",
            texts
                .invoke_mode_label("NoiseCanceling".into(), "fallback".into())
                .as_str()
        );

        // The fallback keeps a setting whose id the window has no words for, and a code the catalogue does not
        // know, from disappearing.
        assert_eq!(
            "fallback",
            texts
                .invoke_setting_label("notASetting".into(), "fallback".into())
                .as_str()
        );
        assert_eq!(
            "fallback",
            texts
                .invoke_mode_label("SomeModeNoDeviceUses".into(), "fallback".into())
                .as_str()
        );

        // Protocol identifiers and product names are not translations: the option table must not grow a branch
        // for them.
        for untranslated in [
            "RealTime",
            "VolumeUp",
            "NoiseCanceling",
            "Soundcore Liberty 4 Pro",
        ] {
            assert_eq!(
                untranslated,
                texts.invoke_option(untranslated.into()).as_str(),
                "an English window shows {untranslated} as it is"
            );
        }

        // The maintained Russian catalogue translates the setting names and the displayed English values.
        crate::model::languages::apply(Some("ru"));
        let texts = window.global::<LocalizedText>();
        assert_eq!(
            "Настройки",
            window
                .global::<crate::Strings>()
                .invoke_title(Page::Settings)
                .as_str(),
            "the window's static text is Russian"
        );
        assert_eq!(
            "Версия прошивки",
            texts
                .invoke_setting_label("firmwareVersion".into(), "fallback".into())
                .as_str(),
            "the catalogue is Russian; it returned {:?}",
            texts.invoke_setting_label("firmwareVersion".into(), "fallback".into())
        );
        assert_eq!(
            "Частота обновления уровня громкости",
            texts
                .invoke_setting_label("limitHighVolumeRefreshRate".into(), "fallback".into())
                .as_str()
        );
        assert_eq!(
            "Каждые 10 секунд",
            texts.invoke_option("Every 10 seconds".into()).as_str()
        );
        assert_eq!(
            "10 секунд",
            texts.invoke_option("10 seconds".into()).as_str(),
            "the Easy Chat wait time has its own displayed English value"
        );
        assert_ne!(
            texts.invoke_option("Every 10 seconds".into()),
            texts.invoke_option("10 seconds".into()),
            "the limiter refresh rate and the Easy Chat wait time must not collapse into one value"
        );
        assert_eq!(
            "Шумоподавление",
            texts
                .invoke_mode_label("NoiseCanceling".into(), "fallback".into())
                .as_str()
        );
        assert_eq!(
            "Самолёт",
            texts.invoke_option("Plane".into()).as_str(),
            "a displayed value the shared catalogue produces is translated"
        );
        assert_eq!(
            "RealTime",
            texts.invoke_option("RealTime".into()).as_str(),
            "a protocol identifier stays untranslated in every language"
        );
        crate::model::languages::apply(Some("en"));
    }

    #[test]
    fn the_shared_controls_take_keyboard_focus_only_when_the_window_opts_in() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        window.show().expect("the headless window shows");
        window
            .window()
            .set_size(slint::LogicalSize::new(1280.0, 820.0));
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();
        // Both AppWindow entries opt in: the release window publishes the property with the rest of its app state
        // (#346) and the closed pilot sets it here.
        assert!(state.get_app_controls_focusable());

        // A window that does not set the property keeps its previous focus chain: the Theme options are not Tab
        // stops, so Space cannot reach or change them. The comparison stand, which is not an AppWindow page entry,
        // is such a window.
        state.set_app_controls_focusable(false);
        actions.invoke_navigate(Page::Settings);
        for _ in 0..24 {
            if state.get_page() != Page::Settings {
                actions.invoke_navigate(Page::Settings);
            }
            press_key(&window, "\t");
            press_key(&window, " ");
            assert_eq!(
                0,
                state.get_app_theme(),
                "without the opt-in the Theme choice is not on the Tab chain"
            );
        }
        // The gate changes the keyboard chain only: the page and its published values are the same.
        actions.invoke_navigate(Page::Settings);
        assert_eq!(Page::Settings, state.get_page());
        assert_eq!(
            crate::model::languages::LANGUAGES.len() + 1,
            state.get_language_names().row_count()
        );
        assert_eq!(1, opener.opens());
        super::stop();
    }

    #[test]
    fn the_settings_saved_in_the_window_are_applied_after_a_restart() {
        let ru = crate::model::languages::LANGUAGES
            .iter()
            .position(|language| language.code == "ru")
            .expect("the bundled Russian translation") as i32
            + 1;
        let window = seeded_headless_window();
        let path = test_config_path();
        let _ = std::fs::remove_file(&path);
        std::fs::write(&path, "language = \"en\"\n").expect("the test settings are writable");
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener.clone(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                Config::load(path.clone()),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        {
            let actions = window.global::<Actions>();
            actions.invoke_set_app_theme(2);
            actions.invoke_set_palette(1);
            actions.invoke_set_content_scale(1);
            actions.invoke_set_badge(false);
            // the live language change is saved with them
            actions.invoke_set_language(ru);
        }
        super::stop();

        // The next start reads the same file, as `run()` does before the window opens.
        let window = reopened_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener.clone(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                Config::load(path.clone()),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let state = window.global::<AppState>();
        assert!(
            window.global::<crate::Theme>().get_dark(),
            "the theme saved by the previous window reaches the next one"
        );
        assert_eq!(
            crate::PaletteChoice::Sage,
            window.global::<crate::Theme>().get_palette(),
            "the saved accent reaches the next window"
        );
        assert_eq!(
            1.1,
            window.global::<crate::Theme>().get_content_scale(),
            "the saved content scale reaches the next window"
        );
        assert_eq!(2, state.get_app_theme());
        assert_eq!(1, state.get_app_palette());
        assert_eq!(1, state.get_app_content_scale());
        assert!(
            !state.get_show_one_earbud_badge(),
            "the saved badge choice reaches the next window"
        );
        assert_eq!(
            ru,
            state.get_app_language(),
            "the language saved by the previous window reaches the next one"
        );
        assert_eq!(
            "Обычный",
            state.get_normal_label().as_str(),
            "the next window is worded in the saved language"
        );
        assert_eq!(
            "Настройки",
            window
                .global::<crate::Strings>()
                .invoke_title(Page::Settings)
                .as_str()
        );
        assert_eq!(1, opener.opens());
        super::stop();
    }

    #[test]
    fn closing_the_window_follows_the_close_to_tray_choice_saved_in_the_settings_page() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let seams = TestSeams::default();
        let setup = seams.setup(
            TrayBinding::presence(true, true, true),
            test_config(),
            test_library(),
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        );
        let events = start_for_test_with(&window, opener.clone(), setup);
        wait_for_connected(&window, &events);

        // A hosted icon with closeToTray on hides the window instead of ending the app.
        with_backend(Backend::close_requested);
        assert_eq!(0, seams.end_requests(), "a hosted tray keeps the app");
        // The settings page turns closeToTray off: the close rule uses it at once, so the next close ends the app.
        window.global::<Actions>().invoke_set_close_to_tray(false);
        assert!(!window.global::<AppState>().get_app_close_to_tray());
        with_backend(Backend::close_requested);
        assert_eq!(
            1,
            seams.end_requests(),
            "without closeToTray closing asks the event loop to end"
        );
        assert_eq!(1, opener.opens(), "the close rule never opened a session");
        super::stop();
    }

    #[test]
    fn disabling_the_tray_restores_its_hidden_window_before_removing_the_icon() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let seams = TestSeams::default();
        let mut setup = seams.setup(
            TrayBinding::presence(true, true, true),
            saved_config("language = \"en\"\ntray = true\ncloseToTray = true\n"),
            test_library(),
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        );
        let presentations = Arc::clone(&seams.presentations);
        setup.make_tray = Box::new(move |settings| {
            if !settings.tray {
                assert_eq!(
                    1,
                    presentations.load(std::sync::atomic::Ordering::SeqCst),
                    "the last visible tray icon keeps the event loop alive until the window returns"
                );
            }
            TrayBinding::presence(false, false, settings.close_to_tray)
        });
        let events = start_for_test_with(&window, opener.clone(), setup);
        wait_for_connected(&window, &events);
        with_backend(Backend::close_requested);

        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();
        actions.invoke_set_tray(false);
        assert!(!state.get_app_tray_available());
        actions.invoke_set_tray(true);
        assert!(!state.get_app_tray_available());
        with_backend(|backend| {
            backend.on_event(Event::TrayStatus(crate::app::tray::TrayStatus {
                host: true,
                registered: true,
            }));
        });
        assert!(state.get_app_tray_available());
        assert_eq!(1, opener.opens());
        assert_eq!(0, seams.end_requests());
        super::stop();
    }

    #[test]
    fn the_settings_page_and_its_choices_are_reachable_with_the_keyboard() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        // A software window needs its size before its layout makes the page's controls focusable, as a shown window
        // has one.
        window.show().expect("the headless window shows");
        window
            .window()
            .set_size(slint::LogicalSize::new(1280.0, 820.0));
        let state = window.global::<AppState>();
        let actions = window.global::<Actions>();

        // The sidebar's Settings entry is a keyboard destination: Tab reaches it and Space opens it. The page is not
        // hidden behind the pilot limit any more.
        actions.invoke_navigate(Page::Devices);
        let mut opened = false;
        for _ in 0..64 {
            if state.get_page() != Page::Devices {
                actions.invoke_navigate(Page::Devices);
            }
            press_key(&window, "\t");
            press_key(&window, " ");
            if state.get_page() == Page::Settings {
                opened = true;
                break;
            }
        }
        assert!(
            opened,
            "Tab reaches the sidebar's Settings entry and Space opens the page"
        );

        // The page's controls are keyboard destinations too: Tab reaches the Theme choice and Space picks another
        // option, exactly what the Segmented control's focus scope handles.
        let mut changed = false;
        for _ in 0..32 {
            if state.get_page() != Page::Settings {
                actions.invoke_navigate(Page::Settings);
            }
            press_key(&window, "\t");
            let before = state.get_app_theme();
            press_key(&window, " ");
            if state.get_page() == Page::Settings && state.get_app_theme() != before {
                changed = true;
                break;
            }
        }
        assert!(
            changed,
            "Tab reaches the Theme choice and Space picks another option"
        );
        assert_eq!(
            1,
            opener.opens(),
            "the keyboard changes used the one session"
        );
        super::stop();
    }

    #[test]
    fn the_pilot_installs_the_device_actions_it_offers_and_keeps_the_rest_behind_its_limit() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let state = window.global::<AppState>();

        assert!(state.get_pilot_limited());
        let gates = window.global::<ConnectionActions>();
        assert!(
            gates.invoke_offers_cancel(ConnectionView::Connecting),
            "the pilot installs Cancel, so the connecting stage offers it"
        );
        assert!(
            gates.invoke_offers_cancel(ConnectionView::Recovering),
            "a recovering connection can be cancelled through the same session owner"
        );
        assert!(!gates.invoke_offers_cancel(ConnectionView::Connected));
        // The Settings page's own values are published even with the limit on, so its visibility no longer depends on
        // it: the page is part of this backend's surface.
        assert!(!state.get_app_version().is_empty());
        assert_eq!(
            crate::model::languages::LANGUAGES.len() + 1,
            state.get_language_names().row_count()
        );
        assert_eq!(
            crate::config::TrayPlatform::current() == crate::config::TrayPlatform::Windows,
            state.get_app_tray_items_available(),
            "the page offers the W7 tray composition switches only in the Windows pilot"
        );
        assert!(
            state.get_app_mode_view_applies(),
            "the positioned model offers both modes views"
        );

        // Only a saved record is in the app's catalog, so only its card offers Forget; the virtual entry is the
        // window's own demo device and has no record to remove.
        assert!(
            !card(&window, 0).forgettable,
            "the virtual entry is not a saved record"
        );
        assert!(
            (1..state_devices(&window)).all(|index| card(&window, index).forgettable),
            "every saved record's card offers Forget"
        );

        // The Add action opens the release window's dialog over the catalog path. Its demo mode is not offered:
        // a saved demonstration record would be one this window's transport could never open.
        let actions = window.global::<Actions>();
        actions.invoke_open_add_device();
        assert!(
            state.get_adding(),
            "the Add action opens the existing dialog"
        );
        assert_eq!(0, state.get_add_step());
        assert!(
            state.get_models().row_count() > 0,
            "the dialog lists the models the release client lists"
        );
        assert!(state.get_add_demo_unavailable());
        assert!(!state.get_add_demo());
        actions.invoke_set_demo(true);
        assert!(
            !state.get_add_demo(),
            "a stale demo-mode call writes no demonstration record"
        );
        state.set_adding(false);

        // Forgetting the virtual card names no saved record, so nothing is removed and the session stays.
        let before = state_devices(&window);
        actions.invoke_forget("0".into());
        assert_eq!(before, state_devices(&window));
        assert_eq!(
            ConnectionView::Connected,
            window.global::<AppState>().get_connection()
        );
        assert_eq!(
            1,
            opener.opens(),
            "the catalog actions opened no second session"
        );
        super::stop();
    }

    /// How many device cards the window shows.
    fn state_devices(window: &AppWindow) -> usize {
        window.global::<AppState>().get_devices().row_count()
    }

    #[test]
    fn the_device_settings_pages_are_filled_from_the_confirmed_state() {
        let window = seeded_headless_window();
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
        for id in [
            "atmospheric",
            "remoteCamera",
            "findDevice",
            "caseSpatialAudio",
        ] {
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
        assert_eq!(
            1,
            panels.row_count(),
            "the About page no longer carries the diagnostics panel: the page is its only place (#320)"
        );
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
        // The confirmed A3954 state reports its per-earbud charging flags, the TWS
        // status and the hosting side, and every one is a translated information row
        // on the same page (#372).
        let information: std::collections::HashMap<String, String> = info
            .rows
            .iter()
            .map(|row| (row.id.to_string(), row.text.to_string()))
            .collect();
        for (id, expected) in [
            ("isChargingLeft", "Not Charging"),
            ("isChargingRight", "Not Charging"),
            ("twsStatus", "Connected"),
            ("hostDevice", "Right"),
        ] {
            assert_eq!(
                Some(expected),
                information.get(id).map(String::as_str),
                "the About page publishes the confirmed {id} row"
            );
        }
        assert!(
            !information.contains_key("isCharging"),
            "a pair reports its charging per side, not as one flag"
        );
        super::stop();
    }

    fn a3945_controls(
        window: &AppWindow,
        opener: Arc<RecordingOpener>,
    ) -> std::sync::mpsc::Receiver<Event> {
        let catalog = catalog_with(vec![saved_entry(ModelDriver::A3945, "A3945", 1)]);
        let events = start_for_test_with_catalog(window, opener, catalog, test_setup());
        wait_for_connected(window, &events);
        window.global::<Actions>().invoke_connect("1".into());
        wait(window, &events, "the connected A3945", |window| {
            let state = window.global::<AppState>();
            state.get_device_code() == "A3945"
                && state.get_connection() == ConnectionView::Connected
        });
        window.global::<Actions>().invoke_navigate(Page::Controls);
        events
    }

    fn displayed_double_press(window: &AppWindow) -> slint::SharedString {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, "Double press")
            .find_map(|element| element.accessible_value())
            .expect("the visible Double press selector publishes its selection")
    }

    #[test]
    fn a3945_shows_the_disabled_double_press_even_with_volume_up_stored() {
        let window = seeded_headless_window();
        let _events = a3945_controls(&window, Arc::new(RecordingOpener::new()));
        window.show().expect("the test window opens");
        window
            .window()
            .set_size(slint::LogicalSize::new(1280., 820.));
        let row = setting_row(&window, Page::Controls, "leftDoublePress")
            .expect("the disabled gesture is still selectable");
        assert!(row.enabled);
        assert_eq!("Disabled", displayed_double_press(&window).as_str());
        super::stop();
    }

    fn left_double_press(window: &AppWindow) -> crate::SettingRow {
        setting_row(window, Page::Controls, "leftDoublePress")
            .expect("the left double press is still offered")
    }

    fn choose_double_press(window: &AppWindow, label: &str) -> i32 {
        let row = left_double_press(window);
        let index = row
            .options
            .iter()
            .position(|option| option == label)
            .unwrap_or_else(|| {
                panic!(
                    "missing {label} in {:?}",
                    row.options.iter().collect::<Vec<_>>()
                )
            }) as i32;
        window.global::<Actions>().invoke_set_option(row.id, index);
        index
    }

    #[test]
    fn a3945_enables_next_song_in_order_and_reports_action_zero_only_when_enabled() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let ledger = opener.ledger();
        let events = a3945_controls(&window, opener);
        let before = ledger.frames().len();
        let next = choose_double_press(&window, "Next song");
        assert_eq!(
            0,
            left_double_press(&window).index,
            "no optimistic selection"
        );
        wait(&window, &events, "confirmed Next song", |window| {
            let row = left_double_press(window);
            row.index == next && row.enabled
        });
        let frames = ledger.frames();
        let commands = &frames[before..];
        assert_eq!(
            [
                SentFrame {
                    command: BUTTON_CONFIGURATION_COMMAND,
                    body: vec![0, 0, 3]
                },
                SentFrame {
                    command: BUTTON_ENABLED_COMMAND,
                    body: vec![0, 0, 1]
                },
            ],
            ledger.button_frames().as_slice(),
        );
        let enable = commands
            .iter()
            .position(|frame| frame.command == BUTTON_ENABLED_COMMAND)
            .expect("the second write enables the gesture");
        assert!(
            commands[enable + 1..]
                .iter()
                .any(|frame| frame.command == STATE_COMMAND),
            "the enable acknowledgement alone cannot confirm the action"
        );
        let volume = choose_double_press(&window, "Volume up");
        assert_ne!(
            0, volume,
            "the disabled choice is distinct from wire action 0"
        );
        wait(&window, &events, "confirmed Volume up", |window| {
            left_double_press(window).index == volume
        });
        assert_eq!(
            vec![0, 0, 0],
            ledger
                .button_frames()
                .last()
                .expect("the Volume up write")
                .body
        );
        super::stop();
    }

    #[test]
    fn a3945_does_not_confirm_the_action_if_read_back_keeps_the_gesture_disabled() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let ledger = opener.ledger();
        let events = a3945_controls(&window, opener);
        ledger.override_state_byte(openscl4_models::A3945_BUTTONS.start, 0);
        choose_double_press(&window, "Next song");
        wait(&window, &events, "unconfirmed gesture", |window| {
            !window
                .global::<AppState>()
                .get_error_message()
                .key
                .is_empty()
        });
        assert_eq!(2, ledger.button_frames().len());
        assert_eq!(0, left_double_press(&window).index);
        super::stop();
    }

    #[test]
    fn a3945_rejects_a_tws_change_between_selection_and_the_fresh_state_read() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let ledger = opener.ledger();
        let events = a3945_controls(&window, opener);
        let before = ledger.frames().len();
        // Only the fresh state reply says that the earbuds separated. The choice was for both.
        ledger.override_state_byte(1, 0);
        choose_double_press(&window, "Next song");
        wait(&window, &events, "rejected stale gesture", |window| {
            let state = window.global::<AppState>();
            state.get_one_earbud() && !state.get_error_message().key.is_empty()
        });
        assert!(
            ledger.frames()[before..]
                .iter()
                .any(|frame| frame.command == STATE_COMMAND)
        );
        assert!(ledger.button_frames().is_empty());
        assert_eq!(0, left_double_press(&window).index);

        // A retry is still the old selection. It must not retarget the other TWS half.
        window.global::<Actions>().invoke_retry();
        dispatch(wait_event(&events, "the stale retry to finish", |event| {
            matches!(event, Event::SettingsFinished { .. })
        }));
        assert!(ledger.button_frames().is_empty());
        assert_eq!(0, left_double_press(&window).index);
        super::stop();
    }

    #[test]
    fn a3949_controls_follow_the_only_earbud_and_restore_the_side_selector() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let ledger = opener.ledger();
        let catalog = catalog_with(vec![saved_entry(ModelDriver::A3949, "A3949", 1)]);
        let events = start_for_test_with_catalog(&window, opener, catalog, test_setup());
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();
        actions.invoke_connect("1".into());
        wait(&window, &events, "the connected A3949", |_| {
            state.get_device_code() == "A3949"
                && state.get_connection() == ConnectionView::Connected
        });
        actions.invoke_navigate(Page::Controls);
        let row = |id| setting_row(&window, Page::Controls, id);
        // A3949 reports the host at byte 0 and TWS at byte 1. Change an unrelated
        // toggle to deliver the new configuration through a real state read.
        let report = |host, connected| {
            ledger.override_state_byte(0, host);
            ledger.override_state_byte(1, connected);
            let target = !row("touchTone").unwrap().checked;
            actions.invoke_set_toggle("touchTone".into(), target);
            // Deliver the command result before any queued ViewChanged. The published rows
            // and selector must already agree when the result reaches the window first.
            let deadline = std::time::Instant::now() + Duration::from_secs(20);
            let mut held = Vec::new();
            loop {
                let event = events
                    .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                    .expect("the touch tone write completes");
                if matches!(&event, Event::SettingsFinished { .. }) {
                    dispatch(event);
                    break;
                }
                held.push(event);
            }
            assert!(row("touchTone").is_some_and(|tone| tone.checked == target && tone.enabled));
            held
        };
        use ControlSide::{Left, Right};
        for (host, present, missing, visible, hidden) in [
            (0, Left, Right, "leftSinglePress", "rightSinglePress"),
            (1, Right, Left, "rightSinglePress", "leftSinglePress"),
        ] {
            assert!(state.get_has_sides());
            actions.invoke_set_side(missing);
            assert!(row(hidden).is_some());
            let held = report(host, 0);
            assert_eq!(present, state.get_controls_side());
            assert!(!state.get_has_sides());
            assert!(row(hidden).is_none());
            assert!(row(visible).is_some());
            held.into_iter().for_each(dispatch);
            let before = ledger.button_frames().len();
            actions.invoke_set_side(missing);
            assert_eq!(present, state.get_controls_side());
            actions.invoke_set_option(hidden.into(), 1);
            assert!(row(visible).is_some_and(|gesture| gesture.enabled && gesture.index == 0));
            actions.invoke_set_option(visible.into(), 1);
            wait(&window, &events, "the remaining earbud's gesture", |_| {
                row(visible).is_some_and(|gesture| gesture.enabled && gesture.index == 1)
            });
            let writes = ledger.button_frames();
            assert_eq!(before + 1, writes.len());
            assert_eq!(host, writes[before].body[0]);
            let held = report(host, 1);
            assert!(state.get_has_sides());
            assert_eq!(present, state.get_controls_side());
            held.into_iter().for_each(dispatch);
            actions.invoke_set_side(missing);
            assert!(row(hidden).is_some());
            assert!(row(visible).is_none());
        }
        let held = report(u8::MAX, 0);
        assert!(!state.get_has_sides());
        assert!(row("leftSinglePress").is_none());
        assert!(row("rightSinglePress").is_none());
        held.into_iter().for_each(dispatch);
        super::stop();
    }

    #[test]
    fn a3954_only_hides_the_unknown_gesture_and_keeps_the_other_side_separate() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let ledger = opener.ledger();
        ledger.override_state_byte(openscl4_models::A3954_BUTTONS_MAIN.start, 0x69);
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);
        assert!(setting_row(&window, Page::Controls, "leftSinglePress").is_none());
        let next = choose_double_press(&window, "Next song");
        wait(&window, &events, "the unaffected neighbour", |window| {
            let row = left_double_press(window);
            row.index == next && row.enabled
        });
        assert!(setting_row(&window, Page::Controls, "leftSinglePress").is_none());
        let writes = ledger.button_frames();
        assert_eq!(1, writes.len());
        assert_eq!([0, 0], writes[0].body[..2]);
        let actions = window.global::<Actions>();
        actions.invoke_set_side(ControlSide::Right);
        assert!(setting_row(&window, Page::Controls, "rightSinglePress").is_some());
        assert!(setting_row(&window, Page::Controls, "leftDoublePress").is_none());
        actions.invoke_set_option("leftDoublePress".into(), 0);
        assert!(
            setting_row(&window, Page::Controls, "rightDoublePress").is_some_and(|row| row.enabled),
            "the stale selection did not start a pending write"
        );
        assert_eq!(writes, ledger.button_frames());
        super::stop();
    }

    /// Every gesture the confirmed A3954 state reports is a row on the Controls page of the side it
    /// belongs to, and the acknowledged reset is offered beside them. The parity matrix lists the
    /// twelve gesture ids individually, so this test names them instead of trusting a row count.
    #[test]
    fn the_a3954_controls_page_lists_every_confirmed_gesture_and_the_reset() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();
        actions.invoke_navigate(Page::Controls);

        fn press_row_ids(window: &AppWindow) -> Vec<String> {
            let panels = window.global::<AppState>().get_panels();
            let presses = panels.row_data(0).expect("the gestures panel");
            assert_eq!(crate::PanelKind::Presses, presses.kind);
            presses.rows.iter().map(|row| row.id.to_string()).collect()
        }

        let left: Vec<String> = [
            "leftSinglePress",
            "leftDoublePress",
            "leftTriplePress",
            "leftLongPress",
            "leftSlideUp",
            "leftSlideDown",
        ]
        .iter()
        .map(|id| (*id).to_string())
        .collect();
        assert_eq!(left, press_row_ids(&window), "the left earbud's gestures");

        actions.invoke_set_side(ControlSide::Right);
        let right: Vec<String> = [
            "rightSinglePress",
            "rightDoublePress",
            "rightTriplePress",
            "rightLongPress",
            "rightSlideUp",
            "rightSlideDown",
        ]
        .iter()
        .map(|id| (*id).to_string())
        .collect();
        assert_eq!(right, press_row_ids(&window), "the right earbud's gestures");

        assert!(
            page_row_ids(&window, Page::Controls)
                .iter()
                .any(|id| id == "resetButtonsToDefault"),
            "the Controls page offers the acknowledged reset"
        );
        super::stop();
    }

    /// The ids of the settings rows a device page publishes, after navigating there.
    fn page_row_ids(window: &AppWindow, page: Page) -> Vec<String> {
        page_rows(window, page)
            .iter()
            .map(|row| row.id.to_string())
            .collect()
    }

    /// A catalog with the given saved records next to the virtual Liberty 4 Pro, for the family scenarios.
    fn catalog_with(records: Vec<DeviceEntry>) -> Catalog {
        Catalog::new(records, None)
    }

    #[test]
    fn the_remaining_device_settings_pages_show_the_confirmed_rows() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);

        let pages: Vec<Page> = window
            .global::<AppState>()
            .get_device_pages()
            .iter()
            .collect();
        for page in [Page::Comfort, Page::Power] {
            assert!(pages.contains(&page), "{page:?} is offered: {pages:?}");
        }

        // The A3954 reports the comfort settings the session can confirm: the high-volume limiter, wearing
        // detection, sound leak compensation and Easy Chat with its wait time.
        let comfort = page_row_ids(&window, Page::Comfort);
        for id in [
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "wearingDetection",
            "easyChat",
            "easyChatWaitTime",
            "soundLeakCompensation",
        ] {
            assert!(
                comfort.iter().any(|known| known == id),
                "{id} is listed: {comfort:?}"
            );
        }
        let wearing =
            setting_row(&window, Page::Comfort, "wearingDetection").expect("the wearing row");
        assert_eq!(
            a3954_state().wearing_detection,
            Some(wearing.checked),
            "the row shows the confirmed value"
        );
        let limiter =
            setting_row(&window, Page::Comfort, "limitHighVolumeDbLimit").expect("the limiter row");
        assert_eq!(crate::RowKind::Range, limiter.kind);
        assert_eq!(75, limiter.minimum);
        assert_eq!(100, limiter.maximum);

        // The power page names the confirmed auto power off choice and the low battery prompt.
        let power = page_row_ids(&window, Page::Power);
        for id in ["autoPowerOff", "lowBatteryPrompt"] {
            assert!(
                power.iter().any(|known| known == id),
                "{id} is listed: {power:?}"
            );
        }
        let auto_power_off =
            setting_row(&window, Page::Power, "autoPowerOff").expect("the auto power off row");
        assert_eq!(crate::RowKind::Select, auto_power_off.kind);
        assert!(
            auto_power_off.options.row_count() > 1,
            "the model's durations are listed"
        );
        assert!(
            auto_power_off.index >= 0,
            "the confirmed choice is selected"
        );
        let labels: Vec<String> = auto_power_off
            .options
            .iter()
            .map(|label| label.to_string())
            .collect();
        assert_eq!(
            vec![
                "Disabled".to_string(),
                "10 minutes".to_string(),
                "20 minutes".to_string(),
                "30 minutes".to_string(),
                "60 minutes".to_string()
            ],
            labels,
            "the auto power off durations are words, not the stable 10m/20m/30m/60m codes"
        );

        // The Sound and effects page adds the confirmed spatial-audio controls next to LDAC.
        let effects = page_row_ids(&window, Page::Effects);
        for id in [
            "ldac",
            "spatialAudio",
            "spatialAudioMode",
            "spatialAudioMusicMode",
        ] {
            assert!(
                effects.iter().any(|known| known == id),
                "{id} is listed: {effects:?}"
            );
        }
        let mode =
            setting_row(&window, Page::Effects, "spatialAudioMode").expect("the profile row");
        let labels: Vec<String> = mode.options.iter().map(|label| label.to_string()).collect();
        assert_eq!(
            vec![
                "Music".to_string(),
                "Podcast".to_string(),
                "Movie".to_string(),
                "Gaming".to_string()
            ],
            labels,
            "the option words are the window's, not the stable codes"
        );

        // The Controls page shows the ambient-mode cycle of the confirmed model.
        let controls = page_row_ids(&window, Page::Controls);
        for id in [
            "normalModeInCycle",
            "transparencyModeInCycle",
            "noiseCancelingModeInCycle",
        ] {
            assert!(
                controls.iter().any(|known| known == id),
                "{id} is listed: {controls:?}"
            );
        }

        // The Case page adds the case's confirmed status as information rows.
        let case = page_row_ids(&window, Page::Case);
        for id in ["caseBatteryLevel", "caseFirmwareVersion", "airPressure"] {
            assert!(
                case.iter().any(|known| known == id),
                "{id} is listed: {case:?}"
            );
        }
        let battery =
            setting_row(&window, Page::Case, "caseBatteryLevel").expect("the case battery");
        assert_eq!(crate::RowKind::Info, battery.kind);
        assert!(!battery.text.is_empty(), "the battery is named");

        // The saved P20i/P25i/R50i record is the third reference model: its gaming mode and touch tone are its own
        // rows, and a model without comfort settings gets no empty comfort page.
        window
            .global::<Actions>()
            .invoke_connect("3".to_string().into());
        wait(&window, &events, "the saved P20i record", |window| {
            window.global::<AppState>().get_device_code().as_str() == "A3949"
        });
        let effects = page_row_ids(&window, Page::Effects);
        assert!(
            effects.iter().any(|id| id == "gamingMode"),
            "the A3949 gaming mode is on the effects page: {effects:?}"
        );
        let controls = page_row_ids(&window, Page::Controls);
        assert!(
            controls.iter().any(|id| id == "touchTone"),
            "the A3949 touch tone is a control: {controls:?}"
        );
        let pages: Vec<Page> = window
            .global::<AppState>()
            .get_device_pages()
            .iter()
            .collect();
        assert!(
            !pages.contains(&Page::Comfort),
            "the A3949 reports no comfort settings, so it gets no page: {pages:?}"
        );
        super::stop();
    }

    #[test]
    fn the_catalog_pages_carry_no_state_gated_setting_besides_ldac() {
        // #303's pages are filled from the shared catalog. The only setting those pages show that a temporary device
        // state can restrict is LDAC: its row uses the shared `ldac_availability` rule and keeps its confirmed value
        // with the shared read-only reason. The both-earbuds-gated settings (the equalizer curve and the saved preset
        // ids) belong to the Equalizer page's own binding, so no catalog page may carry them.
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);

        let mut rows = Vec::new();
        let mut pages: Vec<Page> = window
            .global::<AppState>()
            .get_device_pages()
            .iter()
            .collect();
        // The Sound and effects page is a SOUND-section page since #358; its catalog rows are still checked here.
        pages.push(Page::Effects);
        for page in pages {
            rows.extend(page_row_ids(&window, page));
        }
        for id in openscq30_lib::client::battery::BOTH_EARBUDS_SETTING_IDS {
            assert!(
                !rows.iter().any(|row| row == id),
                "{id} belongs to the Equalizer page, not a catalog page: {rows:?}"
            );
        }
        assert!(
            rows.iter().any(|row| row == "ldac"),
            "the temporary-limitation row the pages do show is LDAC: {rows:?}"
        );
        super::stop();
    }

    #[test]
    fn a_comfort_toggle_and_a_power_select_are_confirmed_through_the_one_session() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);

        let wearing =
            setting_row(&window, Page::Comfort, "wearingDetection").expect("the wearing row");
        let target = !wearing.checked;
        window
            .global::<Actions>()
            .invoke_set_toggle("wearingDetection".into(), target);
        wait(
            &window,
            &events,
            "the confirmed wearing detection",
            |window| {
                setting_row(window, Page::Comfort, "wearingDetection")
                    .is_some_and(|row| row.checked == target && row.enabled)
            },
        );

        let auto_power_off =
            setting_row(&window, Page::Power, "autoPowerOff").expect("the auto power off row");
        let count = auto_power_off.options.row_count();
        let target = (auto_power_off.index + 1).rem_euclid(count as i32);
        window
            .global::<Actions>()
            .invoke_set_option("autoPowerOff".into(), target);
        wait(&window, &events, "the confirmed auto power off", |window| {
            setting_row(window, Page::Power, "autoPowerOff")
                .is_some_and(|row| row.index == target && row.enabled)
        });

        assert_eq!(
            1,
            opener.opens(),
            "the settings writes use the one session already open"
        );
        super::stop();
    }

    #[test]
    fn the_sleep_earbuds_read_and_write_their_alarms_and_sleep_settings() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let catalog = catalog_with(vec![saved_entry(
            ModelDriver::D1301,
            "Sleep earbuds · saved",
            5,
        )]);
        let events = start_for_test_catalog_with(&window, catalog, opener.clone(), test_setup());
        wait_for_connected(&window, &events);
        window
            .global::<Actions>()
            .invoke_connect("1".to_string().into());
        wait(&window, &events, "the sleep earbuds", |window| {
            window.global::<AppState>().get_device_code().as_str() == "D1301"
        });
        // The alarm list and the auto-stop timer are targeted reports: the paged rows appear with them.
        wait(&window, &events, "the alarm list", |window| {
            page_row_ids(window, Page::Alarms)
                .iter()
                .any(|id| id == "alarm1Enabled")
        });

        let pages: Vec<Page> = window
            .global::<AppState>()
            .get_device_pages()
            .iter()
            .collect();
        for page in [Page::Sleep, Page::Alarms, Page::Power, Page::Controls] {
            assert!(pages.contains(&page), "{page:?} is offered: {pages:?}");
        }

        let sleep = page_row_ids(&window, Page::Sleep);
        for id in [
            "listeningMode",
            "defaultListeningMode",
            "incomingCallsDuringBluetoothMode",
            "autoSwitchOnceAsleep",
            "autoStopTimer",
            "autoStopTimerDuration",
        ] {
            assert!(
                sleep.iter().any(|known| known == id),
                "{id} is listed: {sleep:?}"
            );
        }
        let power = page_row_ids(&window, Page::Power);
        for id in [
            "lowBatteryPrompt",
            "autoPowerOffPrompt",
            "listeningModePrompt",
            "noiseCancelingPrompt",
        ] {
            assert!(
                power.iter().any(|known| known == id),
                "{id} is listed: {power:?}"
            );
        }
        let alarms = page_row_ids(&window, Page::Alarms);
        for id in [
            "createAlarm",
            "deleteAlarm1",
            "alarm1Enabled",
            "alarm1Time",
            "alarm1Repeat",
            "alarm1WakeUpTune",
            "alarm1Volume",
            "alarm1SnoozeDuration",
        ] {
            assert!(
                alarms.iter().any(|known| known == id),
                "{id} is listed: {alarms:?}"
            );
        }

        // The option words are the window's own: the stable code never reaches the page.
        let listening =
            setting_row(&window, Page::Sleep, "listeningMode").expect("the listening mode row");
        let labels: Vec<String> = listening
            .options
            .iter()
            .map(|label| label.to_string())
            .collect();
        assert_eq!(
            vec!["Bluetooth".to_string(), "Stored on the earbuds".to_string()],
            labels
        );
        let tune = setting_row(&window, Page::Alarms, "alarm1WakeUpTune").expect("the tune row");
        assert_eq!(
            vec![
                "Nature".to_string(),
                "Glow".to_string(),
                "Rhythm".to_string(),
                "Bloom".to_string()
            ],
            tune.options
                .iter()
                .map(|label| label.to_string())
                .collect::<Vec<_>>()
        );
        // The repeat days are a multi-select in the shared catalog and the window's row model has no multi-select
        // control, so the page shows the confirmed days as information instead of an editor. The limitation is
        // declared in the catalog module and the development guide; the command line still writes the days.
        let repeat = setting_row(&window, Page::Alarms, "alarm2Repeat").expect("the repeat row");
        assert_eq!(
            crate::RowKind::Info,
            repeat.kind,
            "the repeat days stay a declared information row"
        );
        assert_eq!(
            "Sunday",
            repeat.text.as_str(),
            "the row names the confirmed repeat day instead of an empty editor"
        );

        // The auto-switch-once-asleep choice is two confirmed writes: the enable flag, then the action.
        let choice = setting_row(&window, Page::Sleep, "autoSwitchOnceAsleep")
            .expect("the sleep audio choice");
        assert_eq!(3, choice.options.row_count());
        let target = if choice.index == 2 { 1 } else { 2 };
        window
            .global::<Actions>()
            .invoke_set_option("autoSwitchOnceAsleep".into(), target);
        wait(
            &window,
            &events,
            "the confirmed sleep audio choice",
            |window| {
                setting_row(window, Page::Sleep, "autoSwitchOnceAsleep")
                    .is_some_and(|row| row.index == target && row.enabled)
            },
        );

        // The alarm rows are targeted reports: a toggle and a time are confirmed by a fresh list.
        wait(
            &window,
            &events,
            "the alarm rows after the write",
            |window| {
                page_row_ids(window, Page::Alarms)
                    .iter()
                    .any(|id| id == "alarm1Enabled")
            },
        );
        let enabled =
            setting_row(&window, Page::Alarms, "alarm1Enabled").expect("the alarm toggle");
        let target = !enabled.checked;
        window
            .global::<Actions>()
            .invoke_set_toggle("alarm1Enabled".into(), target);
        wait(&window, &events, "the confirmed alarm", |window| {
            setting_row(window, Page::Alarms, "alarm1Enabled")
                .is_some_and(|row| row.checked == target)
        });
        let time = setting_row(&window, Page::Alarms, "alarm1Time").expect("the alarm time");
        let target = (time.value + 60).rem_euclid(24 * 60);
        window
            .global::<Actions>()
            .invoke_set_number("alarm1Time".into(), target);
        wait(&window, &events, "the confirmed alarm time", |window| {
            setting_row(window, Page::Alarms, "alarm1Time").is_some_and(|row| row.value == target)
        });

        // No device identifier reaches a page: the record's address is not part of any row.
        for page in pages {
            window.global::<Actions>().invoke_navigate(page);
            for panel in window.global::<AppState>().get_panels().iter() {
                for row in panel.rows.iter() {
                    for text in std::iter::once(row.label.to_string())
                        .chain(std::iter::once(row.text.to_string()))
                        .chain(row.options.iter().map(|option| option.to_string()))
                    {
                        assert!(
                            !text.contains("00:00:00:00:00"),
                            "the address reaches {page:?}: {text}"
                        );
                    }
                }
            }
        }
        assert_eq!(
            2,
            opener.opens(),
            "the start and the switch to the saved sleep earbuds"
        );
        super::stop();
    }

    /// The gesture action values the model publishes and the closed pilot's gesture list come from the one table in
    /// the window's `PilotText`: `action-name` resolves a legacy wire id to the displayed English value, and the
    /// window's localization catalogue translates that value. The pairs are asserted here instead of a second
    /// wording table, and an id the table does not know keeps the declared `Action {n}` fallback.
    #[test]
    fn the_gesture_action_values_come_from_the_shared_option_table() {
        let window = seeded_headless_window();
        // A window created without the backend starts on Slint's system-locale translation; the English assertions
        // below need both the library and the window in the source language.
        crate::model::languages::apply(Some("en"));
        let texts = window.global::<PilotText>();
        let localized = window.global::<LocalizedText>();
        for (action, displayed) in [
            (0, "Volume up"),
            (1, "Volume down"),
            (2, "Previous song"),
            (3, "Next song"),
            (4, "Sound mode"),
            (5, "Voice assistant"),
            (6, "Play/pause"),
            (7, "Bass up"),
            (8, "Noise canceling"),
            (9, "Gaming mode"),
            (13, "Change mode"),
        ] {
            assert_eq!(
                displayed,
                texts.invoke_action_name(action).as_str(),
                "action {action} resolves to its displayed English value"
            );
            assert_eq!(
                localized.invoke_option(displayed.into()),
                texts.invoke_action_name(action),
                "the window's catalogue translates the displayed value of action {action}"
            );
        }
        assert_eq!(
            "Disabled",
            texts.invoke_action_name(15).as_str(),
            "the disabled marker is the optional selects' disabled displayed value"
        );
        assert_eq!(
            localized.invoke_option("Disabled".into()),
            texts.invoke_action_name(15),
            "the disabled choice is translated as the option it is"
        );
        assert!(
            texts.invoke_action_name(42).as_str().contains("42"),
            "an id with no displayed value keeps the declared fallback: {}",
            texts.invoke_action_name(42)
        );
    }

    #[test]
    fn the_light_and_prompt_families_show_their_own_settings() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let catalog = catalog_with(vec![
            saved_entry(ModelDriver::A3876, "Glow speaker · saved", 6),
            saved_entry(ModelDriver::A3953, "Liberty 4 · saved", 7),
            saved_entry(ModelDriver::A3116, "Motion+ · saved", 8),
            saved_entry(ModelDriver::A3330, "Life Q30 · saved", 9),
        ]);
        let events = start_for_test_catalog_with(&window, catalog, opener.clone(), test_setup());
        wait_for_connected(&window, &events);

        // The colorful-light speaker: the lights page and the comfort and effects flags it reports.
        window
            .global::<Actions>()
            .invoke_connect("1".to_string().into());
        wait(&window, &events, "the colorful-light speaker", |window| {
            window.global::<AppState>().get_device_code().as_str() == "A3876"
        });
        let lights = page_row_ids(&window, Page::Lights);
        for id in [
            "lightsEnabled",
            "lightsBrightness",
            "autoLightsOffMinutes",
            "lightsColor",
            "lightsMode",
        ] {
            assert!(
                lights.iter().any(|known| known == id),
                "{id} is listed: {lights:?}"
            );
        }
        let hue = setting_row(&window, Page::Lights, "lightsColor").expect("the hue row");
        assert_eq!(crate::RowKind::Hue, hue.kind);
        let mode = setting_row(&window, Page::Lights, "lightsMode").expect("the lights mode row");
        assert_eq!(
            vec![
                "Steady light".to_string(),
                "Breathing".to_string(),
                "Flash".to_string(),
                "Follows the music".to_string()
            ],
            mode.options
                .iter()
                .map(|label| label.to_string())
                .collect::<Vec<_>>()
        );
        let comfort = page_row_ids(&window, Page::Comfort);
        assert!(
            comfort.iter().any(|id| id == "volumeBalance"),
            "the volume balance is a comfort setting: {comfort:?}"
        );
        let effects = page_row_ids(&window, Page::Effects);
        assert!(
            effects.iter().any(|id| id == "gamingMode"),
            "the gaming mode is on the effects page: {effects:?}"
        );

        // The Liberty 4 reports the press sensitivity and the prompt flags the Other page shows.
        window
            .global::<Actions>()
            .invoke_connect("2".to_string().into());
        wait(&window, &events, "the Liberty 4", |window| {
            window.global::<AppState>().get_device_code().as_str() == "A3953"
        });
        let pages: Vec<Page> = window
            .global::<AppState>()
            .get_device_pages()
            .iter()
            .collect();
        assert!(
            pages.contains(&Page::Other),
            "the Other page is offered: {pages:?}"
        );
        let other = page_row_ids(&window, Page::Other);
        for id in ["ambientSoundPrompt", "pressSensitivity"] {
            assert!(
                other.iter().any(|known| known == id),
                "{id} is listed: {other:?}"
            );
        }
        let comfort = page_row_ids(&window, Page::Comfort);
        assert!(
            comfort.iter().any(|id| id == "wearingTone"),
            "the wearing tone is a comfort setting: {comfort:?}"
        );
        let case = page_row_ids(&window, Page::Case);
        assert!(
            case.iter().any(|id| id == "caseBatteryLevel"),
            "the case status names the battery: {case:?}"
        );

        // The Motion+ reports the volume and the acknowledged power-off action.
        window
            .global::<Actions>()
            .invoke_connect("3".to_string().into());
        wait(&window, &events, "the Motion+", |window| {
            window.global::<AppState>().get_device_code().as_str() == "A3116"
        });
        let volume = setting_row(&window, Page::Comfort, "volume").expect("the volume row");
        assert_eq!(crate::RowKind::Range, volume.kind);
        assert_eq!(0, volume.minimum);
        assert_eq!(16, volume.maximum);
        let power = page_row_ids(&window, Page::Power);
        for id in ["powerOff", "autoPowerOff", "voicePrompt"] {
            assert!(
                power.iter().any(|known| known == id),
                "{id} is listed: {power:?}"
            );
        }
        let power_off = setting_row(&window, Page::Power, "powerOff").expect("the power off row");
        assert_eq!(
            crate::RowKind::Action,
            power_off.kind,
            "an acknowledgement-only action is a button, not a value"
        );
        let auto_power_off =
            setting_row(&window, Page::Power, "autoPowerOff").expect("the Motion+ power off row");
        let labels: Vec<String> = auto_power_off
            .options
            .iter()
            .map(|label| label.to_string())
            .collect();
        assert_eq!(
            vec![
                "5 minutes".to_string(),
                "10 minutes".to_string(),
                "30 minutes".to_string(),
                "60 minutes".to_string()
            ],
            labels,
            "the A3116's own duration table is named in words, not its legacy FiveMinutes codes"
        );

        // The acknowledged action reaches the session and resolves its banner without claiming a value. It runs
        // before the next switch because it powers the virtual speaker off.
        window.global::<Actions>().invoke_press("powerOff".into());
        wait(&window, &events, "the acknowledged power off", |window| {
            let state = window.global::<AppState>();
            state.get_error_message().key.is_empty()
                && state.get_connection() != ConnectionView::Connected
        });

        // The call-button family: the disable-all-buttons flag and the second legacy action table are its own
        // controls.
        window
            .global::<Actions>()
            .invoke_connect("4".to_string().into());
        wait(&window, &events, "the call-button family", |window| {
            window.global::<AppState>().get_device_code().as_str() == "A3330"
        });
        let controls = page_row_ids(&window, Page::Controls);
        for id in ["buttonsEnabled", "leftDoublePressDuringCall"] {
            assert!(
                controls.iter().any(|known| known == id),
                "{id} is listed: {controls:?}"
            );
        }
        let call = setting_row(&window, Page::Controls, "leftDoublePressDuringCall")
            .expect("the call gesture row");
        assert!(
            call.options
                .iter()
                .any(|label| label == "Decline call" || label == "Answer call"),
            "the call actions are named in the window's words"
        );
        let enabled = setting_row(&window, Page::Controls, "buttonsEnabled")
            .expect("the disable-all-buttons row");
        let target = !enabled.checked;
        window
            .global::<Actions>()
            .invoke_set_toggle("buttonsEnabled".into(), target);
        wait(
            &window,
            &events,
            "the confirmed disable-all-buttons flag",
            |window| {
                setting_row(window, Page::Controls, "buttonsEnabled")
                    .is_some_and(|row| row.checked == target && row.enabled)
            },
        );

        assert_eq!(
            5,
            opener.opens(),
            "the start and the four switches each opened one session"
        );
        super::stop();
    }

    #[test]
    fn a_settings_result_of_the_previous_device_is_not_shown_under_the_new_one() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);

        // A write of the Liberty 4 is in flight when the window switches to the saved Space One Pro record.
        window
            .global::<Actions>()
            .invoke_set_toggle("wearingDetection".into(), true);
        window
            .global::<Actions>()
            .invoke_connect("2".to_string().into());
        wait(&window, &events, "the saved Space One Pro", |window| {
            window.global::<AppState>().get_device_code().as_str() == "A3062"
        });
        // The previous device's row cannot appear under the new one, and its result leaves no banner.
        let comfort = page_row_ids(&window, Page::Comfort);
        assert!(
            !comfort.iter().any(|id| id == "wearingDetection"),
            "the Space One Pro reports no wearing detection: {comfort:?}"
        );
        assert!(
            comfort.iter().any(|id| id == "limitHighVolume"),
            "the new device's own rows are published: {comfort:?}"
        );
        assert_eq!(
            "",
            window.global::<AppState>().get_error_message().key.as_str(),
            "a result of the replaced device is ignored"
        );
        super::stop();
    }

    #[test]
    fn a_devices_button_write_goes_through_the_one_session() {
        let window = seeded_headless_window();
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

    /// The A3027 state the probe device answers with: the model has no recorded identity response, so the session
    /// identifies it from the measured state after the identity read times out.
    fn probe_state_body() -> Vec<u8> {
        let mut decoder = FrameDecoder::default();
        decoder.push(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/data/a3027-state.bin"
        )));
        decoder
            .next_frame()
            .expect("the A3027 fixture decodes")
            .expect("one state frame")
            .body
            .to_vec()
    }

    /// The fixture's device serial, in the two forms the archive must never carry.
    const PROBE_SERIAL: &str = "3027TEST00000000";

    /// Every outbound frame a probe device received, with its command and body.
    type ProbeFrames = Arc<Mutex<Vec<([u8; 2], Vec<u8>)>>>;

    /// What the probe device answers to one read-only probe.
    #[derive(Clone, Copy)]
    enum ProbeAnswer {
        /// An encoded reply with this body.
        Reply(&'static [u8]),
        /// The body after a delay, so a test can cancel while the probe is in flight.
        Slow(&'static [u8], u64),
    }

    /// A virtual A3027 that answers state reads and the two probe commands, and records every outbound frame. This
    /// is the core probe test's device: the desktop page tests use it so the three probes complete in milliseconds.
    struct ProbeDevice {
        state: Vec<u8>,
        battery: ProbeAnswer,
        charging: ProbeAnswer,
        sent: ProbeFrames,
        /// Unrequested state frames the device pushes while the page's capture is on: a real device sends state
        /// notifications, and the unidentified page's capture export needs an exchange recorded after the page
        /// opened it.
        announce: Option<Vec<u8>>,
    }

    impl ProbeDevice {
        fn new(kind: ProbeKind, sent: ProbeFrames) -> Self {
            let (state, battery) = match kind {
                ProbeKind::Responding => (probe_state_body(), ProbeAnswer::Reply(&[3, 4])),
                ProbeKind::Slow => (probe_state_body(), ProbeAnswer::Slow(&[3, 4], 600)),
                // A valid state frame that names no registered model, so the session stays read-only and the
                // probes have no reviewable layout.
                ProbeKind::Unidentified => (vec![0; 12], ProbeAnswer::Reply(&[3, 4])),
            };
            let announce = match kind {
                ProbeKind::Unidentified => Some(state.clone()),
                _ => None,
            };
            Self {
                state,
                battery,
                charging: ProbeAnswer::Reply(&[1]),
                sent,
                announce,
            }
        }
    }

    /// The device a [`ProbeOpener`] answers with.
    #[derive(Clone, Copy)]
    enum ProbeKind {
        Responding,
        Slow,
        Unidentified,
    }

    fn probe_target() -> ConnectTarget {
        ConnectTarget {
            mac: RedactedMac::from_octets(*b"PRB001"),
            service: None,
        }
    }

    #[async_trait]
    impl TransportProvider for ProbeDevice {
        async fn connect(
            &self,
            _: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let (replies, incoming) = tokio::sync::mpsc::unbounded_channel();
            // Unrequested state frames the session decodes while the capture is on: the unidentified page's export
            // has an exchange to carry even though the run itself was refused before any probe frame. They repeat
            // slowly, so the test does not depend on a single delay racing the page entry or the save.
            if let Some(body) = self.announce.clone() {
                let sender = replies.clone();
                tokio::spawn(async move {
                    for _ in 0..40 {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        let Ok(frame) = encode_frame(
                            openscl4_protocol::Direction::Inbound,
                            openscl4_models::STATE_COMMAND,
                            &body,
                        ) else {
                            return;
                        };
                        if sender.send(Ok(frame)).is_err() {
                            return;
                        }
                    }
                });
            }
            Ok(Box::new(ProbeLink {
                tx: ProbeTx {
                    decoder: FrameDecoder::default(),
                    replies,
                    state: self.state.clone(),
                    battery: self.battery,
                    charging: self.charging,
                    sent: Arc::clone(&self.sent),
                },
                rx: ProbeRx(incoming),
            }))
        }
    }

    struct ProbeLink {
        tx: ProbeTx,
        rx: ProbeRx,
    }

    impl TransportLink for ProbeLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.tx), Box::new(self.rx))
        }
    }

    struct ProbeTx {
        decoder: FrameDecoder,
        replies: tokio::sync::mpsc::UnboundedSender<Result<Bytes, TransportError>>,
        state: Vec<u8>,
        battery: ProbeAnswer,
        charging: ProbeAnswer,
        sent: ProbeFrames,
    }

    #[async_trait]
    impl LinkTx for ProbeTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.decoder.push(&request);
            while let Some(frame) = self.decoder.next_frame().map_err(|_| TransportError::Io)? {
                if frame.direction != openscl4_protocol::Direction::Outbound {
                    continue;
                }
                self.sent
                    .lock()
                    .expect("sent frames")
                    .push((frame.command, frame.body.to_vec()));
                if !frame.body.is_empty() {
                    continue;
                }
                let reply = match frame.command {
                    // The A3027 has no recorded identity response; the session identifies it from the state read.
                    openscl4_models::STATE_COMMAND => Some(
                        encode_frame(
                            openscl4_protocol::Direction::Inbound,
                            frame.command,
                            &self.state,
                        )
                        .map_err(|_| TransportError::Io)?,
                    ),
                    [0x01, 0x03] => self.answer(self.battery, frame.command).await?,
                    [0x01, 0x04] => self.answer(self.charging, frame.command).await?,
                    _ => None,
                };
                if let Some(reply) = reply {
                    self.replies
                        .send(Ok(reply))
                        .map_err(|_| TransportError::Closed)?;
                }
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }

    impl ProbeTx {
        async fn answer(
            &self,
            answer: ProbeAnswer,
            command: [u8; 2],
        ) -> Result<Option<Bytes>, TransportError> {
            match answer {
                ProbeAnswer::Reply(body) => Ok(Some(
                    encode_frame(openscl4_protocol::Direction::Inbound, command, body)
                        .map_err(|_| TransportError::Io)?,
                )),
                ProbeAnswer::Slow(body, millis) => {
                    tokio::time::sleep(Duration::from_millis(millis)).await;
                    Ok(Some(
                        encode_frame(openscl4_protocol::Direction::Inbound, command, body)
                            .map_err(|_| TransportError::Io)?,
                    ))
                }
            }
        }
    }

    struct ProbeRx(tokio::sync::mpsc::UnboundedReceiver<Result<Bytes, TransportError>>);

    #[async_trait]
    impl LinkRx for ProbeRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            self.0.recv().await.unwrap_or(Err(TransportError::Closed))
        }
    }

    /// An opener that answers every entry with one #[probe device]; the page tests need the A3027's state layout
    /// because only that reference state is identified without a recorded identity response.
    struct ProbeOpener {
        opens: AtomicUsize,
        sent: ProbeFrames,
        kind: ProbeKind,
    }

    impl ProbeOpener {
        fn new(kind: ProbeKind) -> Self {
            Self {
                opens: AtomicUsize::new(0),
                sent: Arc::new(Mutex::new(Vec::new())),
                kind,
            }
        }

        fn opens(&self) -> usize {
            self.opens.load(SeqCst)
        }

        fn sent(&self) -> Vec<([u8; 2], Vec<u8>)> {
            self.sent.lock().expect("sent frames").clone()
        }
    }

    impl SessionOpener for ProbeOpener {
        fn open(&self, entry: &DeviceEntry) -> lifecycle::OpenFuture {
            self.opens.fetch_add(1, SeqCst);
            // The catalog's first entry is the virtual Liberty 4 Pro; it opens through the same responder the
            // scenario uses, so the page tests can start on it and switch to a saved probe device.
            if entry.demo {
                let model = entry.model;
                return Box::pin(async move { lifecycle::start_virtual_session(model) });
            }
            let device = ProbeDevice::new(self.kind, Arc::clone(&self.sent));
            Box::pin(async move {
                Ok(SessionRunner::start_with_policy(
                    device,
                    probe_target(),
                    ReconnectPolicy::External,
                ))
            })
        }
    }

    /// The entries the probe page tests open: an A3027 first, and a second record of the same model for a device
    /// switch that must drop the previous selection's save.
    fn probe_catalog() -> Catalog {
        Catalog::new(
            vec![
                saved_entry(ModelDriver::A3027, "Life Q35 · probe", 4),
                saved_entry(ModelDriver::A3027, "Life Q35 · second", 5),
            ],
            None,
        )
    }

    /// Switches the window to the saved probe record at `index` (the virtual entry is 0) and waits for the session.
    fn connect_probe_card(
        window: &AppWindow,
        events: &std::sync::mpsc::Receiver<Event>,
        index: usize,
    ) {
        let mac = card(window, index).mac.to_string();
        window.global::<Actions>().invoke_connect(mac.into());
        wait_for_connected(window, events);
    }

    /// The entry names of a written archive and its readable text, so the checks can assert what the file carries.
    fn archive_text(path: &Path) -> (Vec<String>, String) {
        let file = std::fs::File::open(path).expect("the exported archive exists");
        let mut archive = zip::ZipArchive::new(file).expect("the export is a ZIP archive");
        let mut names = Vec::new();
        let mut text = String::new();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).expect("the archive entry reads");
            names.push(
                entry
                    .name()
                    .expect("the archive entry has a name")
                    .into_owned(),
            );
            let mut content = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut content).expect("the entry content reads");
            text.push_str(&String::from_utf8_lossy(&content));
            text.push('\n');
        }
        (names, text)
    }

    /// One archive entry as text.
    fn archive_entry(path: &Path, name: &str) -> String {
        let file = std::fs::File::open(path).expect("the exported archive exists");
        let mut archive = zip::ZipArchive::new(file).expect("the export is a ZIP archive");
        let mut text = String::new();
        std::io::Read::read_to_string(
            &mut archive.by_name(name).expect("the archive entry exists"),
            &mut text,
        )
        .expect("the entry is text");
        text
    }

    /// The hexadecimal form of a byte string, as the manifest would print a reply.
    fn hex_text(text: &str) -> String {
        text.bytes().map(|byte| format!("{byte:02X}")).collect()
    }

    #[test]
    fn the_diagnostics_page_runs_the_three_probes_and_saves_the_reviewed_archive() {
        let window = seeded_headless_window();
        let directory = tempfile::tempdir().expect("temporary export directory");
        let export = directory.path().join("diagnostics.zip");
        let chosen = export.clone();
        let opener = Arc::new(ProbeOpener::new(ProbeKind::Responding));
        let events = start_for_test_with_catalog(
            &window,
            opener.clone(),
            probe_catalog(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(move || Some(chosen.clone())),
                },
            ),
        );
        wait_for_connected(&window, &events);
        // The catalog starts on the virtual Liberty 4 Pro; the probe run needs the saved Life Q35 record.
        connect_probe_card(&window, &events, 1);

        let actions = window.global::<Actions>();
        actions.invoke_navigate(Page::Diagnostics);
        {
            let state = window.global::<AppState>();
            assert!(
                state.get_modular(),
                "the diagnostics page belongs to the modular window"
            );
            assert_eq!(Page::Diagnostics, state.get_page());
            assert_eq!(crate::DiagnosticStep::Device, state.get_diagnostic_step());
            assert_eq!(
                3,
                state.get_diagnostic_probes().row_count(),
                "the page shows the three catalog probes"
            );
            assert!(
                !state.get_diagnostic_demo(),
                "the saved Life Q35 is not the demo responder"
            );
        }

        actions.invoke_diagnostic_start();
        wait(&window, &events, "the reviewed diagnostics run", |window| {
            window.global::<AppState>().get_diagnostic_step() == crate::DiagnosticStep::Review
        });
        {
            let state = window.global::<AppState>();
            assert_eq!(
                crate::DiagnosticFailure::None,
                state.get_diagnostic_failure()
            );
            assert_eq!(
                3,
                state.get_diagnostic_completed(),
                "all three probes finished"
            );
            assert!(
                state.get_diagnostic_frame_count() > 0,
                "the capture recorded the probe exchange"
            );
            assert!(
                state.get_diagnostic_report(),
                "a completed run offers its report to the issue button"
            );
            assert!(
                !state.get_diagnostic_capture_only(),
                "a completed run is not a capture-only answer"
            );
            let catalog = window.global::<crate::Messages>();
            for index in 0..3 {
                let probe = state
                    .get_diagnostic_probes()
                    .row_data(index)
                    .expect("the probe row exists");
                assert_eq!(
                    crate::ProbeState::Done,
                    probe.state,
                    "probe {index} answered"
                );
                assert_eq!(
                    "Done",
                    catalog.invoke_text(probe.status).as_str(),
                    "probe {index} is named by the device-model catalog"
                );
            }
        }

        // The note is user text: it reaches the local manifest and is never derived from the device.
        actions.invoke_diagnostic_note("left earbud pops".into());
        actions.invoke_diagnostic_save_zip();
        wait(&window, &events, "the saved archive", |window| {
            window.global::<AppState>().get_diagnostic_step() == crate::DiagnosticStep::Done
        });
        {
            let state = window.global::<AppState>();
            assert_eq!(
                "diagnostics.zip",
                state.get_diagnostic_saved_name().as_str()
            );
            assert!(state.get_diagnostic_saved_bytes() > 0);
            assert!(
                state.get_diagnostic_report(),
                "the done step of a reviewed run keeps the issue available"
            );
            assert!(
                !state.get_diagnostic_capture_only(),
                "the reviewed archive is not a capture-only one"
            );
        }

        let (names, text) = archive_text(&export);
        for name in ["manifest.json", "frames.jsonl", "README.txt"] {
            assert!(
                names.iter().any(|entry| entry == name),
                "{name} is in the archive"
            );
        }
        let manifest: serde_json::Value =
            serde_json::from_str(&archive_entry(&export, "manifest.json")).expect("manifest JSON");
        assert_eq!(2, manifest["schema"], "the report manifest's schema");
        assert_eq!("A3027", manifest["model"]);
        assert_eq!("left earbud pops", manifest["note"]);
        assert_eq!(3, manifest["probeCount"]);
        assert_eq!("state", manifest["probes"][0]["id"]);
        assert_eq!("ok", manifest["probes"][0]["status"]);
        assert_eq!(true, manifest["redaction"]["serials"]);
        assert!(
            manifest["frameCount"].as_u64().expect("frame count") > 0,
            "the archive carries the captured frames"
        );
        assert!(
            !text.contains(PROBE_SERIAL),
            "the serial never reaches the archive"
        );
        assert!(
            !text.contains(&hex_text(PROBE_SERIAL)),
            "the serial's hexadecimal form never reaches the archive"
        );
        // The run writes nothing to the device: every frame the probe device received is a read command.
        let sent = opener.sent();
        assert!(
            sent.iter().any(|(command, _)| *command == [0x01, 0x03]),
            "the battery probe reached the device"
        );
        assert!(
            sent.iter().any(|(command, _)| *command == [0x01, 0x04]),
            "the charging probe reached the device"
        );
        for (command, _) in &sent {
            assert_eq!(
                0,
                command[1] & 0x80,
                "the diagnostics run sent a write-looking command {command:02X?}"
            );
        }
        assert_eq!(
            2,
            opener.opens(),
            "the virtual entry and the saved probe record each opened once"
        );
        super::stop();
    }

    #[test]
    fn an_unidentified_device_offers_the_capture_without_probes() {
        let window = seeded_headless_window();
        let directory = tempfile::tempdir().expect("temporary export directory");
        let export = directory.path().join("diagnostics.zip");
        // The first save names a destination under a directory that does not exist, so the export fails while the
        // capture stays on; the retry writes the same capture to the real file.
        let attempts = Arc::new(AtomicUsize::new(0));
        let chooser_attempts = Arc::clone(&attempts);
        let chosen = export.clone();
        let failing = directory.path().join("missing").join("diagnostics.zip");
        let opener = Arc::new(ProbeOpener::new(ProbeKind::Unidentified));
        let events = start_for_test_with_catalog(
            &window,
            opener,
            probe_catalog(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(move || {
                        if chooser_attempts.fetch_add(1, SeqCst) == 0 {
                            Some(failing.clone())
                        } else {
                            Some(chosen.clone())
                        }
                    }),
                },
            ),
        );
        wait_for_connected(&window, &events);
        // The saved record answers with a valid state that names no model, so the session stays read-only.
        let mac = card(&window, 1).mac.to_string();
        window.global::<Actions>().invoke_connect(mac.into());
        wait(&window, &events, "the read-only session", |window| {
            let state = window.global::<AppState>();
            state.get_diagnostic_available() && state.get_connection() == ConnectionView::Failed
        });
        let actions = window.global::<Actions>();
        actions.invoke_navigate(Page::Diagnostics);
        assert_eq!(
            crate::DiagnosticStep::Device,
            window.global::<AppState>().get_diagnostic_step(),
            "a read-only session still starts at the device step"
        );
        actions.invoke_diagnostic_start();
        wait(
            &window,
            &events,
            "the unavailable diagnostics answer",
            |window| {
                window.global::<AppState>().get_diagnostic_step() == crate::DiagnosticStep::Review
            },
        );
        assert_eq!(
            crate::DiagnosticFailure::Unidentified,
            window.global::<AppState>().get_diagnostic_failure(),
            "the run reports the typed cause instead of invented probe results"
        );
        {
            let state = window.global::<AppState>();
            assert!(
                state.get_diagnostic_capture_only(),
                "the page offers the capture export instead of a report"
            );
            assert!(
                !state.get_diagnostic_report(),
                "an unidentified run has no report to prefill the issue from"
            );
        }
        // The page opened the capture when the user entered it, and the virtual device pushes one unrequested state
        // frame afterwards; the capture-only export therefore carries that exchange, not an empty archive.
        std::thread::sleep(Duration::from_secs(2));
        // The first export fails: the page keeps the capture and the capture-only answer for a retry.
        actions.invoke_diagnostic_save_zip();
        wait(&window, &events, "the failed capture save", |window| {
            window.global::<AppState>().get_diagnostic_failure()
                == crate::DiagnosticFailure::SaveFailed
        });
        {
            let state = window.global::<AppState>();
            assert_eq!(
                crate::DiagnosticStep::Review,
                state.get_diagnostic_step(),
                "a failed capture export leaves the review for a retry"
            );
            assert!(
                state.get_diagnostic_capture_only(),
                "the retry still exports the capture instead of returning without a result"
            );
        }
        actions.invoke_diagnostic_save_zip();
        wait(&window, &events, "the saved capture", |window| {
            window.global::<AppState>().get_diagnostic_step() == crate::DiagnosticStep::Done
        });
        assert_eq!(
            2,
            attempts.load(SeqCst),
            "the failing destination was followed by the real one"
        );
        let (names, frames) = archive_text(&export);
        assert!(
            names.iter().any(|entry| entry == "frames.jsonl"),
            "the capture-only archive has its frame records"
        );
        assert!(
            !frames.trim().is_empty(),
            "the capture-only archive carries the frame the page recorded"
        );
        let manifest: serde_json::Value =
            serde_json::from_str(&archive_entry(&export, "manifest.json")).expect("manifest JSON");
        assert_eq!(2, manifest["schema"]);
        assert_eq!(
            0, manifest["probeCount"],
            "the capture export carries no probes"
        );
        assert_eq!(serde_json::Value::Null, manifest["model"]);
        assert_eq!("", manifest["note"]);
        assert!(
            manifest["frameCount"].as_u64().expect("frame count") > 0,
            "the capture export carries the frames captured while the page was open"
        );
        {
            let state = window.global::<AppState>();
            assert!(
                state.get_diagnostic_capture_only(),
                "the done step remembers that the archive has no report"
            );
            assert!(
                !state.get_diagnostic_report(),
                "a capture-only done step offers no prefilled issue"
            );
        }
        super::stop();
    }

    #[test]
    fn cancelling_the_capture_leaves_no_review_or_result() {
        let window = seeded_headless_window();
        let opener = Arc::new(ProbeOpener::new(ProbeKind::Slow));
        let events = start_for_test_with_catalog(&window, opener, probe_catalog(), test_setup());
        wait_for_connected(&window, &events);
        connect_probe_card(&window, &events, 1);
        let actions = window.global::<Actions>();
        actions.invoke_navigate(Page::Diagnostics);
        actions.invoke_diagnostic_start();
        assert_eq!(
            crate::DiagnosticStep::Capture,
            window.global::<AppState>().get_diagnostic_step()
        );
        assert!(window.global::<AppState>().get_diagnostic_busy());
        // The battery probe is still in flight, so the cancel drops a live run.
        std::thread::sleep(Duration::from_millis(150));
        actions.invoke_diagnostic_cancel();
        assert_eq!(
            crate::DiagnosticStep::Device,
            window.global::<AppState>().get_diagnostic_step()
        );
        assert!(!window.global::<AppState>().get_diagnostic_busy());
        // A late event of the aborted run cannot turn the page back into a review.
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            if let Ok(event) = events.recv_timeout(Duration::from_millis(100)) {
                dispatch(event);
            }
        }
        let state = window.global::<AppState>();
        assert_eq!(crate::DiagnosticStep::Device, state.get_diagnostic_step());
        assert_eq!(
            crate::DiagnosticFailure::None,
            state.get_diagnostic_failure()
        );
        super::stop();
    }

    #[test]
    fn a_save_of_a_replaced_selection_never_changes_the_new_page() {
        let window = seeded_headless_window();
        let directory = tempfile::tempdir().expect("temporary export directory");
        let export = directory.path().join("diagnostics.zip");
        let chosen = export.clone();
        let (release, release_rx) = std::sync::mpsc::channel::<()>();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let chooser = Arc::new(move || {
            release_rx
                .lock()
                .expect("the chooser is not poisoned")
                .recv_timeout(Duration::from_secs(10))
                .expect("the test releases the chooser");
            Some(chosen.clone())
        });
        let opener = Arc::new(ProbeOpener::new(ProbeKind::Responding));
        let events = start_for_test_with_catalog(
            &window,
            opener,
            probe_catalog(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
                test_library(),
                app_diagnostics::Setup { chooser },
            ),
        );
        wait_for_connected(&window, &events);
        connect_probe_card(&window, &events, 1);
        let actions = window.global::<Actions>();
        actions.invoke_navigate(Page::Diagnostics);
        actions.invoke_diagnostic_start();
        wait(&window, &events, "the reviewed run", |window| {
            window.global::<AppState>().get_diagnostic_step() == crate::DiagnosticStep::Review
        });
        // The save is held in its dialog; the window moves to the second record meanwhile.
        actions.invoke_diagnostic_save_zip();
        assert!(window.global::<AppState>().get_diagnostic_busy());
        let second = card(&window, 2).mac.to_string();
        actions.invoke_connect(second.into());
        wait_for_connected(&window, &events);
        release.send(()).expect("the chooser waits for the release");
        let stale = loop {
            let event = events
                .recv_timeout(Duration::from_secs(10))
                .expect("the stale save result arrives");
            if matches!(event, Event::DiagnosticsSaved { .. }) {
                break event;
            }
            dispatch(event);
        };
        dispatch(stale);
        let state = window.global::<AppState>();
        assert_eq!(
            crate::DiagnosticStep::Device,
            state.get_diagnostic_step(),
            "the replaced selection's save publishes nothing"
        );
        assert_eq!("", state.get_diagnostic_saved_name().as_str());
        super::stop();
    }

    /// Opens the shared window on the Slint test platform with the given modular flag and a seeded state, then shows
    /// it so the conditional page, row and button items exist in the element tree.
    fn element_window(modular: bool, setup: impl FnOnce(&AppState)) -> AppWindow {
        let window = AppWindow::new().expect("the release window opens in tests");
        // The window's compilation unit registers the bundled translations; only then can the test pin the English
        // source instead of the machine's locale, which decides the words the element tree carries.
        slint::select_bundled_translation("en").expect("English is the source language");
        seed_state(&window, EarbudsColor::Silver);
        let state = window.global::<AppState>();
        state.set_modular(modular);
        setup(&state);
        window.show().expect("the window shows in tests");
        window
    }

    /// Whether the accessibility tree of the shown window carries an element with this label. Buttons and text items
    /// publish their own words, so this reads the drawn surface the way an accessibility adapter does instead of
    /// matching the Slint source text.
    fn has_label(window: &AppWindow, label: &str) -> bool {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
            .next()
            .is_some()
    }

    /// The element-tree platform of the Slint probes: the window gets a size and publishes the tree an accessibility
    /// adapter reads, without a display, a window manager or an event loop.
    fn element_platform() {
        crate::test_window::hold_window();
        i_slint_backend_testing::init_no_event_loop();
    }

    #[test]
    fn the_diagnostics_surface_is_only_drawn_for_the_modular_window() {
        element_platform();
        // The legacy release window leaves the modular flag at its default: it has no sidebar entry, no page and no
        // way to it from Settings, and it keeps the diagnostics panel its Settings page always had.
        let unseeded = AppWindow::new().expect("the release window opens in tests");
        assert!(
            !unseeded.global::<AppState>().get_modular(),
            "the modular flag defaults to the legacy window"
        );
        let legacy_devices = element_window(false, |state| state.set_page(Page::Devices));
        assert!(
            !has_label(&legacy_devices, "Diagnostics"),
            "the legacy sidebar offers no diagnostics entry"
        );
        let legacy_settings = element_window(false, |state| state.set_page(Page::Settings));
        assert!(
            !has_label(&legacy_settings, "Open diagnostics"),
            "the legacy Settings page offers no way to the diagnostics page"
        );
        assert!(
            has_label(&legacy_settings, "Copy logs"),
            "the legacy Settings page keeps its own diagnostics panel"
        );
        let legacy_page = element_window(false, |state| state.set_page(Page::Diagnostics));
        assert!(
            !has_label(&legacy_page, "Open My devices"),
            "the legacy window draws no diagnostics page even when the route is selected"
        );

        // The modular window draws the same three surfaces from the same window state.
        let modular_devices = element_window(true, |state| state.set_page(Page::Devices));
        assert!(
            has_label(&modular_devices, "Diagnostics"),
            "the modular sidebar offers the diagnostics entry"
        );
        let modular_settings = element_window(true, |state| state.set_page(Page::Settings));
        assert!(
            has_label(&modular_settings, "Open diagnostics"),
            "the modular Settings page offers the way to the diagnostics page"
        );
        assert!(
            !has_label(&modular_settings, "Copy logs"),
            "the modular Settings page has no second diagnostics panel"
        );
        let modular_page = element_window(true, |state| state.set_page(Page::Diagnostics));
        assert!(
            has_label(&modular_page, "Open My devices"),
            "the modular window draws the diagnostics page with its empty state"
        );
    }

    #[test]
    fn config_toml_profiles_move_only_on_request_and_leave_the_device_and_sources_intact() {
        use crate::pilot::migration::{
            BACKUP_FILE, DATABASE_FILE,
            fixture::{PROFILE, legacy_database},
        };
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(DATABASE_FILE);
        drop(legacy_database(&db));
        let source = dir.path().join("config.toml");
        let text = format!(
            r#"
[equalizer_custom_profiles."{PROFILE}"]
volume_offsets = [0,0,0,0,0,0,0,0]
[equalizer_custom_profiles.Old]
volume_offsets = [10,-20,30,0,0,0,0,0]
[equalizer_custom_profiles.Second]
volume_offsets = [0,0,0,0,0,0,0,0]
[equalizer_custom_profiles.Wrong]
volume_offsets = [10,20]
[equalizer_custom_profiles.Invalid]
volume_offsets = [999,0,0,0,0,0,0,0]
"#
        );
        std::fs::write(&source, &text).unwrap();
        let load = || {
            crate::pilot::build_runtime()
                .unwrap()
                .block_on(crate::pilot::devices::load_startup(dir.path()))
                .0
        };
        let library = load();
        let before = stored_library(dir.path());
        let backup = dir.path().join(BACKUP_FILE);
        let original = std::fs::read(&backup).unwrap();
        let original_db = std::fs::read(&db).unwrap();
        let (_temp, window, _events, _opener, ledger) = recording_tray_window(library);
        let offered = || {
            window
                .global::<AppState>()
                .get_eq_legacy()
                .iter()
                .map(|p| p.name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(offered(), ["Old", "Second"]);
        assert_eq!(stored_library(dir.path()), before);
        let actions = window.global::<Actions>();
        actions.invoke_eq_migrate(PROFILE.into());
        assert_eq!(stored_library(dir.path()), before);
        actions.invoke_eq_migrate("Old".into());
        assert_eq!(offered(), ["Second"]);
        actions.invoke_eq_migrate("".into());
        assert!(offered().is_empty());
        assert_eq!(ledger.equalizer_frames(), 0);
        assert_eq!(ledger.links_opened(), 1);
        super::stop();
        let reopened = load();
        let saved = reopened.library.profiles(ModelDriver::A3954);
        assert_eq!(saved.len(), 3);
        assert_eq!(
            saved
                .iter()
                .find(|p| p.key.name == "Old")
                .unwrap()
                .volume_adjustments,
            [10, -20, 30, 0, 0, 0, 0, 0]
        );
        let after = stored_library(dir.path());
        assert_eq!(before.quick_presets, after.quick_presets);
        for profile in before.equalizer_profiles {
            assert!(after.equalizer_profiles.contains(&profile));
        }
        assert_eq!(std::fs::read_to_string(source).unwrap(), text);
        assert_eq!(std::fs::read(backup).unwrap(), original);
        assert_eq!(std::fs::read(db).unwrap(), original_db);
    }

    #[test]
    fn the_capture_only_review_offers_no_issue_and_no_probe_results() {
        element_platform();
        use crate::{DiagnosticFailure, DiagnosticStep};
        // The unidentified device's review has no probe results: its archive sentence says so and the issue button,
        // which has no report to prefill, is not drawn.
        let capture_only = element_window(true, |state| {
            state.set_page(Page::Diagnostics);
            state.set_diagnostic_step(DiagnosticStep::Review);
            state.set_diagnostic_failure(DiagnosticFailure::Unidentified);
            state.set_diagnostic_capture_only(true);
            state.set_diagnostic_report(false);
        });
        assert!(
            has_label(&capture_only, "Save ZIP"),
            "the capture-only review still offers its archive"
        );
        assert!(
            !has_label(&capture_only, "Open GitHub issue"),
            "a capture-only review has no report to prefill the issue from"
        );
        assert!(
            has_label(
                &capture_only,
                "The archive contains the manifest and any frames captured while this page was open. It may contain no frames."
            ),
            "the capture-only review promises only what it can carry"
        );
        assert!(
            !has_label(
                &capture_only,
                "The archive contains the manifest, the probe results and the captured frames."
            ),
            "the capture-only review does not promise probe results"
        );
        // The done step of the same archive keeps the issue hidden; the reviewed run shows it.
        let capture_only_done = element_window(true, |state| {
            state.set_page(Page::Diagnostics);
            state.set_diagnostic_step(DiagnosticStep::Done);
            state.set_diagnostic_capture_only(true);
            state.set_diagnostic_report(false);
            state.set_diagnostic_saved_name("diagnostics.zip".into());
            state.set_diagnostic_saved_bytes(1024);
        });
        assert!(
            !has_label(&capture_only_done, "Open GitHub issue"),
            "the done step of a capture-only archive offers no issue"
        );
        let reviewed = element_window(true, |state| {
            state.set_page(Page::Diagnostics);
            state.set_diagnostic_step(DiagnosticStep::Review);
            state.set_diagnostic_report(true);
            state.set_diagnostic_capture_only(false);
        });
        assert!(
            has_label(&reviewed, "Open GitHub issue"),
            "a reviewed run offers the prefilled issue"
        );
        assert!(
            has_label(
                &reviewed,
                "The archive contains the manifest, the probe results and the captured frames."
            ),
            "a reviewed run promises the probe results it carries"
        );
    }

    #[test]
    fn the_diagnostics_page_explains_an_empty_state_instead_of_offering_a_run() {
        element_platform();
        // No usable session: the page sends the user to the device list and offers no run.
        let no_session = element_window(true, |state| {
            state.set_page(Page::Diagnostics);
            state.set_connection(ConnectionView::Connecting);
            state.set_diagnostic_available(false);
        });
        assert!(
            has_label(&no_session, "Open My devices"),
            "the empty state offers the way to the device list"
        );
        assert!(
            !has_label(&no_session, "Start capture"),
            "no run is offered without a session"
        );
        // A read-only session whose model is not identified still offers the run, whose typed answer is honest.
        let read_only = element_window(true, |state| {
            state.set_page(Page::Diagnostics);
            state.set_connection(ConnectionView::Failed);
            state.set_diagnostic_available(true);
        });
        assert!(
            has_label(&read_only, "Start capture"),
            "a read-only session offers the run and reports its typed cause"
        );
    }

    #[test]
    fn the_demo_marker_is_drawn_only_for_the_demo_responder() {
        element_platform();
        // Both windows show the same identified model; only the virtual demo responder makes the page say its
        // readings are simulated, so the marker is bound to the responder, not to the page.
        let demo = element_window(true, |state| {
            state.set_page(Page::Diagnostics);
            state.set_connection(ConnectionView::Connected);
            state.set_device_name("Liberty 4 Pro".into());
            state.set_device_code("A3954".into());
            state.set_diagnostic_demo(true);
        });
        assert!(
            has_label(&demo, "Simulated device data"),
            "the virtual demo responder's readings are marked as simulated"
        );
        let saved = element_window(true, |state| {
            state.set_page(Page::Diagnostics);
            state.set_connection(ConnectionView::Connected);
            state.set_device_name("Liberty 4 Pro · test".into());
            state.set_device_code("A3954".into());
            state.set_diagnostic_demo(false);
        });
        assert!(
            !has_label(&saved, "Simulated device data"),
            "a saved record is not claimed as simulated"
        );
    }

    #[test]
    fn the_demo_device_is_named_as_simulated_on_the_diagnostics_page() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);
        window
            .global::<Actions>()
            .invoke_navigate(Page::Diagnostics);
        assert!(
            window.global::<AppState>().get_diagnostic_demo(),
            "the virtual Liberty 4 Pro's readings are marked as simulated"
        );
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
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener.clone(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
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
                .map(|preset| preset.target.name.to_string())
                .collect();
            assert_eq!(vec![PRESET.to_string()], presets);
        }
        window
            .global::<Actions>()
            .invoke_apply_stored_quick_preset(PRESET.into());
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
        window
            .global::<Actions>()
            .invoke_apply_equalizer_profile(PROFILE.into());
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
        window
            .global::<Actions>()
            .invoke_set_live_equalizer(0, gain);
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
                    .target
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
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let seams = TestSeams::default();
        let events = start_for_test_with(
            &window,
            opener.clone(),
            seams.setup(
                TrayBinding::presence(true, true, true),
                test_config(),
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

    /// The tray panel view of the running backend. `with_backend` is a callback runner that returns no value; tests
    /// that inspect the published view read the same thread-local backend directly.
    fn tray_panel_view() -> TrayPanelView {
        BACKEND.with(|cell| {
            cell.borrow()
                .as_ref()
                .expect("the pilot backend runs")
                .tray_panel_view()
        })
    }

    /// The connection generation of the running backend's shown snapshot.
    fn tray_generation() -> u64 {
        BACKEND.with(|cell| {
            cell.borrow()
                .as_ref()
                .expect("the pilot backend runs")
                .generation
        })
    }

    /// The tray panel's apply-stored-quick-preset handler on the running backend.
    fn tray_apply_stored_quick_preset(key: &str) -> bool {
        let mut applied = false;
        with_backend(|backend| applied = backend.tray_apply_stored_quick_preset(key));
        applied
    }

    /// The tray panel's apply-stored-quick-preset handler for a request admitted from an earlier view.
    fn tray_apply_stored_quick_preset_request(
        request: &crate::app::tray::TrayPanelRequest,
    ) -> bool {
        let mut applied = false;
        with_backend(|backend| applied = backend.tray_apply_stored_quick_preset_request(request));
        applied
    }

    #[test]
    fn the_pilot_tray_panel_publishes_the_confirmed_snapshot_without_a_new_connection() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);

        let panel = tray_panel_view();
        let state = a3954_state();
        assert_eq!(TrayPanelConnection::Ready, panel.connection);
        assert_eq!("Liberty 4 Pro", panel.device_name);
        assert_eq!(
            crate::view::model_art(storage_model(ModelDriver::A3954).expect("the storage model")),
            panel.art
        );
        assert_eq!(
            vec![
                TrayPanelBattery {
                    slot: TrayBatterySlot::Left,
                    percent: Some(96),
                },
                TrayPanelBattery {
                    slot: TrayBatterySlot::Right,
                    percent: Some(98),
                },
                TrayPanelBattery {
                    slot: TrayBatterySlot::Case,
                    percent: Some(100),
                },
            ],
            panel.batteries
        );
        let current = state.sound_mode.expect("the fixture reports a mode").code();
        assert_eq!(
            Some(current),
            panel
                .mode_index
                .map(|index| panel.modes[index].key.as_str())
        );
        assert!(panel.modes.len() >= 3);
        assert!(panel.modes.iter().all(|mode| mode.enabled));
        assert!(
            panel.presets.is_empty(),
            "the empty test library offers no presets"
        );
        assert!(panel.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
        assert!(!panel.accepts(&TrayPanelAction::ApplyStoredQuickPreset("Work".into())));
        assert_eq!(1, opener.opens(), "reading the view opened no connection");
        super::stop();
    }

    #[test]
    fn the_pilot_tray_panel_keeps_confirmed_data_stale_and_closes_writes_after_loss() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let before = tray_panel_view();
        let confirmed = a3954_state();
        let generation = tray_generation();
        let epoch = current_epoch();

        let recovering = SessionView {
            revision: 5,
            generation: generation + 1,
            connection: ConnectionState::Reconnecting {
                last_confirmed: confirmed,
                reason: SessionError::Closed,
            },
            last_confirmed: Some(confirmed),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(recovering),
            });
        });
        let stale = tray_panel_view();
        assert_eq!(TrayPanelConnection::Recovering, stale.connection);
        assert_eq!(before.batteries, stale.batteries);
        assert_eq!(before.mode_index, stale.mode_index);
        assert!(stale.modes.iter().all(|mode| !mode.enabled));
        assert!(!stale.accepts(&TrayPanelAction::ChooseMode("Normal".into())));

        let closed = SessionView {
            revision: 6,
            generation: generation + 2,
            connection: ConnectionState::Closed,
            last_confirmed: Some(confirmed),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(closed),
            });
        });
        let disconnected = tray_panel_view();
        assert_eq!(TrayPanelConnection::Disconnected, disconnected.connection);
        assert_eq!(before.batteries, disconnected.batteries);
        assert!(disconnected.can_connect);
        assert!(disconnected.accepts(&TrayPanelAction::Connect));
        assert!(disconnected.modes.iter().all(|mode| !mode.enabled));
        assert!(
            !disconnected.accepts(&TrayPanelAction::ChooseMode("Normal".into())),
            "a disconnected link admits no write"
        );

        let failed = SessionView {
            revision: 7,
            generation: generation + 3,
            connection: ConnectionState::Failed(SessionError::Closed),
            last_confirmed: Some(confirmed),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(failed),
            });
        });
        let view = tray_panel_view();
        assert_eq!(TrayPanelConnection::Failed, view.connection);
        assert!(view.can_retry);
        assert!(view.accepts(&TrayPanelAction::Retry));
        assert!(!view.accepts(&TrayPanelAction::Connect));
        assert_eq!(before.batteries, view.batteries);
        assert!(!view.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
        assert_eq!(1, opener.opens());
        super::stop();
    }

    #[test]
    fn the_pilot_tray_panel_is_updated_while_the_main_window_is_hidden_without_a_second_session() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let seams = TestSeams::default();
        let events = start_for_test_with(
            &window,
            opener.clone(),
            seams.setup(
                TrayBinding::presence(true, true, true),
                test_config(),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let visible = tray_panel_view();
        assert_eq!(TrayPanelConnection::Ready, visible.connection);

        with_backend(Backend::close_requested);
        assert_eq!(0, seams.end_requests(), "a hosted tray keeps the app");
        assert_eq!(1, opener.opens());
        let hidden = tray_panel_view();
        assert_eq!(
            visible, hidden,
            "hiding the window keeps the confirmed tray view"
        );

        let epoch = current_epoch();
        let mut refreshed = a3954_state();
        refreshed.battery.left = Some(42);
        let generation = tray_generation() + 1;
        let refreshed_view = SessionView {
            revision: 9,
            generation,
            connection: ConnectionState::Ready(refreshed),
            last_confirmed: Some(refreshed),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(refreshed_view),
            });
        });
        let updated = tray_panel_view();
        assert_eq!(Some(42), updated.batteries[0].percent);
        assert_eq!(TrayPanelConnection::Ready, updated.connection);
        assert_eq!(
            1,
            opener.opens(),
            "an update while hidden opens no second session"
        );

        with_backend(Backend::show_window);
        assert_eq!(1, seams.presentations());
        assert_eq!(updated, tray_panel_view());
        assert_eq!(0, seams.end_requests());
        super::stop();
    }

    #[test]
    fn switching_between_two_records_of_one_model_clears_the_tray_view_and_rejects_the_old_epoch() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let first = tray_panel_view();
        assert_eq!(TrayPanelConnection::Ready, first.connection);
        let request = first
            .admit(TrayPanelAction::ChooseMode("Normal".into()))
            .expect("the ready view admits the mode");
        let previous_epoch = current_epoch();

        // The saved record has the same model code as the virtual Liberty 4 Pro already shown.
        window.global::<Actions>().invoke_connect("1".into());
        let switching = tray_panel_view();
        assert_eq!(TrayPanelConnection::Connecting, switching.connection);
        assert!(switching.batteries.is_empty());
        assert!(switching.modes.is_empty());
        assert_eq!(None, switching.mode_index);
        assert_ne!(first.stamp, switching.stamp);
        assert!(
            !switching.still_admits(&request),
            "the action belongs to the previous record of the same model"
        );

        wait(
            &window,
            &events,
            "the second record of the same model",
            |window| {
                window.global::<AppState>().get_connection() == ConnectionView::Connected
                    && card(window, 1).current
            },
        );
        let second = tray_panel_view();
        assert_eq!(TrayPanelConnection::Ready, second.connection);
        assert_eq!("Liberty 4 Pro", second.device_name);
        let debug = format!("{second:?}");
        assert!(
            !debug.contains("saved"),
            "the record's label is not the safe model name"
        );
        assert!(
            !debug.contains("00:00"),
            "no address in the view or its Debug"
        );
        assert_eq!(2, opener.opens(), "one open per record");

        // A late snapshot of the previous attempt, even with the same model code, cannot change the shown record.
        let mut late = a3954_state();
        late.battery.left = Some(42);
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch: previous_epoch,
                view: Arc::new(SessionView {
                    revision: 99,
                    generation: 1,
                    connection: ConnectionState::Ready(late),
                    last_confirmed: Some(late),
                    peers: None,
                    peer_read_requires_reconnect: false,
                }),
            });
        });
        assert_eq!(second, tray_panel_view());
        super::stop();
    }

    #[test]
    fn a_stale_pilot_connection_generation_is_ignored_by_the_tray_view() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);
        let epoch = current_epoch();
        let generation = tray_generation();

        let mut fresh = a3954_state();
        fresh.battery.left = Some(42);
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(SessionView {
                    revision: 5,
                    generation: generation + 1,
                    connection: ConnectionState::Ready(fresh),
                    last_confirmed: Some(fresh),
                    peers: None,
                    peer_read_requires_reconnect: false,
                }),
            });
        });
        assert_eq!(Some(42), tray_panel_view().batteries[0].percent);

        let mut old = a3954_state();
        old.battery.left = Some(55);
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(SessionView {
                    revision: 6,
                    generation,
                    connection: ConnectionState::Ready(old),
                    last_confirmed: Some(old),
                    peers: None,
                    peer_read_requires_reconnect: false,
                }),
            });
        });
        let after = tray_panel_view();
        assert_eq!(
            Some(42),
            after.batteries[0].percent,
            "the older connection generation cannot repopulate the tray"
        );
        super::stop();
    }

    #[test]
    fn the_pilot_tray_presets_share_the_applied_and_matching_states_and_clear_on_loss() {
        use crate::pilot::migration::fixture::PRESET;

        let (_directory, window, events, opener) = migrated_window();
        let initial = tray_panel_view();
        let preset = initial
            .presets
            .iter()
            .find(|preset| preset.name == PRESET)
            .expect("the migrated preset is offered by the tray");
        assert!(preset.enabled);
        assert_ne!(TrayPresetState::AppliedLast, preset.state);
        assert_eq!(1, opener.opens());

        window
            .global::<Actions>()
            .invoke_apply_stored_quick_preset(PRESET.into());
        wait(&window, &events, "the tray preset applied", |_window| {
            tray_panel_view()
                .presets
                .iter()
                .any(|preset| preset.name == PRESET && preset.state == TrayPresetState::AppliedLast)
        });
        assert_eq!(
            1,
            opener.opens(),
            "applying a preset opens no second session"
        );

        let confirmed = BACKEND.with(|cell| {
            cell.borrow()
                .as_ref()
                .expect("the pilot backend runs")
                .devices
                .confirmed
                .expect("a confirmed state after the preset")
        });
        let generation = tray_generation();
        let epoch = current_epoch();
        let recovering = SessionView {
            revision: 9,
            generation: generation + 1,
            connection: ConnectionState::Reconnecting {
                last_confirmed: confirmed,
                reason: SessionError::Closed,
            },
            last_confirmed: Some(confirmed),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(recovering),
            });
        });
        let stale = tray_panel_view();
        let stale_preset = stale
            .presets
            .iter()
            .find(|preset| preset.name == PRESET)
            .expect("the saved preset stays listed");
        assert_eq!(
            TrayPresetState::MatchesCurrent,
            stale_preset.state,
            "the applied mark clears with the lost connection while the matching mark stays"
        );
        assert_status_case(&window, PRESET, "retired");
        assert!(
            !stale_preset.enabled,
            "a recovering link offers no preset write"
        );
        assert!(!stale.accepts(&TrayPanelAction::ApplyStoredQuickPreset(PRESET.to_owned())));

        let ready_again = SessionView {
            revision: 10,
            generation: generation + 2,
            connection: ConnectionState::Ready(confirmed),
            last_confirmed: Some(confirmed),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(ready_again),
            });
        });
        let restored = tray_panel_view();
        assert!(
            restored.presets.iter().any(|preset| {
                preset.name == PRESET
                    && preset.state == TrayPresetState::MatchesCurrent
                    && preset.enabled
            }),
            "a new connection restores availability and matching, not the last application"
        );
        assert!(
            preset_marks(&window)
                .iter()
                .any(|(name, mark)| name == PRESET && *mark == 1),
            "the main page must agree with the tray after reconnect"
        );
        assert_eq!(1, opener.opens());
        super::stop();
    }

    #[test]
    fn a_rejected_model_mismatch_leaves_the_pilot_tray_without_a_target() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        opener.answer_as(2, ModelDriver::A3954);
        let events = start_for_test(&window, opener);
        wait_for_connected(&window, &events);
        window.global::<Actions>().invoke_connect("2".into());
        wait(&window, &events, "the blocked saved record", |window| {
            card(window, 2).unavailable == DeviceUnavailable::ProfileMismatch
        });
        assert_eq!(
            ConnectionView::Failed,
            window.global::<AppState>().get_connection()
        );
        let view = tray_panel_view();
        assert_eq!(TrayPanelConnection::NoDevice, view.connection);
        assert_eq!("", view.device_name);
        assert!(view.art.is_none());
        assert!(view.batteries.is_empty());
        assert!(view.modes.is_empty());
        assert!(view.presets.is_empty());
        assert!(!view.can_connect);
        assert!(!view.can_retry);
        assert!(!view.accepts(&TrayPanelAction::Retry));
        super::stop();
    }

    #[test]
    fn a_connecting_view_with_a_retained_snapshot_shows_no_old_batteries_modes_or_presets() {
        use crate::pilot::migration::fixture::PRESET;

        let (_directory, _window, _events, opener) = migrated_window();
        assert!(
            !tray_panel_view().presets.is_empty(),
            "the migrated preset is offered while the device is ready"
        );
        let confirmed = BACKEND.with(|cell| {
            cell.borrow()
                .as_ref()
                .expect("the pilot backend runs")
                .devices
                .confirmed
                .expect("a confirmed state before the reconnect")
        });
        let generation = tray_generation();
        let epoch = current_epoch();
        let connecting = SessionView {
            revision: 11,
            generation: generation + 1,
            connection: ConnectionState::Connecting,
            last_confirmed: Some(confirmed),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(connecting),
            });
        });
        let view = tray_panel_view();
        assert_eq!(TrayPanelConnection::Connecting, view.connection);
        assert_eq!("Liberty 4 Pro", view.device_name);
        assert!(view.batteries.is_empty());
        assert!(view.modes.is_empty());
        assert!(view.presets.is_empty());
        assert_eq!(None, view.mode_index);
        assert!(!view.accepts(&TrayPanelAction::ApplyStoredQuickPreset(PRESET.to_owned())));
        assert_eq!(1, opener.opens());
        super::stop();
    }

    #[test]
    fn the_pilot_tray_enables_presets_only_when_the_preset_writes_something() {
        use openscl4_profiles::{
            PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, QuickPreset as StoredPreset,
            QuickPresetField as StoredField,
        };

        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let store = ProfileStore::new(directory.path().join("profiles.json"));
        let field = |setting_id: &str, value: PresetValue| StoredField {
            setting_id: setting_id.to_owned(),
            value,
            is_enabled: true,
        };
        let preset = |name: &str, fields: Vec<StoredField>| StoredPreset {
            key: ProfileKey {
                model: "A3954".to_owned(),
                name: name.to_owned(),
            },
            fields,
        };
        store
            .replace(&ProfileSnapshot {
                equalizer_profiles: Vec::new(),
                quick_presets: vec![
                    preset(
                        "ActionOnly",
                        vec![field("resetButtonsToDefault", PresetValue::Bool(true))],
                    ),
                    preset("Empty", vec![]),
                    preset(
                        "Disabled",
                        vec![StoredField {
                            is_enabled: false,
                            ..field("ambientSoundMode", PresetValue::String("Normal".into()))
                        }],
                    ),
                    preset(
                        "Duplicate",
                        vec![
                            field("ambientSoundMode", PresetValue::String("Normal".to_owned())),
                            field(
                                "ambientSoundMode",
                                PresetValue::String("NoiseCanceling".to_owned()),
                            ),
                        ],
                    ),
                ],
            })
            .expect("the test profile store writes");
        let library = crate::pilot::profiles::Store::open(store);
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener,
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
                library,
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let view = tray_panel_view();
        let action_only = view
            .presets
            .iter()
            .find(|preset| preset.name == "ActionOnly")
            .expect("the action-only preset is listed");
        assert!(
            !action_only.enabled,
            "a preset with no field the modular path writes offers no tray action"
        );
        assert_status_case(&window, "Empty", "empty");
        assert_status_case(&window, "Disabled", "disabledOnly");
        assert_status_case(&window, "ActionOnly", "actionOnly");
        let duplicate = view
            .presets
            .iter()
            .find(|preset| preset.name == "Duplicate")
            .expect("the duplicate preset is listed");
        assert!(
            duplicate.enabled,
            "a duplicate enabled field still leaves one written field"
        );
        super::stop();
    }

    /// One frame the recording transport sent.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct SentFrame {
        command: [u8; 2],
        body: Vec<u8>,
    }

    /// The shared record of the recording opener's links, outbound frames and disconnect switches.
    #[derive(Default)]
    struct RecordingLedger {
        opens: AtomicUsize,
        frames: Mutex<Vec<SentFrame>>,
        /// Override selected bytes in each complete virtual state reply, including the read-back.
        state_bytes: Mutex<std::collections::BTreeMap<usize, u8>>,
        links: Mutex<Vec<tokio::sync::watch::Sender<bool>>>,
        drop_after_next_mode_write: AtomicBool,
        /// Drops the next sound-mode write before it reaches the device, so no acknowledgement or read-back of
        /// the requested mode can arrive while the link stays up.
        swallow_next_mode_write: AtomicBool,
        swallow_next_curve: AtomicBool,
        reorder_sources: AtomicBool,
        /// Holds the next inbound chunk after a mode write until the test releases its gate, so a command's
        /// completion can be ordered explicitly against another command and its snapshots.
        arm_next_mode_reply: AtomicBool,
        gate_next_mode_reply: AtomicBool,
        mode_reply_gate: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    }

    impl RecordingLedger {
        fn override_state_byte(&self, offset: usize, value: u8) {
            self.state_bytes
                .lock()
                .expect("the state override is not poisoned")
                .insert(offset, value);
        }

        fn button_frames(&self) -> Vec<SentFrame> {
            self.frames()
                .into_iter()
                .filter(|frame| {
                    matches!(
                        frame.command,
                        BUTTON_CONFIGURATION_COMMAND | BUTTON_ENABLED_COMMAND
                    )
                })
                .collect()
        }

        fn frames(&self) -> Vec<SentFrame> {
            self.frames
                .lock()
                .expect("the recording is not poisoned")
                .clone()
        }

        fn mode_frames(&self) -> Vec<SentFrame> {
            self.frames()
                .into_iter()
                .filter(|frame| frame.command == SOUND_MODE_COMMAND)
                .collect()
        }

        fn equalizer_frames(&self) -> usize {
            self.frames()
                .iter()
                .filter(|frame| frame.command == EQUALIZER_COMMAND)
                .count()
        }

        fn links_opened(&self) -> usize {
            self.links.lock().expect("the links are not poisoned").len()
        }

        fn hold_next_mode_reply(&self) -> tokio::sync::oneshot::Sender<()> {
            let (release, held) = tokio::sync::oneshot::channel();
            *self
                .mode_reply_gate
                .lock()
                .expect("the reply gate is not poisoned") = Some(held);
            self.arm_next_mode_reply.store(true, SeqCst);
            release
        }

        /// Holds the next inbound reply of the idle session, so a test can observe the pending state
        /// deterministically before releasing the device's answer.
        fn hold_next_reply(&self) -> tokio::sync::oneshot::Sender<()> {
            let (release, held) = tokio::sync::oneshot::channel();
            *self
                .mode_reply_gate
                .lock()
                .expect("the reply gate is not poisoned") = Some(held);
            self.gate_next_mode_reply.store(true, SeqCst);
            release
        }
    }

    /// The opener of the frame-recording tests: the same virtual responders, behind a link that records every
    /// outbound frame and can be dropped on demand.
    ///
    /// `opens` counts the opener calls, so a test can tell a write that reused the one session from a new
    /// connection, and `handles` exposes the one `SessionHandle` of the shown record for a test that prepares a
    /// confirmed value (the A3062 equalizer curve) through the public session boundary.
    struct RecordingOpener {
        ledger: Arc<RecordingLedger>,
        handles: Arc<Mutex<Vec<SessionHandle>>>,
    }

    impl RecordingOpener {
        fn new() -> Self {
            Self {
                ledger: Arc::default(),
                handles: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn ledger(&self) -> Arc<RecordingLedger> {
            Arc::clone(&self.ledger)
        }

        fn opens(&self) -> usize {
            self.ledger.opens.load(SeqCst)
        }

        fn handles(&self) -> Vec<SessionHandle> {
            self.handles
                .lock()
                .expect("the handles are not poisoned")
                .clone()
        }
    }

    impl SessionOpener for RecordingOpener {
        fn open(&self, entry: &DeviceEntry) -> lifecycle::OpenFuture {
            self.ledger.opens.fetch_add(1, SeqCst);
            let model = entry.model;
            let mac = entry
                .saved_mac()
                .unwrap_or_else(|| RedactedMac::from_octets([0; 6]));
            let ledger = Arc::clone(&self.ledger);
            let handles = Arc::clone(&self.handles);
            Box::pin(async move {
                let handle = SessionRunner::start_with_policy(
                    RecordingProvider { model, ledger },
                    ConnectTarget { mac, service: None },
                    ReconnectPolicy::Internal,
                );
                handles
                    .lock()
                    .expect("the handles are not poisoned")
                    .push(handle.clone());
                Ok(handle)
            })
        }
    }

    struct RecordingProvider {
        model: ModelDriver,
        ledger: Arc<RecordingLedger>,
    }

    #[async_trait]
    impl TransportProvider for RecordingProvider {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let inner: Box<dyn TransportProvider> = match self.model {
                ModelDriver::A3954
                    if target.mac
                        == RedactedMac::from_octets(
                            crate::test_window::identifiers::CONTROL_DEVICE_MAC,
                        ) =>
                {
                    Box::new(crate::test_window::identifiers::ControlIdentifiers {
                        one_earbud: false,
                    })
                }
                ModelDriver::A3954 => Box::new(VirtualSoundcoreDevice),
                ModelDriver::A3062 if self.ledger.reorder_sources.load(SeqCst) => {
                    Box::new(VirtualA3062::with_reordered_peers())
                }
                ModelDriver::A3062 => Box::new(VirtualA3062),
                ModelDriver::A3945 => Box::new(VirtualA3945),
                ModelDriver::A3949 => Box::new(VirtualA3949),
                ModelDriver::A3909 => Box::new(VirtualA3909),
                ModelDriver::A3936 => Box::new(VirtualA3936),
                _ => return Err(TransportError::DeviceNotFound),
            };
            let link = inner.connect(target).await?;
            Ok(Box::new(RecordingLink {
                inner: link,
                ledger: Arc::clone(&self.ledger),
            }))
        }
    }

    struct RecordingLink {
        inner: Box<dyn TransportLink>,
        ledger: Arc<RecordingLedger>,
    }

    impl TransportLink for RecordingLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let Self { inner, ledger } = *self;
            let (tx, rx) = inner.split();
            let (disconnected, observe) = tokio::sync::watch::channel(false);
            let rx_ledger = Arc::clone(&ledger);
            ledger
                .links
                .lock()
                .expect("the links are not poisoned")
                .push(disconnected.clone());
            (
                Box::new(RecordingTx {
                    inner: tx,
                    ledger,
                    disconnected,
                }),
                Box::new(RecordingRx {
                    inner: rx,
                    disconnected: observe,
                    ledger: rx_ledger,
                }),
            )
        }
    }

    struct RecordingTx {
        inner: Box<dyn LinkTx>,
        ledger: Arc<RecordingLedger>,
        disconnected: tokio::sync::watch::Sender<bool>,
    }

    #[async_trait]
    impl LinkTx for RecordingTx {
        async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
            if *self.disconnected.borrow() {
                return Err(TransportError::Disconnected);
            }
            let mut drop_after = false;
            let mut swallow = false;
            if let Some(frame) = recorded_frame(&data) {
                if frame.command == EQUALIZER_COMMAND {
                    swallow = self.ledger.swallow_next_curve.swap(false, SeqCst);
                }
                if frame.command == SOUND_MODE_COMMAND {
                    if self.ledger.arm_next_mode_reply.swap(false, SeqCst) {
                        self.ledger.gate_next_mode_reply.store(true, SeqCst);
                    }
                    if self.ledger.drop_after_next_mode_write.swap(false, SeqCst) {
                        drop_after = true;
                    }
                    if self.ledger.swallow_next_mode_write.swap(false, SeqCst) {
                        swallow = true;
                    }
                }
                self.ledger
                    .frames
                    .lock()
                    .expect("the recording is not poisoned")
                    .push(frame);
            }
            if swallow {
                // The frame never reaches the device: no acknowledgement or mode report can arrive.
                return Ok(());
            }
            if drop_after {
                // The command reaches the device, but the link is gone before its reply can be read: the write's
                // confirmation is lost and the session has to recover.
                self.disconnected.send_replace(true);
            }
            self.inner.send(data).await
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }

    struct RecordingRx {
        inner: Box<dyn LinkRx>,
        disconnected: tokio::sync::watch::Receiver<bool>,
        ledger: Arc<RecordingLedger>,
    }

    #[async_trait]
    impl LinkRx for RecordingRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            let data = tokio::select! {
                biased;
                _ = self.disconnected.wait_for(|disconnected| *disconnected) => {
                    Err(TransportError::Disconnected)
                }
                data = self.inner.recv() => data,
            };
            if data.is_ok() && self.ledger.gate_next_mode_reply.swap(false, SeqCst) {
                let gate = self
                    .ledger
                    .mode_reply_gate
                    .lock()
                    .expect("the reply gate is not poisoned")
                    .take();
                if let Some(gate) = gate {
                    let _ = gate.await;
                }
            }
            let data = data?;
            let overrides = self
                .ledger
                .state_bytes
                .lock()
                .expect("the state override is not poisoned");
            if !overrides.is_empty()
                && let Some(mut state) = recorded_frame(&data)
                && state.command == STATE_COMMAND
            {
                for (&offset, &value) in overrides.iter() {
                    state.body[offset] = value;
                }
                return Ok(encode_frame(
                    openscl4_protocol::Direction::Inbound,
                    STATE_COMMAND,
                    &state.body,
                )
                .expect("changing state bytes keeps the virtual frame encodable"));
            }
            Ok(data)
        }
    }

    /// The command and body of one complete frame the recording transport saw.
    fn recorded_frame(data: &[u8]) -> Option<SentFrame> {
        let mut decoder = FrameDecoder::default();
        decoder.push(data);
        decoder.next_frame().ok().flatten().map(|frame| SentFrame {
            command: frame.command,
            body: frame.body.to_vec(),
        })
    }

    /// Runs one request admitted from the tray panel view through the same backend entry point W7 calls.
    fn execute_tray_request(request: TrayPanelRequest) -> bool {
        BACKEND.with(|cell| {
            cell.borrow_mut()
                .as_mut()
                .expect("the pilot backend runs")
                .tray_choose_mode(request)
        })
    }

    /// Admits the stable mode key from the current tray panel view and runs it through the backend.
    fn choose_tray_mode(key: &str) -> bool {
        let view = tray_panel_view();
        let Some(request) = view.admit(TrayPanelAction::ChooseMode(key.to_owned())) else {
            return false;
        };
        execute_tray_request(request)
    }

    /// Runs the backend's Retry for the failed tray mode selection.
    fn retry_tray_mode() -> bool {
        BACKEND.with(|cell| {
            cell.borrow_mut()
                .as_mut()
                .expect("the pilot backend runs")
                .tray_retry()
        })
    }

    #[test]
    fn the_pilot_tray_mode_choice_confirms_the_stable_key_from_a_fresh_snapshot_and_one_session() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let ledger = opener.ledger();
        assert_eq!(1, opener.opens());
        assert_eq!(
            1,
            ledger.links_opened(),
            "the confirmed session owns one transport link"
        );

        let initial = tray_panel_view();
        assert_eq!(TrayPanelConnection::Ready, initial.connection);
        let initial_index = initial.mode_index.expect("the fixture confirms a mode");
        assert_eq!("NoiseCanceling", initial.modes[initial_index].key);
        assert!(
            ledger.mode_frames().is_empty(),
            "no sound-mode write at startup"
        );
        assert_eq!(None, initial.pending_mode);
        assert_eq!(TrayPanelNotice::None, initial.notice);

        // The confirmed mode is already the requested one: accepted as a no-op with no frame.
        assert!(choose_tray_mode("NoiseCanceling"));
        assert!(ledger.mode_frames().is_empty());
        assert_eq!(None, tray_panel_view().pending_mode);

        // NoiseCanceling -> Normal: the requested key is pending, the confirmed mode is still NoiseCanceling, and the
        // outbound frame is the positioned sound-mode write with the mode's remembered strength.
        let request = initial
            .admit(TrayPanelAction::ChooseMode("Normal".into()))
            .expect("the ready view offers the mode");
        let release = ledger.hold_next_mode_reply();
        assert!(execute_tray_request(request));
        let pending = tray_panel_view();
        assert_eq!(Some("Normal".into()), pending.pending_mode);
        assert_eq!(initial.mode_index, pending.mode_index);
        assert_eq!(TrayPanelNotice::None, pending.notice);
        assert!(pending.busy());
        assert_eq!(1, opener.opens(), "the write reuses the one session");
        release
            .send(())
            .expect("the held Normal reply is released for the confirmation");

        // The confirmed snapshot changes the view and the asynchronous mode result delivers the tray refresh
        // event: both reach the W7-level per-event handler without any polling.
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut refreshed = false;
        loop {
            let event = events
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .expect("the confirmed Normal mode and its tray refresh arrive");
            if matches!(&event, Event::TrayModeFinished { .. }) {
                refreshed = true;
            }
            dispatch(event);
            let view = tray_panel_view();
            if refreshed
                && view.pending_mode.is_none()
                && view
                    .mode_index
                    .is_some_and(|index| view.modes[index].key == "Normal")
            {
                break;
            }
        }
        assert!(
            refreshed,
            "the async mode result delivers the tray refresh event"
        );
        let frames = ledger.mode_frames();
        assert_eq!(
            1,
            frames.len(),
            "one positioned sound-mode write reached the device"
        );
        assert_eq!(SOUND_MODE_COMMAND, frames[0].command);
        assert_eq!(
            vec![0x02, 0x06, 0x00, 0x01],
            frames[0].body,
            "the measured state's wind-suppression flag (1) is preserved beside the requested Normal mode"
        );
        let normal = tray_panel_view();
        assert_eq!(TrayPanelNotice::None, normal.notice);
        assert!(!normal.busy());
        assert_eq!(
            6,
            window.global::<AppState>().get_scale_position(),
            "the fresh state confirms the position the request selected"
        );
        assert_eq!(1, opener.opens());

        // Normal -> back to the mode the transition started from. The confirmed NoiseCanceling strength (5 at
        // position 11) was remembered from the initial Ready snapshot, so the return restores position 11.
        let release = ledger.hold_next_mode_reply();
        assert!(choose_tray_mode("NoiseCanceling"));
        let pending = tray_panel_view();
        assert_eq!(Some("NoiseCanceling".into()), pending.pending_mode);
        assert_eq!(
            "Normal",
            pending.modes[pending.mode_index.expect("a confirmed mode")].key
        );
        release
            .send(())
            .expect("the held NoiseCanceling reply is released for the confirmation");
        wait(&window, &events, "the restored NoiseCanceling mode", |_| {
            let view = tray_panel_view();
            view.pending_mode.is_none()
                && view
                    .mode_index
                    .is_some_and(|index| view.modes[index].key == "NoiseCanceling")
        });
        let frames = ledger.mode_frames();
        assert_eq!(2, frames.len(), "the return write reached the device");
        assert_eq!(
            vec![0x00, 0x0b, 0x00, 0x01],
            frames[1].body,
            "NoiseCanceling returns at the confirmed position 11 (strength 5), not a default"
        );
        assert_eq!(11, window.global::<AppState>().get_scale_position());
        assert_eq!(1, opener.opens(), "both writes stayed in the one session");
        assert_eq!(
            1,
            ledger.links_opened(),
            "the mode writes opened no second link or subscription"
        );
        super::stop();
    }

    #[test]
    fn the_pilot_tray_mode_cycle_remembers_a_strength_confirmed_from_the_main_window() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let ledger = opener.ledger();

        // The main window's scale confirms NoiseCanceling at position 9 (strength 3).
        window.global::<Actions>().invoke_set_scale(9);
        wait(&window, &events, "the confirmed position 9", |window| {
            window.global::<AppState>().get_scale_position() == 9
        });
        assert_eq!(TrayPanelConnection::Ready, tray_panel_view().connection);

        // The panel's Normal, then NoiseCanceling again: the confirmed strength 3 is restored at position 9.
        assert!(choose_tray_mode("Normal"));
        wait(&window, &events, "the confirmed Normal mode", |_| {
            let view = tray_panel_view();
            view.pending_mode.is_none()
                && view
                    .mode_index
                    .is_some_and(|index| view.modes[index].key == "Normal")
        });
        assert!(choose_tray_mode("NoiseCanceling"));
        wait(&window, &events, "the restored NoiseCanceling mode", |_| {
            let view = tray_panel_view();
            view.pending_mode.is_none()
                && view
                    .mode_index
                    .is_some_and(|index| view.modes[index].key == "NoiseCanceling")
        });
        let frames = ledger.mode_frames();
        assert_eq!(3, frames.len());
        assert_eq!(
            vec![0x00, 0x09, 0x00, 0x01],
            frames[0].body,
            "the main window's scale write confirms strength 3"
        );
        assert_eq!(vec![0x02, 0x06, 0x00, 0x01], frames[1].body);
        assert_eq!(
            vec![0x00, 0x09, 0x00, 0x01],
            frames[2].body,
            "the panel's return to NoiseCanceling restores the confirmed position 9"
        );
        assert_eq!(9, window.global::<AppState>().get_scale_position());
        assert_eq!(1, opener.opens());
        super::stop();
    }

    #[test]
    fn the_pilot_tray_mode_choice_on_a3062_keeps_the_confirmed_equalizer_and_uses_the_ambient_write()
     {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        window
            .global::<Actions>()
            .invoke_connect("2".to_string().into());
        wait(&window, &events, "the Space One Pro record", |window| {
            let app = window.global::<AppState>();
            app.get_connection() == ConnectionView::Connected
                && app.get_device_code().as_str() == "A3062"
        });
        let ledger = opener.ledger();
        let handle = opener.handles().last().cloned().expect("the A3062 session");
        assert_eq!(2, opener.opens());

        const CUSTOM: EqualizerSetting = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [30, -30, 60, 0, -60, 20, 0, -20, 0, -120],
        };
        let runtime = build_runtime().expect("the test runtime starts");
        let applied = runtime.block_on(async {
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(CUSTOM),
                    ..Default::default()
                }))
                .expect("queue the equalizer preset")
                .wait()
                .await
                .expect("confirm the equalizer preset")
        });
        let CommandOutcome::Applied(state) = applied else {
            panic!("expected a confirmed equalizer state");
        };
        assert_eq!(Some(CUSTOM), state.equalizer);
        let equalizer_frames = ledger.equalizer_frames();

        let before = tray_panel_view();
        let normal_index = before.mode_index.expect("the fixture confirms a mode");
        assert_eq!("Normal", before.modes[normal_index].key);
        let noise_index = before
            .modes
            .iter()
            .position(|mode| mode.key == "NoiseCanceling")
            .expect("the A3062 offers noise canceling");
        let release = ledger.hold_next_mode_reply();
        assert!(choose_tray_mode("NoiseCanceling"));
        let pending = tray_panel_view();
        assert_eq!(Some("NoiseCanceling".into()), pending.pending_mode);
        assert_eq!(Some(normal_index), pending.mode_index);
        assert_eq!(
            equalizer_frames,
            ledger.equalizer_frames(),
            "the ambient-mode selection writes no equalizer frame"
        );
        release
            .send(())
            .expect("the held ambient-mode reply is released for the confirmation");
        wait(
            &window,
            &events,
            "the confirmed A3062 NoiseCanceling mode",
            |_| {
                let view = tray_panel_view();
                view.connection == TrayPanelConnection::Ready
                    && view.pending_mode.is_none()
                    && view.mode_index == Some(noise_index)
            },
        );
        let confirmed = handle
            .subscribe()
            .borrow()
            .last_confirmed
            .expect("the A3062 confirms its state");
        assert_eq!(
            Some(CUSTOM),
            confirmed.equalizer,
            "changing the ambient mode on the A3062 preserves the applied equalizer curve"
        );
        assert_eq!(
            Some(SoundMode::NoiseCanceling),
            confirmed.sound_mode,
            "the fresh state confirms the requested ambient mode"
        );
        let frames = ledger.mode_frames();
        assert_eq!(1, frames.len(), "one ambient-mode write reached the device");
        assert_eq!(SOUND_MODE_COMMAND, frames[0].command);
        assert_eq!(
            0x00, frames[0].body[0],
            "the ambient write encodes NoiseCanceling"
        );
        assert_eq!(6, frames[0].body.len(), "the A3062 ambient-mode body");
        assert_eq!(
            equalizer_frames,
            ledger.equalizer_frames(),
            "the mode change rewrote no equalizer value"
        );
        assert_eq!(
            2,
            opener.opens(),
            "the mode write stayed in the one A3062 session"
        );
        super::stop();
    }

    #[test]
    fn the_pilot_tray_refuses_a_mode_choice_on_a_model_without_sound_modes_and_sends_no_frame() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        window
            .global::<Actions>()
            .invoke_connect("3".to_string().into());
        wait(&window, &events, "the P20i record", |window| {
            let app = window.global::<AppState>();
            app.get_connection() == ConnectionView::Connected
                && app.get_device_code().as_str() == "A3949"
        });
        let view = tray_panel_view();
        assert_eq!(TrayPanelConnection::Ready, view.connection);
        assert!(view.modes.is_empty(), "the P20i offers no sound mode");
        assert_eq!(None, view.mode_index);
        assert!(!view.accepts(&TrayPanelAction::ChooseMode("NoiseCanceling".into())));
        assert!(
            view.admit(TrayPanelAction::ChooseMode("Normal".into()))
                .is_none()
        );
        let frames_before = opener.ledger().frames().len();
        let forged = TrayPanelRequest {
            action: TrayPanelAction::ChooseMode("NoiseCanceling".into()),
            stamp: view.stamp,
            preset_revision: 0,
        };
        assert!(!execute_tray_request(forged));
        assert_eq!(
            frames_before,
            opener.ledger().frames().len(),
            "an unavailable mode sends no frame"
        );
        assert!(opener.ledger().mode_frames().is_empty());
        let after = tray_panel_view();
        assert_eq!(None, after.pending_mode);
        assert_eq!(2, opener.opens());
        super::stop();
    }

    #[test]
    fn a_tray_mode_action_of_a_replaced_record_or_generation_is_rejected_before_any_frame() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let ledger = opener.ledger();
        let first = tray_panel_view();
        let request = first
            .admit(TrayPanelAction::ChooseMode("Normal".into()))
            .expect("the ready view admits the mode");

        // The other record is the same model: only the stamp separates their actions.
        window
            .global::<Actions>()
            .invoke_connect("1".to_string().into());
        let switching = tray_panel_view();
        assert_eq!(TrayPanelConnection::Connecting, switching.connection);
        assert_ne!(first.stamp, switching.stamp);
        assert!(!execute_tray_request(request.clone()));
        assert_eq!(None, tray_panel_view().pending_mode);
        assert!(
            ledger.mode_frames().is_empty(),
            "the action of the previous record sends no frame"
        );
        wait(&window, &events, "the second A3954 record", |window| {
            let app = window.global::<AppState>();
            app.get_connection() == ConnectionView::Connected && card(window, 1).current
        });
        assert_eq!(2, opener.opens());
        assert!(!execute_tray_request(request));
        assert!(ledger.mode_frames().is_empty());
        assert_eq!(None, tray_panel_view().pending_mode);

        // A new connection generation of the same record changes the stamp too: the request admitted before it
        // is stale even though the mode key is still offered.
        let ready = tray_panel_view();
        let admitted = ready
            .admit(TrayPanelAction::ChooseMode("Normal".into()))
            .expect("the resynchronized view admits the mode");
        let epoch = current_epoch();
        let generation = tray_generation();
        let confirmed = BACKEND.with(|cell| {
            cell.borrow()
                .as_ref()
                .expect("the pilot backend runs")
                .devices
                .confirmed
                .expect("a confirmed state")
        });
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(SessionView {
                    revision: 99,
                    generation: generation + 1,
                    connection: ConnectionState::Ready(confirmed),
                    last_confirmed: Some(confirmed),
                    peers: None,
                    peer_read_requires_reconnect: false,
                }),
            });
        });
        let newer = tray_panel_view();
        assert_ne!(ready.stamp, newer.stamp);
        assert!(!execute_tray_request(admitted));
        assert_eq!(None, newer.pending_mode);
        assert!(
            ledger.mode_frames().is_empty(),
            "the action of the previous generation sends no frame"
        );
        super::stop();
    }

    #[test]
    fn a_tray_mode_choice_refused_before_any_frame_clears_pending_and_shows_the_notice() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let ledger = opener.ledger();
        let request = tray_panel_view()
            .admit(TrayPanelAction::ChooseMode("Normal".into()))
            .expect("the ready view admits the mode");
        // The view still offers the mode, but the active session handle is gone: the dispatch is refused before
        // any frame.
        with_backend(|backend| backend.session.clear());
        assert!(!execute_tray_request(request));
        let refused = tray_panel_view();
        assert_eq!(None, refused.pending_mode);
        assert_eq!(TrayPanelNotice::ModeRejected, refused.notice);
        assert!(
            ledger.mode_frames().is_empty(),
            "a refusal before transmission sends no frame"
        );
        assert!(!refused.busy());
        assert!(refused.accepts(&TrayPanelAction::ChooseMode("NoiseCanceling".into())));
        assert!(refused.can_retry);
        assert!(refused.accepts(&TrayPanelAction::Retry));
        // Retrying with the handle still gone is refused before any frame again and keeps the failure notice.
        assert!(!retry_tray_mode());
        assert_eq!(None, tray_panel_view().pending_mode);
        assert_eq!(TrayPanelNotice::ModeRejected, tray_panel_view().notice);
        assert!(ledger.mode_frames().is_empty());
        super::stop();
    }

    #[test]
    fn a_foreign_failed_command_does_not_enable_the_tray_panels_mode_retry() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        with_backend(|backend| {
            let token = backend.banner.submit(
                backend.generation,
                RetryAction::Equalizer(EqualizerSetting {
                    preset_id: 0,
                    volume_adjustments: [0; 10],
                }),
            );
            backend
                .banner
                .fail(&window, token, banner::FailureTone::Refused);
        });
        assert_eq!(
            crate::messages::ERROR_SETTING_WRITE,
            window.global::<AppState>().get_error_message().key.as_str(),
            "the window's own banner shows the foreign failure and keeps its Retry"
        );
        let view = tray_panel_view();
        assert_eq!(TrayPanelNotice::None, view.notice);
        assert!(
            !view.can_retry,
            "another area's banner retry is not the tray panel's failed mode selection"
        );
        assert!(!view.accepts(&TrayPanelAction::Retry));
        assert!(!retry_tray_mode());
        assert_eq!(1, opener.opens());
        super::stop();
    }

    #[test]
    fn a_tray_mode_choice_works_while_the_main_window_is_hidden_without_a_second_session() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let seams = TestSeams::default();
        let events = start_for_test_with(
            &window,
            opener.clone(),
            seams.setup(
                TrayBinding::presence(true, true, true),
                test_config(),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        with_backend(Backend::close_requested);
        assert_eq!(0, seams.end_requests(), "a hosted tray keeps the app");
        assert_eq!(1, opener.opens());
        let hidden = tray_panel_view();
        assert_eq!(TrayPanelConnection::Ready, hidden.connection);

        assert!(choose_tray_mode("Normal"));
        wait(
            &window,
            &events,
            "the hidden window's confirmed mode",
            |_| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == "Normal")
            },
        );
        assert_eq!(
            1,
            opener.opens(),
            "a tray choice while the window is hidden uses the one session"
        );
        assert_eq!(0, seams.end_requests());
        assert_eq!(
            6,
            window.global::<AppState>().get_scale_position(),
            "the hidden window still receives the confirmed snapshot"
        );
        with_backend(Backend::show_window);
        assert_eq!(1, seams.presentations());
        assert_eq!(TrayPanelConnection::Ready, tray_panel_view().connection);
        super::stop();
    }

    #[test]
    fn a_mode_change_in_the_main_window_updates_the_pilot_tray_view() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        // The release scale's own write path (the A3954's 1-11 slider) confirms Normal at position 6; the fixture
        // starts in NoiseCanceling at position 11.
        window.global::<Actions>().invoke_set_scale(6);
        wait(&window, &events, "the confirmed scale position", |window| {
            window.global::<AppState>().get_scale_position() == 6
        });
        let scaled = tray_panel_view();
        assert_eq!(
            Some("Normal"),
            scaled
                .mode_index
                .map(|index| scaled.modes[index].key.as_str())
        );
        assert_eq!(None, scaled.pending_mode);

        // A tile of the A3062's own Sound modes page changes the same confirmed snapshot the tray view reads.
        window
            .global::<Actions>()
            .invoke_connect("2".to_string().into());
        wait(&window, &events, "the Space One Pro record", |window| {
            let app = window.global::<AppState>();
            app.get_connection() == ConnectionView::Connected
                && app.get_device_code().as_str() == "A3062"
        });
        let before = tray_panel_view();
        assert_eq!(
            Some("Normal"),
            before
                .mode_index
                .map(|index| before.modes[index].key.as_str())
        );
        let noise_index = before
            .modes
            .iter()
            .position(|mode| mode.key == "NoiseCanceling")
            .expect("the A3062 offers noise canceling");
        let noise_index = i32::try_from(noise_index).expect("the tile index fits");
        window
            .global::<Actions>()
            .invoke_set_sound_mode(noise_index);
        wait(
            &window,
            &events,
            "the main window's confirmed mode",
            |window| window.global::<AppState>().get_mode_index() == noise_index,
        );
        let after = tray_panel_view();
        assert_eq!(
            Some(noise_index),
            after.mode_index.map(|index| index as i32)
        );
        assert_eq!(
            None, after.pending_mode,
            "the main window's write is not a tray pending"
        );
        assert_eq!(TrayPanelNotice::None, after.notice);
        assert_eq!(2, opener.opens());
        super::stop();
    }

    #[test]
    fn set_sound_mode_clears_pending_on_lost_confirmation_and_never_replays_on_recovery() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let ledger = opener.ledger();
        let before = tray_panel_view();
        assert_eq!(
            Some("NoiseCanceling"),
            before
                .mode_index
                .map(|index| before.modes[index].key.as_str())
        );
        ledger.drop_after_next_mode_write.store(true, SeqCst);
        assert!(choose_tray_mode("Normal"));
        wait(
            &window,
            &events,
            "the recovering view after the dropped confirmation",
            |_| {
                let view = tray_panel_view();
                view.connection == TrayPanelConnection::Recovering
                    && view.pending_mode.is_none()
                    && view.notice == TrayPanelNotice::ModeUnconfirmed
            },
        );
        let recovering = tray_panel_view();
        assert_eq!(None, recovering.pending_mode);
        assert_eq!(TrayPanelNotice::ModeUnconfirmed, recovering.notice);
        assert_eq!(
            1,
            ledger.mode_frames().len(),
            "the write reached the device before the link dropped"
        );
        assert_eq!(
            Some("NoiseCanceling"),
            recovering
                .mode_index
                .map(|index| recovering.modes[index].key.as_str()),
            "the lost request is not the confirmed mode"
        );
        assert!(
            !recovering.accepts(&TrayPanelAction::ChooseMode("Normal".into())),
            "writes are closed until a fresh synchronization"
        );

        wait(&window, &events, "the resynchronized session", |window| {
            tray_panel_view().connection == TrayPanelConnection::Ready
                && window.global::<AppState>().get_connection() == ConnectionView::Connected
        });
        let resynchronized = tray_panel_view();
        assert_eq!(None, resynchronized.pending_mode);
        assert_eq!(
            1,
            ledger.mode_frames().len(),
            "recovery does not repeat the lost command automatically"
        );
        assert_eq!(
            Some("NoiseCanceling"),
            resynchronized
                .mode_index
                .map(|index| resynchronized.modes[index].key.as_str()),
            "the fresh connection's own confirmed state is shown"
        );
        assert!(resynchronized.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
        assert_eq!(1, opener.opens(), "recovery stays in the one session");
        assert_eq!(
            2,
            ledger.links_opened(),
            "the session reconnected once with its own provider"
        );
        super::stop();
    }

    #[test]
    fn a_silently_unconfirmed_mode_write_clears_pending_and_shows_the_notice_without_retrying() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let ledger = opener.ledger();
        let before = tray_panel_view();
        assert_eq!(
            Some("NoiseCanceling"),
            before
                .mode_index
                .map(|index| before.modes[index].key.as_str())
        );
        ledger.swallow_next_mode_write.store(true, SeqCst);
        assert!(choose_tray_mode("Normal"));
        assert_eq!(Some("Normal".into()), tray_panel_view().pending_mode);
        // A W7-level handler that refreshes on backend events alone observes pending -> CommandFailed: the
        // unconfirmed write publishes no new session snapshot, so the tray refresh event is the one that delivers
        // the change. No polling of the view is involved.
        wait(
            &window,
            &events,
            "the tray refresh after the unconfirmed write",
            |_| {
                let view = tray_panel_view();
                view.pending_mode.is_none() && view.notice == TrayPanelNotice::ModeUnconfirmed
            },
        );
        let failed = tray_panel_view();
        assert_eq!(
            TrayPanelConnection::Ready,
            failed.connection,
            "the link never dropped"
        );
        assert_eq!(TrayPanelNotice::ModeUnconfirmed, failed.notice);
        assert_eq!(
            Some("NoiseCanceling"),
            failed
                .mode_index
                .map(|index| failed.modes[index].key.as_str()),
            "the unconfirmed request is not a confirmed mode"
        );
        assert!(!failed.busy());
        assert!(failed.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
        assert!(
            failed.accepts(&TrayPanelAction::Retry),
            "the failed tray mode selection is retryable"
        );
        assert_eq!(
            1,
            ledger.mode_frames().len(),
            "the write appeared once on the wire"
        );
        // Give a possible automatic resend a moment to appear; the session has none.
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            1,
            ledger.mode_frames().len(),
            "the unconfirmed write is not repeated automatically"
        );
        assert_eq!(1, opener.opens());

        // The panel's Retry repeats the failed tray key as a fresh pending selection; while it is pending a second
        // Retry sends nothing and another mode cannot start a second write.
        let release = ledger.hold_next_mode_reply();
        assert!(retry_tray_mode());
        let retried = tray_panel_view();
        assert_eq!(Some("Normal".into()), retried.pending_mode);
        assert!(retried.busy());
        assert_eq!(TrayPanelNotice::None, retried.notice);
        assert!(
            !retried.accepts(&TrayPanelAction::ChooseMode("NoiseCanceling".into())),
            "another mode cannot start while the retry is pending"
        );
        assert!(!retried.accepts(&TrayPanelAction::Retry));
        assert!(
            !retry_tray_mode(),
            "a repeated Retry while the retry is pending sends nothing"
        );
        release
            .send(())
            .expect("the held retried-mode reply is released for the confirmation");
        wait(
            &window,
            &events,
            "the confirmed retried Normal mode",
            |_| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == "Normal")
            },
        );
        let confirmed = tray_panel_view();
        assert_eq!(TrayPanelNotice::None, confirmed.notice);
        assert!(!confirmed.can_retry);
        assert!(!confirmed.accepts(&TrayPanelAction::Retry));
        let frames = ledger.mode_frames();
        assert_eq!(2, frames.len(), "the retry sent exactly one more write");
        assert_eq!(vec![0x02, 0x06, 0x00, 0x01], frames[1].body);
        assert_eq!(6, window.global::<AppState>().get_scale_position());
        assert_eq!(1, opener.opens());
        super::stop();
    }

    #[test]
    fn the_pilot_tray_applies_a_saved_preset_through_the_one_session_while_the_window_is_hidden() {
        let (_directory, window, events, opener) = migrated_window();
        let actions = window.global::<Actions>();

        // The saved preset and a second user-named preset are the same list the presets page shows.
        actions.invoke_save_quick_preset("Второй".into(), false);
        wait(&window, &events, "the second saved preset", |window| {
            window.global::<AppState>().get_preset_cards().row_count() == 2
        });
        let before = tray_panel_view();
        assert_eq!(2, before.presets.len());
        assert!(
            before
                .presets
                .iter()
                .any(|preset| preset.name == "Второй"
                    && preset.state == TrayPresetState::MatchesCurrent),
            "a preset created from the current settings matches without being applied: {before:?}"
        );
        assert!(
            before
                .presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast),
            "nothing was applied on this connection"
        );
        let admitted = before
            .admit(TrayPanelAction::ApplyStoredQuickPreset(PRESET.into()))
            .expect("the ready view admits the saved preset");

        window.hide().expect("the headless main window hides");
        assert!(
            tray_apply_stored_quick_preset(PRESET),
            "the existing apply path accepted the tray request"
        );
        let pending = tray_panel_view();
        assert!(pending.busy());
        assert_eq!(Some(PRESET), pending.pending_preset.as_deref());
        assert_eq!(TrayPanelNotice::None, pending.notice);
        assert!(pending.preset_result.is_none());
        assert_eq!(
            1, pending.preset_skipped,
            "the migrated preset names the enabled field outside the modular write path"
        );
        assert!(!pending.accepts(&TrayPanelAction::ApplyStoredQuickPreset(PRESET.into())));
        // Neither a repeat nor another preset enters the queue while the application is pending.
        assert!(!tray_apply_stored_quick_preset(PRESET));
        assert!(!tray_apply_stored_quick_preset("Второй"));
        assert!(
            !tray_apply_stored_quick_preset_request(&admitted),
            "the admitted request is refused while the application is busy"
        );
        assert_eq!(1, opener.opens(), "nothing opened a second session");

        wait(&window, &events, "the tray preset applied", |_| {
            let panel = tray_panel_view();
            panel.pending_preset.is_none()
                && panel.presets.iter().any(|preset| {
                    preset.name == PRESET && preset.state == TrayPresetState::AppliedLast
                })
        });
        let applied = tray_panel_view();
        assert_eq!(TrayPanelNotice::None, applied.notice);
        assert_eq!(None, applied.notice_owner);
        assert!(applied.preset_notice().is_none());
        assert!(applied.preset_result.is_none());
        assert_eq!(
            1, applied.preset_skipped,
            "the skipped-field count stays after the supported fields were applied"
        );
        assert_eq!(TrayPanelConnection::Ready, applied.connection);
        assert!(applied.accepts(&TrayPanelAction::ApplyStoredQuickPreset(PRESET.into())));
        assert!(
            preset_marks(&window).contains(&(PRESET.to_owned(), 2)),
            "the presets page shows the same applied preset"
        );
        assert!(
            applied
                .presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast
                    || preset.name == PRESET),
            "no other preset is marked as applied"
        );
        assert_eq!(
            1,
            opener.opens(),
            "applying a preset while hidden opened no second session"
        );

        // A value changed from the main window moves the same view: the applied mark clears and the preset no
        // longer matches, while an untouched preset that still matches would stay `MatchesCurrent`.
        let gain = {
            let app = window.global::<AppState>();
            let band = app.get_eq_bands().row_data(0).expect("the first band");
            if band.value < app.get_eq_max() - 10 {
                band.value + 10
            } else {
                band.value - 10
            }
        };
        actions.invoke_set_live_equalizer(0, gain);
        wait(
            &window,
            &events,
            "the main window value change clears the applied mark",
            |_| {
                let panel = tray_panel_view();
                panel.pending_preset.is_none()
                    && !panel.busy()
                    && panel
                        .presets
                        .iter()
                        .all(|preset| preset.state != TrayPresetState::AppliedLast)
            },
        );
        let changed = tray_panel_view();
        assert!(changed.presets.iter().any(|preset| {
            preset.name == PRESET && preset.state == TrayPresetState::NotApplied
        }));
        assert_status_case(&window, PRESET, "changed");
        assert!(
            preset_marks(&window).iter().all(|(_, status)| *status != 2),
            "the page and the tray view agree after the main-window change"
        );
        actions.invoke_save_quick_preset("Третий".into(), false);
        wait(&window, &events, "the third saved preset", |window| {
            window.global::<AppState>().get_preset_cards().row_count() == 3
        });
        let with_third = tray_panel_view();
        assert!(
            with_third
                .presets
                .iter()
                .any(|preset| preset.name == "Третий"
                    && preset.state == TrayPresetState::MatchesCurrent),
            "a preset created after the main-window change matches without being applied: {with_third:?}"
        );
        assert!(
            with_third
                .presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast)
        );
        assert_eq!(1, opener.opens(), "the change used the one open session");
        super::stop();
    }

    #[test]
    fn a_tray_partial_preset_names_the_confirmed_fields_and_where_it_stopped() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let (library, store_path) = p30i_library(directory.path());
        let window = seeded_headless_window();
        let events = start_for_test_with_catalog(
            &window,
            Arc::new(ModelsOpener),
            p30i_catalog(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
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

        let before = tray_panel_view();
        let preset = before
            .presets
            .iter()
            .find(|preset| preset.name == "Работа")
            .expect("the saved P30i preset is offered by the tray");
        assert!(preset.enabled);
        assert_ne!(TrayPresetState::AppliedLast, preset.state);

        assert!(tray_apply_stored_quick_preset("Работа"));
        assert_eq!(
            Some("Работа"),
            tray_panel_view().pending_preset.as_deref(),
            "the applied preset is pending until its typed result arrives"
        );
        wait(&window, &events, "the partly applied tray preset", |_| {
            let panel = tray_panel_view();
            panel.pending_preset.is_none() && panel.notice == TrayPanelNotice::PartialPreset
        });
        let after = tray_panel_view();
        let result = after
            .preset_result
            .as_ref()
            .expect("the partial result carries its typed detail");
        assert_eq!(TrayPanelNotice::PartialPreset, result.notice);
        assert_eq!("Работа", result.preset);
        assert_eq!(
            vec![SettingId::AmbientSoundMode],
            result
                .confirmed_fields
                .iter()
                .map(|field| field.setting)
                .collect::<Vec<_>>(),
            "only the mode field the confirmed snapshot carries was confirmed"
        );
        assert_eq!(
            SettingId::AmbientSoundMode.translate(),
            result.confirmed_fields[0].label(),
            "the field carries its localized name for the panel"
        );
        assert_eq!(
            Some(SettingId::VolumeAdjustments),
            result.unconfirmed_field.as_ref().map(|field| field.setting),
            "the curve is the field whose read-back did not confirm"
        );
        assert_eq!(TrayPresetStopReason::NotConfirmed, result.reason);
        assert_eq!(Some(TrayPanelNoticeOwner::Preset), after.notice_owner);
        assert!(after.preset_notice().is_some());
        assert!(
            after
                .presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast),
            "a partial application is not the applied mark"
        );
        assert_status_case(&window, "Работа", "partial");
        assert!(
            after.accepts(&TrayPanelAction::ApplyStoredQuickPreset("Работа".into())),
            "after reporting the stop the panel admits the saved preset again"
        );
        // The detail stores setting ids, not a frozen translation: switching the language re-localizes it in the
        // view and on the presets page without re-applying the preset.
        let english_label = after.preset_result.as_ref().unwrap().confirmed_fields[0].label();
        let ru = crate::model::languages::LANGUAGES
            .iter()
            .position(|language| language.code == "ru")
            .expect("the bundled Russian translation") as i32
            + 1;
        window.global::<Actions>().invoke_set_language(ru);
        let russian_label = tray_panel_view()
            .preset_result
            .as_ref()
            .expect("the result survives a language change")
            .confirmed_fields[0]
            .label();
        assert_ne!(english_label, russian_label);
        assert_eq!(SettingId::AmbientSoundMode.translate(), russian_label);
        assert_eq!(
            russian_label,
            window.global::<AppState>().get_preset_confirmed().as_str(),
            "the presets page and the tray detail use the current language"
        );
        let stored = openscl4_profiles::ProfileStore::new(store_path)
            .load()
            .expect("the store still reads")
            .expect("the store still exists");
        assert!(
            stored.quick_preset("A3936", "Работа").is_some(),
            "the saved preset stays in the library after a partial application"
        );
        super::stop();
    }

    /// Opens the saved A3062 record through the virtual A3062 transport whose equalizer write fails with a lost link.
    /// The virtual Liberty 4 Pro remains on the window's first catalog card.
    #[derive(Default)]
    struct DisconnectOnEqOpener {
        opens: AtomicUsize,
    }

    impl DisconnectOnEqOpener {
        fn opens(&self) -> usize {
            self.opens.load(SeqCst)
        }
    }

    impl SessionOpener for DisconnectOnEqOpener {
        fn open(&self, entry: &DeviceEntry) -> lifecycle::OpenFuture {
            self.opens.fetch_add(1, SeqCst);
            let handle = if entry.model == ModelDriver::A3062 {
                SessionRunner::start_with_policy(
                    DisconnectOnEqualizer,
                    ConnectTarget {
                        mac: RedactedMac::from_octets([0; 6]),
                        service: None,
                    },
                    ReconnectPolicy::Internal,
                )
            } else {
                lifecycle::start_virtual_session(entry.model)
                    .expect("the test model has a virtual responder")
            };
            Box::pin(async move { Ok(handle) })
        }
    }

    struct DisconnectOnEqualizer;

    #[async_trait]
    impl TransportProvider for DisconnectOnEqualizer {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            Ok(Box::new(DisconnectingLink(
                VirtualA3062.connect(target).await?,
            )))
        }
    }

    struct DisconnectingLink(Box<dyn TransportLink>);

    impl TransportLink for DisconnectingLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let (tx, rx) = self.0.split();
            (Box::new(DisconnectingTx(tx)), rx)
        }
    }

    struct DisconnectingTx(Box<dyn LinkTx>);

    #[async_trait]
    impl LinkTx for DisconnectingTx {
        async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
            if data.get(5..7) == Some(&EQUALIZER_COMMAND) {
                return Err(TransportError::Disconnected);
            }
            self.0.send(data).await
        }

        async fn close(&mut self) {
            self.0.close().await;
        }
    }

    #[test]
    fn a_tray_preset_interrupted_on_its_curve_is_partial_and_interrupted() {
        use openscl4_profiles::{
            PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, QuickPreset as StoredPreset,
            QuickPresetField as StoredField,
        };

        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let path = directory.path().join("profiles.json");
        let preset_name = "Прерванный";
        ProfileStore::new(path.clone())
            .replace(&ProfileSnapshot {
                quick_presets: vec![StoredPreset {
                    key: ProfileKey {
                        model: "A3062".to_owned(),
                        name: preset_name.to_owned(),
                    },
                    fields: vec![
                        StoredField {
                            setting_id: "ambientSoundMode".to_owned(),
                            value: PresetValue::String("Transparency".to_owned()),
                            is_enabled: true,
                        },
                        StoredField {
                            setting_id: "volumeAdjustments".to_owned(),
                            value: PresetValue::I16Vec(vec![10, 0, -20, 0, 0, 0, 0, 0, 0, 0]),
                            is_enabled: true,
                        },
                    ],
                }],
                ..ProfileSnapshot::default()
            })
            .expect("the test profile store writes");
        let library = crate::pilot::profiles::Store::open(ProfileStore::new(path));
        let window = seeded_headless_window();
        let opener = Arc::new(DisconnectOnEqOpener::default());
        let events = start_for_test_with_catalog(
            &window,
            opener.clone(),
            catalog_with(vec![saved_entry(
                ModelDriver::A3062,
                "Space One Pro · saved",
                2,
            )]),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
                library,
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        window.global::<Actions>().invoke_connect("1".into());
        wait(&window, &events, "the virtual A3062 session", |window| {
            window.global::<AppState>().get_connection() == ConnectionView::Connected
                && card(window, 1).current
        });
        let before = tray_panel_view();
        assert_eq!(TrayPanelConnection::Ready, before.connection);
        assert!(
            before
                .presets
                .iter()
                .any(|preset| preset.name == preset_name && preset.enabled)
        );
        assert_eq!(2, opener.opens());

        // The ambient field is confirmed; the equalizer write then loses the link inside the session, so the real
        // typed PresetInterrupted arrives through the normal report path.
        assert!(tray_apply_stored_quick_preset(preset_name));
        assert_eq!(
            Some(preset_name),
            tray_panel_view().pending_preset.as_deref()
        );
        wait(&window, &events, "the interrupted tray preset", |_| {
            let panel = tray_panel_view();
            panel.pending_preset.is_none() && panel.notice == TrayPanelNotice::PartialPreset
        });
        let after = tray_panel_view();
        assert_eq!(Some(TrayPanelNoticeOwner::Preset), after.notice_owner);
        assert!(after.preset_notice().is_some());
        let result = after
            .preset_result
            .as_ref()
            .expect("the interrupted result carries its typed detail");
        assert_eq!(TrayPanelNotice::PartialPreset, result.notice);
        assert_eq!(preset_name, result.preset);
        assert_eq!(
            TrayPresetStopReason::Interrupted {
                may_have_written: true
            },
            result.reason,
            "the session reported a write whose send was interrupted"
        );
        assert_eq!(
            vec![SettingId::AmbientSoundMode],
            result
                .confirmed_fields
                .iter()
                .map(|field| field.setting)
                .collect::<Vec<_>>(),
            "the mode write was confirmed before the curve write was interrupted"
        );
        assert_eq!(
            Some(SettingId::VolumeAdjustments),
            result.unconfirmed_field.as_ref().map(|field| field.setting)
        );
        assert!(
            after
                .presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast),
            "an interrupted application is not the applied mark"
        );
        assert_eq!(
            2,
            opener.opens(),
            "the interruption opened no extra session by itself"
        );

        // Let recovery run: the interrupted preset is not replayed automatically.
        std::thread::sleep(Duration::from_millis(250));
        while let Ok(event) = events.try_recv() {
            dispatch(event);
        }
        let settled = tray_panel_view();
        assert_eq!(None, settled.pending_preset);
        assert!(
            settled
                .presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast),
            "recovery does not apply the interrupted preset again"
        );
        assert!(
            settled
                .presets
                .iter()
                .any(|preset| preset.name == preset_name),
            "the saved preset stays listed after the interruption"
        );
        super::stop();
    }

    #[test]
    fn the_pilot_tray_reports_a_refused_preset_as_command_failed_and_clears_pending() {
        use openscl4_profiles::{
            PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, QuickPreset as StoredPreset,
            QuickPresetField as StoredField,
        };

        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let path = directory.path().join("profiles.json");
        ProfileStore::new(path.clone())
            .replace(&ProfileSnapshot {
                quick_presets: vec![StoredPreset {
                    key: ProfileKey {
                        model: "A3954".to_owned(),
                        name: "Invalid".to_owned(),
                    },
                    fields: vec![StoredField {
                        setting_id: "volumeAdjustments".to_owned(),
                        value: PresetValue::I16Vec(vec![200, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
                        is_enabled: true,
                    }],
                }],
                ..ProfileSnapshot::default()
            })
            .expect("the test profile store writes");
        let library = crate::pilot::profiles::Store::open(ProfileStore::new(path));
        let window = seeded_headless_window();
        let events = start_for_test_with(
            &window,
            Arc::new(VirtualTestOpener::new()),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
                library,
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let before = tray_panel_view();
        let invalid = before
            .presets
            .iter()
            .find(|preset| preset.name == "Invalid")
            .expect("the saved preset with the out-of-range curve is listed");
        assert!(invalid.enabled, "the stored curve is an effective field");

        // The session refuses the out-of-range curve before any frame. Whether the refusal is synchronous or
        // arrives as the command's typed end, the pending mark clears and the error is named, not marked applied.
        if tray_apply_stored_quick_preset("Invalid") {
            wait(&window, &events, "the refused preset", |_| {
                let panel = tray_panel_view();
                panel.pending_preset.is_none() && panel.notice == TrayPanelNotice::CommandFailed
            });
        }
        let after = tray_panel_view();
        assert_eq!(None, after.pending_preset);
        assert_eq!(TrayPanelNotice::CommandFailed, after.notice);
        let result = after
            .preset_result
            .as_ref()
            .expect("the failed result carries its typed detail");
        assert_eq!("Invalid", result.preset);
        assert_eq!(TrayPanelNotice::CommandFailed, result.notice);
        assert_eq!(TrayPresetStopReason::Failed, result.reason);
        assert!(result.confirmed_fields.is_empty());
        assert_eq!(None, result.unconfirmed_field);
        assert!(
            after
                .presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast),
            "a refused preset is not marked applied"
        );
        assert!(
            after.accepts(&TrayPanelAction::ApplyStoredQuickPreset("Invalid".into())),
            "the pending mark is cleared after the failure"
        );
        super::stop();
    }

    #[test]
    fn the_pilot_tray_refuses_a_stale_request_after_the_list_or_target_changes() {
        let (_directory, window, events, opener) = migrated_window();
        let actions = window.global::<Actions>();
        let first = tray_panel_view();
        let request = first
            .admit(TrayPanelAction::ApplyStoredQuickPreset(PRESET.into()))
            .expect("the ready view admits the migrated preset");

        // Adding another preset changes the list without changing the saved record: the same request still names
        // the same unchanged preset on the same target.
        actions.invoke_save_quick_preset("Второй".into(), false);
        wait(&window, &events, "the second saved preset", |window| {
            window.global::<AppState>().get_preset_cards().row_count() == 2
        });
        assert!(tray_panel_view().still_admits(&request));
        assert!(tray_apply_stored_quick_preset_request(&request));
        wait(
            &window,
            &events,
            "the preset applied from the admitted request",
            |_| {
                tray_panel_view().presets.iter().any(|preset| {
                    preset.name == PRESET && preset.state == TrayPresetState::AppliedLast
                })
            },
        );

        // The page has no rename action: a rename is the removed old name and a newly created record. A request
        // naming the removed record is refused and no neighbouring preset is applied in its place.
        let listed = tray_panel_view();
        assert!(
            listed
                .presets
                .iter()
                .any(|preset| preset.name == "Второй" && preset.enabled)
        );
        let removed = listed
            .admit(TrayPanelAction::ApplyStoredQuickPreset("Второй".into()))
            .expect("the ready view admits the other saved preset");
        actions.invoke_delete_quick_preset(displayed_preset(&window, "Второй"));
        wait(
            &window,
            &events,
            "the removed preset leaves the view",
            |_| {
                tray_panel_view()
                    .presets
                    .iter()
                    .all(|preset| preset.name != "Второй")
            },
        );
        let after_delete = tray_panel_view();
        assert!(!after_delete.still_admits(&removed));
        assert!(!tray_apply_stored_quick_preset_request(&removed));
        assert!(!tray_apply_stored_quick_preset("Второй"));
        assert_eq!(None, after_delete.pending_preset);
        assert!(
            after_delete
                .presets
                .iter()
                .any(|preset| preset.name == PRESET)
        );

        // A request from the first record is refused after switching to a second record of the same model, even
        // though the new device's view offers the same saved preset name. A fresh key on the new target works.
        let stale = tray_panel_view()
            .admit(TrayPanelAction::ApplyStoredQuickPreset(PRESET.into()))
            .expect("the first record's ready view admits the preset");
        let previous_device = displayed_preset(&window, PRESET);
        actions.invoke_connect("1".into());
        wait(
            &window,
            &events,
            "the saved record of the same model",
            |window| {
                card(window, 1).current
                    && window.global::<AppState>().get_connection() == ConnectionView::Connected
            },
        );
        let second_target = tray_panel_view();
        assert_ne!(first.stamp, second_target.stamp);
        assert!(second_target.accepts(&TrayPanelAction::ApplyStoredQuickPreset(PRESET.into())));
        assert!(!second_target.still_admits(&stale));
        assert!(!tray_apply_stored_quick_preset_request(&stale));
        assert_eq!(None, second_target.pending_preset);
        assert_stale_edits_refused(&window, previous_device);
        assert!(
            second_target
                .presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast),
            "the second record starts without the previous target's applied mark"
        );

        assert!(tray_apply_stored_quick_preset(PRESET));
        wait(
            &window,
            &events,
            "the preset applied on the second record",
            |_| {
                tray_panel_view().presets.iter().any(|preset| {
                    preset.name == PRESET && preset.state == TrayPresetState::AppliedLast
                })
            },
        );
        assert_eq!(
            2,
            opener.opens(),
            "the record switch opened one session per record and the stale request opened none"
        );
        super::stop();
    }

    #[test]
    fn the_pilot_tray_lists_long_and_many_saved_presets_for_two_devices_of_one_model() {
        use openscl4_profiles::{
            PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, QuickPreset as StoredPreset,
            QuickPresetField as StoredField,
        };

        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let store = ProfileStore::new(directory.path().join("profiles.json"));
        let long_name = format!("Очень длинное имя пресета — {}", "x".repeat(180));
        let names = vec![
            "Alpha".to_owned(),
            long_name.clone(),
            "Gamma".to_owned(),
            "Delta".to_owned(),
        ];
        let presets = names
            .iter()
            .map(|name| StoredPreset {
                key: ProfileKey {
                    model: "A3954".to_owned(),
                    name: name.clone(),
                },
                fields: vec![StoredField {
                    setting_id: "ambientSoundMode".to_owned(),
                    value: PresetValue::String("Normal".to_owned()),
                    is_enabled: true,
                }],
            })
            .collect();
        store
            .replace(&ProfileSnapshot {
                quick_presets: presets,
                ..ProfileSnapshot::default()
            })
            .expect("the test profile store writes");
        let library = crate::pilot::profiles::Store::open(ProfileStore::new(
            directory.path().join("profiles.json"),
        ));
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener.clone(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
                library,
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);

        let view = tray_panel_view();
        let mut sorted_names = names.clone();
        sorted_names.sort();
        assert_eq!(
            sorted_names,
            view.presets
                .iter()
                .map(|preset| preset.name.clone())
                .collect::<Vec<_>>(),
            "all saved presets are offered with the user's full names, including the long one"
        );
        assert!(view.presets.iter().all(|preset| preset.enabled));

        // The second record has the same public model code. Its own view offers the same saved names, but a request
        // admitted for the first record is stale by its stamp.
        let request = view
            .admit(TrayPanelAction::ApplyStoredQuickPreset(long_name.clone()))
            .expect("the ready view admits the long-named preset");
        window.global::<Actions>().invoke_connect("1".into());
        wait(
            &window,
            &events,
            "the saved record of the same model",
            |window| {
                card(window, 1).current
                    && window.global::<AppState>().get_connection() == ConnectionView::Connected
            },
        );
        let second = tray_panel_view();
        assert_eq!(names.len(), second.presets.len());
        assert_ne!(view.stamp, second.stamp);
        assert!(!second.still_admits(&request));
        assert!(!tray_apply_stored_quick_preset_request(&request));
        assert_eq!(None, second.pending_preset);
        assert!(tray_apply_stored_quick_preset(&long_name));
        assert_eq!(
            Some(long_name.as_str()),
            tray_panel_view().pending_preset.as_deref()
        );
        wait(&window, &events, "the long-named preset applied", |_| {
            tray_panel_view().presets.iter().any(|preset| {
                preset.name == long_name && preset.state == TrayPresetState::AppliedLast
            })
        });
        assert_eq!(2, opener.opens());
        super::stop();
    }

    #[test]
    fn the_pilot_tray_clears_the_applied_mark_on_disconnect_and_does_not_replay_the_preset() {
        let (directory, window, events, opener) = migrated_window();
        assert!(tray_apply_stored_quick_preset(PRESET));
        wait(&window, &events, "the tray preset applied", |_| {
            tray_panel_view()
                .presets
                .iter()
                .any(|preset| preset.name == PRESET && preset.state == TrayPresetState::AppliedLast)
        });

        window.global::<Actions>().invoke_disconnect();
        wait(&window, &events, "the released session", |_| {
            tray_panel_view().connection != TrayPanelConnection::Ready
        });
        let disconnected = tray_panel_view();
        assert_eq!(None, disconnected.pending_preset);
        assert!(
            disconnected
                .presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast)
        );
        assert_eq!(TrayPanelNotice::None, disconnected.notice);

        // Reopening the same target through the existing action lists the saved preset again, with no applied mark
        // and nothing submitted automatically.
        window.global::<Actions>().invoke_connect("0".into());
        wait(
            &window,
            &events,
            "the reopened virtual Liberty 4 Pro",
            |window| window.global::<AppState>().get_connection() == ConnectionView::Connected,
        );
        let reopened = tray_panel_view();
        assert_eq!(TrayPanelConnection::Ready, reopened.connection);
        assert_eq!(None, reopened.pending_preset);
        assert_eq!(TrayPanelNotice::None, reopened.notice);
        assert!(reopened.presets.iter().any(|preset| preset.name == PRESET));
        assert!(
            reopened
                .presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast),
            "the reconnected connection does not carry the previous applied mark"
        );
        assert_eq!(
            2,
            opener.opens(),
            "only the explicit reopen opened a session"
        );
        super::stop();
        let stored = crate::pilot::open_library(directory.path());
        assert!(
            stored.library.preset(ModelDriver::A3954, PRESET).is_some(),
            "the saved preset survives the disconnect"
        );
    }

    #[test]
    fn a_new_ready_generation_without_an_intermediate_snapshot_clears_the_applied_mark() {
        let (_directory, window, events, opener) = migrated_window();
        assert!(tray_apply_stored_quick_preset(PRESET));
        wait(&window, &events, "the tray preset applied", |_| {
            tray_panel_view()
                .presets
                .iter()
                .any(|preset| preset.name == PRESET && preset.state == TrayPresetState::AppliedLast)
        });
        let confirmed = BACKEND.with(|cell| {
            cell.borrow()
                .as_ref()
                .expect("the pilot backend runs")
                .devices
                .confirmed
                .expect("a confirmed state after the preset")
        });
        let epoch = current_epoch();
        let generation = tray_generation();
        let after = SessionView {
            revision: 31,
            generation: generation + 1,
            connection: ConnectionState::Ready(confirmed),
            last_confirmed: Some(confirmed),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(after),
            });
        });
        let ready = tray_panel_view();
        let state = ready
            .presets
            .iter()
            .find(|p| p.name == PRESET)
            .unwrap()
            .state;
        super::stop();
        assert_eq!(1, opener.opens());
        assert_eq!(TrayPresetState::MatchesCurrent, state);
    }

    #[test]
    fn a_closed_pilot_session_clears_the_applied_mark_and_keeps_the_saved_entries() {
        let (_directory, window, events, opener) = migrated_window();
        assert!(tray_apply_stored_quick_preset(PRESET));
        wait(&window, &events, "the tray preset applied", |_| {
            tray_panel_view()
                .presets
                .iter()
                .any(|preset| preset.name == PRESET && preset.state == TrayPresetState::AppliedLast)
        });
        let confirmed = BACKEND.with(|cell| {
            cell.borrow()
                .as_ref()
                .expect("the pilot backend runs")
                .devices
                .confirmed
                .expect("a confirmed state after the preset")
        });
        let epoch = current_epoch();
        let generation = tray_generation();
        let closed = SessionView {
            revision: 30,
            generation: generation + 1,
            connection: ConnectionState::Closed,
            last_confirmed: Some(confirmed),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(closed),
            });
        });
        let disconnected = tray_panel_view();
        assert_eq!(TrayPanelConnection::Disconnected, disconnected.connection);
        assert!(
            disconnected
                .presets
                .iter()
                .any(|preset| preset.name == PRESET),
            "the saved record stays listed while the ended session's state is stale"
        );
        assert!(
            disconnected
                .presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast),
            "the ended connection clears the applied mark"
        );

        // Even a Ready snapshot of the same ended connection (no new attempt) does not restore the old applied mark.
        let ready_again = SessionView {
            revision: 31,
            generation: generation + 2,
            connection: ConnectionState::Ready(confirmed),
            last_confirmed: Some(confirmed),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(ready_again),
            });
        });
        let ready = tray_panel_view();
        assert_eq!(TrayPanelConnection::Ready, ready.connection);
        assert!(ready.presets.iter().any(|preset| preset.name == PRESET));
        assert!(
            ready
                .presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast),
            "the mark does not come back without a new confirmed application"
        );
        assert_eq!(1, opener.opens(), "the synthetic views opened no session");
        super::stop();
    }

    #[test]
    fn a_pilot_link_that_leaves_ready_clears_the_pending_preset_without_marking_it_applied() {
        let (_directory, _window, _events, opener) = migrated_window();
        let confirmed = BACKEND.with(|cell| {
            cell.borrow()
                .as_ref()
                .expect("the pilot backend runs")
                .devices
                .confirmed
                .expect("a confirmed state before the application")
        });
        let epoch = current_epoch();
        let generation = tray_generation();
        assert!(tray_apply_stored_quick_preset(PRESET));
        assert_eq!(
            Some(PRESET),
            tray_panel_view().pending_preset.as_deref(),
            "the request is pending until its typed result"
        );

        let recovering = SessionView {
            revision: 40,
            generation: generation + 1,
            connection: ConnectionState::Reconnecting {
                last_confirmed: confirmed,
                reason: SessionError::Closed,
            },
            last_confirmed: Some(confirmed),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch,
                view: Arc::new(recovering),
            });
        });
        let lost = tray_panel_view();
        assert_eq!(TrayPanelConnection::Recovering, lost.connection);
        assert_eq!(
            None, lost.pending_preset,
            "a link that left Ready can no longer show the write as pending"
        );
        assert!(
            lost.presets
                .iter()
                .all(|preset| preset.state != TrayPresetState::AppliedLast),
            "a lost confirmation is not the applied mark"
        );
        assert!(!lost.accepts(&TrayPanelAction::ApplyStoredQuickPreset(PRESET.into())));
        assert_eq!(
            1,
            opener.opens(),
            "the pending loss opened no second session"
        );
        super::stop();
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

    /// One published row's label, without changing the page, so a republish is observed where it happened.
    fn published_label(window: &AppWindow, id: &str) -> Option<String> {
        window
            .global::<AppState>()
            .get_panels()
            .iter()
            .flat_map(|panel| panel.rows.iter().collect::<Vec<_>>())
            .find(|row| row.id.as_str() == id)
            .map(|row| row.label.to_string())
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

        let runtime = build_runtime().expect("the pilot runtime starts");
        // A later start loses the one-app claim before it opens the store or runs the import: it writes neither the
        // marker nor the store of the app that owns the folder.
        assert!(
            claim_and_import(&runtime, directory.path(), || false).is_none(),
            "a later start opens no library"
        );
        assert!(!store.exists(), "a later start writes no store");
        assert!(
            !marker.exists(),
            "a later start writes no completion marker"
        );

        // The first start claims the folder first and only then imports the 1.x data.
        assert!(
            claim_and_import(&runtime, directory.path(), || true).is_some(),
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
        let window = seeded_headless_window();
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
        let window = seeded_headless_window();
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
        let window = seeded_headless_window();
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
        let window = seeded_headless_window();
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
    fn write_setting_on_a_stale_generation_is_refused_before_a_frame() {
        let window = seeded_headless_window();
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
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| backend.publish(&stale));
        let row = setting_row(&window, Page::Effects, "ldac").expect("the LDAC row");
        let target = !row.checked;
        window
            .global::<Actions>()
            .invoke_set_toggle("ldac".into(), target);
        let state = window.global::<AppState>();
        assert_eq!(
            crate::messages::ERROR_SETTING_WRITE,
            state.get_error_message().key.as_str(),
            "the refusal is a typed banner for the changed setting"
        );
        let subject: &'static str = SettingId::Ldac.into();
        assert_eq!(
            subject,
            state.get_error_message().arg0.as_str(),
            "the banner quotes the setting's catalog key, not a translated label"
        );
        let row = setting_row(&window, Page::Effects, "ldac").expect("the LDAC row");
        assert_eq!(
            confirmed.ldac_enabled(),
            Some(row.checked),
            "the refused request never becomes the confirmed value"
        );
        super::stop();
    }

    /// Waits until `ready` holds, for a background effect that publishes no window event of its own.
    fn wait_until(description: &str, ready: impl Fn() -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while !ready() {
            assert!(
                std::time::Instant::now() < deadline,
                "waiting for {description}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Dispatches queued events until the opener reports its typed failure, and returns that error.
    ///
    /// The window shows an open failure as a `Failed` connection, so the typed cause the seam produced is only
    /// observable here, in the event the worker dispatched.
    fn wait_for_open_failure(events: &std::sync::mpsc::Receiver<Event>) -> OpenError {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let event = events
                .recv_timeout(remaining)
                .unwrap_or_else(|error| panic!("waiting for the typed open failure: {error}"));
            let failure = match &event {
                Event::OpenFailed { error, .. } => Some(*error),
                _ => None,
            };
            dispatch(event);
            if let Some(error) = failure {
                return error;
            }
        }
    }

    #[test]
    fn every_registered_driver_has_a_storage_model() {
        use openscl4_models::registry;

        // The storage enum and the core registry name the same registered codes; the mapping is the code itself.
        for driver in registry::DRIVERS {
            assert!(
                storage_model(driver).is_some(),
                "{} has a storage model",
                driver.code()
            );
        }
        assert_eq!(
            crate::pilot::devices::REGISTERED_DRIVERS,
            registry::DRIVERS.len()
        );
    }

    #[test]
    fn a_saved_model_without_a_driver_is_a_card_with_its_reason_and_no_connect() {
        use openscq30_lib::DeviceModel;

        let window = seeded_headless_window();
        let catalog = test_catalog().with_unavailable(vec![devices::UnavailableRecord::no_driver(
            DeviceModel::SoundcoreDevelopment,
            RedactedMac::from_octets([0, 0, 0, 0, 0, 9]),
        )]);
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_catalog_with(&window, catalog, opener.clone(), test_setup());
        wait_for_connected(&window, &events);
        assert_eq!(5, window.global::<AppState>().get_devices().row_count());
        {
            let record = card(&window, 4);
            assert_eq!(DeviceUnavailable::UnsupportedModel, record.unavailable);
            assert!(!record.current);
            assert!(!record.demo);
            assert!(record.firmware.is_empty());
            assert_eq!(
                crate::view::model_name(DeviceModel::SoundcoreDevelopment),
                record.name.to_string()
            );
            assert_eq!(
                crate::view::model_code(DeviceModel::SoundcoreDevelopment),
                record.code.to_string()
            );
            assert!(
                record.mac.parse::<usize>().is_err(),
                "an unavailable card is not a selectable position"
            );
        }
        assert!(
            !window
                .global::<ConnectionActions>()
                .invoke_offers_connect(false, card(&window, 4).unavailable),
            "a model without a driver offers no Connect action"
        );
        // The card's Connect resolves no catalog entry, so it opens nothing.
        let mac = card(&window, 4).mac;
        window.global::<Actions>().invoke_connect(mac);
        assert_eq!(1, opener.opens(), "the unsupported record opens nothing");
        super::stop();
    }

    #[test]
    fn duplicate_saved_records_are_distinguishable_cards_without_identifiers() {
        use macaddr::MacAddr6;
        use openscq30_lib::storage::{PairedDevice, SqliteDatabase};

        use crate::pilot::migration::DATABASE_FILE;

        // Two saved records of one model: the catalog labels them with an ordinal, the cards keep it, and the opaque
        // position still hides every address.
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let path = directory.path().join(DATABASE_FILE);
        let runtime = build_runtime().expect("the test runtime starts");
        runtime.block_on(async {
            let database = SqliteDatabase::new_file(path)
                .await
                .expect("open the saved device database");
            for octet in [1u8, 2] {
                database
                    .upsert_paired_device(PairedDevice {
                        mac_address: MacAddr6::from([2, 17, 34, 51, 68, octet]),
                        model: openscq30_lib::DeviceModel::SoundcoreA3954,
                        is_demo: false,
                    })
                    .await
                    .expect("save a Liberty 4 Pro record");
            }
        });
        let catalog = runtime.block_on(devices::load(directory.path()));
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_catalog_with(&window, catalog, opener, test_setup());
        wait_for_connected(&window, &events);

        let cards = window.global::<AppState>().get_devices();
        assert_eq!(
            3,
            cards.row_count(),
            "the virtual entry and both saved records"
        );
        let mut saved: Vec<String> = (1..cards.row_count())
            .map(|index| {
                cards
                    .row_data(index)
                    .expect("the card exists")
                    .name
                    .to_string()
            })
            .collect();
        saved.sort();
        assert_eq!(
            vec![
                "Liberty 4 Pro · 1".to_string(),
                "Liberty 4 Pro · 2".to_string()
            ],
            saved,
            "two records of one model are distinguishable cards"
        );
        for index in 0..cards.row_count() {
            let card = cards.row_data(index).expect("the card exists");
            assert_eq!(
                index.to_string(),
                card.mac.to_string(),
                "a card carries its catalog handle, not an address"
            );
            for text in [card.name.to_string(), card.code.to_string()] {
                assert!(
                    !text.contains("02:11:22:33:44:01") && !text.contains("02:11:22:33:44:02"),
                    "no saved address reaches the card: {text}"
                );
            }
        }
        super::stop();
    }

    #[test]
    fn a_saved_record_answered_as_another_model_stays_blocked_and_releases_its_session() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        // The saved A3062 record's address answers as the A3954 responder: the session confirms another model.
        opener.answer_as(2, ModelDriver::A3954);
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        window
            .global::<Actions>()
            .invoke_connect("2".to_string().into());
        wait(&window, &events, "the blocked saved record", |window| {
            card(window, 2).unavailable == DeviceUnavailable::ProfileMismatch
        });
        {
            let app = window.global::<AppState>();
            assert_eq!(ConnectionView::Failed, app.get_connection());
            assert_eq!(
                crate::messages::CONNECT_UNIDENTIFIED,
                app.get_failure_message().key.as_str(),
                "the blocked record's typed cause is the unidentified catalog phrase"
            );
            assert_eq!("", app.get_device_name().as_str());
            assert_eq!("", app.get_device_code().as_str());
            assert_eq!(0, app.get_batteries().row_count());
            let blocked = card(&window, 2);
            assert_eq!("A3062", blocked.unavailable_saved.as_str());
            assert_eq!("A3954", blocked.unavailable_detected.as_str());
            assert!(!blocked.current);
            assert!(blocked.firmware.is_empty());
        }
        // The session that answered as another model is closed instead of holding the transport. The worker that
        // opened it is its only closer: the release happens without a newer open request, and the session ends
        // through a clean close instead of a failure.
        wait_until("the mismatched session to be released", || {
            opener.handles()[1]
                .subscribe()
                .borrow()
                .connection
                .is_terminal()
        });
        assert_eq!(
            2,
            opener.opens(),
            "the window released the rejected session through the worker, not by opening another entry"
        );
        assert!(
            matches!(
                opener.handles()[1].subscribe().borrow().connection,
                ConnectionState::Closed | ConnectionState::PoweredOff
            ),
            "the rejected session closed cleanly: {:?}",
            opener.handles()[1].subscribe().borrow().connection
        );
        // A late snapshot of the rejected attempt cannot clear the block or publish the other device's state.
        let late = a3954_state();
        let rejected_epoch = current_epoch();
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch: rejected_epoch,
                view: Arc::new(SessionView {
                    revision: 2,
                    generation: 1,
                    connection: ConnectionState::Ready(late),
                    last_confirmed: Some(late),
                    peers: None,
                    peer_read_requires_reconnect: false,
                }),
            });
        });
        {
            let app = window.global::<AppState>();
            assert_eq!("", app.get_device_name().as_str());
            assert_eq!(
                DeviceUnavailable::ProfileMismatch,
                card(&window, 2).unavailable
            );
        }
        // Opening another record does not clear the block: the record stays blocked until its own next attempt.
        window
            .global::<Actions>()
            .invoke_connect("3".to_string().into());
        wait(&window, &events, "the next saved record", |window| {
            window.global::<AppState>().get_connection() == ConnectionView::Connected
                && card(window, 3).current
                && card(window, 2).unavailable == DeviceUnavailable::ProfileMismatch
        });
        // The next attempt of a different record opened only after the rejected transport was released.
        assert!(
            opener.handles()[1]
                .subscribe()
                .borrow()
                .connection
                .is_terminal(),
            "the previous transport stays released when the next record opens"
        );
        assert_eq!(3, opener.opens(), "one attempt per selection");
        // The blocked card keeps a Connect action: its next attempt is the way out of the block, as the card's own
        // action (not another record's) is used here.
        let blocked_card = card(&window, 2);
        assert!(
            window
                .global::<ConnectionActions>()
                .invoke_offers_connect(false, blocked_card.unavailable),
            "a profile-mismatch record offers the retry of its own card"
        );
        opener.answer_as_saved(2);
        window
            .global::<Actions>()
            .invoke_connect(blocked_card.mac.clone());
        wait(&window, &events, "the retried saved record", |window| {
            let app = window.global::<AppState>();
            card(window, 2).current
                && card(window, 2).unavailable == DeviceUnavailable::None
                && app.get_connection() == ConnectionView::Connected
                && app.get_device_code().as_str() == "A3062"
        });
        assert_eq!(4, opener.opens(), "one attempt per selection");
        super::stop();
    }

    #[test]
    fn the_debug_seam_answers_a_saved_record_with_its_own_model_and_refuses_a_model_without_a_responder()
     {
        // The seam the UI Automation scenario runs (`OPENSCL4_PILOT_TEST_OPENER=virtual`): an entry opens the
        // virtual responder of its own model instead of one fixed device, so a saved record can be confirmed as the
        // record it is. A registered model without a virtual responder is a typed refusal, never another model
        // answering for it.
        let window = seeded_headless_window();
        let catalog = Catalog::new(
            vec![
                saved_entry(ModelDriver::A3062, "Space One Pro · saved", 2),
                saved_entry(ModelDriver::A3947, "Liberty 4 NC · saved", 7),
            ],
            None,
        );
        let events = start_for_test_catalog_with(
            &window,
            catalog,
            Arc::new(lifecycle::VirtualOpener),
            test_setup(),
        );
        wait_for_connected(&window, &events);

        // The saved A3062 record is confirmed as A3062, not blocked as the virtual Liberty 4 Pro.
        window
            .global::<Actions>()
            .invoke_connect("1".to_string().into());
        wait(
            &window,
            &events,
            "the saved A3062 through the seam",
            |window| {
                window.global::<AppState>().get_connection() == ConnectionView::Connected
                    && card(window, 1).current
                    && card(window, 1).unavailable == DeviceUnavailable::None
                    && window.global::<AppState>().get_device_code().as_str() == "A3062"
            },
        );
        assert!(
            !card(&window, 1).firmware.is_empty(),
            "the seam's A3062 session confirms its firmware"
        );

        // A model the seam has no virtual responder for is refused with its typed cause; no other model's state
        // is published under the record.
        window
            .global::<Actions>()
            .invoke_connect("2".to_string().into());
        let error = wait_for_open_failure(&events);
        assert_eq!(
            OpenError::NoVirtualResponder(ModelDriver::A3947),
            error,
            "a model without a virtual responder is a typed refusal"
        );
        {
            let app = window.global::<AppState>();
            assert_eq!(ConnectionView::Failed, app.get_connection());
            assert_eq!("", app.get_device_code().as_str());
        }
        assert_eq!(
            DeviceUnavailable::None,
            card(&window, 2).unavailable,
            "a refusal is not a profile mismatch of another model"
        );
        assert!(card(&window, 2).firmware.is_empty());
        super::stop();
    }

    #[test]
    fn a_d1202_record_answered_as_its_family_alias_stays_blocked() {
        // The core identifies the D1202 and D1202C as public codes selected by the discovered service UUID; it
        // exposes no family-equivalence rule that would let a D1202C answer confirm a D1202 record. Following the
        // ticket's strict rule, a differing public code blocks the record. The check below names that decision.
        assert_ne!(
            openscl4_session::registry::by_code("D1202").map(ModelDriver::code),
            openscl4_session::registry::by_code("D1202C").map(ModelDriver::code),
            "the two public codes stay distinct in the shared registry"
        );

        let window = seeded_headless_window();
        let catalog = Catalog::new(
            vec![saved_entry(ModelDriver::D1202, "P31i · saved", 5)],
            None,
        );
        let opener = Arc::new(VirtualTestOpener::new());
        opener.answer_as(1, ModelDriver::D1202C);
        let events = start_for_test_catalog_with(&window, catalog, opener.clone(), test_setup());
        wait_for_connected(&window, &events);
        window
            .global::<Actions>()
            .invoke_connect("1".to_string().into());
        wait(&window, &events, "the blocked family record", |window| {
            card(window, 1).unavailable == DeviceUnavailable::ProfileMismatch
        });
        {
            let blocked = card(&window, 1);
            assert_eq!("D1202", blocked.unavailable_saved.as_str());
            assert_eq!("D1202C", blocked.unavailable_detected.as_str());
        }
        // The same public code as the record confirms it and clears the block.
        opener.answer_as(1, ModelDriver::D1202);
        window
            .global::<Actions>()
            .invoke_connect("1".to_string().into());
        wait(&window, &events, "the confirmed family record", |window| {
            let app = window.global::<AppState>();
            card(window, 1).current
                && card(window, 1).unavailable == DeviceUnavailable::None
                && app.get_connection() == ConnectionView::Connected
                && app.get_device_code().as_str() == "D1202"
        });
        super::stop();
    }

    #[test]
    fn saved_records_of_three_models_switch_one_at_a_time_and_ignore_a_late_snapshot() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        assert_eq!(1, opener.opens());
        assert_eq!(
            "Liberty 4 Pro",
            window.global::<AppState>().get_device_name().as_str()
        );

        let mut previous_epoch = current_epoch();
        let mut expected_opens = 1;
        for (id, model) in [
            (1usize, ModelDriver::A3954),
            (2, ModelDriver::A3062),
            (3, ModelDriver::A3949),
        ] {
            let storage = storage_model(model).expect("the storage model of a registered driver");
            let name = crate::view::model_name(storage);
            let code = crate::view::model_code(storage);
            // The attempt this switch replaces; its late snapshot must not reach the new record.
            previous_epoch = current_epoch();
            window
                .global::<Actions>()
                .invoke_connect(id.to_string().into());
            wait(&window, &events, "the next saved record", |window| {
                let app = window.global::<AppState>();
                card(window, id).current
                    && app.get_connection() == ConnectionView::Connected
                    && app.get_device_name().as_str() == name
                    && app.get_device_code().as_str() == code
            });
            expected_opens += 1;
            assert_eq!(expected_opens, opener.opens(), "one open per switch");
            // The previous transport is released before this session is the one the window shows.
            let handles = opener.handles();
            for handle in &handles[..handles.len() - 1] {
                assert!(
                    handle.subscribe().borrow().connection.is_terminal(),
                    "the previous transport is released before the next open"
                );
            }
            assert!(
                !handles
                    .last()
                    .expect("the open session")
                    .subscribe()
                    .borrow()
                    .connection
                    .is_terminal()
            );
            let epoch = current_epoch();
            assert!(epoch > previous_epoch, "each switch is a new attempt");
            // Only the shown record's card is current and carries the confirmed firmware.
            let cards = window.global::<AppState>().get_devices();
            for index in 0..cards.row_count() {
                let shown = cards.row_data(index).expect("the card exists");
                assert!(
                    shown.mac.parse::<usize>().is_ok(),
                    "a card carries a catalog handle, not an address"
                );
                if index == id {
                    continue;
                }
                assert!(!shown.current);
                assert!(
                    shown.firmware.is_empty(),
                    "a confirmed state belongs only to the record it was confirmed for"
                );
            }
            // No address, serial or Bluetooth name of a saved record reaches the card.
            for text in [card(&window, id).name, card(&window, id).code] {
                assert!(!text.contains("00:00:00:00:00:01"));
                assert!(!text.contains("00:00:00:00:00:02"));
                assert!(!text.contains("00:00:00:00:00:03"));
            }
        }

        // A snapshot of the attempt before the last switch cannot replace the shown record's confirmed state.
        let late = a3954_state();
        let stale = SessionView {
            revision: 42,
            generation: 1,
            connection: ConnectionState::Ready(late),
            last_confirmed: Some(late),
            peers: None,
            peer_read_requires_reconnect: false,
        };
        with_backend(|backend| {
            backend.on_event(Event::ViewChanged {
                epoch: previous_epoch,
                view: Arc::new(stale),
            });
        });
        {
            let app = window.global::<AppState>();
            assert_eq!("A3949", app.get_device_code().as_str());
            assert_eq!(
                crate::view::model_name(
                    storage_model(ModelDriver::A3949).expect("the A3949 storage model")
                ),
                app.get_device_name().to_string()
            );
            assert!(card(&window, 1).firmware.is_empty());
        }

        super::stop();
        for handle in opener.handles() {
            assert!(
                handle.subscribe().borrow().connection.is_terminal(),
                "leaving the window releases the open session"
            );
        }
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
                    true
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
    fn displayed_preset(window: &AppWindow, name: &str) -> crate::PresetTarget {
        window
            .global::<AppState>()
            .get_preset_cards()
            .iter()
            .map(|card| card.target)
            .find(|target| target.name.as_str() == name)
            .expect("the displayed preset")
    }

    fn preset_marks(window: &AppWindow) -> Vec<(String, i32)> {
        window
            .global::<AppState>()
            .get_preset_cards()
            .iter()
            .map(|card| (card.target.name.to_string(), card.status))
            .collect()
    }

    fn profile_file(rows: impl IntoIterator<Item = (String, Vec<f64>)>) -> String {
        use openscq30_lib::client::equalizer::{TransferProfile, profiles_json};

        let profiles: Vec<_> = rows
            .into_iter()
            .map(|(name, volume_adjustments)| TransferProfile {
                name,
                volume_adjustments,
            })
            .collect();
        profiles_json(&profiles)
    }

    #[test]
    fn ambiguous_export_leaves_the_file_and_clipboard_untouched_until_selection_changes() {
        use i_slint_backend_testing::{AccessibleRole, ElementHandle};
        use openscl4_profiles::{EqualizerProfile, ProfileKey, ProfileSnapshot, ProfileStore};
        use std::sync::atomic::{AtomicUsize, Ordering};

        element_platform();
        let directory = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(directory.path().join("profiles.json"));
        store
            .replace(&ProfileSnapshot {
                equalizer_profiles: ["Дом", " Дом ", "Офис"]
                    .into_iter()
                    .map(|name| EqualizerProfile {
                        key: ProfileKey {
                            model: "A3954".into(),
                            name: name.into(),
                        },
                        volume_adjustments: vec![0; 8],
                    })
                    .collect(),
                quick_presets: Vec::new(),
            })
            .unwrap();
        let seams = TransferSeams::new(directory.path());
        std::fs::write(seams.export_path(), "original").unwrap();
        *seams.clipboard.lock().unwrap() = Some("original".into());
        let mut transfer = seams.setup();
        let chooser = transfer.save;
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        transfer.save = Arc::new(move || {
            observed.fetch_add(1, Ordering::SeqCst);
            chooser()
        });
        let window = element_window(true, |_| {});
        let events = start_for_test_with(
            &window,
            Arc::new(VirtualTestOpener::new()),
            TestSeams::default().setup_with_transfer(
                TrayBinding::presence(false, false, true),
                test_config(),
                super::super::profiles::Store::open(store),
                transfer,
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        window
            .window()
            .set_size(slint::LogicalSize::new(1680., 5000.));
        let state = window.global::<AppState>();
        state.set_page(Page::Equalizer);
        let actions = window.global::<Actions>();
        assert_eq!(state.get_eq_export_count(), 3);
        assert!(state.get_eq_export_conflict());
        actions.invoke_eq_export_copy();
        assert_eq!(seams.clipboard.lock().unwrap().as_deref(), Some("original"));
        actions.invoke_eq_export_file();
        for (locale, warning) in [
            (
                "en",
                "If names differ only by surrounding spaces, select one profile at a time. Skip unnamed profiles.",
            ),
            (
                "ru",
                "Если имена отличаются только пробелами по краям, выбирайте по одному профилю. Пропустите профили без имени.",
            ),
        ] {
            slint::select_bundled_translation(locale).unwrap();
            i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(1));
            assert!(has_label(&window, warning), "missing warning {warning}");
            for label in ["“ Дом ”", "Дом", "Офис"] {
                for role in [AccessibleRole::Button, AccessibleRole::Checkbox] {
                    let mut rows = ElementHandle::find_by_accessible_label(&window, label);
                    assert!(
                        rows.any(|row| row.accessible_role() == Some(role)),
                        "{role:?} {label}"
                    );
                }
            }
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            std::fs::read_to_string(seams.export_path()).unwrap(),
            "original"
        );

        actions.invoke_eq_export_choose("Дом".into(), false);
        assert!(!state.get_eq_export_conflict());
        actions.invoke_eq_export_copy();
        let copied = seams.clipboard.lock().unwrap().clone().unwrap();
        let preview = app_transfer::import_preview(&copied, None, &[]).unwrap();
        assert_eq!(preview.profiles.len(), 2);
        assert_eq!(preview.profiles[0].name, " Дом ");
        actions.invoke_eq_export_choose("Офис".into(), false);
        actions.invoke_eq_export_file();
        wait(&window, &events, "single export", |window| {
            window.global::<AppState>().get_transfer_note() == TransferNote::FileSaved
        });
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let saved = std::fs::read_to_string(seams.export_path()).unwrap();
        let preview = app_transfer::import_preview(&saved, None, &[]).unwrap();
        assert_eq!(preview.profiles.len(), 1);
        assert_eq!(preview.profiles[0].name, " Дом ");
        ElementHandle::find_by_accessible_label(&window, "“ Дом ”")
            .find(|row| row.accessible_checked() == Some(true))
            .expect("checked export row for the padded key")
            .invoke_accessible_default_action();
        assert_eq!(state.get_eq_export_count(), 0);
        super::stop();
    }

    #[test]
    fn source_panel_heading_and_sound_mode_action_match_the_window_language() {
        element_platform();
        let files = tempfile::tempdir().unwrap();
        let (_directory, window, _events) = migrated_window_on(
            element_window(true, |_| {}),
            TransferSeams::new(files.path()).setup(),
            Arc::new(VirtualTestOpener::new()),
        );
        window
            .window()
            .set_size(slint::LogicalSize::new(1680., 3000.));
        let actions = window.global::<Actions>();
        let localized = window.global::<LocalizedText>();
        for (locale, sources, mode, intro) in [
            (
                "en",
                "Sources",
                "Sound mode",
                "Choose which modes the “Sound mode” action cycles through.",
            ),
            (
                "ru",
                "Источники",
                "Режим звука",
                "Выберите режимы, которые переключает действие «Режим звука».",
            ),
        ] {
            slint::select_bundled_translation(locale).unwrap();
            actions.invoke_navigate(Page::Connections);
            i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(1));
            assert!(has_label(&window, sources), "missing heading {sources}");
            actions.invoke_navigate(Page::Controls);
            i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(1));
            for value in ["Sound mode", "Ambient sound mode"] {
                assert_eq!(localized.invoke_option(value.into()).as_str(), mode);
            }
            assert!(has_label(&window, intro), "missing note {intro}");
        }
        super::stop();
    }

    #[test]
    fn import_feedback_reports_the_committed_count_in_both_languages() {
        use i_slint_backend_testing::mock_elapsed_time;

        element_platform();
        let files = tempfile::tempdir().unwrap();
        let seams = TransferSeams::new(files.path());
        let (_directory, window, _events) = migrated_window_on(
            element_window(true, |_| {}),
            seams.setup(),
            Arc::new(VirtualTestOpener::new()),
        );
        let state = window.global::<AppState>();
        state.set_page(Page::Equalizer);
        // Slint omits clipped items from the accessibility tree. Keep the transfer panel in view.
        window
            .window()
            .set_size(slint::LogicalSize::new(1680., 3000.));
        assert!(state.get_has_saved_profiles());
        let actions = window.global::<Actions>();
        let preview = |count: usize| {
            let rows = (0..count).map(|index| (format!("Test {index}"), vec![1.0; 8]));
            *seams.clipboard.lock().unwrap() = Some(profile_file(rows));
            actions.invoke_eq_import_paste();
            assert!(state.get_importing() && !state.get_import_blocked());
        };
        // Cancel closes the dialog. A late confirmation must leave the library intact.
        preview(1);
        state.set_importing(false);
        actions.invoke_eq_import();
        assert_eq!(vec![PROFILE.to_owned()], saved_profile_names(&window));
        assert_eq!(crate::ToastKind::None, state.get_toast());
        for (count, en, ru) in [
            (1, "Imported 1 profile", "Импортирован 1 профиль"),
            (2, "Imported 2 profiles", "Импортировано 2 профиля"),
            (2, "Imported 2 profiles", "Импортировано 2 профиля"),
            (5, "Imported 5 profiles", "Импортировано 5 профилей"),
        ] {
            preview(count);
            actions.invoke_eq_import();
            assert_eq!(TransferNote::Imported, state.get_transfer_note());
            assert_eq!(crate::ToastKind::Imported, state.get_toast());
            assert_eq!(count + 1, saved_profile_names(&window).len());
            mock_elapsed_time(Duration::from_secs(1));
            for (locale, text) in [("en", en), ("ru", ru)] {
                slint::select_bundled_translation(locale).unwrap();
                let labels =
                    i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, text);
                assert_eq!(
                    2,
                    labels.count(),
                    "panel and toast must both say {text}, page {:?}, transfer panel {}, count {}",
                    state.get_page(),
                    has_label(&window, "Import and export"),
                    state.get_toast_count()
                );
            }
        }
        slint::select_bundled_translation("en").unwrap();
        with_backend(|backend| backend.library.detach(&window));
        assert_eq!(crate::ToastKind::None, state.get_toast());
        assert_eq!(TransferNote::None, state.get_transfer_note());
        super::stop();
    }

    #[test]
    fn import_feedback_survives_the_previous_notifications_deadline() {
        use super::super::app_preferences::toast;
        use crate::ToastKind;
        use i_slint_backend_testing::mock_elapsed_time;

        element_platform();
        let window = element_window(true, |_| {});
        let state = window.global::<AppState>();
        for (count, kind) in [
            (2, ToastKind::Imported),
            (1, ToastKind::Imported),
            (0, ToastKind::Copied),
            (0, ToastKind::PresetApplied),
        ] {
            state.set_toast_count(1);
            toast(&window, ToastKind::Imported);
            mock_elapsed_time(Duration::from_secs(1));
            state.set_toast_count(count);
            toast(&window, kind);
            mock_elapsed_time(Duration::from_secs(2));
            assert_eq!(kind, state.get_toast());
            assert_eq!(count, state.get_toast_count());
            mock_elapsed_time(Duration::from_millis(999));
            assert_eq!(kind, state.get_toast());
            mock_elapsed_time(Duration::from_millis(1));
            assert_eq!(ToastKind::None, state.get_toast());
        }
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
        let import_path = directory.path().join("import.backup");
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
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test_with(
            &window,
            opener,
            TestSeams::default().setup_with_transfer(
                TrayBinding::presence(false, false, true),
                test_config(),
                library,
                seams.setup(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();
        actions.invoke_copy("01.58".into());
        assert_eq!(Some("01.58"), seams.clipboard.lock().unwrap().as_deref());
        assert_eq!(
            crate::ToastKind::Copied,
            window.global::<AppState>().get_toast()
        );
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
        actions.invoke_set_live_equalizer(0, gain);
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
        assert_eq!(1, window.global::<AppState>().get_toast_count());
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
        assert!(
            window
                .global::<AppState>()
                .get_import_items()
                .iter()
                .all(|item| item.status == 1)
        );
        actions.invoke_eq_import();
        wait(&window, &events, "the re-imported profiles", |window| {
            let app = window.global::<AppState>();
            app.get_eq_profiles().row_count() == 2
                && app.get_transfer_note() == TransferNote::Imported
                && app.get_transfer_count() == 2
        });

        // A file that is not a profiles file is a typed note and leaves the library as it was.
        assert_eq!(2, window.global::<AppState>().get_toast_count());
        let last_success = window.global::<AppState>().get_toast_revision();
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
        assert_eq!(
            last_success,
            window.global::<AppState>().get_toast_revision()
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

    fn assert_stale_edits_refused(window: &AppWindow, stale: crate::PresetTarget) {
        let state = window.global::<AppState>();
        let actions = window.global::<Actions>();
        let current = displayed_preset(window, PRESET);
        assert_ne!(current, stale);
        let before = tray_panel_view().presets;
        let marks = preset_marks(window);

        actions.invoke_preset_edit(PRESET.into());
        actions.invoke_set_quick_preset_field_enabled(
            stale.clone(),
            "manualNoiseCanceling".into(),
            false,
        );
        assert!(state.get_preset_selection_expired());
        assert_eq!(state.get_editing_preset().as_str(), PRESET);
        assert_eq!(current, displayed_preset(window, PRESET));
        assert_eq!(before, tray_panel_view().presets);
        assert_eq!(marks, preset_marks(window));

        actions.invoke_preset_edit("".into());
        assert!(!state.get_preset_selection_expired());
        actions.invoke_delete_quick_preset(stale);
        assert!(state.get_preset_selection_expired());
        assert_eq!(current, displayed_preset(window, PRESET));
        assert_eq!(before, tray_panel_view().presets);
        assert_eq!(marks, preset_marks(window));
    }

    #[test]
    fn a_stale_edit_preserves_the_applied_mark_on_an_identical_local_replacement() {
        let (directory, window, events, _opener) = migrated_window();
        let actions = window.global::<Actions>();
        let store = openscl4_profiles::ProfileStore::new(super::super::migration::destination(
            directory.path(),
        ));
        let read = || store.load_versioned_library().unwrap().unwrap();
        actions.invoke_save_quick_preset(PRESET.into(), true);
        let stale = displayed_preset(&window, PRESET);
        let before = read();
        actions.invoke_save_quick_preset(PRESET.into(), true);
        assert_eq!(before.library, read().library);
        actions.invoke_apply_stored_quick_preset(PRESET.into());
        wait(
            &window,
            &events,
            "the current preset marked as applied",
            |w| preset_card_status(w, PRESET) == Some(2),
        );
        let latest = read();
        assert_stale_edits_refused(&window, stale);
        assert_eq!(read(), latest);
        super::stop();
    }

    fn show_seventh_revision(
        window: &AppWindow,
        store: &openscl4_profiles::ProfileStore,
    ) -> openscl4_profiles::VersionedLibrary {
        // The migrated preset starts at revision one. Six edits restore the original settings.
        let actions = window.global::<Actions>();
        for edit in 0..6 {
            actions.invoke_set_quick_preset_field_enabled(
                displayed_preset(window, PRESET),
                "manualNoiseCanceling".into(),
                edit % 2 == 1,
            );
        }
        let shown = store.load_versioned_library().unwrap().unwrap();
        let old = shown
            .library
            .snapshot
            .quick_preset("A3954", PRESET)
            .unwrap();
        assert_eq!(shown.quick_preset_revision(&old.key), Some(7));
        shown
    }

    fn remove_preset_externally(
        store: &openscl4_profiles::ProfileStore,
        name: &str,
    ) -> openscl4_profiles::ProfileLibrary {
        let saved = store.load_versioned_library().unwrap().unwrap().library;
        let mut removed = saved.clone();
        removed
            .snapshot
            .quick_presets
            .retain(|p| p.key.model != "A3954" || p.key.name != name);
        store.replace_library(&removed).unwrap();
        saved
    }

    fn recreate_preset_externally(store: &openscl4_profiles::ProfileStore, name: &str) {
        let saved = remove_preset_externally(store, name);
        store.replace_library(&saved).unwrap();
    }

    #[test]
    fn a_preset_created_elsewhere_requires_confirmation_before_replacement() {
        let (directory, window, events, _opener) = migrated_window();
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();
        let store = openscl4_profiles::ProfileStore::new(super::super::migration::destination(
            directory.path(),
        ));
        let read = || store.load_versioned_library().unwrap().unwrap();
        actions.invoke_apply_stored_quick_preset(PRESET.into());
        wait(&window, &events, "the applied record", |w| {
            preset_card_status(w, PRESET) == Some(2)
        });
        let applied = displayed_preset(&window, PRESET);
        state.set_creating_preset(true);

        // The name was free when the dialog opened. A second writer takes it first.
        let mut latest = read().library;
        let mut other = latest
            .snapshot
            .quick_preset("A3954", PRESET)
            .unwrap()
            .clone();
        other.key.name = "Дома".into();
        let curve = other
            .fields
            .iter_mut()
            .find(|f| f.setting_id == "volumeAdjustments")
            .unwrap();
        curve.is_enabled = false;
        curve.value = openscl4_profiles::PresetValue::I16Vec(vec![25; 10]);
        latest.snapshot.quick_presets.push(other);
        store.replace_library(&latest).unwrap();
        let before = read();
        assert_eq!(preset_card_status(&window, "Дома"), None);

        actions.invoke_save_quick_preset(" Дома ".into(), false);
        assert_eq!(state.get_preset_create_problem(), 2);
        assert_eq!(state.get_preset_existing(), "Дома");
        assert!(state.get_creating_preset());
        assert!(state.get_editing_preset().is_empty());
        assert_eq!(read(), before);
        assert_eq!(displayed_preset(&window, PRESET), applied);
        assert_preset_mark(&window, Some(TrayPresetState::AppliedLast));
        let shown = displayed_preset(&window, "Дома");

        actions.invoke_save_quick_preset(" Дома ".into(), true);
        assert!(!state.get_creating_preset());
        assert!(!state.get_preset_selection_expired());
        assert_ne!(displayed_preset(&window, "Дома"), shown);
        let after = read();
        let replaced = after
            .library
            .snapshot
            .quick_preset("A3954", "Дома")
            .unwrap();
        let curve = replaced
            .fields
            .iter()
            .find(|f| f.setting_id == "volumeAdjustments")
            .unwrap();
        assert!(!curve.is_enabled);
        assert_ne!(
            curve.value,
            openscl4_profiles::PresetValue::I16Vec(vec![25; 10])
        );
        assert_preset_mark(&window, Some(TrayPresetState::AppliedLast));
        super::stop();
    }

    #[test]
    fn a_recreated_preset_cannot_be_overwritten_by_the_old_replace_dialog() {
        assert_old_replace_dialog_refused(false);
    }

    #[test]
    fn a_profile_refresh_cannot_retarget_an_open_preset_replace_dialog() {
        assert_old_replace_dialog_refused(true);
    }

    fn assert_old_replace_dialog_refused(refresh: bool) {
        let (directory, window, _events, _opener) = migrated_window();
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();
        let store = openscl4_profiles::ProfileStore::new(super::super::migration::destination(
            directory.path(),
        ));
        let shown = displayed_preset(&window, PRESET);
        state.set_creating_preset(true);
        actions.invoke_save_quick_preset(PRESET.into(), false);
        assert_eq!(state.get_preset_create_problem(), 2);
        recreate_preset_externally(&store, PRESET);
        if refresh {
            actions.invoke_save_equalizer_profile("Saved curve".into(), false);
            assert_ne!(shown, displayed_preset(&window, PRESET));
        }
        let before = store.load_versioned_library().unwrap();
        actions.invoke_save_quick_preset(PRESET.into(), true);
        assert!(state.get_preset_selection_expired());
        assert!(!state.get_creating_preset());
        assert_eq!(state.get_preset_create_problem(), 0);
        assert_ne!(shown, displayed_preset(&window, PRESET));
        assert_eq!(store.load_versioned_library().unwrap(), before);
        super::stop();
    }

    #[test]
    fn loading_a_deleted_preset_closes_the_expired_editor() {
        let (directory, window, _events, _opener) = migrated_window();
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();
        let store = openscl4_profiles::ProfileStore::new(super::super::migration::destination(
            directory.path(),
        ));
        actions.invoke_preset_edit(PRESET.into());
        assert_eq!(state.get_editing_preset(), PRESET);
        remove_preset_externally(&store, PRESET);
        let before = store.load_versioned_library().unwrap();
        actions.invoke_preset_load(PRESET.into());
        assert!(state.get_preset_selection_expired());
        assert!(state.get_editing_preset().is_empty());
        assert_eq!(preset_card_status(&window, PRESET), None);
        assert_eq!(store.load_versioned_library().unwrap(), before);
        super::stop();
    }

    #[test]
    fn a_recreated_preset_refuses_the_previous_records_retry_after_refresh() {
        let (directory, window, events, _opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        let target = displayed_preset(&window, PRESET);
        let store = openscl4_profiles::ProfileStore::new(
            directory.path().join("preset-fault-profiles.json"),
        );
        recreate_preset_externally(&store, PRESET);
        window
            .global::<Actions>()
            .invoke_delete_quick_preset(target);
        assert!(window.global::<AppState>().get_preset_selection_expired());
        let frames_before = ledger.frames().len();
        press_stale_retry(&window, &ledger, frames_before);
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));
        super::stop();
    }

    #[test]
    fn a_recreated_preset_cannot_inherit_the_applied_mark_or_tray_request() {
        check_recreated_preset_mark(false);
    }

    #[test]
    fn a_recreated_preset_cannot_inherit_an_in_flight_confirmation() {
        check_recreated_preset_mark(true);
    }

    fn check_recreated_preset_mark(in_flight: bool) {
        let (directory, window, events, _opener) = migrated_window();
        let actions = window.global::<Actions>();
        let store = openscl4_profiles::ProfileStore::new(super::super::migration::destination(
            directory.path(),
        ));
        let read = || store.load_versioned_library().unwrap().unwrap();
        let shown = show_seventh_revision(&window, &store);
        let old = shown
            .library
            .snapshot
            .quick_preset("A3954", PRESET)
            .unwrap();
        let target = displayed_preset(&window, PRESET);
        let admitted = tray_panel_view()
            .admit(TrayPanelAction::ApplyStoredQuickPreset(PRESET.into()))
            .unwrap();
        assert!(tray_apply_stored_quick_preset_request(&admitted));
        if in_flight {
            assert!(tray_panel_view().pending_preset.is_some());
        } else {
            wait(&window, &events, "the applied record", |w| {
                preset_card_status(w, PRESET) == Some(2)
            });
        }
        recreate_preset_externally(&store, PRESET);
        let newer = read();
        assert_eq!(newer.quick_preset_revision(&old.key), Some(8));
        actions.invoke_delete_quick_preset(target);
        assert!(window.global::<AppState>().get_preset_selection_expired());
        assert_eq!(newer, read());
        wait(&window, &events, "the first record's confirmation", |_| {
            tray_panel_view().pending_preset.is_none()
        });
        assert_preset_mark(&window, Some(TrayPresetState::MatchesCurrent));
        assert!(!tray_panel_view().still_admits(&admitted));
        assert!(!tray_apply_stored_quick_preset_request(&admitted));
        super::stop();
    }

    #[test]
    fn a_profile_save_retires_retry_after_a_preset_is_recreated() {
        let (directory, window, events, _opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        let store = openscl4_profiles::ProfileStore::new(
            directory.path().join("preset-fault-profiles.json"),
        );
        let old = displayed_preset(&window, PRESET);
        recreate_preset_externally(&store, PRESET);
        window
            .global::<Actions>()
            .invoke_save_equalizer_profile("Saved curve".into(), false);
        assert_ne!(old, displayed_preset(&window, PRESET));
        press_stale_retry(&window, &ledger, ledger.frames().len());
        super::stop();
    }

    #[test]
    fn a_profile_save_cannot_transfer_an_applied_mark_to_a_recreated_preset() {
        profile_save_after_recreation(false);
    }

    #[test]
    fn a_profile_save_cannot_transfer_a_late_confirmation_to_a_recreated_preset() {
        profile_save_after_recreation(true);
    }

    fn profile_save_after_recreation(in_flight: bool) {
        let (directory, window, events, _opener) = migrated_window();
        let actions = window.global::<Actions>();
        let store = openscl4_profiles::ProfileStore::new(super::super::migration::destination(
            directory.path(),
        ));
        let original = displayed_preset(&window, PRESET);
        let admitted = tray_panel_view()
            .admit(TrayPanelAction::ApplyStoredQuickPreset(PRESET.into()))
            .unwrap();
        actions.invoke_apply_stored_quick_preset(PRESET.into());
        if in_flight {
            assert!(tray_panel_view().pending_preset.is_some());
        } else {
            wait(&window, &events, "the applied record", |w| {
                preset_card_status(w, PRESET) == Some(2)
            });
        }
        recreate_preset_externally(&store, PRESET);
        // A profile save refreshes the same library without editing this preset.
        actions.invoke_save_equalizer_profile("Saved curve".into(), false);
        assert_ne!(original, displayed_preset(&window, PRESET));
        wait(&window, &events, "the original confirmation", |_| {
            tray_panel_view().pending_preset.is_none()
        });
        assert_status_case(&window, PRESET, "retired");
        assert!(!tray_panel_view().still_admits(&admitted));
        assert!(!tray_apply_stored_quick_preset_request(&admitted));
        super::stop();
    }

    #[test]
    fn identical_presets_only_mark_the_record_applied_on_this_connection() {
        let opener = Arc::new(RecordingOpener::new());
        let ledger = opener.ledger();
        let (directory, window, events) = migrated_window_with(silent_transfer(), opener);
        let actions = window.global::<Actions>();
        for name in ["p", "q"] {
            actions.invoke_save_quick_preset(name.into(), false);
            actions.invoke_preset_edit("".into());
        }
        let before = ledger.frames();
        actions.invoke_navigate(Page::Presets);
        assert_status_case(&window, "p", "opened");
        assert_status_case(&window, "q", "opened");
        assert_eq!(
            before,
            ledger.frames(),
            "opening the list must not read the device"
        );
        actions.invoke_apply_stored_quick_preset("q".into());
        wait(&window, &events, "the window application", |_| {
            tray_panel_view().pending_preset.is_none()
        });
        assert_status_case(&window, "q", "applied");
        assert_status_case(&window, "p", "identicalPeer");
        assert!(tray_apply_stored_quick_preset("p"));
        wait(&window, &events, "the tray application", |_| {
            tray_panel_view().pending_preset.is_none()
        });
        assert_status_case(&window, "p", "applied");
        assert_status_case(&window, "q", "identicalPeer");

        // A later success belongs to the old Q. It supersedes P but not a single
        // record in the refreshed list owns that confirmation.
        let store = openscl4_profiles::ProfileStore::new(super::super::migration::destination(
            directory.path(),
        ));
        let old = displayed_preset(&window, "q");
        actions.invoke_apply_stored_quick_preset("q".into());
        assert!(tray_panel_view().pending_preset.is_some());
        recreate_preset_externally(&store, "q");
        actions.invoke_save_equalizer_profile("Saved curve".into(), false);
        assert_ne!(old, displayed_preset(&window, "q"));
        wait(&window, &events, "the old Q confirmation", |_| {
            tray_panel_view().pending_preset.is_none()
        });
        assert_status_case(&window, "p", "retired");
        assert_status_case(&window, "q", "retired");
        super::stop();
    }

    #[test]
    fn a_stale_edit_of_another_record_keeps_the_applied_mark_and_revision() {
        let (directory, window, events, _opener) = migrated_window();
        let actions = window.global::<Actions>();
        let store = openscl4_profiles::ProfileStore::new(super::super::migration::destination(
            directory.path(),
        ));
        actions.invoke_save_quick_preset("Другой".into(), false);
        actions.invoke_preset_edit("".into());
        actions.invoke_apply_stored_quick_preset(PRESET.into());
        wait(&window, &events, "the applied record", |w| {
            preset_card_status(w, PRESET) == Some(2)
        });
        let applied = displayed_preset(&window, PRESET);
        let other = displayed_preset(&window, "Другой");
        recreate_preset_externally(&store, "Другой");
        actions.invoke_delete_quick_preset(other.clone());
        assert!(window.global::<AppState>().get_preset_selection_expired());
        assert_ne!(other, displayed_preset(&window, "Другой"));
        assert_eq!(applied, displayed_preset(&window, PRESET));
        assert_preset_mark(&window, Some(TrayPresetState::AppliedLast));
        super::stop();
    }

    #[test]
    fn a_stale_delete_cannot_remove_a_replaced_preset() {
        assert_stale_preset_action(true, false);
    }

    #[test]
    fn a_stale_toggle_cannot_edit_a_replaced_preset() {
        assert_stale_preset_action(false, false);
    }

    #[test]
    fn a_stale_delete_cannot_remove_an_identical_recreated_preset() {
        assert_stale_preset_action(true, true);
    }

    #[test]
    fn a_stale_toggle_cannot_edit_an_identical_recreated_preset() {
        assert_stale_preset_action(false, true);
    }

    fn assert_stale_preset_action(delete: bool, recreate: bool) {
        use openscl4_profiles::ProfileStore;

        let (directory, window, _events, _opener) = migrated_window();
        let state = window.global::<AppState>();
        state.set_page(Page::Presets);
        let actions = window.global::<Actions>();
        let store = ProfileStore::new(super::super::migration::destination(directory.path()));
        let read = || store.load_versioned_library().unwrap().unwrap();
        actions.invoke_preset_edit(PRESET.into());
        let shown = show_seventh_revision(&window, &store);
        let old = shown
            .library
            .snapshot
            .quick_preset("A3954", PRESET)
            .unwrap();
        let selected = displayed_preset(&window, PRESET);
        let row = state
            .get_preset_groups()
            .iter()
            .flat_map(|group| group.fields.iter().collect::<Vec<_>>())
            .find(|field| field.id.as_str() == "manualNoiseCanceling")
            .unwrap();
        assert_eq!(row.target, selected);
        if delete {
            actions.invoke_preset_edit("".into());
            state.set_deleting_preset(selected.clone());
        }

        // A second writer changes the store without changing the session snapshot.
        if recreate {
            recreate_preset_externally(&store, PRESET);
        } else {
            let mut replacement = shown.library.clone();
            let fields = &mut replacement
                .snapshot
                .quick_presets
                .iter_mut()
                .find(|p| p.key == old.key)
                .unwrap()
                .fields;
            fields
                .iter_mut()
                .find(|field| field.setting_id == "volumeAdjustments")
                .unwrap()
                .is_enabled = false;
            store.replace_library(&replacement).unwrap();
        }
        let newer = read();
        assert_eq!(newer.quick_preset_revision(&old.key), Some(8));

        if delete {
            actions.invoke_delete_quick_preset(state.get_deleting_preset());
        } else {
            actions.invoke_set_quick_preset_field_enabled(row.target, row.id, false);
        }
        assert_eq!(
            read(),
            newer,
            "the newer preset must survive a stale action"
        );
        assert!(state.get_preset_selection_expired());
        let current = displayed_preset(&window, PRESET);
        assert_ne!(current, selected);

        let submit = || {
            if delete {
                actions.invoke_delete_quick_preset(current.clone());
            } else {
                actions.invoke_set_quick_preset_field_enabled(
                    current.clone(),
                    "manualNoiseCanceling".into(),
                    false,
                );
            }
        };
        submit();
        assert!(!state.get_preset_selection_expired());
        let once = read();
        let saved = once.library.snapshot.quick_preset("A3954", PRESET);
        if delete {
            assert!(saved.is_none());
        } else {
            assert_eq!(once.quick_preset_revision(&old.key), Some(9));
            assert!(
                !saved
                    .unwrap()
                    .fields
                    .iter()
                    .find(|f| f.setting_id == "manualNoiseCanceling")
                    .unwrap()
                    .is_enabled
            );
        }
        submit();
        assert!(state.get_preset_selection_expired());
        assert_eq!(
            read(),
            once,
            "a repeated action cannot edit a later version"
        );
        super::stop();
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
        for _ in 0..2 {
            actions.invoke_set_quick_preset_field_enabled(
                displayed_preset(&window, PRESET),
                "manualNoiseCanceling".into(),
                false,
            );
            assert_eq!(0, window.global::<AppState>().get_preset_skipped());
        }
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
        actions.invoke_apply_stored_quick_preset(PRESET.into());
        wait(&window, &events, "the applied preset", |window| {
            preset_marks(window)
                .iter()
                .any(|(name, status)| name == PRESET && *status == 2)
        });

        assert_status_case(&window, PRESET, "disabledMismatch");
        // A preset created from the confirmed values matches them without having been applied: one mark each.
        actions.invoke_save_quick_preset("Второй".into(), false);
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
        actions.invoke_set_live_equalizer(0, gain);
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
        actions.invoke_apply_stored_quick_preset(PRESET.into());
        wait(&window, &events, "the partial preset result", |window| {
            window.global::<AppState>().get_preset_partial()
        });
        {
            let app = window.global::<AppState>();
            assert_eq!(
                crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
                app.get_error_message().key.as_str(),
                "the write was sent and not confirmed, so its current value is unknown"
            );
            assert_eq!(
                crate::messages::SUBJECT_SOUND_MODE,
                app.get_error_message().arg0.as_str(),
                "the banner names the field that was not confirmed by its catalog noun"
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

    /// The three feature branches meet on one ordinary window: a saved record opens through the test opener, an app
    /// setting changes live, and an imported profile plus an edited preset are applied through the one session.
    #[test]
    fn the_joint_appwindow_smoke_opens_a_saved_record_changes_a_setting_and_applies_an_imported_preset()
     {
        use openscq30_lib::client::equalizer::{TransferProfile, profiles_json};

        // The ordinary start opens the existing window; the developer opt-in never selects the old pilot window.
        assert_eq!(Interface::Window, interface_from(false));

        let transfer_directory = tempfile::tempdir().expect("temporary transfer directory");
        let seams = TransferSeams::new(transfer_directory.path());
        let import_path = transfer_directory.path().join("joint.json");
        let imported = TransferProfile {
            name: "Совместный".to_owned(),
            volume_adjustments: vec![-12.0, 0.0, 13.4, 0.0, 0.0, 0.0, 0.0, 0.0],
        };
        std::fs::write(&import_path, profiles_json(std::slice::from_ref(&imported)))
            .expect("the test writes the profiles file");
        seams.choose_import(&import_path);

        let opener = Arc::new(VirtualTestOpener::new());
        let (_directory, window, events) =
            migrated_window_with(seams.setup(), Arc::clone(&opener) as Arc<dyn SessionOpener>);
        let actions = window.global::<Actions>();
        assert_eq!(vec![PROFILE.to_owned()], saved_profile_names(&window));
        assert_eq!(1, opener.opens(), "the virtual entry opened once");

        // The saved record is selected through the existing card and confirmed by its own session.
        actions.invoke_connect("1".to_string().into());
        wait(&window, &events, "the joint saved record", |window| {
            card(window, 1).current
                && window.global::<AppState>().get_connection() == ConnectionView::Connected
        });
        assert_eq!(2, opener.opens(), "one open per selection");
        assert!(
            opener.handles()[0]
                .subscribe()
                .borrow()
                .connection
                .is_terminal()
        );

        // A live application setting changes without opening another session.
        let before_theme = window.global::<AppState>().get_app_theme();
        let next_theme = if before_theme == 0 { 2 } else { 0 };
        actions.invoke_set_app_theme(next_theme);
        assert_eq!(
            next_theme,
            window.global::<AppState>().get_app_theme(),
            "the page shows the changed theme"
        );
        assert_eq!(2, opener.opens(), "a live setting keeps the one session");

        // The imported equalizer profile is written to the active store and published on the same page.
        actions.invoke_eq_import_file();
        wait(&window, &events, "the joint import preview", |window| {
            let app = window.global::<AppState>();
            app.get_importing() && app.get_import_items().row_count() == 1
        });
        actions.invoke_eq_import();
        wait(&window, &events, "the joint imported profile", |window| {
            let app = window.global::<AppState>();
            app.get_transfer_note() == TransferNote::Imported
                && app.get_eq_profiles().row_count() == 2
        });
        assert_eq!(
            vec![PROFILE.to_owned(), "Совместный".to_owned()],
            saved_profile_names(&window)
        );

        // The migrated preset's stored field is edited and the preset is applied through the same session.
        actions.invoke_preset_edit(PRESET.into());
        actions.invoke_set_quick_preset_field_enabled(
            displayed_preset(&window, PRESET),
            "manualNoiseCanceling".into(),
            false,
        );
        actions.invoke_preset_load(PRESET.into());
        actions.invoke_preset_edit("".into());
        actions.invoke_apply_stored_quick_preset(PRESET.into());
        wait(&window, &events, "the joint applied preset", |window| {
            preset_marks(window)
                .iter()
                .any(|(name, status)| name == PRESET && *status == 2)
        });

        // All three changes are still on the one window and its one active session.
        let app = window.global::<AppState>();
        assert_eq!(next_theme, app.get_app_theme());
        assert_eq!(
            vec![PROFILE.to_owned(), "Совместный".to_owned()],
            saved_profile_names(&window)
        );
        assert_eq!(
            2,
            opener.opens(),
            "the joint scenario opened no extra session"
        );
        let handles = opener.handles();
        assert!(handles[0].subscribe().borrow().connection.is_terminal());
        assert!(!handles[1].subscribe().borrow().connection.is_terminal());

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
                base_label: "P30i".to_owned(),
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
                lifecycle::start_virtual_session(entry.model)
                    .expect("the test model has a virtual responder")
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

        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));
        let seams = TransferSeams::new(directory.path());
        let library = crate::pilot::open_library(directory.path());
        let window = seeded_headless_window();
        let events = start_for_test_with(
            &window,
            Arc::new(VirtualTestOpener::new()),
            TestSeams::default().setup_with_transfer(
                TrayBinding::presence(false, false, true),
                test_config(),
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
            std::fs::write(&path, profile_file([(name.to_owned(), gains)]))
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
            assert_eq!(
                crate::ToastKind::None,
                window.global::<AppState>().get_toast()
            );
        }

        // A directory in place of the store makes replacement fail on both Windows and Unix.
        let backup = directory.path().join("before.json");
        std::fs::rename(&store_path, &backup).unwrap();
        std::fs::create_dir(&store_path).unwrap();
        *seams.clipboard.lock().unwrap() = Some(profile_file([("Refused".into(), vec![0.0; 8])]));
        let actions = window.global::<Actions>();
        actions.invoke_eq_import_paste();
        assert!(!window.global::<AppState>().get_import_blocked());
        actions.invoke_eq_import();
        let state = window.global::<AppState>();
        assert_eq!(TransferNote::StoreFailed, state.get_transfer_note());
        assert_eq!(crate::ToastKind::None, state.get_toast());
        assert_eq!(vec![PROFILE.to_owned()], saved_profile_names(&window));
        let after = ProfileStore::new(backup)
            .load()
            .expect("the store still reads")
            .expect("the store still exists");
        assert_eq!(before, after, "a blocked import changes no stored record");
        super::stop();
    }

    fn padded_profile_store(path: &std::path::Path) -> openscl4_profiles::ProfileStore {
        use openscl4_profiles::{EqualizerProfile, ProfileKey, ProfileSnapshot, ProfileStore};

        let store = ProfileStore::new(path);
        let initial = ProfileSnapshot {
            equalizer_profiles: vec![EqualizerProfile {
                key: ProfileKey {
                    model: "A3954".into(),
                    name: " Дом ".into(),
                },
                volume_adjustments: vec![80; 8],
            }],
            quick_presets: Vec::new(),
        };
        store.replace(&initial).unwrap();
        store
    }

    #[test]
    fn concurrent_profile_replacement_requires_a_new_confirmation_for_the_current_key() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let store = padded_profile_store(&path);
        let (_temp, window, _events, _opener, _ledger) = recording_tray_window(
            super::super::profiles::Store::open(openscl4_profiles::ProfileStore::new(&path)),
        );
        let state = window.global::<AppState>();
        let actions = window.global::<Actions>();
        state.set_eq_saving(true);
        actions.invoke_save_equalizer_profile("Дом".into(), false);
        assert_eq!(state.get_eq_save_existing().as_str(), " Дом ");

        let mut external = store.load().unwrap().unwrap();
        let mut exact = external.equalizer_profiles[0].clone();
        exact.key.name = "Дом".into();
        exact.volume_adjustments = vec![40; 8];
        external.equalizer_profiles.push(exact);
        store.replace(&external).unwrap();

        actions.invoke_save_equalizer_profile("Дом".into(), true);
        assert_eq!(store.load().unwrap().as_ref(), Some(&external));
        assert!(state.get_eq_saving());
        assert_eq!(state.get_eq_save_state(), ProfileSaveState::Failed);
        assert_eq!(state.get_transfer_note(), TransferNote::ProfileConflict);
        assert!(state.get_eq_save_existing().is_empty());
        assert_eq!(saved_profile_names(&window), [" Дом ", "Дом"]);

        actions.invoke_save_equalizer_profile(
            "Дом".into(),
            state.get_eq_save_state() == ProfileSaveState::ConfirmReplace,
        );
        assert_eq!(state.get_eq_save_state(), ProfileSaveState::ConfirmReplace);
        assert_eq!(state.get_eq_save_existing().as_str(), "Дом");
        assert_eq!(store.load().unwrap(), Some(external));
        actions.invoke_save_equalizer_profile("Дом".into(), true);
        assert!(!state.get_eq_saving());
        assert_eq!(state.get_transfer_note(), TransferNote::None);
        let saved = store.load().unwrap().unwrap();
        assert_eq!(
            saved
                .equalizer_profile("A3954", " Дом ")
                .unwrap()
                .volume_adjustments,
            [80; 8]
        );
        assert_ne!(
            saved
                .equalizer_profile("A3954", "Дом")
                .unwrap()
                .volume_adjustments,
            [40; 8]
        );
        super::stop();
    }

    #[test]
    fn concurrent_profile_edit_refuses_deletion_and_refreshes_the_visible_curve() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let store = padded_profile_store(&path);
        let (_temp, window, _events, _opener, _ledger) = recording_tray_window(
            super::super::profiles::Store::open(openscl4_profiles::ProfileStore::new(&path)),
        );
        let state = window.global::<AppState>();
        let actions = window.global::<Actions>();
        let before = state.get_eq_profiles().row_data(0).unwrap().curve;
        let mut external = store.load().unwrap().unwrap();
        external.equalizer_profiles[0].volume_adjustments = vec![-60; 8];
        store.replace(&external).unwrap();

        actions.invoke_delete_equalizer_profile(" Дом ".into());
        assert_eq!(store.load().unwrap(), Some(external));
        assert_eq!(state.get_transfer_note(), TransferNote::ProfileConflict);
        assert_ne!(before, state.get_eq_profiles().row_data(0).unwrap().curve);
        actions.invoke_delete_equalizer_profile(" Дом ".into());
        assert_eq!(state.get_transfer_note(), TransferNote::None);
        assert!(saved_profile_names(&window).is_empty());
        super::stop();
    }

    #[test]
    fn a_unique_legacy_key_is_shown_before_the_save_dialog_replaces_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let store = padded_profile_store(&path);
        let (_temp, window, _events, _opener, _ledger) = recording_tray_window(
            super::super::profiles::Store::open(openscl4_profiles::ProfileStore::new(&path)),
        );
        let initial = store.load().unwrap().unwrap();
        let state = window.global::<AppState>();
        let actions = window.global::<Actions>();
        state.set_eq_saving(true);
        actions.invoke_save_equalizer_profile("Дом".into(), false);
        assert_eq!(state.get_eq_save_state(), ProfileSaveState::ConfirmReplace);
        assert_eq!(state.get_eq_save_existing().as_str(), " Дом ");
        assert_eq!(store.load().unwrap(), Some(initial));
        actions.invoke_save_equalizer_profile("Дом".into(), true);
        let profiles = store.load().unwrap().unwrap().equalizer_profiles;
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].key.name, " Дом ");
        assert_ne!(profiles[0].volume_adjustments, [80; 8]);
        super::stop();
    }

    #[test]
    fn padded_profile_save_requires_confirmation_for_the_actual_store_key() {
        let (_directory, window, _events, _opener) = migrated_window();
        let state = window.global::<AppState>();
        let actions = window.global::<Actions>();
        state.set_eq_saving(true);
        actions.invoke_save_equalizer_profile(format!(" {PROFILE} ").into(), false);
        assert!(state.get_eq_saving());
        assert_eq!(state.get_eq_save_state(), ProfileSaveState::ConfirmReplace);
        assert_eq!(state.get_eq_save_existing().as_str(), PROFILE);
        actions.invoke_save_equalizer_profile(format!(" {PROFILE} ").into(), true);
        assert!(!state.get_eq_saving());
        assert_eq!(saved_profile_names(&window), [PROFILE]);
        super::stop();
    }

    /// A store refusal is a localized transfer note, not the device error banner, and the store keeps its records.
    #[test]
    fn a_store_refusal_is_a_transfer_note_and_not_a_device_error() {
        let (_directory, window, _events, _opener) = migrated_window();
        assert_eq!(
            "",
            window.global::<AppState>().get_error_message().key.as_str()
        );

        window
            .global::<Actions>()
            .invoke_save_equalizer_profile("   ".into(), false);

        {
            let app = window.global::<AppState>();
            assert_eq!(
                TransferNote::StoreFailed,
                app.get_transfer_note(),
                "the refused save is a typed transfer note"
            );
            assert_eq!(app.get_eq_save_state(), ProfileSaveState::EmptyName);
            assert_eq!(
                "",
                app.get_error_message().key.as_str(),
                "a store refusal is not shown as a device write"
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
        let window = seeded_headless_window();
        let events = start_for_test_with_catalog(
            &window,
            Arc::new(ModelsOpener),
            p30i_catalog(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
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
            .invoke_apply_stored_quick_preset("Работа".into());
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

    /// A discovered device the substituted platform source answers with: the Space One Pro the virtual opener
    /// confirms.
    fn discovered_device(name: &str) -> openscq30_lib::DiscoveredDevice {
        openscq30_lib::DiscoveredDevice::new(
            openscq30_lib::RedactedMac::from_octets([0x02, 0, 0, 0, 0, 1]),
            name,
            [openscq30_lib::SERIAL_PORT_UUID],
        )
    }

    fn discovered_space_one_pro() -> openscq30_lib::DiscoveredDevice {
        discovered_device("Space One Pro")
    }

    /// The platform discovery the substituted catalog answers with.
    ///
    /// Every search reads the shared scripted answer: a typed failure when a test wants the dialog's error state,
    /// or the configured discovered devices. The production discovery rules, generation checks and the shared
    /// storage are real; only the platform's answer about which devices exist is the test's, exactly the part
    /// Bluetooth would answer in a real run.
    struct TestCatalogSource {
        found: Mutex<Vec<openscq30_lib::DiscoveredDevice>>,
        failure: Mutex<Option<openscq30_lib::DiscoveryError>>,
    }

    #[async_trait::async_trait]
    impl openscq30_lib::DiscoverySource for TestCatalogSource {
        async fn discover(
            &self,
        ) -> Result<Vec<openscq30_lib::DiscoveredDevice>, openscq30_lib::DiscoveryError> {
            let failure = self
                .failure
                .lock()
                .expect("the failure is not poisoned")
                .take();
            let found = self
                .found
                .lock()
                .expect("the discovery answer is not poisoned")
                .clone();
            failure.map_or(Ok(found), Err)
        }
    }

    /// The modular catalog path with a substituted platform discovery.
    ///
    /// The Add dialog, the discovery rules and generation checks, the catalog write and the removal are the
    /// production ones over the shared saved-record store in the isolated test database. Only the platform's answer
    /// about which devices exist is the test's.
    struct TestCatalog {
        inner: app_catalog::ModularCatalog,
        source: Arc<TestCatalogSource>,
        opener: Arc<VirtualTestOpener>,
        /// Set by `remove`: whether every session the window opened was already released when the catalog write ran.
        released_before_removal: Arc<Mutex<Option<bool>>>,
    }

    impl TestCatalog {
        fn new(
            directory: &std::path::Path,
            opener: Arc<VirtualTestOpener>,
            found: Vec<openscq30_lib::DiscoveredDevice>,
        ) -> Arc<Self> {
            let source = Arc::new(TestCatalogSource {
                found: Mutex::new(found),
                failure: Mutex::new(None),
            });
            let inner = app_catalog::ModularCatalog::with_source(
                directory.join(crate::pilot::migration::DATABASE_FILE),
                source.clone(),
            );
            Arc::new(Self {
                inner,
                source,
                opener,
                released_before_removal: Arc::new(Mutex::new(None)),
            })
        }

        /// Makes the next discovery answer a typed failure instead of the discovered devices.
        fn fail_discovery(&self, failure: openscq30_lib::DiscoveryError) {
            *self
                .source
                .failure
                .lock()
                .expect("the failure is not poisoned") = Some(failure);
        }

        fn released_before_removal(&self) -> Option<bool> {
            *self
                .released_before_removal
                .lock()
                .expect("the observation is not poisoned")
        }
    }

    impl CatalogPath for TestCatalog {
        fn discover(
            &self,
            model: openscq30_lib::DeviceModel,
        ) -> app_catalog::CatalogFuture<
            Result<openscq30_lib::DiscoverySnapshot, app_catalog::CatalogFailure>,
        > {
            self.inner.discover(model)
        }

        fn cancel(&self) {
            self.inner.cancel();
        }

        fn validate(&self, snapshot: &openscq30_lib::DiscoverySnapshot) -> bool {
            self.inner.validate(snapshot)
        }

        fn save(
            &self,
            record: openscq30_lib::storage::PairedDevice,
        ) -> app_catalog::CatalogFuture<Result<(), app_catalog::CatalogFailure>> {
            self.inner.save(record)
        }

        fn remove(
            &self,
            mac: RedactedMac,
        ) -> app_catalog::CatalogFuture<Result<(), app_catalog::CatalogFailure>> {
            // The window asks for the removal only after the worker released the record's session. Read the
            // sessions the test opener handed out *now*, so the assertion is about the real ordering.
            let released = self
                .opener
                .handles()
                .iter()
                .all(|handle| handle.subscribe().borrow().connection.is_terminal());
            *self
                .released_before_removal
                .lock()
                .expect("the observation is not poisoned") = Some(released);
            self.inner.remove(mac)
        }
    }

    /// Reads the saved records the release database holds, through the release client's own database API.
    fn stored_records(path: &std::path::Path) -> Vec<openscq30_lib::storage::PairedDevice> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread test runtime");
        runtime.block_on(async {
            let database = openscq30_lib::storage::SqliteDatabase::new_file(path.to_path_buf())
                .await
                .expect("the isolated catalog database opens");
            database
                .fetch_all_paired_devices()
                .await
                .expect("the saved records read")
        })
    }

    /// The stored records as an assertion message names them: their stored order and models, never the addresses
    /// the release database keeps.
    fn record_summary(records: &[openscq30_lib::storage::PairedDevice]) -> String {
        records
            .iter()
            .enumerate()
            .map(|(position, record)| format!("{position}: {}", record.model))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The migrated 1.x library the first start published, read through the versioned store the window uses.
    fn stored_library(config_dir: &std::path::Path) -> openscl4_profiles::ProfileSnapshot {
        openscl4_profiles::ProfileStore::new(crate::pilot::migration::destination(config_dir))
            .load()
            .expect("the versioned library reads")
            .expect("the first start imported the 1.x library")
    }

    #[test]
    fn an_assertion_summary_names_positions_and_models_without_addresses() {
        let records = [
            openscq30_lib::storage::PairedDevice {
                mac_address: macaddr::MacAddr6::from([0x02, 0x11, 0x22, 0x33, 0x44, 0x01]),
                model: openscq30_lib::DeviceModel::SoundcoreA3062,
                is_demo: false,
            },
            openscq30_lib::storage::PairedDevice {
                mac_address: macaddr::MacAddr6::from([0x02, 0x11, 0x22, 0x33, 0x44, 0x02]),
                model: openscq30_lib::DeviceModel::SoundcoreA3954,
                is_demo: false,
            },
        ];
        let summary = record_summary(&records);
        assert_eq!("0: SoundcoreA3062, 1: SoundcoreA3954", summary);
        for record in &records {
            assert!(
                !summary.contains(&record.mac_address.to_string()),
                "an assertion summary carries no address: {summary}"
            );
        }
    }

    /// Writes one more saved record into the isolated release database, as the release client would have.
    fn store_record(path: &std::path::Path, mac: [u8; 6], model: openscq30_lib::DeviceModel) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread test runtime");
        runtime.block_on(async {
            let database = openscq30_lib::storage::SqliteDatabase::new_file(path.to_path_buf())
                .await
                .expect("the isolated catalog database opens");
            database
                .upsert_paired_device(openscq30_lib::storage::PairedDevice {
                    mac_address: macaddr::MacAddr6::from(mac),
                    model,
                    is_demo: false,
                })
                .await
                .expect("the record is saved");
        });
    }

    /// A window on the production first-start path with an isolated 1.x database, a substituted platform discovery
    /// and the recording virtual opener: the test transport the session opens through.
    fn catalog_window(
        extra: Option<(openscq30_lib::DeviceModel, [u8; 6])>,
        found: Vec<openscq30_lib::DiscoveredDevice>,
    ) -> (
        tempfile::TempDir,
        AppWindow,
        std::sync::mpsc::Receiver<Event>,
        Arc<VirtualTestOpener>,
        Arc<TestCatalog>,
    ) {
        use crate::pilot::migration::{DATABASE_FILE, fixture::legacy_database};

        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let database = directory.path().join(DATABASE_FILE);
        drop(legacy_database(&database));
        if let Some((model, mac)) = extra {
            store_record(&database, mac, model);
        }
        let opener = Arc::new(VirtualTestOpener::new());
        let catalog = TestCatalog::new(directory.path(), Arc::clone(&opener), found);
        let device_catalog = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread test runtime")
            .block_on(devices::load(directory.path()));
        let library = crate::pilot::open_library(directory.path());
        let window = seeded_headless_window();
        let mut setup = TestSeams::default().setup(
            TrayBinding::presence(false, false, true),
            test_config(),
            library,
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        );
        setup.catalog = Arc::clone(&catalog) as Arc<dyn CatalogPath>;
        let events = start_for_test_with_catalog(&window, opener.clone(), device_catalog, setup);
        wait_for_connected(&window, &events);
        (directory, window, events, opener, catalog)
    }

    /// Dispatches every queued background event, so a test can assert what a late result did after it released it.
    fn settle(events: &std::sync::mpsc::Receiver<Event>) {
        while let Ok(event) = events.recv_timeout(Duration::from_millis(300)) {
            dispatch(event);
        }
    }

    /// Applies queued background events until one matches `ready`, and returns it.
    fn wait_event(
        events: &std::sync::mpsc::Receiver<Event>,
        description: &str,
        ready: impl Fn(&Event) -> bool,
    ) -> Event {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let event = events
                .recv_timeout(remaining)
                .unwrap_or_else(|error| panic!("waiting for {description}: {error}"));
            if ready(&event) {
                return event;
            }
            dispatch(event);
        }
    }

    /// The handle of the saved-record card that shows the public model code.
    ///
    /// The window's own virtual entry can share a public code with a saved record (both A3954); the demo card is not
    /// a saved record, so it is skipped here.
    fn card_handle(window: &AppWindow, code: &str) -> String {
        let cards = window.global::<AppState>().get_devices();
        for index in 0..cards.row_count() {
            let card = cards.row_data(index).expect("the card exists");
            if card.code.as_str() == code && card.mac.parse::<usize>().is_ok() && !card.demo {
                return card.mac.to_string();
            }
        }
        panic!("no saved-record card for {code}");
    }

    /// The published open attempt's card is the selected record, or nothing is selected.
    fn active_is(id: Option<usize>) -> bool {
        BACKEND.with(|cell| {
            cell.borrow()
                .as_ref()
                .expect("the pilot backend runs")
                .devices
                .active
                == id
        })
    }

    #[test]
    fn an_added_record_reuses_a_label_a_removed_record_left_free() {
        // A catalog that only kept the second of two "Space One Pro" records: the base name is free again, so the
        // next added record takes it instead of colliding with "Space One Pro · 2".
        let catalog = Catalog::new(
            vec![saved_entry(ModelDriver::A3062, "Space One Pro · 2", 1)],
            None,
        );
        let mut devices = AppDevices::new(catalog);
        let added = devices
            .add_record(&openscq30_lib::storage::PairedDevice {
                mac_address: macaddr::MacAddr6::from([0x02, 0, 0, 0, 0, 9]),
                model: openscq30_lib::DeviceModel::SoundcoreA3062,
                is_demo: false,
            })
            .expect("an implemented model is a selectable entry");
        let labels: Vec<&str> = devices
            .entries
            .iter()
            .map(|entry| entry.label.as_str())
            .collect();
        assert_eq!(
            Some(added),
            devices.entries.iter().position(|entry| entry.id == added)
        );
        assert_eq!(
            vec!["Liberty 4 Pro", "Space One Pro · 2", "Space One Pro"],
            labels,
            "the added record takes the free base label instead of a duplicate ordinal"
        );
    }

    #[test]
    fn a_device_added_through_the_modular_catalog_path_is_stored_and_connects_from_the_window() {
        // Criterion 1 and 3: an isolated 1.x database and the test transport, from Add to a connected session, all
        // through the modular catalog path (shared discovery rules over the substituted platform source and the
        // shared `SavedDevicesStore` over the app's database).
        let (directory, window, events, opener, _catalog) =
            catalog_window(None, vec![discovered_space_one_pro()]);
        let database = directory
            .path()
            .join(crate::pilot::migration::DATABASE_FILE);
        assert_eq!(
            2,
            window.global::<AppState>().get_devices().row_count(),
            "the virtual entry and the 1.x saved record"
        );
        assert_eq!(1, stored_records(&database).len());

        // The existing Add action opens the release dialog; the exact model is chosen first.
        let actions = window.global::<Actions>();
        actions.invoke_open_add_device();
        {
            let state = window.global::<AppState>();
            assert!(state.get_adding(), "the Add action opens the dialog");
            assert_eq!(0, state.get_add_step());
        }
        actions.invoke_filter_models("A3062".into(), 0);
        let codes: Vec<String> = window
            .global::<AppState>()
            .get_models()
            .iter()
            .map(|model| model.code.to_string())
            .collect();
        assert!(
            codes.iter().any(|code| code == "A3062"),
            "the model search lists the exact model: {codes:?}"
        );
        actions.invoke_choose_model("A3062".into());
        assert_eq!(
            1,
            window.global::<AppState>().get_add_step(),
            "the dialog moves to the paired-device step"
        );

        // The platform's answer lists one paired device; its row carries a position, never an address.
        wait(
            &window,
            &events,
            "the platform's paired devices",
            |window| {
                let state = window.global::<AppState>();
                !state.get_add_loading() && state.get_paired_options().row_count() == 1
            },
        );
        let option = window
            .global::<AppState>()
            .get_paired_options()
            .row_data(0)
            .expect("the paired device row");
        assert_eq!("Space One Pro", option.name.as_str());
        assert!(
            option.mac.parse::<usize>().is_ok(),
            "the paired row carries a position, not an address: {}",
            option.mac
        );
        actions.invoke_pair(option.mac.clone(), option.name.clone());

        // Pairing writes the selected device into the release database and opens it from the same window.
        wait(&window, &events, "the added device to connect", |window| {
            let state = window.global::<AppState>();
            state.get_connection() == ConnectionView::Connected
                && state.get_device_code().as_str() == "A3062"
                && state.get_devices().row_count() == 3
                && !state.get_adding()
        });
        assert_eq!(2, opener.opens(), "the initial entry and the added one");
        {
            let cards = window.global::<AppState>().get_devices();
            for index in 0..cards.row_count() {
                let card = cards.row_data(index).expect("the card exists");
                assert!(
                    card.mac.parse::<usize>().is_ok(),
                    "a card carries a catalog handle, not an address"
                );
                assert!(!card.name.contains(':'), "the card names no address");
            }
        }
        // The record is in the app's catalog, next to the 1.x record the fixture saved.
        let records = stored_records(&database);
        assert_eq!(2, records.len(), "the added record and the 1.x record");
        assert!(
            records.iter().any(|record| {
                record.model == openscq30_lib::DeviceModel::SoundcoreA3062
                    && record.mac_address == macaddr::MacAddr6::from([0x02, 0, 0, 0, 0, 1])
            }),
            "the selected device was written with the platform's address: {}",
            record_summary(&records)
        );
        assert!(
            records
                .iter()
                .any(|record| record.model == openscq30_lib::DeviceModel::SoundcoreA3954),
            "the other saved record is untouched"
        );
        // The migrated 1.x library belongs to the app, not to the catalog: the write adds one saved record and
        // leaves the profiles and quick presets the import carried for the records already there.
        use crate::pilot::migration::fixture::{PRESET, PROFILE};
        let library = stored_library(directory.path());
        assert!(
            library.equalizer_profile("A3954", PROFILE).is_some(),
            "the migrated profile of the 1.x record stays"
        );
        assert!(
            library.equalizer_profile("A3062", PROFILE).is_some(),
            "the migrated profile of the other model stays"
        );
        assert!(
            library.quick_preset("A3954", PRESET).is_some(),
            "the migrated quick preset stays"
        );
        // The saved record survives a restart: the shared store reads it and a fresh catalog load offers the
        // added device next to the virtual entry and the 1.x record, with no extra database write.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread test runtime");
        let stored = runtime
            .block_on(
                openscq30_lib::storage::SavedDevicesStore::new(database.clone())
                    .get(macaddr::MacAddr6::from([0x02, 0, 0, 0, 0, 1])),
            )
            .expect("the added record reads through the shared store");
        assert_eq!(
            Some(openscq30_lib::DeviceModel::SoundcoreA3062),
            stored.map(|record| record.model),
            "the stored record keeps the chosen model"
        );
        let reloaded = runtime.block_on(devices::load(directory.path()));
        assert_eq!(
            3,
            reloaded.entries().len(),
            "the virtual entry, the 1.x record and the added record after a restart"
        );
        assert!(
            reloaded
                .entries()
                .iter()
                .any(|entry| entry.label == "Space One Pro"),
            "the added record is offered after a restart"
        );
        super::stop();
    }

    /// The Add dialog's failure travels as a catalog message: the dialog keeps no sentence of its own, and the
    /// model's key is what the window resolves. Both a typed cause with its own sentence and a cause with only the
    /// generic advice are covered (#319).
    #[test]
    fn the_add_dialog_shows_a_typed_failure_as_a_catalog_message() {
        let (_directory, window, events, _opener, catalog) = catalog_window(None, vec![]);
        catalog.fail_discovery(openscq30_lib::DiscoveryError::Empty);
        let actions = window.global::<Actions>();
        actions.invoke_open_add_device();
        actions.invoke_choose_model("A3062".into());
        wait(&window, &events, "the dialog's typed failure", |window| {
            let state = window.global::<AppState>();
            !state.get_add_loading() && state.get_add_failure_kind() == FailureKind::NotFound
        });
        {
            let state = window.global::<AppState>();
            assert_eq!(
                crate::messages::CONNECT_NOT_FOUND,
                state.get_add_error_message().key.as_str(),
                "the dialog carries the model's catalog key, not a sentence"
            );
            assert_eq!(0, state.get_paired_options().row_count());
        }

        // A cause without a typed sentence gets the dialog's own generic advice as a catalog message.
        catalog.fail_discovery(openscq30_lib::DiscoveryError::Unavailable);
        actions.invoke_refresh_paired();
        wait(&window, &events, "the dialog's generic failure", |window| {
            let state = window.global::<AppState>();
            !state.get_add_loading() && state.get_add_failure_kind() == FailureKind::Other
        });
        assert_eq!(
            crate::messages::ADD_FAILED,
            window
                .global::<AppState>()
                .get_add_error_message()
                .key
                .as_str()
        );

        // A refused permission is a typed generic failure with the same understandable advice.
        catalog.fail_discovery(openscq30_lib::DiscoveryError::PermissionDenied);
        actions.invoke_refresh_paired();
        wait(
            &window,
            &events,
            "the dialog's permission failure",
            |window| {
                let state = window.global::<AppState>();
                !state.get_add_loading()
                    && state.get_add_failure_kind() == FailureKind::Other
                    && state.get_add_error_message().key.as_str() == crate::messages::ADD_FAILED
            },
        );

        // Bluetooth off is the dialog's own banner: no failure kind and no error message.
        catalog.fail_discovery(openscq30_lib::DiscoveryError::BluetoothDisabled);
        actions.invoke_refresh_paired();
        wait(
            &window,
            &events,
            "the dialog's bluetooth-off banner",
            |window| {
                let state = window.global::<AppState>();
                !state.get_add_loading() && state.get_add_bluetooth_off()
            },
        );
        {
            let state = window.global::<AppState>();
            assert_eq!(FailureKind::None, state.get_add_failure_kind());
            assert_eq!(crate::messages::empty(), state.get_add_error_message());
            assert_eq!(0, state.get_paired_options().row_count());
        }
        super::stop();
    }

    #[test]
    fn a_late_discovery_result_of_a_closed_dialog_writes_nothing() {
        let (_directory, window, events, _opener, _catalog) =
            catalog_window(None, vec![discovered_space_one_pro()]);
        let actions = window.global::<Actions>();
        actions.invoke_open_add_device();
        actions.invoke_choose_model("A3062".into());
        assert!(window.global::<AppState>().get_add_loading());

        // The dialog's own X clears `AppState.adding` in the window file; the discovery answer arrives afterwards.
        window.global::<AppState>().set_adding(false);
        settle(&events);
        {
            let state = window.global::<AppState>();
            assert!(
                !state.get_adding(),
                "a result of the abandoned discovery cannot reopen the dialog"
            );
            assert_eq!(0, state.get_paired_options().row_count());
            assert_eq!(
                2,
                state.get_devices().row_count(),
                "no record was written by a cancelled discovery"
            );
        }
        super::stop();
    }

    /// A paired-device row the catalog no longer answers for writes nothing: the catalog path has started a newer
    /// search (a refresh or another model choice installs it and cancels the previous one), so the row the dialog
    /// still shows belongs to the superseded discovery. The click returns before the write starts: the database
    /// keeps its records, no card is added, no session opens and the dialog stays at its paired step. Without that
    /// check in `CatalogBinding::pair` the same click would write the record and open the card.
    #[test]
    fn a_stale_row_of_a_superseded_search_writes_no_record_and_adds_no_card() {
        let (directory, window, events, opener, catalog) =
            catalog_window(None, vec![discovered_space_one_pro()]);
        let database = directory
            .path()
            .join(crate::pilot::migration::DATABASE_FILE);
        let actions = window.global::<Actions>();
        actions.invoke_open_add_device();
        actions.invoke_choose_model("A3062".into());
        wait(&window, &events, "the paired device row", |window| {
            let state = window.global::<AppState>();
            !state.get_add_loading() && state.get_paired_options().row_count() == 1
        });
        let option = window
            .global::<AppState>()
            .get_paired_options()
            .row_data(0)
            .expect("the paired device row");

        // The catalog path starts a newer search while the dialog still shows the previous answer's row. The
        // production `ModularCatalog::discover` installs the new discovery and cancels the old one before its
        // future is polled, so the shown snapshot is superseded from this point on.
        let _superseding = catalog.discover(openscq30_lib::DeviceModel::SoundcoreA3062);
        actions.invoke_pair(option.mac.clone(), option.name.clone());

        // The stale click returns before the write starts: the dialog is at rest on the row it already shows.
        {
            let state = window.global::<AppState>();
            assert!(
                !state.get_add_loading(),
                "a stale row starts no catalog write"
            );
            assert!(state.get_adding(), "the dialog stays at its paired step");
            assert_eq!(
                1,
                state.get_paired_options().row_count(),
                "the row the dialog shows is left as it was"
            );
        }
        settle(&events);
        assert_eq!(
            2,
            window.global::<AppState>().get_devices().row_count(),
            "no card was added for the stale row"
        );
        let records = stored_records(&database);
        assert_eq!(
            1,
            records.len(),
            "the stale selection wrote no record: {}",
            record_summary(&records)
        );
        assert!(
            records
                .iter()
                .all(|record| record.model != openscq30_lib::DeviceModel::SoundcoreA3062),
            "no record of the chosen model arrived: {}",
            record_summary(&records)
        );
        assert_eq!(1, opener.opens(), "the stale selection opened no session");
        super::stop();
    }

    /// A database error on the catalog write is a typed storage failure: the dialog stays open with the generic
    /// advice, no card is added and the stored catalog is untouched. The corrupted database is a file fixture, no
    /// hardware or UI Automation is involved.
    #[test]
    fn a_catalog_storage_failure_keeps_the_dialog_and_writes_no_card() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let database = directory
            .path()
            .join(crate::pilot::migration::DATABASE_FILE);
        std::fs::write(&database, b"not a sqlite database")
            .expect("the corrupt fixture is writable");
        let opener = Arc::new(VirtualTestOpener::new());
        let catalog = TestCatalog::new(
            directory.path(),
            Arc::clone(&opener),
            vec![discovered_space_one_pro()],
        );
        let device_catalog = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread test runtime")
            .block_on(devices::load(directory.path()));
        assert_eq!(
            "SavedDevices(Database)",
            device_catalog.error_code(),
            "the unreadable database is reported without stopping the window"
        );
        let window = seeded_headless_window();
        let mut setup = TestSeams::default().setup(
            TrayBinding::presence(false, false, true),
            test_config(),
            crate::pilot::open_library(directory.path()),
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        );
        setup.catalog = Arc::clone(&catalog) as Arc<dyn CatalogPath>;
        let events = start_for_test_with_catalog(&window, opener.clone(), device_catalog, setup);
        wait_for_connected(&window, &events);
        assert_eq!(
            1,
            window.global::<AppState>().get_devices().row_count(),
            "the virtual entry is still offered without a readable database"
        );
        let actions = window.global::<Actions>();
        actions.invoke_open_add_device();
        actions.invoke_choose_model("A3062".into());
        wait(&window, &events, "the paired device row", |window| {
            let state = window.global::<AppState>();
            !state.get_add_loading() && state.get_paired_options().row_count() == 1
        });
        let option = window
            .global::<AppState>()
            .get_paired_options()
            .row_data(0)
            .expect("the paired device row");
        actions.invoke_pair(option.mac.clone(), option.name.clone());
        wait(
            &window,
            &events,
            "the storage failure in the dialog",
            |window| {
                let state = window.global::<AppState>();
                !state.get_add_loading()
                    && state.get_add_failure_kind() == FailureKind::Other
                    && state.get_add_error_message().key.as_str() == crate::messages::ADD_FAILED
            },
        );
        {
            let state = window.global::<AppState>();
            assert!(
                state.get_adding(),
                "the dialog stays open on the failed write"
            );
            assert_eq!(1, state.get_devices().row_count(), "no card was added");
        }
        assert_eq!(
            b"not a sqlite database".as_slice(),
            std::fs::read(&database)
                .expect("the fixture still reads")
                .as_slice(),
            "the failed write leaves the database file untouched"
        );
        assert_eq!(1, opener.opens(), "the failure opened no second session");
        super::stop();
    }

    /// Criterion 3: a reversible setting write is confirmed by fresh snapshots and updates both the main window and
    /// the tray view through the one control session; restoring the previous mode confirms again without opening a
    /// second session.
    #[test]
    fn a_reversible_write_updates_both_views_through_the_one_session() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let seams = TestSeams::default();
        let events = start_for_test_with(
            &window,
            opener.clone(),
            seams.setup(
                TrayBinding::presence(true, true, true),
                test_config(),
                test_library(),
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        assert_eq!(1, opener.opens());
        assert_eq!(
            1,
            opener.handles().len(),
            "one session serves window and tray"
        );
        let initial = tray_panel_view();
        assert_eq!(TrayPanelConnection::Ready, initial.connection);
        assert_eq!(
            Some("NoiseCanceling"),
            initial
                .mode_index
                .map(|index| initial.modes[index].key.as_str()),
            "the fixture starts in noise canceling"
        );

        // A write from the main window is confirmed by a fresh snapshot and reaches the tray view.
        window.global::<Actions>().invoke_set_scale(6);
        wait(&window, &events, "the confirmed Normal scale", |window| {
            window.global::<AppState>().get_scale_position() == 6
        });
        let written = tray_panel_view();
        assert_eq!(
            Some("Normal"),
            written
                .mode_index
                .map(|index| written.modes[index].key.as_str()),
            "the tray view follows the main window's confirmed write"
        );

        // Restoring from the tray view is confirmed by the same session and reaches the main window again.
        assert!(choose_tray_mode("NoiseCanceling"));
        wait(
            &window,
            &events,
            "the restored noise canceling mode",
            |window| window.global::<AppState>().get_scale_position() == 11,
        );
        let restored = tray_panel_view();
        assert_eq!(
            Some("NoiseCanceling"),
            restored
                .mode_index
                .map(|index| restored.modes[index].key.as_str()),
            "the tray view shows the restored confirmed mode"
        );
        assert_eq!(None, restored.pending_mode);
        assert_eq!(
            1,
            opener.opens(),
            "the reversible write reused the one session"
        );
        assert_eq!(1, opener.handles().len(), "still one control session");
        super::stop();
    }

    #[test]
    fn cancelling_disconnecting_and_reconnecting_keep_one_session_owner() {
        // Criterion 2: Cancel, Disconnect and a repeated Connect all go through the one worker; a late result of a
        // cancelled attempt never reaches the connected stage.
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();
        assert_eq!(1, opener.opens());

        // Connect another saved card, but hold the attempt inside discovery.
        let release = opener.hold_next_open();
        actions.invoke_connect("2".to_string().into());
        assert_eq!(
            ConnectionView::Connecting,
            window.global::<AppState>().get_connection()
        );
        assert!(active_is(Some(2)), "the selected card is opening");
        actions.invoke_cancel_connect();
        assert_eq!(
            ConnectionView::Off,
            window.global::<AppState>().get_connection(),
            "Cancel stops showing the attempt at once"
        );
        assert_eq!("", window.global::<AppState>().get_device_name().as_str());
        // Wait until the worker reports the abandoned attempt, then let the held discovery finish: the future was
        // dropped, so there is nothing left that could start a session for it.
        wait_event(&events, "the cancelled attempt", |event| {
            matches!(event, Event::Cancelled)
        });
        let _ = release.send(());
        settle(&events);
        {
            let state = window.global::<AppState>();
            assert_eq!(
                ConnectionView::Off,
                state.get_connection(),
                "the late result of a cancelled opening does not connect the window"
            );
            assert_eq!("", state.get_device_code().as_str());
        }
        assert_eq!(2, opener.opens(), "one attempt per Connect");
        assert_eq!(
            1,
            opener.handles().len(),
            "the cancelled attempt started no session"
        );

        // Reconnect the saved card: the previous transport was released before this session opened.
        actions.invoke_connect("2".to_string().into());
        wait(&window, &events, "the reconnected saved record", |window| {
            window.global::<AppState>().get_connection() == ConnectionView::Connected
                && window.global::<AppState>().get_device_code().as_str() == "A3062"
        });
        let handles = opener.handles();
        assert_eq!(2, handles.len());
        assert!(
            handles[0].subscribe().borrow().connection.is_terminal(),
            "the previous transport stays released"
        );

        // Disconnect keeps the selected record in the catalog and releases its session through the same worker.
        actions.invoke_disconnect();
        assert_eq!(
            ConnectionView::Off,
            window.global::<AppState>().get_connection()
        );
        wait_until("the disconnected session to be released", || {
            handles[1].subscribe().borrow().connection.is_terminal()
        });
        assert!(
            (0..window.global::<AppState>().get_devices().row_count()).any(|index| index == 2),
            "the selected card stays in the catalog after Disconnect"
        );
        // The card's Connect opens the same record again, through the one worker.
        actions.invoke_connect("2".to_string().into());
        wait(
            &window,
            &events,
            "the reconnect after Disconnect",
            |window| {
                window.global::<AppState>().get_connection() == ConnectionView::Connected
                    && window.global::<AppState>().get_device_code().as_str() == "A3062"
            },
        );
        assert_eq!(
            4,
            opener.opens(),
            "one attempt per Connect, and Cancel opened nothing"
        );
        super::stop();
    }

    #[test]
    fn an_open_that_finished_after_its_cancel_cannot_connect_the_window() {
        // The other race of the same rule: the open attempt is not held, so the worker may already have the session
        // when the window cancels and has not applied any of its events yet. Cancel moves the epoch on before those
        // events are applied, so the queued Opened/ViewChanged of the cancelled attempt are stale.
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();

        actions.invoke_connect("2".to_string().into());
        actions.invoke_cancel_connect();
        assert_eq!(
            ConnectionView::Off,
            window.global::<AppState>().get_connection(),
            "Cancel stops showing the attempt before any of its events were applied"
        );
        // Apply everything the worker sent for the attempt: a late Opened/ViewChanged must not reach the connected
        // stage, and the worker closes the session it already had.
        wait_event(&events, "the cancelled attempt", |event| {
            matches!(event, Event::Cancelled)
        });
        settle(&events);
        {
            let state = window.global::<AppState>();
            assert_eq!(
                ConnectionView::Off,
                state.get_connection(),
                "the late result of a cancelled opening does not connect the window"
            );
            assert_eq!("", state.get_device_code().as_str());
            assert_eq!("", state.get_device_name().as_str());
            assert_eq!(0, state.get_batteries().row_count());
        }
        // The attempt the worker started is released; the worker stays usable for the next Connect.
        assert_eq!(2, opener.opens(), "one attempt per Connect");
        wait_until("the cancelled session to be released", || {
            opener
                .handles()
                .iter()
                .all(|handle| handle.subscribe().borrow().connection.is_terminal())
        });
        actions.invoke_connect("2".to_string().into());
        wait(
            &window,
            &events,
            "the reconnect after the cancel",
            |window| {
                window.global::<AppState>().get_connection() == ConnectionView::Connected
                    && window.global::<AppState>().get_device_code().as_str() == "A3062"
            },
        );
        assert_eq!(3, opener.opens());
        super::stop();
    }

    #[test]
    fn forgetting_the_active_record_releases_its_session_before_the_catalog_write() {
        // Criterion 1: the active record's session and transport are released first, then the record leaves the
        // app's catalog; the other saved records and their saved data stay.
        let (directory, window, events, opener, catalog) = catalog_window(
            Some((
                openscq30_lib::DeviceModel::SoundcoreA3062,
                [0, 0, 0, 0, 0, 2],
            )),
            Vec::new(),
        );
        let database = directory
            .path()
            .join(crate::pilot::migration::DATABASE_FILE);
        assert_eq!(3, window.global::<AppState>().get_devices().row_count());
        assert_eq!(2, stored_records(&database).len());

        // Open the saved Liberty 4 Pro record (the 1.x record) and forget it while it is the active one.
        let actions = window.global::<Actions>();
        let forgotten_handle = card_handle(&window, "A3954");
        actions.invoke_connect(forgotten_handle.clone().into());
        wait(&window, &events, "the saved Liberty 4 Pro", |window| {
            window.global::<AppState>().get_connection() == ConnectionView::Connected
                && window.global::<AppState>().get_device_code().as_str() == "A3954"
        });
        let sessions = opener.handles();
        let forgotten = sessions.last().expect("the active session").clone();
        assert!(!forgotten.subscribe().borrow().connection.is_terminal());

        actions.invoke_forget(forgotten_handle.into());
        assert_eq!(
            ConnectionView::Off,
            window.global::<AppState>().get_connection(),
            "the window stops showing the forgotten record at once"
        );
        wait(&window, &events, "the forgotten card to leave", |window| {
            window.global::<AppState>().get_devices().row_count() == 2
        });
        assert_eq!(
            Some(true),
            catalog.released_before_removal(),
            "the session and its transport were released before the catalog write"
        );
        assert!(
            forgotten.subscribe().borrow().connection.is_terminal(),
            "the forgotten record's session is released"
        );
        let records = stored_records(&database);
        assert_eq!(
            1,
            records.len(),
            "only the forgotten record left the catalog"
        );
        assert!(
            records
                .iter()
                .any(|record| record.model == openscq30_lib::DeviceModel::SoundcoreA3062),
            "the other saved record stays: {}",
            record_summary(&records)
        );
        // The catalog write goes through the shared `SavedDevicesStore::remove`: it removes the paired-device row
        // only. Profiles and quick presets are keyed by model and are not part of that row, so the forgotten
        // record's saved data stays as well as the other record's, and this is what the release window does too. The shared Forget dialog's "together with its profiles and presets"
        // wording therefore overpromises in both windows; the PR records it as an inherited limitation, not a new
        // behavior of this catalog.
        use crate::pilot::migration::fixture::{PRESET, PROFILE};
        let library = stored_library(directory.path());
        assert!(
            library.equalizer_profile("A3062", PROFILE).is_some(),
            "the other record's saved data stays"
        );
        assert!(
            library.equalizer_profile("A3954", PROFILE).is_some(),
            "the forgotten record's saved profile stays, as the release client's Unpair leaves it"
        );
        assert!(
            library.quick_preset("A3954", PRESET).is_some(),
            "the forgotten record's saved preset stays, as the release client's Unpair leaves it"
        );
        super::stop();
    }

    #[test]
    fn forgetting_a_saved_record_that_holds_no_session_keeps_the_active_one() {
        let (directory, window, events, opener, _catalog) = catalog_window(None, Vec::new());
        let database = directory
            .path()
            .join(crate::pilot::migration::DATABASE_FILE);
        let actions = window.global::<Actions>();

        // The virtual entry is active; forget the saved 1.x record next to it.
        let saved = card_handle(&window, "A3954");
        actions.invoke_forget(saved.into());
        wait(&window, &events, "the saved card to leave", |window| {
            window.global::<AppState>().get_devices().row_count() == 1
        });
        {
            let state = window.global::<AppState>();
            assert_eq!(ConnectionView::Connected, state.get_connection());
            assert_eq!("A3954", state.get_device_code().as_str());
        }
        assert!(stored_records(&database).is_empty());
        assert_eq!(
            1,
            opener.opens(),
            "removing a saved record opened no session"
        );
        super::stop();
    }

    #[test]
    fn adding_a_model_the_core_cannot_open_is_a_stored_card_with_its_reason_not_a_fake_connection()
    {
        // The ticket's typed-refusal rule: the release path stores the record, but the window does not claim a
        // session for a model the modular core has no driver for; its card names the reason. The development model
        // is the one stored model without a driver, and the release dialog does not list it; the test asks for it
        // directly to exercise the path a stored record of such a model takes.
        let (directory, window, events, opener, _catalog) = catalog_window(
            None,
            vec![openscq30_lib::DiscoveredDevice::new(
                openscq30_lib::RedactedMac::from_octets([0x02, 0, 0, 0, 0, 7]),
                "Development",
                [openscq30_lib::SERIAL_PORT_UUID],
            )],
        );
        let database = directory
            .path()
            .join(crate::pilot::migration::DATABASE_FILE);
        let actions = window.global::<Actions>();
        actions.invoke_open_add_device();
        actions.invoke_choose_model("Development".into());
        wait(
            &window,
            &events,
            "the paired development device",
            |window| !window.global::<AppState>().get_add_loading(),
        );
        let option = window
            .global::<AppState>()
            .get_paired_options()
            .row_data(0)
            .expect("the paired device row");
        actions.invoke_pair(option.mac.clone(), option.name.clone());
        wait(&window, &events, "the stored card", |window| {
            window.global::<AppState>().get_devices().row_count() == 3
        });
        {
            let state = window.global::<AppState>();
            assert!(
                !state.get_adding(),
                "the dialog closes once the record is stored"
            );
            let added = card(&window, 2);
            assert_eq!(DeviceUnavailable::UnsupportedModel, added.unavailable);
            assert!(added.firmware.is_empty());
            assert!(
                state.get_device_code().as_str() == "A3954",
                "the window stays on the device it had confirmed, not on the stored model"
            );
            assert_eq!(
                2,
                stored_records(&database).len(),
                "the stored development record is in the database next to the 1.x record"
            );
        }
        assert_eq!(
            1,
            opener.opens(),
            "a model without a driver opens no session"
        );
        super::stop();
    }

    #[test]
    fn the_multipoint_source_forget_stays_a_session_command_outside_the_catalog() {
        // Criterion 3: the remembered sources' Forget is the session's peer command; it removes no saved record.
        let (directory, window, events, opener, _catalog) = catalog_window(None, Vec::new());
        let database = directory
            .path()
            .join(crate::pilot::migration::DATABASE_FILE);
        let before = stored_records(&database);
        assert_eq!(1, before.len());
        let cards = window.global::<AppState>().get_devices().row_count();

        if let Some(sources) = setting_row(&window, Page::Connections, "dualConnectionsDevices")
            && sources.options.row_count() > 0
        {
            window
                .global::<Actions>()
                .invoke_remove_item("dualConnectionsDevices".into(), 0);
            wait(&window, &events, "the confirmed source list", |window| {
                setting_row(window, Page::Connections, "dualConnectionsDevices")
                    .is_some_and(|row| row.options.row_count() < sources.options.row_count())
            });
        } else if let Some(flag) = setting_row(&window, Page::Connections, "dualConnections") {
            // A multipoint-off confirmed state has no list; the flag itself is still a typed session write.
            let target = !flag.checked;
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
        assert_eq!(
            before,
            stored_records(&database),
            "the multipoint command changes no saved record"
        );
        assert_eq!(
            cards,
            window.global::<AppState>().get_devices().row_count(),
            "the multipoint command removes no device card"
        );
        assert_eq!(
            1,
            opener.opens(),
            "the multipoint command runs in the one session, not a new one"
        );
        super::stop();
    }

    /// The batch-2 single-battery families publish their confirmed identity the way the Liberty 4 Pro does: the
    /// Overview battery card carries the model's own confirmed percentage and the About card the confirmed
    /// firmware. Every state comes from that model's virtual responder, so the expected values are its own.
    #[test]
    fn the_single_state_families_publish_their_confirmed_battery_and_firmware() {
        fn confirmed_state(
            runtime: &tokio::runtime::Runtime,
            provider: impl TransportProvider,
        ) -> DeviceState {
            runtime.block_on(async {
                let handle = SessionRunner::start_with_policy(
                    provider,
                    ConnectTarget {
                        mac: RedactedMac::from_octets([0; 6]),
                        service: None,
                    },
                    ReconnectPolicy::External,
                );
                let mut views = handle.subscribe();
                let state = loop {
                    let current = views.borrow_and_update().clone();
                    if matches!(current.connection, ConnectionState::Ready(_))
                        && let Some(state) = current.last_confirmed
                    {
                        break state;
                    }
                    views
                        .changed()
                        .await
                        .expect("the virtual session stays open");
                };
                handle.close().await.expect("close the virtual link");
                state
            })
        }

        let runtime = build_runtime().expect("the test runtime starts");
        let states = [
            confirmed_state(&runtime, VirtualA3004),
            confirmed_state(&runtime, VirtualA3005),
            confirmed_state(&runtime, VirtualA3033),
            confirmed_state(&runtime, VirtualA3027),
            confirmed_state(&runtime, VirtualA3028),
            confirmed_state(&runtime, VirtualA3029),
            confirmed_state(&runtime, VirtualA3030),
            confirmed_state(&runtime, VirtualA3116),
        ];
        let expected = [
            (ModelDriver::A3004, "80%", "00.26"),
            (ModelDriver::A3005, "80%", "01.21"),
            (ModelDriver::A3033, "80%", "01.21"),
            (ModelDriver::A3027, "100%", "01.20"),
            (ModelDriver::A3028, "100%", "02.30"),
            (ModelDriver::A3029, "100%", "02.30"),
            (ModelDriver::A3030, "100%", "01.20"),
            (ModelDriver::A3116, "100%", "38.39"),
        ];

        let window = seeded_headless_window();
        for (state, (model, battery, firmware)) in states.into_iter().zip(expected) {
            assert_eq!(model, state.model, "the responder names its own model");
            publish_for_test(&window, &view(ConnectionState::Ready(state), Some(state)));
            let app = window.global::<AppState>();
            assert_eq!(
                model.code(),
                app.get_device_code().as_str(),
                "the card names the confirmed model"
            );
            let batteries = app.get_batteries();
            assert_eq!(
                1,
                batteries.row_count(),
                "{model:?} shows the single confirmed battery"
            );
            let tile = batteries.row_data(0).expect("the battery tile");
            assert_eq!(battery, tile.value.as_str(), "{model:?} battery");
            let percent: f32 = battery
                .trim_end_matches('%')
                .parse()
                .expect("a battery percentage");
            assert!(
                (tile.progress - percent / 100.0).abs() < f32::EPSILON,
                "{model:?} battery progress"
            );
            assert_eq!(
                firmware,
                app.get_device_firmware().as_str(),
                "{model:?} firmware"
            );
        }
        super::stop();
    }

    /// The remaining families publish their confirmed identity the way the Liberty 4 Pro does: the Overview
    /// battery tiles carry each model's own confirmed percentages (the missing earbud's dash included) and the
    /// About card the confirmed firmware pair. Every state comes from that model's virtual responder, so the
    /// expected values are its own captured ones.
    #[test]
    fn the_remaining_families_publish_their_confirmed_batteries_and_firmware() {
        fn confirmed_state(
            runtime: &tokio::runtime::Runtime,
            provider: impl TransportProvider,
        ) -> DeviceState {
            runtime.block_on(async {
                let handle = SessionRunner::start_with_policy(
                    provider,
                    ConnectTarget {
                        mac: RedactedMac::from_octets([0; 6]),
                        service: None,
                    },
                    ReconnectPolicy::External,
                );
                let mut views = handle.subscribe();
                let state = loop {
                    let current = views.borrow_and_update().clone();
                    if matches!(current.connection, ConnectionState::Ready(_))
                        && let Some(state) = current.last_confirmed
                    {
                        break state;
                    }
                    views
                        .changed()
                        .await
                        .expect("the virtual session stays open");
                };
                handle.close().await.expect("close the virtual link");
                state
            })
        }

        let runtime = build_runtime().expect("the test runtime starts");
        let states = [
            confirmed_state(&runtime, VirtualA3031),
            confirmed_state(&runtime, VirtualA3909),
            confirmed_state(&runtime, VirtualA3926),
            confirmed_state(&runtime, VirtualA3930),
            confirmed_state(&runtime, VirtualA3944),
            confirmed_state(&runtime, VirtualA3949),
            confirmed_state(&runtime, VirtualD1301),
        ];
        // The left and right battery tiles and the About card's confirmed firmware pair, per model.
        let expected = [
            (
                ModelDriver::A3031,
                [(0, "100%"), (1, "80%")],
                "01.10 / 01.20",
            ),
            (ModelDriver::A3909, [(0, "—"), (1, "100%")], "01.28 / 01.28"),
            (
                ModelDriver::A3926,
                [(0, "60%"), (1, "80%")],
                "01.60 / 01.60",
            ),
            (
                ModelDriver::A3930,
                [(0, "80%"), (1, "100%")],
                "01.70 / 01.70",
            ),
            (
                ModelDriver::A3944,
                [(0, "100%"), (1, "100%")],
                "02.27 / 02.27",
            ),
            (
                ModelDriver::A3949,
                [(0, "100%"), (1, "80%")],
                "14.43 / 14.43",
            ),
            (
                ModelDriver::D1301,
                [(0, "100%"), (1, "100%")],
                "01.91 / 01.91",
            ),
        ];

        let window = seeded_headless_window();
        for (state, (model, batteries, firmware)) in states.into_iter().zip(expected) {
            assert_eq!(model, state.model, "the responder names its own model");
            publish_for_test(&window, &view(ConnectionState::Ready(state), Some(state)));
            let app = window.global::<AppState>();
            assert_eq!(
                model.code(),
                app.get_device_code().as_str(),
                "the card names the confirmed model"
            );
            let shown = app.get_batteries();
            assert_eq!(
                batteries.len(),
                shown.row_count(),
                "{model:?} shows the confirmed battery tiles"
            );
            for (index, &(label, value)) in batteries.iter().enumerate() {
                let tile = shown.row_data(index).expect("the battery tile");
                assert_eq!(label, tile.label, "{model:?} tile {index} side");
                assert_eq!(
                    value,
                    tile.value.as_str(),
                    "{model:?} tile {index} confirmed value"
                );
            }
            assert_eq!(
                firmware,
                app.get_device_firmware().as_str(),
                "{model:?} firmware pair"
            );
        }
        super::stop();
    }

    /// The batch-4 families publish their confirmed identity the way the other families do: the Overview tiles carry
    /// each model's own confirmed percentages (the charging case included for the models that report one, and the
    /// single battery of the Space Q45), and the About card the confirmed firmware. Every state comes from that
    /// model's virtual responder, so the expected values are its own captured ones.
    #[test]
    fn the_batch_four_families_publish_their_confirmed_batteries_and_firmware() {
        fn confirmed_state(
            runtime: &tokio::runtime::Runtime,
            provider: impl TransportProvider,
        ) -> DeviceState {
            runtime.block_on(async {
                let handle = SessionRunner::start_with_policy(
                    provider,
                    ConnectTarget {
                        mac: RedactedMac::from_octets([0; 6]),
                        service: None,
                    },
                    ReconnectPolicy::External,
                );
                let mut views = handle.subscribe();
                let state = loop {
                    let current = views.borrow_and_update().clone();
                    if matches!(current.connection, ConnectionState::Ready(_))
                        && let Some(state) = current.last_confirmed
                    {
                        break state;
                    }
                    views
                        .changed()
                        .await
                        .expect("the virtual session stays open");
                };
                handle.close().await.expect("close the virtual link");
                state
            })
        }

        let runtime = build_runtime().expect("the test runtime starts");
        let states = [
            confirmed_state(&runtime, VirtualA3388),
            confirmed_state(&runtime, VirtualA3948),
            confirmed_state(&runtime, VirtualA3040),
            confirmed_state(&runtime, VirtualA3931),
            confirmed_state(&runtime, VirtualA3935),
            confirmed_state(&runtime, VirtualA3945),
        ];
        // The confirmed battery tiles (label index, value) and the About card's confirmed firmware string, per model.
        type ExpectedIdentity = (&'static str, &'static [(i32, &'static str)], &'static str);
        let expected: [ExpectedIdentity; 6] = [
            (
                "A3388",
                &[(0, "90%"), (1, "90%"), (2, "80%")],
                "01.49 / 01.49",
            ),
            ("A3948", &[(0, "100%"), (1, "100%")], "24.56 / 24.56"),
            ("A3040", &[(3, "60%")], "02.34"),
            ("A3931", &[(0, "0%"), (1, "0%")], "00.00 / 00.00"),
            ("A3935", &[(0, "0%"), (1, "0%")], "00.00 / 00.00"),
            ("A3945", &[(0, "0%"), (1, "0%"), (2, "0%")], "00.00 / 00.00"),
        ];

        let window = seeded_headless_window();
        for (state, (code, batteries, firmware)) in states.into_iter().zip(expected) {
            assert_eq!(
                code,
                state.model.code(),
                "the responder names its own model"
            );
            publish_for_test(&window, &view(ConnectionState::Ready(state), Some(state)));
            let app = window.global::<AppState>();
            assert_eq!(
                code,
                app.get_device_code().as_str(),
                "the card names the confirmed model"
            );
            let shown = app.get_batteries();
            assert_eq!(
                batteries.len(),
                shown.row_count(),
                "{code} shows the confirmed battery tiles"
            );
            for (index, &(label, value)) in batteries.iter().enumerate() {
                let tile = shown.row_data(index).expect("the battery tile");
                assert_eq!(label, tile.label, "{code} tile {index} confirmed label");
                assert_eq!(
                    value,
                    tile.value.as_str(),
                    "{code} tile {index} confirmed value"
                );
            }
            assert_eq!(
                firmware,
                app.get_device_firmware().as_str(),
                "{code} confirmed firmware"
            );
        }
        super::stop();
    }

    /// The batch-5 families publish their confirmed identity the way the other families do: the Overview tiles carry
    /// each model's own confirmed percentages (both earbuds and the charging case of the C30i, and the single battery
    /// of the A3035/A3062), and the About card the confirmed firmware pair. Every state comes from that model's
    /// virtual responder, so the expected values are its own captured ones.
    #[test]
    fn the_batch_five_families_publish_their_confirmed_batteries_and_firmware() {
        fn confirmed_state(
            runtime: &tokio::runtime::Runtime,
            provider: impl TransportProvider,
        ) -> DeviceState {
            runtime.block_on(async {
                let handle = SessionRunner::start_with_policy(
                    provider,
                    ConnectTarget {
                        mac: RedactedMac::from_octets([0; 6]),
                        service: None,
                    },
                    ReconnectPolicy::External,
                );
                let mut views = handle.subscribe();
                let state = loop {
                    let current = views.borrow_and_update().clone();
                    if matches!(current.connection, ConnectionState::Ready(_))
                        && let Some(state) = current.last_confirmed
                    {
                        break state;
                    }
                    views
                        .changed()
                        .await
                        .expect("the virtual session stays open");
                };
                handle.close().await.expect("close the virtual link");
                state
            })
        }

        let runtime = build_runtime().expect("the test runtime starts");
        let states = [
            confirmed_state(&runtime, VirtualA3330),
            confirmed_state(&runtime, VirtualA3876),
            confirmed_state(&runtime, VirtualD1101),
            confirmed_state(&runtime, VirtualA3951),
            confirmed_state(&runtime, VirtualA3035),
            confirmed_state(&runtime, VirtualA3062),
        ];
        // The confirmed battery tiles (label index, value) and the About card's confirmed firmware string, per model.
        type ExpectedIdentity = (&'static str, &'static [(i32, &'static str)], &'static str);
        let expected: [ExpectedIdentity; 6] = [
            (
                "A3330",
                &[(0, "100%"), (1, "100%"), (2, "40%")],
                "04.27 / 04.27",
            ),
            ("A3876", &[(0, "60%"), (1, "100%")], "03.15 / 03.15"),
            ("D1101", &[(0, "100%"), (1, "10%")], "01.28 / 01.28"),
            ("A3951", &[(0, "100%"), (1, "40%")], "01.80 / 01.80"),
            ("A3035", &[(3, "100%")], "06.87"),
            ("A3062", &[(3, "30%")], "04.39"),
        ];

        let window = seeded_headless_window();
        for (state, (code, batteries, firmware)) in states.into_iter().zip(expected) {
            assert_eq!(
                code,
                state.model.code(),
                "the responder names its own model"
            );
            publish_for_test(&window, &view(ConnectionState::Ready(state), Some(state)));
            let app = window.global::<AppState>();
            assert_eq!(
                code,
                app.get_device_code().as_str(),
                "the card names the confirmed model"
            );
            let shown = app.get_batteries();
            assert_eq!(
                batteries.len(),
                shown.row_count(),
                "{code} shows the confirmed battery tiles"
            );
            for (index, &(label, value)) in batteries.iter().enumerate() {
                let tile = shown.row_data(index).expect("the battery tile");
                assert_eq!(label, tile.label, "{code} tile {index} confirmed label");
                assert_eq!(
                    value,
                    tile.value.as_str(),
                    "{code} tile {index} confirmed value"
                );
            }
            assert_eq!(
                firmware,
                app.get_device_firmware().as_str(),
                "{code} confirmed firmware"
            );
        }
        super::stop();
    }

    /// The batch-6 families publish their confirmed identity the way the other families do: the Overview tiles carry
    /// each model's own confirmed percentages (both earbuds and the charging case of the Life Note 3/Life P3, the
    /// Liberty 4, the Space A40 and the Sport X20, the two P30i earbud batteries), and the About card the confirmed
    /// firmware pair. Every state comes from that model's virtual responder, so the expected values are its own
    /// captured ones.
    #[test]
    fn the_batch_six_families_publish_their_confirmed_batteries_and_firmware() {
        fn confirmed_state(
            runtime: &tokio::runtime::Runtime,
            provider: impl TransportProvider,
        ) -> DeviceState {
            runtime.block_on(async {
                let handle = SessionRunner::start_with_policy(
                    provider,
                    ConnectTarget {
                        mac: RedactedMac::from_octets([0; 6]),
                        service: None,
                    },
                    ReconnectPolicy::External,
                );
                let mut views = handle.subscribe();
                let state = loop {
                    let current = views.borrow_and_update().clone();
                    if matches!(current.connection, ConnectionState::Ready(_))
                        && let Some(state) = current.last_confirmed
                    {
                        break state;
                    }
                    views
                        .changed()
                        .await
                        .expect("the virtual session stays open");
                };
                handle.close().await.expect("close the virtual link");
                state
            })
        }

        let runtime = build_runtime().expect("the test runtime starts");
        let states = [
            confirmed_state(&runtime, VirtualA3933),
            confirmed_state(&runtime, VirtualA3939),
            confirmed_state(&runtime, VirtualA3953),
            confirmed_state(&runtime, VirtualA3968),
            confirmed_state(&runtime, VirtualA3959),
            confirmed_state(&runtime, VirtualA3936),
        ];
        // The confirmed battery tiles (label index, value) and the About card's confirmed firmware string, per model.
        type ExpectedIdentity = (&'static str, &'static [(i32, &'static str)], &'static str);
        let expected: [ExpectedIdentity; 6] = [
            ("A3933", &[(0, "0%"), (1, "0%"), (2, "0%")], "00.00 / 00.00"),
            ("A3939", &[(0, "0%"), (1, "0%"), (2, "0%")], "00.00 / 00.00"),
            (
                "A3953",
                &[(0, "100%"), (1, "100%"), (2, "100%")],
                "03.23 / 03.23",
            ),
            (
                "A3968",
                &[(0, "100%"), (1, "100%"), (2, "40%")],
                "01.65 / 01.65",
            ),
            ("A3959", &[(0, "50%"), (1, "60%")], "01.64 / 01.64"),
            (
                "A3936",
                &[(0, "100%"), (1, "60%"), (2, "80%")],
                "04.19 / 04.19",
            ),
        ];

        let window = seeded_headless_window();
        for (state, (code, batteries, firmware)) in states.into_iter().zip(expected) {
            assert_eq!(
                code,
                state.model.code(),
                "the responder names its own model"
            );
            publish_for_test(&window, &view(ConnectionState::Ready(state), Some(state)));
            let app = window.global::<AppState>();
            assert_eq!(
                code,
                app.get_device_code().as_str(),
                "the card names the confirmed model"
            );
            let shown = app.get_batteries();
            assert_eq!(
                batteries.len(),
                shown.row_count(),
                "{code} shows the confirmed battery tiles"
            );
            for (index, &(label, value)) in batteries.iter().enumerate() {
                let tile = shown.row_data(index).expect("the battery tile");
                assert_eq!(label, tile.label, "{code} tile {index} confirmed label");
                assert_eq!(
                    value,
                    tile.value.as_str(),
                    "{code} tile {index} confirmed value"
                );
            }
            assert_eq!(
                firmware,
                app.get_device_firmware().as_str(),
                "{code} confirmed firmware"
            );
        }
        super::stop();
    }

    /// The batch-seven families publish their confirmed identity the way the other families do: the Overview tiles carry
    /// each model's own confirmed percentages (both earbuds and the charging case of the Liberty 3 Pro, the Liberty 4 NC,
    /// the P40i, the Liberty 5 and the two D1202 family codes), and the About card the confirmed firmware pair. Every
    /// state comes from that model's virtual responder, so the expected values are its own captured ones; the two D1202
    /// family codes are opened with the connection metadata that selects their public code.
    #[test]
    fn the_batch_seven_families_publish_their_confirmed_batteries_and_firmware() {
        fn confirmed_state(
            runtime: &tokio::runtime::Runtime,
            provider: impl TransportProvider,
            service: Option<[u8; 16]>,
        ) -> DeviceState {
            runtime.block_on(async {
                let handle = SessionRunner::start_with_policy(
                    provider,
                    ConnectTarget {
                        mac: RedactedMac::from_octets([0; 6]),
                        service,
                    },
                    ReconnectPolicy::External,
                );
                let mut views = handle.subscribe();
                let state = loop {
                    let current = views.borrow_and_update().clone();
                    if matches!(current.connection, ConnectionState::Ready(_))
                        && let Some(state) = current.last_confirmed
                    {
                        break state;
                    }
                    views
                        .changed()
                        .await
                        .expect("the virtual session stays open");
                };
                handle.close().await.expect("close the virtual link");
                state
            })
        }

        let runtime = build_runtime().expect("the test runtime starts");
        let states = [
            confirmed_state(&runtime, VirtualA3952, None),
            confirmed_state(&runtime, VirtualA3947, None),
            confirmed_state(&runtime, VirtualA3955, None),
            confirmed_state(&runtime, VirtualA3957, None),
            confirmed_state(&runtime, VirtualD1202, Some(D1202_SERVICE_ID)),
            confirmed_state(&runtime, VirtualD1202C, Some(D1202C_SERVICE_ID)),
        ];
        // The confirmed battery tiles (label index, value) and the About card's confirmed firmware string, per model.
        type ExpectedIdentity = (&'static str, &'static [(i32, &'static str)], &'static str);
        let expected: [ExpectedIdentity; 6] = [
            (
                "A3952",
                &[(0, "80%"), (1, "80%"), (2, "80%")],
                "04.96 / 04.96",
            ),
            (
                "A3947",
                &[(0, "40%"), (1, "80%"), (2, "40%")],
                "05.88 / 05.88",
            ),
            (
                "A3955",
                &[(0, "100%"), (1, "100%"), (2, "60%")],
                "01.61 / 01.61",
            ),
            (
                "A3957",
                &[(0, "90%"), (1, "90%"), (2, "30%")],
                "03.90 / 03.90",
            ),
            (
                "D1202",
                &[(0, "100%"), (1, "100%"), (2, "40%")],
                "01.83 / 01.83",
            ),
            (
                "D1202C",
                &[(0, "100%"), (1, "100%"), (2, "100%")],
                "04.89 / 04.89",
            ),
        ];

        let window = seeded_headless_window();
        for (state, (code, batteries, firmware)) in states.into_iter().zip(expected) {
            assert_eq!(
                code,
                state.model.code(),
                "the responder names its own model"
            );
            publish_for_test(&window, &view(ConnectionState::Ready(state), Some(state)));
            let app = window.global::<AppState>();
            assert_eq!(
                code,
                app.get_device_code().as_str(),
                "the card names the confirmed model"
            );
            let shown = app.get_batteries();
            assert_eq!(
                batteries.len(),
                shown.row_count(),
                "{code} shows the confirmed battery tiles"
            );
            for (index, &(label, value)) in batteries.iter().enumerate() {
                let tile = shown.row_data(index).expect("the battery tile");
                assert_eq!(label, tile.label, "{code} tile {index} confirmed label");
                assert_eq!(
                    value,
                    tile.value.as_str(),
                    "{code} tile {index} confirmed value"
                );
            }
            assert_eq!(
                firmware,
                app.get_device_firmware().as_str(),
                "{code} confirmed firmware"
            );
        }
        super::stop();
    }

    /// The wave-1 information rows: every family publishes the battery charging
    /// flags the core decodes, the TWS status of a pair, and the host device of the
    /// models whose legacy registration mounts the TWS module. The About page is
    /// the window's information page, so the rows come from the shared catalog
    /// there instead of a page-local copy.
    ///
    /// Every state comes from that model's own virtual responder, so the expected
    /// values are its own captured ones; the two D1202 family codes are opened
    /// with the connection metadata that selects their public code.
    #[test]
    fn the_wave_one_families_publish_the_measured_information_rows() {
        fn confirmed_state(
            runtime: &tokio::runtime::Runtime,
            provider: impl TransportProvider,
            service: Option<[u8; 16]>,
        ) -> DeviceState {
            runtime.block_on(async {
                let handle = SessionRunner::start_with_policy(
                    provider,
                    ConnectTarget {
                        mac: RedactedMac::from_octets([0; 6]),
                        service,
                    },
                    ReconnectPolicy::External,
                );
                let mut views = handle.subscribe();
                let state = loop {
                    let current = views.borrow_and_update().clone();
                    if matches!(current.connection, ConnectionState::Ready(_))
                        && let Some(state) = current.last_confirmed
                    {
                        break state;
                    }
                    views
                        .changed()
                        .await
                        .expect("the virtual session stays open");
                };
                handle.close().await.expect("close the virtual link");
                state
            })
        }

        /// The rows the About page must publish: the charging rows with their
        /// translated phrase, the TWS status and the host device. `None` means the
        /// model does not report the capability, so no row may appear.
        type ExpectedRows = (
            &'static str,
            &'static [(&'static str, &'static str)],
            Option<&'static str>,
            Option<&'static str>,
        );

        let runtime = build_runtime().expect("the test runtime starts");
        let states = [
            confirmed_state(&runtime, VirtualA3004, None),
            confirmed_state(&runtime, VirtualA3005, None),
            confirmed_state(&runtime, VirtualA3027, None),
            confirmed_state(&runtime, VirtualA3028, None),
            confirmed_state(&runtime, VirtualA3029, None),
            confirmed_state(&runtime, VirtualA3030, None),
            confirmed_state(&runtime, VirtualA3033, None),
            confirmed_state(&runtime, VirtualA3062, None),
            confirmed_state(&runtime, VirtualA3116, None),
            confirmed_state(&runtime, VirtualA3031, None),
            confirmed_state(&runtime, VirtualA3909, None),
            confirmed_state(&runtime, VirtualA3926, None),
            confirmed_state(&runtime, VirtualA3930, None),
            confirmed_state(&runtime, VirtualA3931, None),
            confirmed_state(&runtime, VirtualA3933, None),
            confirmed_state(&runtime, VirtualA3935, None),
            confirmed_state(&runtime, VirtualA3936, None),
            confirmed_state(&runtime, VirtualA3939, None),
            confirmed_state(&runtime, VirtualA3944, None),
            confirmed_state(&runtime, VirtualA3945, None),
            confirmed_state(&runtime, VirtualA3947, None),
            confirmed_state(&runtime, VirtualA3948, None),
            confirmed_state(&runtime, VirtualA3949, None),
            confirmed_state(&runtime, VirtualA3951, None),
            confirmed_state(&runtime, VirtualA3952, None),
            confirmed_state(&runtime, VirtualA3953, None),
            a3954_state(),
            confirmed_state(&runtime, VirtualA3955, None),
            confirmed_state(&runtime, VirtualA3957, None),
            confirmed_state(&runtime, VirtualA3959, None),
            confirmed_state(&runtime, VirtualA3968, None),
            confirmed_state(&runtime, VirtualD1202, Some(D1202_SERVICE_ID)),
            confirmed_state(&runtime, VirtualD1202C, Some(D1202C_SERVICE_ID)),
            confirmed_state(&runtime, VirtualA3330, None),
            confirmed_state(&runtime, VirtualA3388, None),
            confirmed_state(&runtime, VirtualA3876, None),
            confirmed_state(&runtime, VirtualD1101, None),
            confirmed_state(&runtime, VirtualD1301, None),
        ];
        const SINGLE: &[(&str, &str)] = &[("isCharging", "Not Charging")];
        const PAIR_OFF: &[(&str, &str)] = &[
            ("isChargingLeft", "Not Charging"),
            ("isChargingRight", "Not Charging"),
        ];
        let expected: [ExpectedRows; 38] = [
            ("A3004", SINGLE, None, None),
            ("A3005", SINGLE, None, None),
            ("A3027", SINGLE, None, None),
            ("A3028", SINGLE, None, None),
            ("A3029", SINGLE, None, None),
            ("A3030", SINGLE, None, None),
            ("A3033", SINGLE, None, None),
            ("A3062", SINGLE, None, None),
            ("A3116", SINGLE, None, None),
            ("A3031", &PAIR_RIGHT_ON, Some("Connected"), Some("Left")),
            ("A3909", PAIR_OFF, Some("Disconnected"), None),
            ("A3926", &PAIR_RIGHT_ON, Some("Connected"), Some("Left")),
            ("A3930", PAIR_OFF, Some("Connected"), Some("Right")),
            ("A3931", PAIR_OFF, Some("Connected"), Some("Left")),
            ("A3933", PAIR_OFF, Some("Connected"), Some("Left")),
            ("A3935", PAIR_OFF, Some("Connected"), Some("Left")),
            ("A3936", &PAIR_BOTH_ON, Some("Connected"), Some("Right")),
            ("A3939", PAIR_OFF, Some("Connected"), Some("Left")),
            ("A3944", PAIR_OFF, Some("Connected"), None),
            ("A3945", PAIR_OFF, Some("Connected"), Some("Left")),
            ("A3947", PAIR_OFF, Some("Connected"), Some("Right")),
            ("A3948", PAIR_OFF, Some("Connected"), Some("Left")),
            ("A3949", PAIR_OFF, Some("Connected"), Some("Right")),
            ("A3951", &PAIR_LEFT_ON, Some("Connected"), Some("Left")),
            ("A3952", PAIR_OFF, Some("Connected"), Some("Right")),
            ("A3953", PAIR_OFF, Some("Connected"), Some("Right")),
            ("A3954", PAIR_OFF, Some("Connected"), Some("Right")),
            ("A3955", &PAIR_RIGHT_ON, Some("Connected"), Some("Left")),
            ("A3957", PAIR_OFF, Some("Connected"), Some("Left")),
            ("A3959", PAIR_OFF, Some("Connected"), Some("Right")),
            ("A3968", PAIR_OFF, Some("Connected"), Some("Left")),
            ("D1202", PAIR_OFF, Some("Connected"), Some("Right")),
            ("D1202C", PAIR_OFF, Some("Connected"), Some("Right")),
            ("A3330", &[], Some("Connected"), Some("Right")),
            ("A3388", &[], Some("Connected"), Some("Left")),
            ("A3876", &[], Some("Connected"), Some("Right")),
            ("D1101", &[], Some("Connected"), Some("Left")),
            ("D1301", &[], Some("Connected"), Some("Right")),
        ];
        const PAIR_RIGHT_ON: [(&str, &str); 2] = [
            ("isChargingLeft", "Not Charging"),
            ("isChargingRight", "Charging"),
        ];
        const PAIR_LEFT_ON: [(&str, &str); 2] = [
            ("isChargingLeft", "Charging"),
            ("isChargingRight", "Not Charging"),
        ];
        const PAIR_BOTH_ON: [(&str, &str); 2] = [
            ("isChargingLeft", "Charging"),
            ("isChargingRight", "Charging"),
        ];

        let window = seeded_headless_window();
        let localized = window.global::<LocalizedText>();
        for (state, (code, charging, tws, host)) in states.into_iter().zip(expected) {
            assert_eq!(code, state.model.code(), "the responder names its model");
            let rows: Vec<(String, String)> = crate::pilot::app_settings::information_rows(
                &state,
                &openscq30_lib::client::catalog::Readout::default(),
                &localized,
            )
            .into_iter()
            .map(|row| (row.id.to_string(), row.text.to_string()))
            .collect();
            let find = |id: &str| {
                rows.iter()
                    .find(|(known, _)| known == id)
                    .map(|(_, text)| text.as_str())
            };
            let firmware = find("firmwareVersion").expect("the confirmed firmware row");
            assert!(
                !firmware.is_empty(),
                "{code} publishes its confirmed firmware"
            );
            for absent in ["isCharging", "isChargingLeft", "isChargingRight"] {
                if !charging.iter().any(|(id, _)| *id == absent) {
                    assert_eq!(None, find(absent), "{code} lists no {absent} row");
                }
            }
            for (id, text) in charging {
                assert_eq!(
                    Some(*text),
                    find(id),
                    "{code} publishes its measured {id} row"
                );
            }
            assert_eq!(tws, find("twsStatus"), "{code} TWS status row");
            assert_eq!(host, find("hostDevice"), "{code} host-device row");
        }
        super::stop();
    }

    #[test]
    fn the_pilot_tray_notice_slot_follows_the_later_of_a_mode_and_a_preset_result() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let (library, _store_path) = p30i_library(directory.path());
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test_with_catalog(
            &window,
            opener.clone(),
            p30i_catalog(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
                library,
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        window.global::<Actions>().invoke_connect("1".into());
        wait(&window, &events, "the P30i session", |window| {
            let app = window.global::<AppState>();
            app.get_connection() == ConnectionView::Connected
                && app.get_preset_cards().row_count() == 1
        });
        let ledger = opener.ledger();
        let opens_after_connect = opener.opens();
        let before = tray_panel_view();
        assert!(
            before
                .presets
                .iter()
                .any(|preset| preset.name == "Работа" && preset.enabled)
        );

        // 1. A partial preset owns the notice: the P30i confirms the mode field and does not apply the curve.
        assert!(tray_apply_stored_quick_preset("Работа"));
        assert_eq!(Some("Работа"), tray_panel_view().pending_preset.as_deref());
        wait(&window, &events, "the partly applied preset", |_| {
            let panel = tray_panel_view();
            panel.pending_preset.is_none() && panel.notice == TrayPanelNotice::PartialPreset
        });
        let partial = tray_panel_view();
        assert_eq!(Some(TrayPanelNoticeOwner::Preset), partial.notice_owner);
        assert!(partial.preset_notice().is_some());
        assert_eq!(
            Some("Работа"),
            partial
                .preset_result
                .as_ref()
                .map(|result| result.preset.as_str())
        );
        assert!(!partial.can_retry);
        let after_partial = partial.notice_sequence;

        // 2. A partial preset followed by a failed mode: the next mode write is swallowed, so no confirmation can
        // arrive. The later mode notice owns the slot, the panel offers Retry for its own failed mode and the older
        // preset detail is masked.
        let current = partial
            .mode_index
            .map(|index| partial.modes[index].key.clone());
        let next = partial
            .modes
            .iter()
            .find(|mode| mode.enabled && Some(&mode.key) != current.as_ref())
            .map(|mode| mode.key.clone())
            .expect("the device offers a second enabled mode");
        ledger.swallow_next_mode_write.store(true, SeqCst);
        assert!(choose_tray_mode(&next));
        wait(
            &window,
            &events,
            "the unconfirmed mode after the partial preset",
            |_| {
                let panel = tray_panel_view();
                panel.pending_mode.is_none() && panel.notice == TrayPanelNotice::ModeUnconfirmed
            },
        );
        let mode_failed = tray_panel_view();
        assert_eq!(Some(TrayPanelNoticeOwner::Mode), mode_failed.notice_owner);
        assert!(mode_failed.notice_sequence > after_partial);
        assert!(mode_failed.preset_notice().is_none());
        assert!(mode_failed.preset_result.is_some());
        assert!(mode_failed.can_retry);
        assert!(mode_failed.accepts(&TrayPanelAction::Retry));
        let after_mode_failure = mode_failed.notice_sequence;

        // 3. A failed mode followed by a partial preset: the later preset result owns the slot and the panel does not
        // offer Retry for the mode whose notice it replaced.
        assert!(tray_apply_stored_quick_preset("Работа"));
        let preset_pending = tray_panel_view();
        assert_eq!(TrayPanelNotice::None, preset_pending.notice);
        assert!(preset_pending.notice_sequence > after_mode_failure);
        assert!(!preset_pending.can_retry);
        wait(&window, &events, "the second partial preset", |_| {
            let panel = tray_panel_view();
            panel.pending_preset.is_none() && panel.notice == TrayPanelNotice::PartialPreset
        });
        let partial_again = tray_panel_view();
        assert_eq!(
            Some(TrayPanelNoticeOwner::Preset),
            partial_again.notice_owner
        );
        assert!(partial_again.preset_notice().is_some());
        assert!(!partial_again.can_retry);
        assert!(!partial_again.accepts(&TrayPanelAction::Retry));
        assert!(
            !retry_tray_mode(),
            "the mode failure masked by the preset result is not retried through the panel's Retry"
        );
        let after_second_partial = partial_again.notice_sequence;

        // 4. A successful mode choice clears the older preset notice, and the stored preset detail does not come
        // back after the mode notice replaced it.
        let current = partial_again
            .mode_index
            .map(|index| partial_again.modes[index].key.clone());
        let next = partial_again
            .modes
            .iter()
            .find(|mode| mode.enabled && Some(&mode.key) != current.as_ref())
            .map(|mode| mode.key.clone())
            .expect("the device still offers a second enabled mode");
        assert!(choose_tray_mode(&next));
        wait(
            &window,
            &events,
            "the confirmed mode clears the older preset notice",
            |_| {
                let panel = tray_panel_view();
                panel.pending_mode.is_none()
                    && panel.notice == TrayPanelNotice::None
                    && panel.notice_owner.is_none()
            },
        );
        let mode_confirmed = tray_panel_view();
        assert!(mode_confirmed.notice_sequence > after_second_partial);
        assert!(mode_confirmed.preset_notice().is_none());
        assert!(mode_confirmed.preset_result.is_some());
        assert!(!mode_confirmed.can_retry);
        assert!(!retry_tray_mode());
        assert_eq!(
            opens_after_connect,
            opener.opens(),
            "the one session served both families"
        );
        super::stop();
    }

    /// Runs `f` with the backend and returns its value (the production `with_backend` returns unit).
    fn backend_value<T>(f: impl FnOnce(&mut Backend) -> T) -> T {
        let mut value = None;
        with_backend(|backend| value = Some(f(backend)));
        value.expect("the backend value was produced")
    }

    /// W7 (#445): a Windows left click toggles the one panel host at the cursor; a platform error falls back to the
    /// main window; the panel's own callbacks run the same W5/W6 routes and Open/Quit; calling them opens no session.
    #[test]
    fn the_pilot_tray_panel_toggles_through_one_host_and_routes_its_callbacks_to_the_backend() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let seams = TestSeams::default();
        let setup = seams.setup(
            TrayBinding::presence(false, false, true),
            test_config(),
            test_library(),
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        );
        let events = start_for_test_with(&window, opener.clone(), setup);
        wait_for_connected(&window, &events);
        use crate::app::tray::TrayStatus;

        let surface = backend_value(|backend| backend.install_test_tray_panel());
        with_backend(|backend| {
            backend.preferences.tray_mut().apply(TrayStatus {
                host: true,
                registered: true,
            });
        });
        assert!(backend_value(|backend| backend.preferences.tray().hosted()));
        let opened = opener.opens();

        if crate::config::TrayPlatform::current() == crate::config::TrayPlatform::Windows {
            with_backend(Backend::toggle_tray_panel);
            assert_eq!(1, surface.toggles());
            assert!(surface.is_fake_open(), "the first click shows the panel");
            with_backend(Backend::toggle_tray_panel);
            assert_eq!(2, surface.toggles());
            assert!(!surface.is_fake_open(), "the repeated click hides it");
            assert_eq!(opened, opener.opens(), "toggling opens no second session");
            assert_eq!(
                0,
                seams.presentations(),
                "showing the panel does not show the main window"
            );

            surface.fail_next_toggle();
            with_backend(Backend::toggle_tray_panel);
            assert_eq!(
                1,
                seams.presentations(),
                "a platform error falls back to the main window"
            );
        } else {
            with_backend(Backend::toggle_tray_panel);
            assert_eq!(
                0,
                surface.toggles(),
                "Linux keeps the previous open behaviour"
            );
            assert_eq!(1, seams.presentations());
        }

        // A user callback from the panel's own Slint unit reaches the backend through the host's dispatch.
        let panel = backend_value(|backend| backend.tray_panel_window_for_test())
            .expect("the injected panel window has a strong handle");
        panel.invoke_choose_mode("Normal".into());
        wait(
            &window,
            &events,
            "the panel's chosen Normal mode is confirmed",
            |_| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == "Normal")
            },
        );
        assert_eq!(
            opened,
            opener.opens(),
            "a mode click reuses the open session"
        );

        panel.invoke_open();
        assert_eq!(
            2,
            seams.presentations(),
            "Open shows and raises the main window"
        );
        assert!(!surface.is_fake_open(), "Open hides the panel first");

        panel.invoke_quit();
        assert_eq!(1, seams.end_requests(), "Quit ends the event loop");
        assert!(
            backend_value(|backend| backend.tray_panel_window_for_test()).is_none(),
            "Quit releases the panel host"
        );
        assert!(!surface.is_fake_open());
        super::stop();
    }

    /// The pilot's native menu gets the same enabled modes and stable keys as the panel, its section switches are
    /// live and saved, and LDAC obeys the platform visibility rule.
    #[test]
    fn the_pilot_native_menu_actions_use_fresh_views_and_live_visibility() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let ledger = opener.ledger();
        use crate::app::tray::TrayStatus;
        with_backend(|backend| {
            backend.preferences.tray_mut().apply(TrayStatus {
                host: true,
                registered: true,
            });
        });
        // A real host report is followed by render_tray; the test delivers it directly and triggers that render.
        window.global::<Actions>().invoke_set_tray_item(0, true);
        let state = window.global::<AppState>();
        let windows_pilot =
            crate::config::TrayPlatform::current() == crate::config::TrayPlatform::Windows;
        assert_eq!(
            windows_pilot,
            state.get_app_tray_items_available(),
            "the settings page offers the W7 tray switches only in the Windows pilot"
        );
        if !windows_pilot {
            assert!(
                backend_value(|backend| backend.tray_menu_modes.is_empty()),
                "the Linux pilot keeps no newly wired native menu mode section"
            );
            let view = tray_panel_view();
            let visibility = backend_value(|backend| {
                backend
                    .preferences
                    .tray_visibility(crate::app::tray::tray_menu_capabilities(&view, true))
            });
            assert_eq!(
                crate::config::TrayVisibility::default(),
                visibility,
                "the Linux pilot menu keeps its previous hidden optional sections"
            );
            with_backend(|backend| backend.tray_menu_choose_mode(0));
            assert!(
                tray_panel_view().pending_mode.is_none(),
                "a native menu action cannot select a mode when the Linux menu has no wired modes"
            );
            super::stop();
            return;
        }
        let initial = tray_panel_view();
        let expected: Vec<String> = initial
            .modes
            .iter()
            .filter(|mode| mode.enabled)
            .map(|mode| mode.key.clone())
            .collect();
        let published = backend_value(|backend| backend.tray_menu_modes.clone());
        assert_eq!(
            expected, published,
            "the menu published the enabled keys in order"
        );
        assert_eq!(Some("Normal"), expected.first().map(String::as_str));
        assert!(published.contains(&"Transparency".to_owned()));
        // The old menu's index 0 resolves through the published key snapshot to Transparency; a fresh-list lookup
        // would pick the first mode (Normal) instead.
        with_backend(|backend| backend.tray_menu_modes = vec!["Transparency".to_owned()]);
        let release = ledger.hold_next_mode_reply();
        with_backend(|backend| backend.tray_menu_choose_mode(0));
        let pending = tray_panel_view();
        assert_eq!(
            Some("Transparency".to_owned()),
            pending.pending_mode,
            "the old menu position resolved to the stable key and W5 admitted it"
        );
        assert!(pending.busy());
        assert!(
            backend_value(|backend| backend.tray_menu_modes.is_empty()),
            "a pending mode hides the menu modes"
        );
        release
            .send(())
            .expect("the held menu mode reply is released for the confirmation");
        wait(&window, &events, "the menu mode is confirmed", |_| {
            let view = tray_panel_view();
            view.pending_mode.is_none()
                && view
                    .mode_index
                    .and_then(|index| view.modes.get(index))
                    .is_some_and(|mode| mode.key == "Transparency")
                && !backend_value(|backend| backend.tray_menu_modes.is_empty())
        });
        assert!(
            !backend_value(|backend| backend.tray_menu_modes.is_empty()),
            "the menu modes return after the confirmation"
        );

        // The section switches are saved live and the visibility flags follow them and the platform rule.
        window.global::<Actions>().invoke_set_tray_item(1, false);
        assert!(!state.get_tray_modes());
        assert!(
            backend_value(|backend| backend.tray_menu_modes.is_empty()),
            "turning modes off removes them from the published menu"
        );
        with_backend(|backend| {
            backend.preferences.tray_mut().apply(TrayStatus {
                host: true,
                registered: true,
            });
        });
        let view = tray_panel_view();
        let visibility = backend_value(|backend| {
            backend
                .preferences
                .tray_visibility(crate::app::tray::tray_menu_capabilities(&view, true))
        });
        assert!(
            !visibility.modes,
            "turning modes off hides the menu section"
        );
        assert!(visibility.battery && visibility.presets);
        assert_eq!(
            crate::config::TrayPlatform::current().offers_ldac(),
            visibility.ldac,
            "Windows keeps LDAC out of the tray even when the confirmed model reports it"
        );
        assert!(!backend_value(|backend| backend
            .preferences
            .settings()
            .tray_items
            .modes));
        // The optional Airplane Mode tray switch is published and saved live; the shared W7 filter removes only
        // that policy key, so the pilot's offered modes and the visible menu stay intact when it is turned off.
        window.global::<Actions>().invoke_set_tray_item(1, true);
        assert!(state.get_tray_airplane_mode());
        let modes_before: Vec<String> = tray_panel_view()
            .modes
            .iter()
            .map(|mode| mode.key.clone())
            .collect();
        window.global::<Actions>().invoke_set_tray_item(4, false);
        assert!(!state.get_tray_airplane_mode());
        assert!(!backend_value(|backend| backend
            .preferences
            .settings()
            .tray_items
            .airplane_mode));
        assert_eq!(
            modes_before,
            tray_panel_view()
                .modes
                .iter()
                .map(|mode| mode.key.clone())
                .collect::<Vec<_>>(),
            "the optional tray switch leaves the pilot's offered modes intact"
        );
        super::stop();
    }

    /// P3(d): the real fallback closure of the pilot host presents the main window after a W2 layout failure.
    #[test]
    fn a_layout_failure_through_the_pilot_host_fallback_presents_the_main_window() {
        use crate::tray_window::TrayHideReason;

        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let seams = TestSeams::default();
        let setup = seams.setup(
            TrayBinding::presence(false, false, true),
            test_config(),
            test_library(),
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        );
        let events = start_for_test_with(&window, opener.clone(), setup);
        wait_for_connected(&window, &events);
        let _surface = backend_value(|backend| backend.install_test_tray_panel());
        let host = backend_value(|backend| backend.tray_panel_host_for_test())
            .expect("the injected host has a strong handle");
        host.handle_hidden(TrayHideReason::LayoutFailed);
        assert_eq!(
            1,
            seams.presentations(),
            "LayoutFailed reaches the pilot's main-window fallback"
        );
        super::stop();
    }

    /// S3: creating and deleting a quick preset republishes the native menu immediately; while the preset is
    /// pending, the menu offers no active mode or preset action and restores after confirmation.
    #[test]
    fn the_pilot_native_menu_follows_preset_changes_and_its_busy_state() {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let ledger = opener.ledger();
        let actions = window.global::<Actions>();
        use crate::app::tray::TrayStatus;
        with_backend(|backend| {
            backend.preferences.tray_mut().apply(TrayStatus {
                host: true,
                registered: true,
            });
        });
        actions.invoke_set_tray_item(0, true);
        if crate::config::TrayPlatform::current() != crate::config::TrayPlatform::Windows {
            let view = tray_panel_view();
            let visibility = backend_value(|backend| {
                backend
                    .preferences
                    .tray_visibility(crate::app::tray::tray_menu_capabilities(&view, true))
            });
            assert_eq!(
                crate::config::TrayVisibility::default(),
                visibility,
                "the Linux pilot native menu keeps its previous hidden optional sections"
            );
            assert!(
                !window.global::<AppState>().get_app_tray_items_available(),
                "the Linux pilot does not offer the Windows tray composition switches"
            );
            assert!(
                backend_value(|backend| backend.tray_menu_modes.is_empty()),
                "the Linux pilot native menu has no newly wired optional mode section"
            );
            super::stop();
            return;
        }

        actions.invoke_save_quick_preset("Work".into(), false);
        wait(&window, &events, "the created preset is listed", |_| {
            tray_panel_view()
                .presets
                .iter()
                .any(|preset| preset.name == "Work")
                && backend_value(|backend| {
                    backend
                        .tray_menu_presets
                        .iter()
                        .any(|(name, enabled, applied)| name == "Work" && *enabled && !*applied)
                })
        });
        assert!(backend_value(|backend| backend
            .tray_menu_presets
            .iter()
            .any(|(name, enabled, applied)| name == "Work"
                && *enabled
                && !*applied)));

        let release = ledger.hold_next_reply();
        with_backend(|backend| backend.tray_menu_apply_stored_quick_preset("Work"));
        let pending = tray_panel_view();
        assert_eq!(Some("Work".to_owned()), pending.pending_preset);
        assert!(pending.busy());
        assert!(backend_value(|backend| backend.tray_menu_modes.is_empty()));
        assert!(backend_value(|backend| backend
            .tray_menu_presets
            .iter()
            .all(|(_, enabled, _)| !*enabled)));
        assert!(backend_value(|backend| backend.tray_menu_modes.is_empty()));
        release
            .send(())
            .expect("the held preset reply is released for its confirmation");
        wait(&window, &events, "the menu preset settles", |_| {
            tray_panel_view().pending_preset.is_none()
                && !backend_value(|backend| backend.tray_menu_modes.is_empty())
                && backend_value(|backend| {
                    backend
                        .tray_menu_presets
                        .iter()
                        .any(|(name, enabled, applied)| name == "Work" && *enabled && *applied)
                })
        });
        assert!(!backend_value(|backend| backend.tray_menu_modes.is_empty()));
        assert!(backend_value(|backend| backend
            .tray_menu_presets
            .iter()
            .any(|(name, enabled, applied)| name == "Work"
                && *enabled
                && *applied)));

        // Change the confirmed mode after the successful application: the saved preset no longer matches the
        // device. Load refreshes the saved preset from the current settings and must republish the menu's applied
        // mark without waiting for another event.
        assert!(choose_tray_mode("Normal"));
        wait(&window, &events, "the changed mode is confirmed", |_| {
            let view = tray_panel_view();
            view.pending_mode.is_none()
                && view
                    .mode_index
                    .and_then(|index| view.modes.get(index))
                    .is_some_and(|mode| mode.key == "Normal")
                && view
                    .presets
                    .iter()
                    .find(|preset| preset.name == "Work")
                    .is_some_and(|preset| preset.state == TrayPresetState::NotApplied)
                && backend_value(|backend| {
                    backend
                        .tray_menu_presets
                        .iter()
                        .any(|(name, enabled, applied)| name == "Work" && *enabled && !*applied)
                })
        });
        let changed = tray_panel_view();
        assert_eq!(
            Some(TrayPresetState::NotApplied),
            changed
                .presets
                .iter()
                .find(|preset| preset.name == "Work")
                .map(|preset| preset.state)
        );
        assert!(backend_value(|backend| backend
            .tray_menu_presets
            .iter()
            .any(|(name, enabled, applied)| name == "Work"
                && *enabled
                && !*applied)));

        actions.invoke_preset_load("Work".into());
        let loaded = tray_panel_view();
        assert_eq!(
            Some(TrayPresetState::MatchesCurrent),
            loaded
                .presets
                .iter()
                .find(|preset| preset.name == "Work")
                .map(|preset| preset.state),
            "Load changes the saved record, so it matches the current settings but was not applied"
        );
        assert!(
            backend_value(|backend| backend
                .tray_menu_presets
                .iter()
                .any(|(name, enabled, applied)| name == "Work" && *enabled && !*applied)),
            "Load republishes the menu's cleared applied mark immediately"
        );

        actions.invoke_delete_quick_preset(displayed_preset(&window, "Work"));
        wait(
            &window,
            &events,
            "the removed preset leaves the view",
            |_| {
                tray_panel_view()
                    .presets
                    .iter()
                    .all(|preset| preset.name != "Work")
                    && backend_value(|backend| {
                        backend
                            .tray_menu_presets
                            .iter()
                            .all(|(name, _, _)| name != "Work")
                    })
            },
        );
        assert!(backend_value(|backend| backend
            .tray_menu_presets
            .iter()
            .all(|(name, _, _)| name != "Work")));
        super::stop();
    }

    /// F4: the applied mark belongs to the saved record, not its name. Overwriting the applied preset, or deleting
    /// and recreating it under the same name, leaves it matching the current settings without being applied; editing
    /// or deleting another preset keeps the applied record's mark.
    #[test]
    fn replacing_or_recreating_the_applied_preset_does_not_keep_the_applied_mark() {
        let (_directory, window, events, opener) = migrated_window();
        let actions = window.global::<Actions>();
        let name = PRESET;
        let state = || {
            tray_panel_view()
                .presets
                .iter()
                .find(|preset| preset.name == name)
                .map(|preset| preset.state)
        };
        let change_current = || {
            let gain = {
                let app = window.global::<AppState>();
                let band = app.get_eq_bands().row_data(0).expect("the first band");
                if band.value < app.get_eq_max() - 10 {
                    band.value + 10
                } else {
                    band.value - 10
                }
            };
            actions.invoke_set_live_equalizer(0, gain);
        };

        assert!(tray_apply_stored_quick_preset(name));
        wait(&window, &events, "the preset applied", |_| {
            tray_panel_view().pending_preset.is_none()
                && state() == Some(TrayPresetState::AppliedLast)
        });

        // The user changes the settings, then overwrites the applied preset from the current state.
        change_current();
        wait(
            &window,
            &events,
            "the changed setting no longer matches the applied preset",
            |_| !tray_panel_view().busy() && state() == Some(TrayPresetState::NotApplied),
        );
        actions.invoke_save_quick_preset(name.into(), true);
        wait(
            &window,
            &events,
            "the overwritten preset matches the current settings",
            |_| !tray_panel_view().busy() && state() == Some(TrayPresetState::MatchesCurrent),
        );
        assert_ne!(
            Some(TrayPresetState::AppliedLast),
            state(),
            "Overwriting the applied record under the same name does not make the new record applied"
        );
        assert!(
            preset_marks(&window)
                .iter()
                .any(|(preset, mark)| preset == name && *mark == 1),
            "the presets page shows the same matched, not applied, state"
        );

        // Applying the recreated record works, then deleting and recreating it under the same name clears the mark.
        assert!(tray_apply_stored_quick_preset(name));
        wait(&window, &events, "the replaced preset applied", |_| {
            tray_panel_view().pending_preset.is_none()
                && state() == Some(TrayPresetState::AppliedLast)
        });
        actions.invoke_delete_quick_preset(displayed_preset(&window, name));
        wait(&window, &events, "the applied preset deleted", |_| {
            state().is_none()
        });
        actions.invoke_save_quick_preset(name.into(), false);
        wait(
            &window,
            &events,
            "the recreated preset matches the current settings",
            |_| !tray_panel_view().busy() && state() == Some(TrayPresetState::MatchesCurrent),
        );
        assert_ne!(
            Some(TrayPresetState::AppliedLast),
            state(),
            "a recreated record under the same name is not the record that was applied"
        );

        // Editing or deleting another preset leaves the applied record's mark alone.
        assert!(tray_apply_stored_quick_preset(name));
        wait(&window, &events, "the recreated preset applied", |_| {
            tray_panel_view().pending_preset.is_none()
                && state() == Some(TrayPresetState::AppliedLast)
        });
        actions.invoke_save_quick_preset("Другой".into(), false);
        wait(&window, &events, "another preset saved", |_| {
            tray_panel_view()
                .presets
                .iter()
                .any(|preset| preset.name == "Другой")
        });
        actions.invoke_set_quick_preset_field_enabled(
            displayed_preset(&window, "Другой"),
            "manualNoiseCanceling".into(),
            false,
        );
        assert_eq!(
            Some(TrayPresetState::AppliedLast),
            state(),
            "editing another preset keeps the applied record's mark"
        );
        actions.invoke_delete_quick_preset(displayed_preset(&window, "Другой"));
        wait(&window, &events, "the other preset deleted", |_| {
            tray_panel_view()
                .presets
                .iter()
                .all(|preset| preset.name != "Другой")
        });
        assert_eq!(
            Some(TrayPresetState::AppliedLast),
            state(),
            "deleting another preset keeps the applied record's mark"
        );
        assert_eq!(1, opener.opens());
        super::stop();
    }

    /// F4: a request admitted before the saved record was replaced or deleted no longer admits its key. A fresh
    /// request from the new record is accepted; the stale one sends no frame.
    #[test]
    fn a_stale_preset_request_does_not_apply_a_replaced_or_recreated_record() {
        let opener = Arc::new(RecordingOpener::new());
        let (_directory, window, events) = migrated_window_with(
            silent_transfer(),
            Arc::clone(&opener) as Arc<dyn SessionOpener>,
        );
        let actions = window.global::<Actions>();
        let name = PRESET;
        let change_current = || {
            let gain = {
                let app = window.global::<AppState>();
                let band = app.get_eq_bands().row_data(0).expect("the first band");
                if band.value < app.get_eq_max() - 10 {
                    band.value + 10
                } else {
                    band.value - 10
                }
            };
            actions.invoke_set_live_equalizer(0, gain);
        };

        let stale = tray_panel_view()
            .admit(TrayPanelAction::ApplyStoredQuickPreset(name.into()))
            .expect("the initial preset is offered");
        actions.invoke_save_quick_preset(name.into(), true);
        assert!(
            !tray_panel_view().still_admits(&stale),
            "replacing the record under the same name invalidates the admitted request"
        );
        let frames = opener.ledger().frames().len();
        assert!(!tray_apply_stored_quick_preset_request(&stale));
        assert!(tray_panel_view().pending_preset.is_none());
        assert_eq!(
            frames,
            opener.ledger().frames().len(),
            "the stale request sent no preset frame"
        );

        // The fresh request from the replaced record applies it.
        change_current();
        wait(
            &window,
            &events,
            "the setting changed before the fresh preset request",
            |window| {
                let view = tray_panel_view();
                view.pending_preset.is_none()
                    && !view.busy()
                    && preset_marks(window)
                        .iter()
                        .any(|(preset, mark)| preset == name && *mark == 0)
            },
        );
        let fresh = tray_panel_view()
            .admit(TrayPanelAction::ApplyStoredQuickPreset(name.into()))
            .expect("the replaced record is offered");
        assert!(tray_apply_stored_quick_preset_request(&fresh));
        wait(&window, &events, "the replaced preset applied", |_| {
            let view = tray_panel_view();
            view.pending_preset.is_none()
                && view.presets.iter().any(|preset| {
                    preset.name == name && preset.state == TrayPresetState::AppliedLast
                })
        });
        let after_fresh = opener.ledger().frames().len();
        assert!(
            after_fresh > frames,
            "the fresh request sent its preset write"
        );

        // Deleting the record also invalidates a request admitted from its old view.
        let stale_delete = tray_panel_view()
            .admit(TrayPanelAction::ApplyStoredQuickPreset(name.into()))
            .expect("the saved record is offered before deletion");
        actions.invoke_delete_quick_preset(displayed_preset(&window, name));
        assert!(
            tray_panel_view()
                .presets
                .iter()
                .all(|preset| preset.name != name)
        );
        assert!(!tray_panel_view().still_admits(&stale_delete));
        let frames = opener.ledger().frames().len();
        assert!(!tray_apply_stored_quick_preset_request(&stale_delete));
        assert!(tray_panel_view().pending_preset.is_none());
        assert_eq!(
            frames,
            opener.ledger().frames().len(),
            "the deleted record's request sent no preset frame"
        );

        // A fresh request after recreating the record under the same name works.
        actions.invoke_save_quick_preset(name.into(), false);
        change_current();
        wait(
            &window,
            &events,
            "the setting changed before the recreated preset request",
            |window| {
                let view = tray_panel_view();
                view.pending_preset.is_none()
                    && !view.busy()
                    && preset_marks(window)
                        .iter()
                        .any(|(preset, mark)| preset == name && *mark == 0)
            },
        );
        let fresh = tray_panel_view()
            .admit(TrayPanelAction::ApplyStoredQuickPreset(name.into()))
            .expect("the recreated record is offered");
        assert!(tray_apply_stored_quick_preset_request(&fresh));
        wait(&window, &events, "the recreated preset applied", |_| {
            let view = tray_panel_view();
            view.pending_preset.is_none()
                && view.presets.iter().any(|preset| {
                    preset.name == name && preset.state == TrayPresetState::AppliedLast
                })
        });
        assert!(
            opener.ledger().frames().len() > frames,
            "the fresh request for the recreated record sent its preset write"
        );
        super::stop();
    }

    /// P3(c): switching to another device keeps the existing pilot host and republishes the new model into it.
    #[test]
    fn switching_the_target_republishes_the_existing_pilot_tray_host() {
        use crate::app::tray::TrayStatus;

        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let _surface = backend_value(|backend| backend.install_test_tray_panel());
        with_backend(|backend| {
            backend.preferences.tray_mut().apply(TrayStatus {
                host: true,
                registered: true,
            });
        });
        window.global::<Actions>().invoke_set_tray_item(0, true);
        let host_before = backend_value(|backend| backend.tray_panel_host_for_test())
            .expect("the injected host has a strong handle");
        let name_before = backend_value(|backend| backend.tray_panel_window_for_test())
            .expect("the injected window has a strong handle")
            .get_device_name();
        assert_eq!("Liberty 4 Pro", name_before.as_str());

        window
            .global::<Actions>()
            .invoke_connect("2".to_string().into());
        wait(
            &window,
            &events,
            "the Space One Pro is connected",
            |window| {
                window.global::<AppState>().get_connection() == ConnectionView::Connected
                    && window.global::<AppState>().get_device_name() == "Space One Pro"
            },
        );
        let host_after = backend_value(|backend| backend.tray_panel_host_for_test())
            .expect("the host stays alive across the switch");
        assert!(host_before.same_host(&host_after));
        let name_after = backend_value(|backend| backend.tray_panel_window_for_test())
            .expect("the window stays alive across the switch")
            .get_device_name();
        assert_eq!("Space One Pro", name_after.as_str());
        super::stop();
    }

    /// R2-P1: W2's direct show confirms its placement synchronously while the click callback still borrows the
    /// backend. A width-clamped confirmation must hide the panel and present the main window directly from that
    /// borrow, never re-enter `with_backend` as an ignored nested call.
    #[cfg(target_os = "windows")]
    #[test]
    fn a_synchronous_width_clamp_during_the_click_presents_the_pilot_main_window() {
        use crate::app::tray::TrayStatus;
        use crate::tray_window::{TrayPlacement, TrayPoint, TraySize};

        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let seams = TestSeams::default();
        let setup = seams.setup(
            TrayBinding::presence(false, false, true),
            test_config(),
            test_library(),
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        );
        let events = start_for_test_with(&window, opener.clone(), setup);
        wait_for_connected(&window, &events);
        let surface = backend_value(|backend| backend.install_test_tray_panel());
        with_backend(|backend| {
            backend.preferences.tray_mut().apply(TrayStatus {
                host: true,
                registered: true,
            });
        });
        let opened = opener.opens();
        let narrow = TrayPlacement {
            position: TrayPoint::new(0, 0),
            size: TraySize::new(300, 400),
            size_clamped: true,
            dpi: 96,
        };
        surface.set_sync_placement(Some(narrow));
        with_backend(Backend::toggle_tray_panel);
        assert_eq!(
            1,
            seams.presentations(),
            "the synchronous width clamp presents the main window from inside the click borrow"
        );
        assert!(!surface.is_fake_open(), "the width-clamped panel is hidden");
        assert_eq!(opened, opener.opens(), "the fallback opens no new session");
        super::stop();
    }

    /// R2-P2: a main window hidden into the tray is restored by the panel's Open button and by a second launch while
    /// the panel is open; the presenter actually shows the window, the panel closes and no session is opened.
    #[test]
    fn open_and_a_second_launch_restore_a_pilot_window_hidden_to_the_tray() {
        use crate::app::tray::TrayStatus;

        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        let seams = TestSeams::default();
        let mut setup = seams.setup(
            TrayBinding::presence(false, false, true),
            test_config(),
            test_library(),
            app_diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        );
        let presentations = Arc::clone(&seams.presentations);
        setup.present = Box::new(move |window: &AppWindow| {
            window.show().expect("the presenter shows the main window");
            presentations.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        let events = start_for_test_with(&window, opener.clone(), setup);
        wait_for_connected(&window, &events);
        let surface = backend_value(|backend| backend.install_test_tray_panel());
        with_backend(|backend| {
            backend.preferences.tray_mut().apply(TrayStatus {
                host: true,
                registered: true,
            });
        });
        window.show().expect("the main window shows");
        assert!(window.window().is_visible());
        let opened = opener.opens();

        // The user closes the main window into the tray; the panel is then opened by the tray icon.
        with_backend(Backend::close_requested);
        assert!(
            !window.window().is_visible(),
            "a hosted tray hides the main window on close"
        );
        assert!(backend_value(|backend| backend.hidden_to_tray));
        let host = backend_value(|backend| backend.tray_panel_host_for_test())
            .expect("the injected host has a strong handle");
        let _ = host.toggle_at_cursor().expect("the fake panel shows");
        assert!(surface.is_fake_open());
        let panel = backend_value(|backend| backend.tray_panel_window_for_test())
            .expect("the injected panel window has a strong handle");
        panel.invoke_open();
        assert!(
            window.window().is_visible(),
            "the panel's Open button presents the hidden main window"
        );
        assert!(!surface.is_fake_open(), "Open hides the panel first");
        assert!(!backend_value(|backend| backend.hidden_to_tray));
        assert_eq!(1, seams.presentations());
        assert_eq!(opened, opener.opens(), "Open opens no second session");

        // The main window is hidden into the tray again while the panel is open; a second launch restores it.
        with_backend(Backend::close_requested);
        assert!(!window.window().is_visible());
        assert!(backend_value(|backend| backend.hidden_to_tray));
        let _ = host.toggle_at_cursor().expect("the fake panel shows again");
        assert!(surface.is_fake_open());
        super::show_from_elsewhere();
        assert!(
            window.window().is_visible(),
            "the second launch presents the hidden main window"
        );
        assert!(!surface.is_fake_open(), "the second launch hides the panel");
        assert!(!backend_value(|backend| backend.hidden_to_tray));
        assert_eq!(2, seams.presentations());
        assert_eq!(
            opened,
            opener.opens(),
            "the second launch opens no new session"
        );
        super::stop();
    }

    #[test]
    fn the_debug_opener_variants_are_selected_by_the_test_opener_value() {
        use std::ffi::OsStr;

        use super::{TestOpenerKind, test_opener_kind_for_value};

        assert_eq!(None, test_opener_kind_for_value(None));
        assert_eq!(
            Some(TestOpenerKind::Virtual),
            test_opener_kind_for_value(Some(OsStr::new("virtual")))
        );
        assert_eq!(
            Some(TestOpenerKind::Virtual),
            test_opener_kind_for_value(Some(OsStr::new("anything-else"))),
            "the original any-value virtual selection keeps working"
        );
        assert_eq!(
            Some(TestOpenerKind::OneEarbud),
            test_opener_kind_for_value(Some(OsStr::new("virtual-one-earbud")))
        );
        assert_eq!(
            Some(TestOpenerKind::Fault),
            test_opener_kind_for_value(Some(OsStr::new("virtual-fault")))
        );
    }

    /// S1.1 at the window boundary: the watcher coalesces the intermediate Normal confirmation away and
    /// only the newer Transparency snapshot reaches the window. The tray's own successful completion still
    /// settles its wait; Transparency keeps display priority, the controls return and nothing is resent.
    #[test]
    fn a_coalesced_mode_confirmation_still_settles_the_waiting_tray_mode_and_shows_the_newer_snapshot()
     {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let ledger = opener.ledger();
        let initial = tray_panel_view();
        assert_eq!(
            Some("NoiseCanceling"),
            initial
                .mode_index
                .map(|index| initial.modes[index].key.as_str())
        );

        assert!(choose_tray_mode("Normal"));

        // The tray's write confirms Normal (R2), but the watcher event for R2 is deliberately not delivered
        // to the window: the test acts as a subscriber that coalesces it away.
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut held = Vec::new();
        let mut saw_normal_snapshot = false;
        while !saw_normal_snapshot {
            let event = events
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .expect("the tray's Normal write is confirmed");
            match &event {
                Event::ViewChanged { view, .. }
                    if view.last_confirmed.and_then(|state| state.sound_mode)
                        == Some(SoundMode::Normal) =>
                {
                    saw_normal_snapshot = true;
                }
                Event::ViewChanged { .. } => {}
                _ => held.push(event),
            }
        }
        assert!(saw_normal_snapshot);

        // The main window changes the device to Transparency (R3). Its snapshot is the only one the
        // window receives; R2 (Normal) was skipped.
        window.global::<Actions>().invoke_set_scale(1);
        let mut saw_transparency_snapshot = false;
        while !saw_transparency_snapshot {
            let event = events
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .expect("the main window's Transparency write is confirmed");
            match &event {
                Event::ViewChanged { view, .. }
                    if view.last_confirmed.and_then(|state| state.sound_mode)
                        == Some(SoundMode::Transparency) =>
                {
                    saw_transparency_snapshot = true;
                    held.push(event);
                }
                Event::ViewChanged { .. } => {}
                _ => held.push(event),
            }
        }
        assert!(saw_transparency_snapshot);
        let mut dispatched_tray_finished = false;
        for event in held {
            if matches!(&event, Event::TrayModeFinished { .. }) {
                dispatched_tray_finished = true;
            }
            dispatch(event);
        }
        wait(
            &window,
            &events,
            "the newer Transparency snapshot",
            |window| window.global::<AppState>().get_scale_position() == 1,
        );
        if !dispatched_tray_finished {
            loop {
                let event = events
                    .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                    .expect("the tray command reports its typed completion");
                let finished = matches!(&event, Event::TrayModeFinished { .. });
                dispatch(event);
                if finished {
                    break;
                }
            }
        }

        let view = tray_panel_view();
        assert_eq!(
            None, view.pending_mode,
            "the waiting Normal command settles on its own confirmed outcome"
        );
        assert!(!view.busy(), "the controls are available again");
        assert_eq!(TrayPanelNotice::None, view.notice);
        assert_eq!(
            Some("Transparency"),
            view.mode_index.map(|index| view.modes[index].key.as_str()),
            "the newer Transparency snapshot keeps display priority over the older Normal outcome"
        );
        assert!(view.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
        assert!(view.accepts(&TrayPanelAction::ChooseMode("NoiseCanceling".into())));
        assert_eq!(TrayPanelConnection::Ready, view.connection);
        assert_eq!(1, window.global::<AppState>().get_scale_position());
        assert!(
            window
                .global::<AppState>()
                .get_error_message()
                .key
                .is_empty(),
            "no false error banner for the coalesced confirmation"
        );
        let frames = ledger.mode_frames();
        assert_eq!(
            2,
            frames.len(),
            "one Normal write and one Transparency write reached the device: {frames:?}"
        );
        assert!(
            frames
                .iter()
                .all(|frame| frame.command == SOUND_MODE_COMMAND)
        );
        assert_eq!(1, opener.opens(), "both writes reused the one session");
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "neither the settled tray request nor the snapshot is resent"
        );
        super::stop();
    }

    /// S1.2 at the window boundary: the main window's write of Transparency confirms successfully while
    /// the tray's own Transparency request (another strength position of the same mode key) is still
    /// pending. That foreign confirmation must not settle the tray's wait; the tray's own write is
    /// swallowed and ends unconfirmed with Retry for its key, keeping the main window's confirmed state.
    #[test]
    fn a_foreign_confirmation_of_the_same_mode_keeps_the_trays_pending_write_until_its_own_timeout()
    {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let ledger = opener.ledger();
        let before = tray_panel_view();
        assert_eq!(
            Some("NoiseCanceling"),
            before
                .mode_index
                .map(|index| before.modes[index].key.as_str())
        );

        // Hold the device's reply to the first (main window's) Transparency write, so the tray's own request can
        // be accepted and queued behind it before that first write confirms.
        let release = ledger.hold_next_mode_reply();
        window.global::<Actions>().invoke_set_scale(1);
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while ledger.mode_frames().is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "the main-window mode write reaches the transport"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(1, ledger.mode_frames().len());
        // The tray command will be the next mode write: swallow it before releasing the first reply.
        ledger.swallow_next_mode_write.store(true, SeqCst);
        assert!(choose_tray_mode("Transparency"));
        let pending = tray_panel_view();
        assert_eq!(Some("Transparency".into()), pending.pending_mode);
        assert!(pending.busy());
        release
            .send(())
            .expect("the held main-window reply is released");

        // The main window's Transparency write completes and its snapshot shows Transparency; the tray wait
        // stays busy: the snapshot reports the target key but not this request's position.
        wait(
            &window,
            &events,
            "the main-window Transparency confirmation",
            |window| window.global::<AppState>().get_scale_position() == 1,
        );
        let after_main = tray_panel_view();
        assert_eq!(
            Some("Transparency".into()),
            after_main.pending_mode,
            "the main window's confirmation of the same mode does not settle the tray's own request"
        );
        assert!(after_main.busy());
        assert_eq!(TrayPanelNotice::None, after_main.notice);
        assert_eq!(
            Some("Transparency"),
            after_main
                .mode_index
                .map(|index| after_main.modes[index].key.as_str()),
            "the main window's confirmed state stays displayed while the tray request waits"
        );

        // The tray's own swallowed write ends unconfirmed: ModeUnconfirmed and Retry for Transparency, with
        // the main window's confirmed strength position kept.
        wait(&window, &events, "the tray command's own timeout", |_| {
            let view = tray_panel_view();
            view.pending_mode.is_none() && view.notice == TrayPanelNotice::ModeUnconfirmed
        });
        let failed = tray_panel_view();
        assert_eq!(None, failed.pending_mode);
        assert_eq!(TrayPanelNotice::ModeUnconfirmed, failed.notice);
        assert_eq!(TrayPanelConnection::Ready, failed.connection);
        assert_eq!(
            Some("Transparency"),
            failed
                .mode_index
                .map(|index| failed.modes[index].key.as_str()),
            "the last confirmed state is preserved"
        );
        assert_eq!(
            1,
            window.global::<AppState>().get_scale_position(),
            "the main window's confirmed Transparency position stays shown"
        );
        assert!(!failed.busy());
        assert!(failed.can_retry, "the failed tray selection offers Retry");
        assert!(failed.accepts(&TrayPanelAction::Retry));
        let frames = ledger.mode_frames();
        assert_eq!(
            2,
            frames.len(),
            "one main-window write and one tray write reached the transport: {frames:?}"
        );
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "the failed tray write is not repeated automatically"
        );
        assert_eq!(1, opener.opens(), "both writes stayed in the one session");
        // A Retry must replay the panel's original position rather than accept the
        // main window's other position as confirmation of the same top-level mode.
        assert!(retry_tray_mode());
        wait(
            &window,
            &events,
            "the original tray position confirmed",
            |window| {
                !tray_panel_view().busy() && window.global::<AppState>().get_scale_position() == 5
            },
        );
        let frames = ledger.mode_frames();
        assert_eq!(3, frames.len());
        assert_eq!(frames[1], frames[2]);
        assert!(!tray_panel_view().can_retry);
        super::stop();
    }

    // ---------------------------------------------------------------------------------------------
    // F4: a saved quick preset's Retry repeats the exact record revision and connection generation
    // it was admitted for. A record edited, replaced, deleted or recreated under the same name after
    // a failed application is never applied by the stale Retry; an unchanged record stays retryable.
    // ---------------------------------------------------------------------------------------------

    /// A recording virtual Liberty 4 Pro whose first sound-mode write is acknowledged but reports a
    /// mismatching mode, so the first preset application fails quickly while the link stays up; later writes
    /// on the same connection apply normally.
    struct PresetFaultProvider {
        ledger: Arc<RecordingLedger>,
        initial: SoundModeSetting,
        reported: SoundModeSetting,
    }

    #[async_trait]
    impl TransportProvider for PresetFaultProvider {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let inner =
                VirtualSoundcoreDevice::with_first_sound_mode_mismatch(self.initial, self.reported);
            let link = inner.connect(target).await?;
            Ok(Box::new(RecordingLink {
                inner: link,
                ledger: Arc::clone(&self.ledger),
            }))
        }
    }

    struct PresetFaultOpener {
        ledger: Arc<RecordingLedger>,
        initial: SoundModeSetting,
        reported: SoundModeSetting,
    }

    impl PresetFaultOpener {
        fn new(initial: SoundModeSetting, reported: SoundModeSetting) -> Self {
            Self {
                ledger: Arc::default(),
                initial,
                reported,
            }
        }

        fn ledger(&self) -> Arc<RecordingLedger> {
            Arc::clone(&self.ledger)
        }

        fn opens(&self) -> usize {
            self.ledger.opens.load(SeqCst)
        }
    }

    impl SessionOpener for PresetFaultOpener {
        fn open(&self, _entry: &DeviceEntry) -> lifecycle::OpenFuture {
            self.ledger.opens.fetch_add(1, SeqCst);
            let provider = PresetFaultProvider {
                ledger: Arc::clone(&self.ledger),
                initial: self.initial,
                reported: self.reported,
            };
            Box::pin(async move {
                Ok(SessionRunner::start_with_policy(
                    provider,
                    ConnectTarget {
                        mac: RedactedMac::from_octets([0; 6]),
                        service: None,
                    },
                    ReconnectPolicy::Internal,
                ))
            })
        }
    }

    /// A library whose single saved preset applies only the ambient sound mode: the other fields are stored
    /// disabled, so a preset application sends exactly one sound-mode frame.
    fn mode_only_preset_library(directory: &std::path::Path) -> super::super::profiles::Store {
        use openscl4_profiles::{
            PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, QuickPreset, QuickPresetField,
        };
        let path = directory.join("preset-fault-profiles.json");
        ProfileStore::new(path.clone())
            .replace(&ProfileSnapshot {
                quick_presets: vec![QuickPreset {
                    key: ProfileKey {
                        model: "A3954".to_owned(),
                        name: PRESET.to_owned(),
                    },
                    fields: vec![
                        QuickPresetField {
                            setting_id: "ambientSoundMode".to_owned(),
                            value: PresetValue::String("Normal".to_owned()),
                            is_enabled: true,
                        },
                        QuickPresetField {
                            setting_id: "manualNoiseCanceling".to_owned(),
                            value: PresetValue::I32(3),
                            is_enabled: false,
                        },
                        QuickPresetField {
                            setting_id: "volumeAdjustments".to_owned(),
                            value: PresetValue::I16Vec(PRESET_GAINS.to_vec()),
                            is_enabled: false,
                        },
                    ],
                }],
                ..ProfileSnapshot::default()
            })
            .expect("the test profile store writes");
        super::super::profiles::Store::open(ProfileStore::new(path))
    }

    fn fault_window(
        catalog: Catalog,
    ) -> (
        tempfile::TempDir,
        AppWindow,
        std::sync::mpsc::Receiver<Event>,
        Arc<PresetFaultOpener>,
        Arc<RecordingLedger>,
    ) {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let library = mode_only_preset_library(directory.path());
        let window = seeded_headless_window();
        let opener = Arc::new(PresetFaultOpener::new(
            SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 10,
            },
            SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 8,
            },
        ));
        let ledger = opener.ledger();
        let events = start_for_test_with_catalog(
            &window,
            opener.clone(),
            catalog,
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
                library,
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        (directory, window, events, opener, ledger)
    }

    fn standard_fault_window() -> (
        tempfile::TempDir,
        AppWindow,
        std::sync::mpsc::Receiver<Event>,
        Arc<PresetFaultOpener>,
        Arc<RecordingLedger>,
    ) {
        fault_window(test_catalog())
    }

    /// Runs one tray application of the prepared preset, which fails at its first sound-mode field through
    /// the virtual mismatch.
    fn fail_prepared_preset(
        window: &AppWindow,
        events: &std::sync::mpsc::Receiver<Event>,
        ledger: &RecordingLedger,
    ) {
        let mode_writes_before = ledger.mode_frames().len();
        assert!(
            tray_apply_stored_quick_preset(PRESET),
            "the tray admitted the prepared preset"
        );
        wait(
            window,
            events,
            "the failed preset application and its error banner",
            |window| {
                let panel = tray_panel_view();
                panel.pending_preset.is_none()
                    && panel.notice == TrayPanelNotice::PartialPreset
                    && window.global::<AppState>().get_scale_position() == 8
                    && !window
                        .global::<AppState>()
                        .get_error_message()
                        .key
                        .is_empty()
            },
        );
        assert_eq!(
            mode_writes_before + 1,
            ledger.mode_frames().len(),
            "the failed application sent exactly one sound-mode write frame"
        );
        assert_eq!(
            crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
            window.global::<AppState>().get_error_message().key.as_str(),
            "the banner names the unconfirmed write of the stopped preset"
        );
        assert!(
            preset_marks(window).iter().all(|(_, status)| *status != 2),
            "a failed preset carries no applied mark"
        );
    }

    /// Compare real projections to the same independent expectations as the generated Android bridge.
    fn assert_status_case(window: &AppWindow, name: &str, scenario: &str) {
        let fixtures: serde_json::Value = serde_json::from_str(include_str!(
            "../../../lib/tests/fixtures/client_rules.json"
        ))
        .unwrap();
        let case = fixtures["presets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["case"] == scenario)
            .expect("a shared preset case");
        let tray = tray_panel_view()
            .presets
            .into_iter()
            .find(|row| row.name == name)
            .unwrap();
        assert_eq!(case["tray"], format!("{:?}", tray.state), "{scenario}");
        assert_eq!(
            case["card"],
            preset_card_status(window, name).unwrap(),
            "{scenario}"
        );
    }

    /// The stored preset's mark as the tray view and the Presets page publish it; both must agree.
    fn assert_preset_mark(window: &AppWindow, expected: Option<TrayPresetState>) {
        let tray = tray_panel_view()
            .presets
            .into_iter()
            .find(|preset| preset.name == PRESET);
        let page = preset_marks(window)
            .into_iter()
            .find(|(name, _)| name == PRESET)
            .map(|(_, status)| status);
        match expected {
            Some(state) => {
                let tray_state = tray
                    .as_ref()
                    .unwrap_or_else(|| panic!("the tray lists {PRESET}"))
                    .state;
                assert_eq!(state, tray_state, "the tray preset state");
                let page_status = match state {
                    TrayPresetState::NotApplied => 0,
                    TrayPresetState::MatchesCurrent => 1,
                    TrayPresetState::AppliedLast => 2,
                };
                assert_eq!(
                    Some(page_status),
                    page,
                    "the Presets page shows the same mark as the tray"
                );
            }
            None => {
                assert!(tray.is_none(), "the deleted preset is not in the tray");
                assert!(page.is_none(), "the deleted preset is not on the page");
            }
        }
    }

    /// The token of the preset failure currently shown in the main window's banner.
    fn banner_preset_token() -> crate::pilot::banner::CommandToken {
        BACKEND.with(|cell| {
            let backend = cell.borrow();
            let backend = backend.as_ref().expect("the pilot backend runs");
            let token = backend
                .banner
                .retry(backend.generation)
                .expect("the failed preset banner offers Retry");
            assert!(
                matches!(token.action(), RetryAction::Preset(_)),
                "the banner retries the failed preset"
            );
            token
        })
    }

    /// Forces a captured Retry action through the library binding even after its banner left the window, to
    /// prove the library itself rejects a stale action before any frame is sent.
    fn force_preset_retry(window: &AppWindow, token: &crate::pilot::banner::CommandToken) {
        with_backend(|backend| {
            let RetryAction::Preset(request) = token.action() else {
                panic!("the token retries a preset");
            };
            backend.library.retry(
                window,
                crate::pilot::app_library::LibraryRequest::Preset(request),
                token.clone(),
            );
        });
    }

    /// Presses the main window's Retry and asserts a stale request sends no frame and dismisses its banner.
    fn press_stale_retry(window: &AppWindow, ledger: &RecordingLedger, frames_before: usize) {
        window.global::<Actions>().invoke_retry();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            frames_before,
            ledger.frames().len(),
            "the stale Retry sent no frame"
        );
        assert!(
            window
                .global::<AppState>()
                .get_error_message()
                .key
                .is_empty(),
            "the stale Retry dismissed the old preset banner"
        );
        assert!(
            tray_panel_view().pending_preset.is_none(),
            "the stale Retry started no command"
        );
    }

    fn assert_preset_retry_applied(
        window: &AppWindow,
        events: &std::sync::mpsc::Receiver<Event>,
        ledger: &RecordingLedger,
    ) {
        let mode_writes_before = ledger.mode_frames().len();
        window.global::<Actions>().invoke_retry();
        wait(window, events, "the confirmed preset retry", |window| {
            let panel = tray_panel_view();
            panel.pending_preset.is_none()
                && panel.notice == TrayPanelNotice::None
                && panel.presets.iter().any(|preset| {
                    preset.name == PRESET && preset.state == TrayPresetState::AppliedLast
                })
                && window
                    .global::<AppState>()
                    .get_error_message()
                    .key
                    .is_empty()
        });
        assert_eq!(
            mode_writes_before + 1,
            ledger.mode_frames().len(),
            "the retry sent exactly one sound-mode write frame"
        );
        assert_preset_mark(window, Some(TrayPresetState::AppliedLast));
        assert_pending_none(window);
    }

    fn assert_pending_none(window: &AppWindow) {
        let app = window.global::<AppState>();
        assert!(
            !app.get_preset_partial(),
            "a confirmed application leaves no partial flag"
        );
        assert!(
            app.get_preset_confirmed().is_empty(),
            "a confirmed application leaves no partial field names"
        );
        assert!(
            tray_panel_view().pending_preset.is_none(),
            "no preset stays pending"
        );
    }

    /// 1. Error -> Retry unchanged: the same record revision is still current, so Retry applies it with one frame.
    #[test]
    fn a_preset_retry_after_a_failure_applies_the_unchanged_record_with_one_frame() {
        let (_directory, window, events, opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        let token = banner_preset_token();
        assert_eq!(
            token.action(),
            banner_preset_token().action(),
            "reading Retry again names the same failed preset action"
        );
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));

        assert_preset_retry_applied(&window, &events, &ledger);
        assert_eq!(1, opener.opens(), "the retry reused the open session");
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "one failed mode frame and one retried mode frame"
        );
        let current = tray_panel_view();
        let preset = current
            .presets
            .iter()
            .find(|preset| preset.name == PRESET)
            .expect("the unchanged preset is listed");
        assert!(preset.enabled, "the unchanged preset stays applicable");
        super::stop();
    }

    /// Error then overwrite: the stale Retry applies neither the old nor the new record content and sends no
    /// frame.
    #[test]
    fn a_preset_retry_after_overwriting_the_record_sends_no_frame() {
        let (_directory, window, events, opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        window
            .global::<Actions>()
            .invoke_save_quick_preset(PRESET.into(), true);
        assert!(
            preset_card_status(&window, PRESET).is_some(),
            "the overwritten record is still listed"
        );
        let overwritten = tray_panel_view()
            .presets
            .into_iter()
            .find(|preset| preset.name == PRESET)
            .expect("the overwritten record is listed in the tray");
        assert_ne!(
            0, overwritten.revision,
            "overwriting bumps the record revision"
        );
        assert!(overwritten.enabled, "the replacement is still applicable");
        // The replacement captures position 8 with manual strength still excluded. Applying only the mode
        // selects the default position 7, so the replacement does not match the confirmed position.
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));

        let frames_before = ledger.frames().len();
        press_stale_retry(&window, &ledger, frames_before);
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));
        assert_eq!(1, opener.opens(), "the stale retry opened no session");
        super::stop();
    }

    /// 3. Error -> the record is deleted -> Retry sends no frame and its stale banner is dismissed.
    #[test]
    fn a_preset_retry_after_deleting_the_record_sends_no_frame() {
        let (_directory, window, events, opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        window
            .global::<Actions>()
            .invoke_delete_quick_preset(displayed_preset(&window, PRESET));
        assert_preset_mark(&window, None);

        let frames_before = ledger.frames().len();
        press_stale_retry(&window, &ledger, frames_before);
        assert_preset_mark(&window, None);
        assert_eq!(1, opener.opens(), "the stale retry opened no session");
        super::stop();
    }

    /// 4. Error -> the record is deleted and recreated under the same name -> Retry sends no frame.
    #[test]
    fn a_preset_retry_after_recreating_the_record_sends_no_frame() {
        let (_directory, window, events, opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        window
            .global::<Actions>()
            .invoke_delete_quick_preset(displayed_preset(&window, PRESET));
        assert_preset_mark(&window, None);
        window
            .global::<Actions>()
            .invoke_save_quick_preset(PRESET.into(), false);
        let recreated = tray_panel_view()
            .presets
            .into_iter()
            .find(|preset| preset.name == PRESET)
            .expect("the recreated record is listed");
        assert_ne!(0, recreated.revision, "recreating bumps the revision");
        assert_preset_mark(&window, Some(TrayPresetState::MatchesCurrent));

        let frames_before = ledger.frames().len();
        press_stale_retry(&window, &ledger, frames_before);
        assert_preset_mark(&window, Some(TrayPresetState::MatchesCurrent));
        assert_eq!(1, opener.opens(), "the stale retry opened no session");
        super::stop();
    }

    /// 5a. Error -> another stored field is enabled -> Retry sends no frame.
    #[test]
    fn a_preset_retry_after_toggling_a_field_sends_no_frame() {
        let (_directory, window, events, opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        window
            .global::<Actions>()
            .invoke_set_quick_preset_field_enabled(
                displayed_preset(&window, PRESET),
                "manualNoiseCanceling".into(),
                true,
            );
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));
        let toggled = tray_panel_view()
            .presets
            .into_iter()
            .find(|preset| preset.name == PRESET)
            .expect("the edited record is listed");
        assert_ne!(0, toggled.revision, "toggling a field bumps the revision");

        let frames_before = ledger.frames().len();
        press_stale_retry(&window, &ledger, frames_before);
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));
        assert_eq!(1, opener.opens(), "the stale retry opened no session");
        super::stop();
    }

    /// 5b. Error -> the record is reloaded from the confirmed settings -> Retry sends no frame.
    #[test]
    fn a_preset_retry_after_reloading_the_record_sends_no_frame() {
        let (_directory, window, events, opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        window.global::<Actions>().invoke_preset_load(PRESET.into());
        let reloaded = tray_panel_view()
            .presets
            .into_iter()
            .find(|preset| preset.name == PRESET)
            .expect("the reloaded record is listed");
        assert_ne!(0, reloaded.revision, "reloading bumps the revision");
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));

        let frames_before = ledger.frames().len();
        press_stale_retry(&window, &ledger, frames_before);
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));
        assert_eq!(1, opener.opens(), "the stale retry opened no session");
        super::stop();
    }

    /// 6. Error -> another preset is changed -> the unchanged record stays retryable and sends one frame.
    #[test]
    fn changing_another_preset_keeps_the_unchanged_records_retry_working() {
        let (_directory, window, events, opener, ledger) = standard_fault_window();
        window
            .global::<Actions>()
            .invoke_save_quick_preset("Другой".into(), false);
        let before = tray_panel_view();
        let revision_before = before
            .presets
            .iter()
            .find(|preset| preset.name == PRESET)
            .expect("the prepared preset is listed")
            .revision;
        fail_prepared_preset(&window, &events, &ledger);
        window
            .global::<Actions>()
            .invoke_set_quick_preset_field_enabled(
                displayed_preset(&window, "Другой"),
                "volumeAdjustments".into(),
                false,
            );
        let after_change = tray_panel_view();
        assert_eq!(
            revision_before,
            after_change
                .presets
                .iter()
                .find(|preset| preset.name == PRESET)
                .expect("the unchanged preset is still listed")
                .revision,
            "changing another record leaves this record's revision alone"
        );
        assert_ne!(
            before
                .presets
                .iter()
                .find(|preset| preset.name == "Другой")
                .expect("the other preset is listed")
                .revision,
            after_change
                .presets
                .iter()
                .find(|preset| preset.name == "Другой")
                .expect("the other preset is still listed")
                .revision,
            "the other record's revision moved"
        );
        assert_eq!(
            before
                .presets
                .iter()
                .find(|preset| preset.name == PRESET)
                .map(|preset| preset.revision),
            after_change
                .presets
                .iter()
                .find(|preset| preset.name == PRESET)
                .map(|preset| preset.revision)
        );

        assert_preset_retry_applied(&window, &events, &ledger);
        assert!(
            preset_marks(&window)
                .iter()
                .any(|(name, _)| name == "Другой"),
            "the other preset stayed saved"
        );
        assert_eq!(1, opener.opens(), "the retry reused the open session");
        super::stop();
    }

    /// Error then switching to another device of the same model, whose library exposes the same preset name
    /// and an equal revision 0: the old Retry token sends no frame.
    #[test]
    fn a_preset_retry_after_switching_devices_sends_no_frame() {
        let catalog = catalog_with(vec![
            saved_entry(ModelDriver::A3954, "Первый", 1),
            saved_entry(ModelDriver::A3954, "Второй", 2),
        ]);
        let (_directory, window, events, opener, ledger) = fault_window(catalog);
        fail_prepared_preset(&window, &events, &ledger);
        let stale_token = banner_preset_token();
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));

        window.global::<Actions>().invoke_connect("1".into());
        wait(
            &window,
            &events,
            "the second Liberty 4 Pro record",
            |window| {
                card(window, 1).current
                    && window.global::<AppState>().get_connection() == ConnectionView::Connected
            },
        );
        assert_eq!(
            2,
            opener.opens(),
            "switching devices opened the second session"
        );
        assert!(
            window
                .global::<AppState>()
                .get_error_message()
                .key
                .is_empty(),
            "the device switch dismissed the previous device's banner"
        );
        assert!(
            BACKEND.with(|cell| {
                let backend = cell.borrow();
                let backend = backend.as_ref().expect("the pilot backend runs");
                backend.banner.retry(backend.generation).is_none()
            }),
            "the old generation's Retry action is gone"
        );
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));

        let frames_before = ledger.frames().len();
        force_preset_retry(&window, &stale_token);
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(
            frames_before,
            ledger.frames().len(),
            "the stale Retry of the previous device sent no frame"
        );
        assert!(
            tray_panel_view().pending_preset.is_none(),
            "the stale Retry started no command on the new device"
        );
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));
        assert_eq!(2, opener.opens(), "the stale Retry opened no session");
        super::stop();
    }

    /// Error then a reconnect with a new connection generation: the old Retry token cannot send a frame even
    /// if it is forced into the library.
    #[test]
    fn a_preset_retry_after_a_generation_change_sends_no_frame() {
        let (_directory, window, events, opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        let stale_token = banner_preset_token();
        let generation_before = tray_generation();
        let previous_link = displayed_preset(&window, PRESET);
        let frames_before_reconnect = ledger.frames().len();
        let links_before = ledger.links_opened();

        // A later sound-mode write loses its link after reaching the device; the internal reconnect
        // synchronizes a new connection generation on the same attempt and the same saved library.
        ledger.drop_after_next_mode_write.store(true, SeqCst);
        assert!(
            choose_tray_mode("Normal"),
            "the tray admitted the mode write"
        );
        wait(
            &window,
            &events,
            "the recovering view after the dropped link",
            |_| tray_panel_view().connection == TrayPanelConnection::Recovering,
        );
        wait(
            &window,
            &events,
            "the resynchronized connection after reconnect",
            |window| {
                tray_panel_view().connection == TrayPanelConnection::Ready
                    && window.global::<AppState>().get_connection() == ConnectionView::Connected
            },
        );
        let generation_after = tray_generation();
        assert!(
            generation_after > generation_before,
            "the reconnect moved the session to a new generation"
        );
        assert_stale_edits_refused(&window, previous_link);
        assert!(
            ledger.links_opened() > links_before,
            "the session opened a fresh link on the same attempt"
        );
        assert_eq!(
            1,
            opener.opens(),
            "the internal reconnect opened no second session"
        );
        assert!(
            window
                .global::<AppState>()
                .get_error_message()
                .key
                .is_empty(),
            "the new generation dismissed the earlier generation's banner"
        );
        assert!(
            BACKEND.with(|cell| {
                let backend = cell.borrow();
                let backend = backend.as_ref().expect("the pilot backend runs");
                backend.banner.retry(backend.generation).is_none()
            }),
            "Retry of the old connection generation is unavailable"
        );
        assert!(
            ledger.frames().len() > frames_before_reconnect,
            "the reconnect and resynchronization exchanged frames"
        );
        assert!(
            tray_panel_view()
                .presets
                .iter()
                .any(|preset| preset.name == PRESET)
        );

        let frames_before = ledger.frames().len();
        force_preset_retry(&window, &stale_token);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(
            frames_before,
            ledger.frames().len(),
            "the stale Retry of the previous generation sent no frame"
        );
        assert!(
            tray_panel_view().pending_preset.is_none(),
            "the stale Retry started no command in the new generation"
        );
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));
        assert_eq!(1, opener.opens(), "the stale Retry opened no session");
        super::stop();
    }

    /// 9a. The record changes while its previous application is in flight and that application succeeds: the
    /// new record matches the confirmed settings without being the applied mark, on the page and in the tray.
    #[test]
    fn modifying_a_preset_during_a_successful_application_does_not_mark_the_new_record_applied() {
        let opener = Arc::new(RecordingOpener::new());
        let (_directory, window, events) = migrated_window_with(
            silent_transfer(),
            Arc::clone(&opener) as Arc<dyn SessionOpener>,
        );
        let ledger = opener.ledger();
        let actions = window.global::<Actions>();
        actions.invoke_apply_stored_quick_preset(PRESET.into());
        // The record is edited before the queued completion event is applied to the library.
        actions.invoke_set_quick_preset_field_enabled(
            displayed_preset(&window, PRESET),
            "manualNoiseCanceling".into(),
            false,
        );
        wait(
            &window,
            &events,
            "the completed application of the changed record",
            |window| {
                let panel = tray_panel_view();
                panel.pending_preset.is_none()
                    && !panel.busy()
                    && preset_marks(window)
                        .iter()
                        .any(|(name, status)| name == PRESET && *status == 1)
            },
        );
        assert_preset_mark(&window, Some(TrayPresetState::MatchesCurrent));
        assert!(
            preset_marks(&window).iter().all(|(_, status)| *status != 2),
            "the new record is not the applied record"
        );
        assert!(
            window
                .global::<AppState>()
                .get_error_message()
                .key
                .is_empty(),
            "the confirmed application leaves no error banner"
        );
        assert!(
            !ledger.frames().is_empty(),
            "the application wrote to the device"
        );
        let frames = ledger.frames().len();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            frames,
            ledger.frames().len(),
            "the confirmed application is not repeated"
        );
        assert_eq!(1, opener.opens(), "the application reused one session");
        super::stop();
    }

    /// 9b. The record changes while its previous application is in flight and that application fails: the
    /// failure is reported, the new record gets no applied mark and its stale Retry sends no frame.
    #[test]
    fn modifying_a_preset_during_a_failed_application_reports_the_failure_without_marking_the_new_record()
     {
        let (_directory, window, events, opener, ledger) = standard_fault_window();
        let mode_writes_before = ledger.mode_frames().len();
        assert!(tray_apply_stored_quick_preset(PRESET));
        // The record is edited while the accepted application is still waiting for its typed result.
        window
            .global::<Actions>()
            .invoke_set_quick_preset_field_enabled(
                displayed_preset(&window, PRESET),
                "manualNoiseCanceling".into(),
                true,
            );
        wait(
            &window,
            &events,
            "the failed application after the record changed",
            |window| {
                let panel = tray_panel_view();
                panel.pending_preset.is_none()
                    && panel.notice == TrayPanelNotice::PartialPreset
                    && !window
                        .global::<AppState>()
                        .get_error_message()
                        .key
                        .is_empty()
            },
        );
        assert_eq!(
            mode_writes_before + 1,
            ledger.mode_frames().len(),
            "the old application sent its one sound-mode write frame"
        );
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));
        assert!(
            preset_marks(&window).iter().all(|(_, status)| *status != 2),
            "the new record is not marked applied by the old content's failure"
        );
        assert_eq!(
            crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
            window.global::<AppState>().get_error_message().key.as_str()
        );
        let changed = tray_panel_view()
            .presets
            .into_iter()
            .find(|preset| preset.name == PRESET)
            .expect("the edited record is listed");
        assert_ne!(0, changed.revision);

        let frames_before = ledger.frames().len();
        press_stale_retry(&window, &ledger, frames_before);
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));
        assert_eq!(1, opener.opens(), "the stale retry opened no session");
        super::stop();
    }

    /// The failed preset banner's Retry carries the same model, record revision and connection identity as
    /// the TrayPanelPreset entry both surfaces publish; changing the record moves the tray revision while the
    /// already admitted token keeps its old revision.
    #[test]
    fn a_failed_preset_banner_and_the_tray_view_share_one_record_revision() {
        let (_directory, window, events, _opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        let listed = tray_panel_view()
            .presets
            .into_iter()
            .find(|preset| preset.name == PRESET)
            .expect("the failed preset is still listed");
        let token = banner_preset_token();
        let RetryAction::Preset(request) = token.action() else {
            panic!("the banner token retries the failed preset");
        };
        assert_eq!(ModelDriver::A3954, request.model);
        assert_eq!(PRESET, request.name.as_str());
        assert_eq!(listed.revision, request.preset_revision);
        assert_eq!(tray_generation(), request.generation);
        assert_eq!(current_epoch(), request.epoch);

        window
            .global::<Actions>()
            .invoke_save_quick_preset(PRESET.into(), true);
        let changed = tray_panel_view()
            .presets
            .into_iter()
            .find(|preset| preset.name == PRESET)
            .expect("the overwritten preset is listed");
        assert_ne!(listed.revision, changed.revision);
        let RetryAction::Preset(admitted) = banner_preset_token().action() else {
            panic!("the shown banner still retries the admitted preset");
        };
        assert_eq!(
            request, admitted,
            "the shown retry keeps its admitted request"
        );
        assert_ne!(changed.revision, admitted.preset_revision);
        super::stop();
    }

    /// S1-01: after a switch to another record of the same model (a new attempt whose session generation is
    /// again one) a token submitted for the previous attempt must not show its banner, become retryable, clear
    /// the new attempt's banner or send its old mode command to the new device.
    #[test]
    fn a_stale_completion_after_a_same_model_device_switch_cannot_show_or_retry_the_old_attempts_banner()
     {
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let ledger = opener.ledger();
        let old_tokens = backend_value(|backend| {
            let generation = backend.generation;
            vec![
                backend
                    .banner
                    .submit(generation, RetryAction::Mode(SoundModeSetting::NORMAL)),
                backend.banner.submit(
                    generation,
                    RetryAction::ModeSelection(crate::pilot::app_modes::ModeRequest::SoundMode(
                        SoundModeSetting::NORMAL,
                    )),
                ),
            ]
        });

        // Another saved record of the same model starts a fresh attempt; its session generation is again one.
        window
            .global::<Actions>()
            .invoke_connect("1".to_string().into());
        wait(&window, &events, "the second same-model record", |window| {
            let app = window.global::<AppState>();
            app.get_connection() == ConnectionView::Connected && card(window, 1).current
        });
        assert_eq!(2, opener.opens());
        let generation = backend_value(|backend| backend.generation);
        assert_eq!(
            1, generation,
            "a fresh session of the same model uses generation one again"
        );

        // Old attempt completions arrive after the switch: neither may show a banner or become retryable.
        for token in &old_tokens {
            with_backend(|backend| {
                backend
                    .banner
                    .fail(&window, token.clone(), banner::FailureTone::Unconfirmed);
            });
            assert_eq!(
                "",
                window.global::<AppState>().get_error_message().key.as_str(),
                "a stale attempt completion must not show a banner on the new device"
            );
            assert!(
                backend_value(|backend| backend.banner.retry(generation)).is_none(),
                "a stale attempt completion must not be retryable on the new device"
            );
        }

        // The new attempt's own failure is shown and retryable; the old attempt's success cannot clear it.
        let new_token = backend_value(|backend| {
            backend
                .banner
                .submit(generation, RetryAction::Mode(SoundModeSetting::NORMAL))
        });
        with_backend(|backend| {
            backend
                .banner
                .fail(&window, new_token.clone(), banner::FailureTone::Refused);
        });
        let retried = backend_value(|backend| backend.banner.retry(generation))
            .expect("the new attempt's failure offers Retry");
        assert_eq!(new_token.action(), retried.action());
        assert_eq!(new_token.generation(), retried.generation());
        with_backend(|backend| {
            backend.banner.succeed(&window, old_tokens[0].clone());
        });
        assert!(
            backend_value(|backend| backend.banner.retry(generation)).is_some(),
            "an old attempt's success does not clear the new attempt's banner"
        );
        with_backend(|backend| backend.banner.dismiss(&window));

        // Retry with no shown token is not the old tray command: no mode frame reaches the new device.
        let frames_before = ledger.mode_frames().len();
        window.global::<Actions>().invoke_retry();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            frames_before,
            ledger.mode_frames().len(),
            "Retry after the switch sends no old mode command to the new device"
        );
        super::stop();
    }

    /// R6-03: rejecting an attempt for answering as another model must invalidate its banner tokens too. A
    /// late completion of that rejected attempt cannot show its banner or Retry on the blocked failed view.
    #[test]
    fn a_rejected_model_mismatch_invalidates_the_previous_attempts_banner_tokens() {
        let window = seeded_headless_window();
        let opener = Arc::new(VirtualTestOpener::new());
        opener.answer_as(2, ModelDriver::A3954);
        let events = start_for_test(&window, opener.clone());
        wait_for_connected(&window, &events);
        let previous_generation = backend_value(|backend| backend.generation);

        window
            .global::<Actions>()
            .invoke_connect("2".to_string().into());
        // The rejected attempt has already started (its own epoch) when a token of its shown generation is
        // admitted, before the mismatching snapshot is published and rejects the attempt.
        let old_token = backend_value(|backend| {
            backend.banner.submit(
                previous_generation,
                RetryAction::Mode(SoundModeSetting::NORMAL),
            )
        });
        wait(&window, &events, "the blocked saved record", |window| {
            card(window, 2).unavailable == DeviceUnavailable::ProfileMismatch
        });
        with_backend(|backend| {
            backend
                .banner
                .fail(&window, old_token.clone(), banner::FailureTone::Unconfirmed);
        });
        assert_eq!(
            "",
            window.global::<AppState>().get_error_message().key.as_str(),
            "a rejected attempt's late completion cannot show a banner"
        );
        assert!(
            backend_value(|backend| backend.banner.retry(previous_generation)).is_none(),
            "a rejected attempt's token is not retryable"
        );
        super::stop();
    }

    fn preset_card_status(window: &AppWindow, name: &str) -> Option<i32> {
        preset_marks(window)
            .into_iter()
            .find(|(card, _)| card == name)
            .map(|(_, status)| status)
    }

    /// A saved quick preset that always writes the equalizer curve, optionally also the Normal sound mode.
    fn preset_library(
        directory: &std::path::Path,
        mode_enabled: bool,
    ) -> super::super::profiles::Store {
        use openscl4_profiles::{
            PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, QuickPreset, QuickPresetField,
        };
        let path = directory.join(if mode_enabled {
            "mode-and-equalizer-preset-profiles.json"
        } else {
            "equalizer-only-preset-profiles.json"
        });
        ProfileStore::new(path.clone())
            .replace(&ProfileSnapshot {
                quick_presets: vec![QuickPreset {
                    key: ProfileKey {
                        model: "A3954".to_owned(),
                        name: PRESET.to_owned(),
                    },
                    fields: vec![
                        QuickPresetField {
                            setting_id: "ambientSoundMode".to_owned(),
                            value: PresetValue::String("Normal".to_owned()),
                            is_enabled: mode_enabled,
                        },
                        QuickPresetField {
                            setting_id: "manualNoiseCanceling".to_owned(),
                            value: PresetValue::I32(3),
                            is_enabled: false,
                        },
                        QuickPresetField {
                            setting_id: "volumeAdjustments".to_owned(),
                            value: PresetValue::I16Vec(PRESET_GAINS.to_vec()),
                            is_enabled: true,
                        },
                    ],
                }],
                ..ProfileSnapshot::default()
            })
            .expect("the test profile store writes");
        super::super::profiles::Store::open(ProfileStore::new(path))
    }

    /// A quick preset that writes only the confirmed ambient mode `value` (for example Transparency),
    /// used to exercise a preset that changes the confirmed mode while a main-window Retry waits.
    fn transparency_preset_library(directory: &std::path::Path) -> super::super::profiles::Store {
        use openscl4_profiles::{
            PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, QuickPreset, QuickPresetField,
        };
        let path = directory.join("transparency-preset-profiles.json");
        ProfileStore::new(path.clone())
            .replace(&ProfileSnapshot {
                quick_presets: vec![QuickPreset {
                    key: ProfileKey {
                        model: "A3954".to_owned(),
                        name: PRESET.to_owned(),
                    },
                    fields: vec![
                        QuickPresetField {
                            setting_id: "ambientSoundMode".to_owned(),
                            value: PresetValue::String("Transparency".to_owned()),
                            is_enabled: true,
                        },
                        QuickPresetField {
                            setting_id: "manualNoiseCanceling".to_owned(),
                            value: PresetValue::I32(3),
                            is_enabled: false,
                        },
                        QuickPresetField {
                            setting_id: "volumeAdjustments".to_owned(),
                            value: PresetValue::I16Vec(PRESET_GAINS.to_vec()),
                            is_enabled: false,
                        },
                    ],
                }],
                ..ProfileSnapshot::default()
            })
            .expect("the test profile store writes");
        super::super::profiles::Store::open(ProfileStore::new(path))
    }

    /// A saved quick preset whose enabled fields write only the equalizer curve. It leaves the confirmed
    /// sound mode untouched, so a mode failure's main-window Retry remains the active failed command.
    fn equalizer_only_preset_library(directory: &std::path::Path) -> super::super::profiles::Store {
        preset_library(directory, false)
    }

    /// T1: a failed tray mode selection remains a live main-window Retry after a newer successful
    /// equalizer-only preset owns the tray notice slot. The Retry repeats the exact failed mode command and
    /// confirms both the window banner and the tray state.
    #[test]
    fn a_main_window_mode_retry_after_an_equalizer_only_preset_succeeds_repeats_the_failed_mode() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let library = equalizer_only_preset_library(directory.path());
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let events = start_for_test_with(
            &window,
            opener.clone(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
                library,
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        let ledger = opener.ledger();
        let before = tray_panel_view();
        assert_eq!(TrayPanelConnection::Ready, before.connection);
        assert!(!before.can_retry);
        let failed_key = "Normal";
        let current_key = before
            .mode_index
            .map(|index| before.modes[index].key.as_str())
            .expect("the fixture confirms a mode");
        assert_ne!(failed_key, current_key);

        // The device never acknowledges the tray's mode write. Its own typed completion reports the failure
        // in the main window's banner and in the tray notice; this is the failed command Retry must repeat.
        ledger.swallow_next_mode_write.store(true, SeqCst);
        assert!(choose_tray_mode(failed_key));
        wait(
            &window,
            &events,
            "the failed tray mode selection and its main-window banner",
            |window| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && view.notice == TrayPanelNotice::ModeUnconfirmed
                    && window.global::<AppState>().get_error_message().key.as_str()
                        == crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED
            },
        );
        let failed = tray_panel_view();
        assert_eq!(
            Some(TrayPanelNoticeOwner::Mode),
            failed.notice_owner,
            "the failed mode owns the tray notice before the preset"
        );
        assert!(
            failed.can_retry,
            "the tray offers Retry for its failed mode"
        );
        assert_eq!(1, ledger.mode_frames().len());
        let failed_mode_index = failed.mode_index;

        // A newer successful quick preset writes only the equalizer; the confirmed mode stays as it was.
        assert!(tray_apply_stored_quick_preset(PRESET));
        wait(
            &window,
            &events,
            "the successful equalizer-only preset",
            |window| {
                let view = tray_panel_view();
                view.pending_preset.is_none()
                    && !view.busy()
                    && view.presets.iter().any(|preset| {
                        preset.name == PRESET && preset.state == TrayPresetState::AppliedLast
                    })
                    && preset_marks(window)
                        .iter()
                        .any(|(name, state)| name == PRESET && *state == 2)
            },
        );
        let after_preset = tray_panel_view();
        assert_eq!(failed_mode_index, after_preset.mode_index);
        assert_eq!(
            TrayPanelNotice::None,
            after_preset.notice,
            "the successful preset owns the tray's single notice slot"
        );
        assert!(
            !after_preset.can_retry,
            "the preset result does not offer the tray's Retry"
        );
        assert_eq!(
            crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
            window.global::<AppState>().get_error_message().key.as_str(),
            "the preset is another area and leaves the mode's main-window banner active"
        );
        assert_eq!(
            1,
            ledger.mode_frames().len(),
            "the equalizer-only preset sent no sound-mode write"
        );

        // The main window still offers Retry for the failed mode. It must start that command even though the
        // tray notice now belongs to the newer preset result. Hold the reply so the pending state is observed.
        let release = ledger.hold_next_mode_reply();
        window.global::<Actions>().invoke_retry();
        let retrying = tray_panel_view();
        assert_eq!(
            Some(failed_key.to_owned()),
            retrying.pending_mode,
            "the main-window Retry starts the tray-owned failed mode pending"
        );
        assert!(retrying.busy());
        assert!(!retrying.can_retry);
        wait_until("the retried mode write to reach the transport", || {
            ledger.mode_frames().len() == 2
        });
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "Retry sends exactly one new sound-mode write"
        );
        release
            .send(())
            .expect("the held Retry reply is released for the confirmation");
        wait(
            &window,
            &events,
            "the confirmed Retry on both surfaces",
            |window| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && !view.busy()
                    && view.notice == TrayPanelNotice::None
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == failed_key)
                    && window
                        .global::<AppState>()
                        .get_error_message()
                        .key
                        .is_empty()
            },
        );
        assert_eq!(
            6,
            window.global::<AppState>().get_scale_position(),
            "the main window shows the Retry's confirmed Normal position"
        );
        assert_preset_mark(&window, Some(TrayPresetState::AppliedLast));
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "the confirmed Retry is not repeated"
        );
        assert_eq!(1, opener.opens(), "the Retry reused the one session");
        super::stop();
    }

    /// A recording window whose opener uses the normal virtual device and whose library is supplied by the test.
    fn recording_tray_window(
        library: super::super::profiles::Store,
    ) -> (
        tempfile::TempDir,
        AppWindow,
        std::sync::mpsc::Receiver<Event>,
        Arc<RecordingOpener>,
        Arc<RecordingLedger>,
    ) {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let window = seeded_headless_window();
        let opener = Arc::new(RecordingOpener::new());
        let ledger = opener.ledger();
        let events = start_for_test_with(
            &window,
            opener.clone(),
            TestSeams::default().setup(
                TrayBinding::presence(false, false, true),
                test_config(),
                library,
                app_diagnostics::Setup {
                    chooser: Arc::new(|| None),
                },
            ),
        );
        wait_for_connected(&window, &events);
        (directory, window, events, opener, ledger)
    }

    /// Drives one tray mode selection through its typed failure, leaving its main-window banner and its
    /// tray notice active. The swallowed write is the single mode frame counted before the call.
    fn fail_tray_mode(
        window: &AppWindow,
        events: &std::sync::mpsc::Receiver<Event>,
        ledger: &RecordingLedger,
        key: &str,
    ) {
        let before = ledger.mode_frames().len();
        ledger.swallow_next_mode_write.store(true, SeqCst);
        assert!(choose_tray_mode(key));
        wait(
            window,
            events,
            "the failed tray mode selection and its main-window banner",
            |window| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && view.notice == TrayPanelNotice::ModeUnconfirmed
                    && window.global::<AppState>().get_error_message().key.as_str()
                        == crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED
            },
        );
        assert_eq!(
            before + 1,
            ledger.mode_frames().len(),
            "the failed mode selection sent one write frame"
        );
    }

    /// T2: a newer preset that confirms the failed target mode makes the mode Retry stale; no second
    /// write of the already confirmed mode is sent.
    #[test]
    fn a_mode_retry_is_invalidated_after_a_successful_preset_changes_the_confirmed_mode() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let library = preset_library(directory.path(), true);
        let (_directory, window, events, opener, ledger) = recording_tray_window(library);
        fail_tray_mode(&window, &events, &ledger, "Normal");
        assert_eq!(1, ledger.mode_frames().len());
        assert!(tray_panel_view().can_retry);
        assert!(tray_apply_stored_quick_preset(PRESET));
        wait(
            &window,
            &events,
            "the preset confirming Normal and clearing the stale mode Retry",
            |window| {
                let view = tray_panel_view();
                view.pending_preset.is_none()
                    && !view.busy()
                    && view.notice == TrayPanelNotice::None
                    && !view.can_retry
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == "Normal")
                    && window
                        .global::<AppState>()
                        .get_error_message()
                        .key
                        .is_empty()
                    && preset_marks(window)
                        .iter()
                        .any(|(name, state)| name == PRESET && *state == 2)
            },
        );
        assert!(
            backend_value(|backend| backend.banner.retry(backend.generation)).is_none(),
            "the stale mode banner and its Retry are invalidated"
        );
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "the confirmed mode is not written again"
        );
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(2, ledger.mode_frames().len());
        assert_eq!(1, opener.opens());
        super::stop();
    }

    /// T3: after a mode failure followed by a preset failure, the main-window Retry belongs to the
    /// preset shown in the banner and repeats that preset command, never the older tray mode command.
    #[test]
    fn a_preset_failure_after_a_mode_failure_retries_the_preset_not_the_older_mode() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let library = preset_library(directory.path(), true);
        let (_directory, window, events, opener, ledger) = recording_tray_window(library);
        fail_tray_mode(&window, &events, &ledger, "Transparency");
        let first_mode = ledger.mode_frames()[0].clone();
        assert_eq!(1, ledger.mode_frames().len());

        // The next mode write is the preset's Normal field; swallow it so the preset stops with a
        // typed failure and its own banner replaces the older mode failure's banner.
        ledger.swallow_next_mode_write.store(true, SeqCst);
        assert!(tray_apply_stored_quick_preset(PRESET));
        wait(
            &window,
            &events,
            "the preset failure replacing the mode failure in the banner",
            |window| {
                let view = tray_panel_view();
                view.pending_preset.is_none()
                    && !view.busy()
                    && view.preset_result.is_some()
                    && !window
                        .global::<AppState>()
                        .get_error_message()
                        .key
                        .is_empty()
            },
        );
        assert_eq!(2, ledger.mode_frames().len());
        assert_eq!(
            Some(TrayPanelNoticeOwner::Preset),
            tray_panel_view().notice_owner,
            "the later preset failure owns the tray notice"
        );
        let shown = backend_value(|backend| backend.banner.retry(backend.generation))
            .expect("the main window offers Retry for the shown preset failure");
        assert!(
            matches!(shown.action(), RetryAction::Preset(_)),
            "the shown banner retries the preset failure"
        );

        window.global::<Actions>().invoke_retry();
        wait_until("the preset retry write to reach the transport", || {
            ledger.mode_frames().len() == 3
        });
        let frames = ledger.mode_frames();
        assert_eq!(
            frames[1].body, frames[2].body,
            "Retry repeats the preset command, not the older tray mode command"
        );
        assert_ne!(
            first_mode.body, frames[2].body,
            "the older failed mode command is not replayed"
        );
        wait(&window, &events, "the confirmed preset retry", |window| {
            let view = tray_panel_view();
            view.pending_preset.is_none()
                && !view.busy()
                && window
                    .global::<AppState>()
                    .get_error_message()
                    .key
                    .is_empty()
        });
        assert_eq!(3, ledger.mode_frames().len());
        assert_eq!(1, opener.opens());
        super::stop();
    }

    /// T4: a double Retry on the main window while the first Retry is pending sends only one command.
    #[test]
    fn a_double_main_window_retry_while_pending_sends_one_mode_command() {
        let (_directory, window, events, opener, ledger) = recording_tray_window(test_library());
        fail_tray_mode(&window, &events, &ledger, "Normal");
        let release = ledger.hold_next_mode_reply();
        window.global::<Actions>().invoke_retry();
        let retrying = tray_panel_view();
        assert_eq!(Some("Normal".to_owned()), retrying.pending_mode);
        assert!(retrying.busy());
        wait_until("the Retry mode write to reach the transport", || {
            ledger.mode_frames().len() == 2
        });

        window.global::<Actions>().invoke_retry();
        let still = tray_panel_view();
        assert_eq!(Some("Normal".to_owned()), still.pending_mode);
        assert!(still.busy());
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "the second Retry click sends no duplicate command"
        );
        release
            .send(())
            .expect("the held Retry reply is released for the confirmation");
        wait(
            &window,
            &events,
            "the confirmed retry on both surfaces",
            |window| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && !view.busy()
                    && view.notice == TrayPanelNotice::None
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == "Normal")
                    && window
                        .global::<AppState>()
                        .get_error_message()
                        .key
                        .is_empty()
            },
        );
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(2, ledger.mode_frames().len());
        assert_eq!(1, opener.opens());
        super::stop();
    }

    /// T5: after switching to another saved record, a stale main-window Retry sends no mode write to
    /// the newly opened device.
    #[test]
    fn a_main_window_retry_after_switching_devices_sends_no_mode_frame_to_the_new_device() {
        let (_directory, window, events, opener, ledger) = recording_tray_window(test_library());
        fail_tray_mode(&window, &events, &ledger, "Normal");
        window
            .global::<Actions>()
            .invoke_connect("1".to_string().into());
        wait(
            &window,
            &events,
            "the second saved record connected",
            |window| {
                window.global::<AppState>().get_connection() == ConnectionView::Connected
                    && card(window, 1).current
            },
        );
        assert_eq!(2, opener.opens());
        assert!(
            window
                .global::<AppState>()
                .get_error_message()
                .key
                .is_empty()
        );
        assert!(backend_value(|backend| backend.banner.retry(backend.generation)).is_none());
        let frames_after_switch = ledger.mode_frames().len();
        window.global::<Actions>().invoke_retry();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(
            frames_after_switch,
            ledger.mode_frames().len(),
            "the old Retry sends no mode frame to the new device"
        );
        super::stop();
    }

    /// T6: a disconnect and internal reconnect moves to a new connection generation; the old mode
    /// Retry is invalidated and neither the reconnect nor a stale Retry replays the failed command.
    #[test]
    fn a_reconnect_invalidates_a_mode_retry_without_replaying_the_failed_command() {
        let (_directory, window, events, opener, ledger) = recording_tray_window(test_library());
        fail_tray_mode(&window, &events, &ledger, "Normal");
        let generation_before = tray_generation();
        assert_eq!(1, ledger.mode_frames().len());
        ledger.drop_after_next_mode_write.store(true, SeqCst);
        assert!(choose_tray_mode("Transparency"));
        wait(
            &window,
            &events,
            "the recovering view after the dropped mode write",
            |_| tray_panel_view().connection == TrayPanelConnection::Recovering,
        );
        wait(
            &window,
            &events,
            "the resynchronized connection after reconnect",
            |window| {
                tray_panel_view().connection == TrayPanelConnection::Ready
                    && window.global::<AppState>().get_connection() == ConnectionView::Connected
            },
        );
        assert!(
            tray_generation() > generation_before,
            "the reconnect publishes a new connection generation"
        );
        assert!(
            window
                .global::<AppState>()
                .get_error_message()
                .key
                .is_empty()
        );
        assert!(backend_value(|backend| backend.banner.retry(backend.generation)).is_none());
        let frames_after_reconnect = ledger.mode_frames().len();
        assert_eq!(
            2, frames_after_reconnect,
            "the dropped Transparency write is the only later mode frame"
        );
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            frames_after_reconnect,
            ledger.mode_frames().len(),
            "no automatic replay after reconnect"
        );
        assert_eq!(1, opener.opens(), "the reconnect stayed in the one session");
        window.global::<Actions>().invoke_retry();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(
            frames_after_reconnect,
            ledger.mode_frames().len(),
            "a stale Retry sends no old mode command after reconnect"
        );
        super::stop();
    }

    /// T9: a late failure of an older Retry submission after a newer Retry succeeded cannot replace
    /// the confirmed mode or bring back the banner.
    #[test]
    fn an_older_retry_failure_after_a_newer_retry_succeeded_does_not_replace_the_confirmed_mode() {
        let (_directory, window, events, opener, ledger) = recording_tray_window(test_library());
        fail_tray_mode(&window, &events, &ledger, "Normal");
        let older = backend_value(|backend| backend.banner.retry(backend.generation))
            .expect("the failed mode banner offers Retry");
        let release = ledger.hold_next_mode_reply();
        window.global::<Actions>().invoke_retry();
        wait_until("the newer Retry mode write", || {
            ledger.mode_frames().len() == 2
        });
        release
            .send(())
            .expect("the held newer Retry reply is released");
        wait(
            &window,
            &events,
            "the newer Retry's confirmed Normal mode",
            |window| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && !view.busy()
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == "Normal")
                    && window
                        .global::<AppState>()
                        .get_error_message()
                        .key
                        .is_empty()
            },
        );
        dispatch(Event::ModeFinished {
            epoch: current_epoch(),
            token: older,
            tone: Some(banner::FailureTone::Unconfirmed),
            snapshot_revision: 0,
        });
        assert!(
            window
                .global::<AppState>()
                .get_error_message()
                .key
                .is_empty(),
            "the older failure cannot replace the newer confirmed result's resolved banner"
        );
        let confirmed = tray_panel_view();
        assert_eq!(
            Some("Normal"),
            confirmed
                .mode_index
                .map(|index| confirmed.modes[index].key.as_str()),
            "the confirmed mode is not rolled back"
        );
        assert_eq!(2, ledger.mode_frames().len());
        assert_eq!(1, opener.opens());
        super::stop();
    }

    /// A direct main-window mode Retry (the positioned scale's `RetryAction::Mode`) keeps its guard
    /// until the window's event loop handles that command's typed completion: a second click arriving
    /// after the device succeeded but before the UI handled `ModeFinished` sends no duplicate write.
    #[test]
    fn a_direct_mode_retry_guard_holds_until_the_event_loop_handles_mode_finished() {
        let (_directory, window, events, opener, ledger) = recording_tray_window(test_library());
        ledger.swallow_next_mode_write.store(true, SeqCst);
        window.global::<Actions>().invoke_set_scale(6);
        wait(
            &window,
            &events,
            "the failed main-window scale selection",
            |window| {
                window.global::<AppState>().get_error_message().key.as_str()
                    == crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED
            },
        );
        assert_eq!(1, ledger.mode_frames().len());
        let retry_is_mode = backend_value(|backend| {
            backend
                .banner
                .retry(backend.generation)
                .is_some_and(|token| matches!(token.action(), RetryAction::Mode(_)))
        });
        assert!(
            retry_is_mode,
            "the main scale banner's Retry is a Mode retry"
        );
        while let Ok(event) = events.try_recv() {
            dispatch(event);
        }

        // The first Retry reaches the fast virtual device, which succeeds. Hold every event of that
        // completion before it is dispatched to the window, so the UI still shows the old failure.
        window.global::<Actions>().invoke_retry();
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut held = Vec::new();
        let mut saw_mode_finished = false;
        while !saw_mode_finished {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let event = events
                .recv_timeout(remaining)
                .expect("the first direct Retry's typed completion reaches the event queue");
            saw_mode_finished = matches!(&event, Event::ModeFinished { tone: None, .. });
            held.push(event);
        }
        assert_eq!(2, ledger.mode_frames().len());
        assert!(
            window.global::<AppState>().get_error_message().key.as_str()
                == crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
            "the UI has not handled the success yet and still shows the old failure banner"
        );

        // A user click in that window must not send a second command while the first Retry is
        // still the pending UI operation.
        window.global::<Actions>().invoke_retry();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "the Retry guard holds until ModeFinished is handled"
        );

        for event in held {
            dispatch(event);
        }
        wait(
            &window,
            &events,
            "the first direct Retry's confirmation on both surfaces",
            |window| {
                window.global::<AppState>().get_scale_position() == 6
                    && window
                        .global::<AppState>()
                        .get_error_message()
                        .key
                        .is_empty()
                    && !tray_panel_view().busy()
                    && tray_panel_view()
                        .mode_index
                        .is_some_and(|index| tray_panel_view().modes[index].key == "Normal")
            },
        );
        assert_eq!(2, ledger.mode_frames().len());
        assert_eq!(1, opener.opens());
        super::stop();
    }

    /// A main-window mode Retry clicked while only an equalizer-only preset is pending is admitted
    /// as a real tray pending mode behind it: both surfaces show pending and stay busy, a second
    /// click sends nothing, and the retry's own typed success clears both pending selections.
    #[test]
    fn a_main_window_mode_retry_queues_behind_a_pending_preset_as_the_trays_pending_mode() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let library = preset_library(directory.path(), false);
        let (_directory, window, events, opener, ledger) = recording_tray_window(library);
        fail_tray_mode(&window, &events, &ledger, "Normal");
        assert_eq!(1, ledger.mode_frames().len());
        let release = ledger.hold_next_reply();
        assert!(tray_apply_stored_quick_preset(PRESET));
        let preset_pending = tray_panel_view();
        assert_eq!(
            Some(PRESET),
            preset_pending.pending_preset.as_deref(),
            "the preset is waiting for its held reply"
        );
        assert_eq!(None, preset_pending.pending_mode.as_deref());
        assert!(preset_pending.busy());

        window.global::<Actions>().invoke_retry();
        let pending = tray_panel_view();
        assert_eq!(
            Some("Normal"),
            pending.pending_mode.as_deref(),
            "the Retry is queued as a tray pending mode behind the preset"
        );
        assert_eq!(
            Some(PRESET),
            pending.pending_preset.as_deref(),
            "the earlier preset stays pending too"
        );
        assert!(pending.busy());
        assert_eq!(
            1,
            ledger.mode_frames().len(),
            "the preset's pending reply blocks the queue before the retry write"
        );
        window.global::<Actions>().invoke_retry();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(1, ledger.mode_frames().len());
        release
            .send(())
            .expect("the held preset reply is released for both queued commands");
        wait(
            &window,
            &events,
            "the preset and the queued mode Retry settled on both surfaces",
            |window| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && view.pending_preset.is_none()
                    && !view.busy()
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == "Normal")
                    && window
                        .global::<AppState>()
                        .get_error_message()
                        .key
                        .is_empty()
                    && preset_marks(window)
                        .iter()
                        .any(|(name, mark)| name == PRESET && *mark == 2)
            },
        );
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "the failed mode, then exactly one confirmed retry write"
        );
        assert_eq!(1, opener.opens());
        super::stop();
    }

    /// A pending preset that itself confirms the failed target mode must not make the queued main
    /// Retry write the mode again: the session's fresh read sees the preset's confirmed state.
    #[test]
    fn a_mode_retry_queued_behind_a_preset_confirming_its_target_sends_no_duplicate_mode_write() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let library = preset_library(directory.path(), true);
        let (_directory, window, events, opener, ledger) = recording_tray_window(library);
        fail_tray_mode(&window, &events, &ledger, "Normal");
        assert_eq!(1, ledger.mode_frames().len());
        let release = ledger.hold_next_reply();
        assert!(tray_apply_stored_quick_preset(PRESET));
        window.global::<Actions>().invoke_retry();
        let pending = tray_panel_view();
        assert_eq!(Some("Normal"), pending.pending_mode.as_deref());
        assert_eq!(Some(PRESET), pending.pending_preset.as_deref());
        window.global::<Actions>().invoke_retry();
        assert_eq!(
            Some("Normal"),
            tray_panel_view().pending_mode.as_deref(),
            "a second main-window Retry while the deferred one waits sends nothing"
        );
        assert_eq!(1, ledger.mode_frames().len());
        release.send(()).expect("the held preset reply is released");
        wait(
            &window,
            &events,
            "the mode-confirming preset and the queued retry settled",
            |window| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && view.pending_preset.is_none()
                    && !view.busy()
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == "Normal")
                    && window
                        .global::<AppState>()
                        .get_error_message()
                        .key
                        .is_empty()
                    && preset_marks(window)
                        .iter()
                        .any(|(name, mark)| name == PRESET && *mark == 2)
            },
        );
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "the preset's one mode write; the queued retry sees the confirmed target and sends no duplicate"
        );
        assert_eq!(1, opener.opens());
        super::stop();
    }

    /// A Retry deferred while a preset is pending still runs after that preset fails its own typed
    /// write: the deferred command is submitted only then and its success clears the mode surfaces.
    #[test]
    fn a_deferred_mode_retry_runs_after_the_pending_preset_fails() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let library = preset_library(directory.path(), true);
        let (_directory, window, events, opener, ledger) = recording_tray_window(library);
        fail_tray_mode(&window, &events, &ledger, "Normal");
        assert_eq!(1, ledger.mode_frames().len());
        ledger.swallow_next_mode_write.store(true, SeqCst);
        assert!(tray_apply_stored_quick_preset(PRESET));
        wait_until(
            "the preset's swallowed mode write reaches the transport",
            || ledger.mode_frames().len() == 2,
        );
        assert_eq!(
            Some(PRESET),
            tray_panel_view().pending_preset.as_deref(),
            "the preset is waiting for the unconfirmed mode write to time out"
        );
        window.global::<Actions>().invoke_retry();
        let deferred = tray_panel_view();
        assert_eq!(Some("Normal"), deferred.pending_mode.as_deref());
        assert_eq!(Some(PRESET), deferred.pending_preset.as_deref());
        assert!(deferred.busy());
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "only the preset's swallowed write was sent; the deferred Retry waits for its typed end"
        );
        wait(
            &window,
            &events,
            "the failed preset and then the deferred mode Retry settled",
            |_window| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && view.pending_preset.is_none()
                    && !view.busy()
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == "Normal")
            },
        );
        assert_eq!(
            3,
            ledger.mode_frames().len(),
            "the failed mode, the failed preset write, then one confirmed retry write"
        );
        assert_eq!(
            crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
            window.global::<AppState>().get_error_message().key.as_str(),
            "the newer preset failure keeps its own banner after the older mode Retry succeeds"
        );
        let shown = backend_value(|backend| {
            backend
                .banner
                .retry(backend.generation)
                .map(|token| token.action().clone())
        })
        .expect("the newer preset failure still offers Retry");
        assert!(
            matches!(shown, RetryAction::Preset(_)),
            "the remaining Retry repeats the newer preset failure, not the older mode"
        );
        assert_eq!(1, opener.opens());
        super::stop();
    }

    /// A newly created preset opens its editor, so the user chooses what it applies; replacing a saved preset keeps
    /// the editor closed, as the release window did before the modular controller.
    #[test]
    fn a_new_preset_opens_its_editor_and_a_replaced_preset_does_not() {
        let (_directory, window, events, _opener) = migrated_window();
        wait_for_connected(&window, &events);
        let actions = window.global::<Actions>();
        let state = window.global::<AppState>();

        actions.invoke_save_quick_preset("Новый".into(), false);
        assert_eq!(
            "Новый",
            state.get_editing_preset().as_str(),
            "a new preset opens the editor so its included settings can be adjusted"
        );
        let fields: Vec<_> = state
            .get_preset_groups()
            .iter()
            .flat_map(|group| group.fields.iter().collect::<Vec<_>>())
            .collect();
        for id in ["ambientSoundMode", "volumeAdjustments"] {
            assert!(
                fields.iter().any(|field| field.id == id && field.enabled),
                "the newly saved {id} is included by default"
            );
        }

        actions.invoke_preset_edit("".into());
        assert_eq!(
            "",
            state.get_editing_preset().as_str(),
            "the editor closes on request"
        );

        actions.invoke_save_quick_preset("Новый".into(), false);
        actions.invoke_save_quick_preset("Новый".into(), true);
        assert_eq!(
            "",
            state.get_editing_preset().as_str(),
            "replacing a saved preset keeps the editor closed"
        );
        super::stop();
    }

    #[test]
    fn replacing_a_quick_preset_keeps_its_included_settings_after_restart() {
        use openscl4_profiles::{PresetValue, ProfileStore};

        let (directory, window, events, _opener) = migrated_window();
        let actions = window.global::<Actions>();
        actions.invoke_preset_edit(PRESET.into());
        actions.invoke_set_quick_preset_field_enabled(
            displayed_preset(&window, PRESET),
            "volumeAdjustments".into(),
            false,
        );
        actions.invoke_preset_edit("".into());

        actions.invoke_apply_equalizer_profile(PROFILE.into());
        actions.invoke_set_scale(3);
        wait(
            &window,
            &events,
            "the settings to capture are confirmed",
            |window| {
                let state = window.global::<AppState>();
                state.get_eq_name().as_str() == PROFILE && state.get_scale_position() == 3
            },
        );
        let store = ProfileStore::new(super::super::migration::destination(directory.path()));
        let snapshot = || {
            store
                .load()
                .expect("the preset store reads")
                .expect("the store exists")
        };
        let before = snapshot();
        let state = window.global::<AppState>();
        state.set_creating_preset(true);
        actions.invoke_save_quick_preset(PRESET.into(), false);
        assert_eq!(2, state.get_preset_create_problem());
        assert_eq!(PRESET, state.get_preset_existing().as_str());
        assert_eq!(before, snapshot(), "the prompt does not replace the record");
        actions.invoke_save_quick_preset(PRESET.into(), true);
        assert!(!state.get_creating_preset());
        assert_eq!(0, state.get_preset_create_problem());
        super::stop();
        drop(window);

        let after = snapshot();
        let fields = &after
            .quick_preset("A3954", PRESET)
            .expect("the saved replacement")
            .fields;
        let saved = |id| {
            let field = fields
                .iter()
                .find(|field| field.setting_id == id)
                .unwrap_or_else(|| panic!("the saved field {id}"));
            (&field.value, field.is_enabled)
        };
        assert_eq!(
            (
                &PresetValue::I16Vec(crate::pilot::migration::fixture::PROFILE_GAINS.to_vec()),
                false
            ),
            saved("volumeAdjustments"),
            "the replacement refreshes the excluded curve and keeps it excluded"
        );
        assert_eq!(
            (&PresetValue::String("Transparency".into()), true),
            saved("ambientSoundMode")
        );
        assert_eq!(
            (&PresetValue::I32(3), true),
            saved("manualNoiseCanceling"),
            "the unavailable value and its flag survive"
        );
        assert_eq!(
            (&PresetValue::I32(3), false),
            saved("manualTransparency"),
            "a newly available field starts excluded"
        );

        let library = super::super::profiles::Store::open(store);
        let window = reopened_window();
        let opener = Arc::new(RecordingOpener::new());
        let ledger = opener.ledger();
        let events = start_for_test_with(
            &window,
            opener,
            Setup {
                library,
                ..test_setup()
            },
        );
        wait_for_connected(&window, &events);
        let state = window.global::<AppState>();
        let gain = || {
            state
                .get_eq_bands()
                .row_data(0)
                .expect("the first EQ band")
                .value
        };
        let initial_gain = gain();
        assert_ne!(
            i32::from(crate::pilot::migration::fixture::PROFILE_GAINS[0]),
            initial_gain
        );
        let mode_writes = ledger.mode_frames().len();
        let eq_writes = ledger.equalizer_frames();
        window
            .global::<Actions>()
            .invoke_apply_stored_quick_preset(PRESET.into());
        wait(&window, &events, "the reopened preset applies", |window| {
            preset_card_status(window, PRESET) == Some(2)
                && window.global::<AppState>().get_scale_position() == 5
        });
        assert_eq!(mode_writes + 1, ledger.mode_frames().len());
        assert_eq!(
            eq_writes,
            ledger.equalizer_frames(),
            "the excluded EQ sends no write"
        );
        assert_eq!(initial_gain, gain());
        super::stop();
    }

    #[test]
    fn replacing_an_a3062_quick_preset_updates_the_ambient_mode_and_curve() {
        use openscl4_profiles::{
            EqualizerProfile, PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, QuickPreset,
            QuickPresetField,
        };

        const GAINS: [i16; 10] = [30, -30, 60, 0, -60, 20, 0, -20, 0, -120];
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let path = directory.path().join("profiles.json");
        let key = |name: &str| ProfileKey {
            model: "A3062".into(),
            name: name.into(),
        };
        let field = |id: &str, value, is_enabled| QuickPresetField {
            setting_id: id.into(),
            value,
            is_enabled,
        };
        ProfileStore::new(&path)
            .replace(&ProfileSnapshot {
                equalizer_profiles: vec![EqualizerProfile {
                    key: key(PROFILE),
                    volume_adjustments: GAINS.to_vec(),
                }],
                quick_presets: vec![QuickPreset {
                    key: key(PRESET),
                    fields: vec![
                        field(
                            "ambientSoundMode",
                            PresetValue::String("Transparency".into()),
                            true,
                        ),
                        field("manualTransparency", PresetValue::I32(3), false),
                        field(
                            "volumeAdjustments",
                            PresetValue::I16Vec(PRESET_GAINS.to_vec()),
                            true,
                        ),
                    ],
                }],
            })
            .expect("the test profile store writes");
        let shows_mode = |window: &AppWindow, expected: &str| {
            let app = window.global::<AppState>();
            let window_mode = usize::try_from(app.get_mode_index())
                .ok()
                .and_then(|index| app.get_modes().row_data(index));
            let view = tray_panel_view();
            window_mode.is_some_and(|mode| mode.value.as_str() == expected)
                && view
                    .mode_index
                    .is_some_and(|index| view.modes[index].key == expected)
        };
        let start = |window: &AppWindow| {
            let opener = Arc::new(RecordingOpener::new());
            let ledger = opener.ledger();
            let events = start_for_test_with(
                window,
                opener,
                Setup {
                    library: super::super::profiles::Store::open(ProfileStore::new(&path)),
                    ..test_setup()
                },
            );
            wait_for_connected(window, &events);
            let actions = window.global::<Actions>();
            actions.invoke_connect("2".into());
            wait(window, &events, "the A3062 confirms Normal", |window| {
                let app = window.global::<AppState>();
                app.get_connection() == ConnectionView::Connected
                    && app.get_device_code() == "A3062"
                    && shows_mode(window, "Normal")
            });
            actions.invoke_apply_equalizer_profile(PROFILE.into());
            wait(
                window,
                &events,
                "the A3062 confirms the profile curve",
                |window| {
                    window.global::<AppState>().get_eq_name() == PROFILE
                        && tray_panel_view()
                            .presets
                            .iter()
                            .any(|preset| preset.name == PRESET && preset.enabled)
                },
            );
            (events, ledger)
        };

        let window = seeded_headless_window();
        let _session = start(&window);
        let actions = window.global::<Actions>();
        actions.invoke_save_quick_preset(PRESET.into(), false);
        assert_eq!(2, window.global::<AppState>().get_preset_create_problem());
        actions.invoke_save_quick_preset(PRESET.into(), true);
        super::stop();
        drop(window);

        let snapshot = ProfileStore::new(&path)
            .load()
            .expect("the preset store reads")
            .expect("the stored library exists");
        assert_eq!(
            vec![
                field(
                    "ambientSoundMode",
                    PresetValue::String("Normal".into()),
                    true
                ),
                field("manualTransparency", PresetValue::I32(3), false),
                field(
                    "volumeAdjustments",
                    PresetValue::I16Vec(GAINS.to_vec()),
                    true
                ),
            ],
            snapshot
                .quick_preset("A3062", PRESET)
                .expect("the saved replacement")
                .fields,
            "replacing an A3062 preset refreshes the confirmed mode and curve, with the old strength left excluded"
        );

        let window = reopened_window();
        let (events, ledger) = start(&window);
        assert_preset_mark(&window, Some(TrayPresetState::MatchesCurrent));
        let mode_writes = ledger.mode_frames().len();
        let eq_writes = ledger.equalizer_frames();
        assert!(choose_tray_mode("Transparency"));

        // The confirmation can reach the UI ahead of the session watcher's event. Keep that event queued
        // to exercise the exact interval when the window already shows Transparency and can capture a preset.
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut queued = Vec::new();
        let finished = loop {
            let event = events
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .expect("the real A3062 mode command reports its typed completion");
            if matches!(&event, Event::TrayModeFinished { key, .. } if key == "Transparency") {
                break event;
            }
            queued.push(event);
        };
        assert!(
            shows_mode(&window, "Normal"),
            "the watcher has not changed either surface"
        );
        dispatch(finished);
        assert!(shows_mode(&window, "Transparency"));
        assert!(tray_panel_view().pending_mode.is_none());
        assert_eq!(PROFILE, window.global::<AppState>().get_eq_name().as_str());
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));
        assert_eq!(mode_writes + 1, ledger.mode_frames().len());
        assert_eq!(eq_writes, ledger.equalizer_frames());

        let actions = window.global::<Actions>();
        let immediate = "Сразу после смены режима";
        actions.invoke_save_quick_preset(immediate.into(), false);
        actions.invoke_preset_edit("".into());
        let saved_now = ProfileStore::new(&path)
            .load()
            .expect("the preset store reads before the watcher's event")
            .expect("the stored library exists");
        let captured_mode = saved_now
            .quick_preset("A3062", immediate)
            .expect("the new preset is saved immediately")
            .fields
            .iter()
            .find(|field| field.setting_id == "ambientSoundMode" && field.is_enabled);
        assert_eq!(
            captured_mode.map(|field| &field.value),
            Some(&PresetValue::String("Transparency".into())),
            "a save before the watcher event captures the mode already confirmed in the window"
        );

        for event in queued {
            dispatch(event);
        }
        assert!(shows_mode(&window, "Transparency"));
        assert_preset_mark(&window, Some(TrayPresetState::NotApplied));

        let mode_writes = ledger.mode_frames().len();
        actions.invoke_apply_stored_quick_preset(PRESET.into());
        wait(
            &window,
            &events,
            "the A3062 applies the saved Normal mode",
            |window| shows_mode(window, "Normal") && preset_card_status(window, PRESET) == Some(2),
        );
        assert_preset_mark(&window, Some(TrayPresetState::AppliedLast));
        assert_eq!(mode_writes + 1, ledger.mode_frames().len());
        assert_eq!(PROFILE, window.global::<AppState>().get_eq_name().as_str());
        super::stop();
    }

    /// The debug-only seam's records are real saved records of the app's own store, so the saved-record scenario
    /// forgets one through the catalog path the window uses.
    #[test]
    fn the_test_seam_records_are_saved_records_the_catalog_path_removes() {
        let directory = tempfile::tempdir().expect("an isolated configuration directory");
        let database = directory.path().join(devices::DATABASE_FILE);
        let runtime = build_runtime().expect("the pilot runtime starts");

        let (library, catalog) = runtime.block_on(devices::load_startup(directory.path()));
        let catalog = seed_test_records(&runtime, &database, &library, catalog)
            .expect("the seam offers its records");
        let labels: Vec<String> = catalog
            .entries()
            .iter()
            .map(|entry| entry.label.clone())
            .collect();
        assert_eq!(
            vec![
                "Liberty 4 Pro".to_owned(),
                "Liberty 4 Pro · test".to_owned(),
                "Space One Pro · test".to_owned(),
                "P20i / P25i / R50i · test".to_owned(),
            ],
            labels,
            "the seam offers the virtual device and its three records under the seam's own labels"
        );

        let stored = stored_records(&database);
        assert_eq!(
            3,
            stored.len(),
            "the seam's records are saved records of the app's own store: {}",
            record_summary(&stored)
        );

        // The window's Forget removes the record through the catalog path; a record that only lived in memory
        // could not be removed.
        let target = catalog
            .entries()
            .iter()
            .find(|entry| entry.label == "Liberty 4 Pro · test")
            .and_then(DeviceEntry::saved_mac)
            .expect("the seam's saved record keeps its address");
        let catalog_path = app_catalog::ModularCatalog::with_source(
            database.clone(),
            Arc::new(openscq30_lib::StubDiscoverySource::new()),
        );
        runtime
            .block_on(catalog_path.remove(target))
            .expect("the catalog path removes the record");
        let forgotten = stored_records(&database);
        assert_eq!(
            2,
            forgotten.len(),
            "the forgotten record left the store: {}",
            record_summary(&forgotten)
        );

        // A later start with the same configuration directory offers each of them once, under the same labels.
        let (library, reloaded) = runtime.block_on(devices::load_startup(directory.path()));
        let reseeded = seed_test_records(&runtime, &database, &library, reloaded)
            .expect("the seam offers its records again");
        let labels_again: Vec<String> = reseeded
            .entries()
            .iter()
            .map(|entry| entry.label.clone())
            .collect();
        assert_eq!(
            labels, labels_again,
            "a later start offers the same cards once"
        );
        assert_eq!(
            3,
            stored_records(&database).len(),
            "a later start writes no second copy of a record"
        );
    }

    #[test]
    fn the_test_opener_keeps_a_saved_record_at_a_fixture_address() {
        use openscq30_lib::storage::{PairedDevice, SavedDevicesStore};

        let directory = tempfile::tempdir().expect("an isolated configuration directory");
        let database = directory.path().join(devices::DATABASE_FILE);
        let runtime = build_runtime().expect("the pilot runtime starts");
        let original = PairedDevice {
            mac_address: macaddr::MacAddr6::from([0, 0, 0, 0, 0, 1]),
            model: DeviceModel::SoundcoreA3062,
            is_demo: false,
        };
        let demo = PairedDevice {
            mac_address: macaddr::MacAddr6::from([0, 0, 0, 0, 0, 2]),
            is_demo: true,
            ..original
        };
        let store = SavedDevicesStore::new(&database);
        runtime
            .block_on(store.add(original))
            .expect("the original record is saved");
        runtime
            .block_on(store.add(demo))
            .expect("the demo record is saved");
        let (library, catalog) = runtime.block_on(devices::load_startup(directory.path()));
        let catalog = seed_test_records(&runtime, &database, &library, catalog)
            .expect("the seam offers its records");

        for record in [original, demo] {
            assert!(
                runtime
                    .block_on(store.get(record.mac_address))
                    .expect("the catalog is readable")
                    == Some(record),
                "seeding the test catalog must preserve the existing record at a fixture address"
            );
        }
        let target = RedactedMac::from_octets(original.mac_address.into_array());
        let entry = catalog
            .entries()
            .iter()
            .find(|entry| entry.saved_mac() == Some(target))
            .expect("the original record remains selectable");
        assert_eq!("Space One Pro", entry.label);
        let demo_address = RedactedMac::from_octets(demo.mac_address.into_array());
        assert!(
            catalog
                .entries()
                .iter()
                .all(|entry| entry.saved_mac() != Some(demo_address))
        );
    }

    #[test]
    fn the_test_opener_does_not_write_after_startup_import_fails() {
        let runtime = build_runtime().expect("the pilot runtime starts");
        for current_schema in [false, true] {
            let directory = tempfile::tempdir().expect("an isolated configuration directory");
            let database = directory.path().join(devices::DATABASE_FILE);
            std::fs::write(&database, []).expect("a version-zero SQLite file");
            if current_schema {
                let store = openscq30_lib::storage::SavedDevicesStore::new(&database);
                runtime
                    .block_on(store.initialize())
                    .expect("the catalog schema is current");
            }
            let before = std::fs::read(&database).expect("the original database");
            let marker = directory.path().join(super::super::migration::MARKER_FILE);
            std::fs::write(marker, br#"{"schema_version":2}"#)
                .expect("an unsupported import marker");
            let (library, catalog) = claim_and_import(&runtime, directory.path(), || true)
                .expect("claim the isolated directory");
            assert!(library.error.is_some(), "startup refused the import");
            assert_eq!(current_schema, catalog.error_code().is_empty());

            let result = seed_test_records(&runtime, &database, &library, catalog);
            assert!(
                before == std::fs::read(database).expect("the database after a refused import"),
                "the test opener must leave the original database untouched after the import refused"
            );
            assert!(result.is_err());
        }
    }

    /// The seam leaves the startup catalog's handles contiguous, so the window's live list hands out a handle no card
    /// holds when it appends a record later.
    #[test]
    fn the_seam_leaves_contiguous_handles_for_a_later_start() {
        let directory = tempfile::tempdir().expect("an isolated configuration directory");
        let database = directory.path().join(devices::DATABASE_FILE);
        let runtime = build_runtime().expect("the pilot runtime starts");

        // A first start writes the seam's records, and a later start loads them back before the seam offers them.
        let (library, catalog) = runtime.block_on(devices::load_startup(directory.path()));
        seed_test_records(&runtime, &database, &library, catalog)
            .expect("the seam writes its records");
        let (library, reloaded) = runtime.block_on(devices::load_startup(directory.path()));
        let reseeded = seed_test_records(&runtime, &database, &library, reloaded)
            .expect("the seam offers its records again");

        let handles: Vec<usize> = reseeded.entries().iter().map(|entry| entry.id).collect();
        assert_eq!(
            (0..reseeded.entries().len()).collect::<Vec<_>>(),
            handles,
            "every card's handle is its position, so the live list's next handle is free"
        );
    }

    #[test]
    fn a_padded_duplicate_preset_name_requires_replace() {
        let (_directory, window, events, _opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        window
            .global::<Actions>()
            .invoke_save_quick_preset(format!(" {PRESET} ").into(), false);
        let problem = window.global::<AppState>().get_preset_create_problem();
        super::stop();
        assert_eq!(
            2, problem,
            "a duplicate canonical name must require Replace"
        );
    }

    #[test]
    fn a_padded_preset_replacement_invalidates_the_old_card_and_retry() {
        let (_directory, window, events, _opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        let stale = tray_panel_view()
            .admit(TrayPanelAction::ApplyStoredQuickPreset(PRESET.into()))
            .unwrap();
        window
            .global::<Actions>()
            .invoke_save_quick_preset(format!(" {PRESET} ").into(), true);
        assert!(!tray_panel_view().still_admits(&stale));
        let before = ledger.frames().len();
        assert!(!tray_apply_stored_quick_preset_request(&stale));
        press_stale_retry(&window, &ledger, before);
        super::stop();
    }

    #[test]
    fn hiding_the_mode_section_blocks_tray_retry_but_preserves_the_main_banner() {
        let directory = tempfile::tempdir().unwrap();
        let library = transparency_preset_library(directory.path());
        let (_directory, window, events, _opener, ledger) = recording_tray_window(library);
        with_backend(|backend| {
            backend
                .preferences
                .tray_mut()
                .apply(crate::app::tray::TrayStatus {
                    host: true,
                    registered: true,
                });
        });
        window.global::<Actions>().invoke_set_tray_item(1, true);
        fail_tray_mode(&window, &events, &ledger, "Normal");
        window.global::<Actions>().invoke_set_tray_item(1, false);
        assert!(!window.global::<AppState>().get_tray_modes());
        assert!(!tray_panel_view().can_retry);
        assert!(!retry_tray_mode());
        assert_eq!(1, ledger.mode_frames().len());
        window.global::<Actions>().invoke_retry();
        wait(&window, &events, "the main Retry confirms Normal", |_| {
            let view = tray_panel_view();
            !view.busy()
                && view
                    .mode_index
                    .is_some_and(|index| view.modes[index].key == "Normal")
        });
        assert_eq!(2, ledger.mode_frames().len());
        super::stop();
    }

    /// A mode-changing preset outcome already carries the confirmed mode the deferred Retry must
    /// compare against, even when AudioFinished reaches the window before its ViewChanged snapshot:
    /// the retry for the old target is dismissed without a frame.
    #[test]
    fn a_mode_changing_preset_result_dismisses_a_deferred_retry_before_its_snapshot() {
        check_preset_before_snapshot(RetryTiming::Pending);
    }

    #[test]
    fn a_retry_after_preset_completion_before_the_snapshot_cannot_overwrite_the_new_mode() {
        check_preset_before_snapshot(RetryTiming::AfterResult);
    }

    #[test]
    fn a_newer_setting_result_cannot_hide_a_presets_confirmation_from_retry() {
        check_preset_before_snapshot(RetryTiming::PendingWithNewerSetting);
    }

    enum RetryTiming {
        Pending,
        PendingWithNewerSetting,
        AfterResult,
    }

    fn check_preset_before_snapshot(timing: RetryTiming) {
        let retry_while_pending = !matches!(timing, RetryTiming::AfterResult);
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let library = transparency_preset_library(directory.path());
        let (_directory, window, events, opener, ledger) = recording_tray_window(library);
        fail_tray_mode(&window, &events, &ledger, "Normal");
        assert_eq!(1, ledger.mode_frames().len());
        while let Ok(event) = events.try_recv() {
            dispatch(event);
        }
        let release = ledger.hold_next_reply();
        assert!(tray_apply_stored_quick_preset(PRESET));
        if retry_while_pending {
            window.global::<Actions>().invoke_retry();
            let pending = tray_panel_view();
            assert_eq!(Some("Normal"), pending.pending_mode.as_deref());
            assert_eq!(Some(PRESET), pending.pending_preset.as_deref());
        }
        release
            .send(())
            .expect("the held Transparency preset reply is released");

        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut held = Vec::new();
        let audio_index = loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let event = events
                .recv_timeout(remaining)
                .expect("the preset completion events reach the queue");
            let is_audio = matches!(&event, Event::AudioFinished { .. });
            let index = held.len();
            held.push(event);
            if is_audio {
                break index;
            }
        };
        let audio = held.remove(audio_index);
        if matches!(timing, RetryTiming::PendingWithNewerSetting) {
            let wearing =
                setting_row(&window, Page::Comfort, "wearingDetection").expect("the wearing row");
            window
                .global::<Actions>()
                .invoke_set_toggle("wearingDetection".into(), !wearing.checked);
            loop {
                let event = events
                    .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                    .expect("the later setting completes");
                if let Event::SettingsFinished { report, .. } = &event {
                    let Event::AudioFinished {
                        report: earlier, ..
                    } = &audio
                    else {
                        unreachable!()
                    };
                    assert!(report.snapshot_revision > earlier.snapshot_revision);
                    dispatch(event);
                    break;
                }
                held.push(event);
            }
        }
        dispatch(audio);
        assert!(
            preset_marks(&window)
                .iter()
                .any(|(name, mark)| name == PRESET && *mark == 2),
            "preset cards must match the confirmed mode before the queued snapshot"
        );
        if !retry_while_pending {
            window.global::<Actions>().invoke_retry();
        }
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "the Transparency preset's write is the last mode frame; the old Normal Retry is dismissed"
        );
        let after_audio = tray_panel_view();
        assert_eq!(None, after_audio.pending_mode.as_deref());
        assert_eq!(None, after_audio.pending_preset.as_deref());
        for event in held {
            dispatch(event);
        }
        wait(
            &window,
            &events,
            "the confirmed Transparency preset and dismissed deferred Normal retry",
            |window| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && view.pending_preset.is_none()
                    && !view.busy()
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == "Transparency")
                    && window
                        .global::<AppState>()
                        .get_error_message()
                        .key
                        .is_empty()
                    && preset_marks(window)
                        .iter()
                        .any(|(name, mark)| name == PRESET && *mark == 2)
            },
        );
        assert_eq!(2, ledger.mode_frames().len());
        assert_eq!(1, opener.opens());
        super::stop();
    }

    /// A newer main-window mode command displaces a deferred Retry waiting behind a pending preset;
    /// the old Retry must not be sent after the user's later confirmed mode choice.
    #[test]
    fn a_new_main_window_mode_choice_displaces_a_deferred_retry() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let library = preset_library(directory.path(), false);
        let (_directory, window, events, opener, ledger) = recording_tray_window(library);
        backend_value(|backend| backend.install_test_tray_panel());
        fail_tray_mode(&window, &events, &ledger, "Normal");
        assert_eq!(1, ledger.mode_frames().len());
        let release = ledger.hold_next_reply();
        assert!(tray_apply_stored_quick_preset(PRESET));
        window.global::<Actions>().invoke_retry();
        assert_eq!(Some("Normal"), tray_panel_view().pending_mode.as_deref());
        let host = backend_value(|backend| backend.tray_panel_host_for_test())
            .expect("the test tray host is installed");
        assert_eq!(
            "Normal",
            host.panel().get_pending_mode().as_str(),
            "the real host rendered the deferred pending mode"
        );
        // The main window's scale chooses Transparency, a newer mode command while the preset is still
        // pending and the old Normal Retry is only deferred.
        window.global::<Actions>().invoke_set_scale(1);
        let after_choice = tray_panel_view();
        assert_eq!(
            None,
            after_choice.pending_mode.as_deref(),
            "the newer main-window choice removes the deferred pending mode"
        );
        assert_eq!(Some(PRESET), after_choice.pending_preset.as_deref());
        assert_eq!(
            "",
            host.panel().get_pending_mode().as_str(),
            "the newly selected main-window mode clears the rendered tray pending state immediately"
        );
        assert!(
            window
                .global::<AppState>()
                .get_error_message()
                .key
                .is_empty(),
            "the new choice dismisses the old failed mode banner"
        );
        assert_eq!(
            1,
            ledger.mode_frames().len(),
            "the new command waits behind the held preset reply"
        );
        release
            .send(())
            .expect("the held preset reply is released for the newer command");
        wait(
            &window,
            &events,
            "the preset then the newer main-window Transparency choice settled",
            |window| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && view.pending_preset.is_none()
                    && !view.busy()
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == "Transparency")
                    && window
                        .global::<AppState>()
                        .get_error_message()
                        .key
                        .is_empty()
                    && preset_marks(window)
                        .iter()
                        .any(|(name, mark)| name == PRESET && *mark == 2)
            },
        );
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "the failed Normal and the newer Transparency write only; the displaced Retry sent nothing"
        );
        assert_eq!(1, opener.opens());
        super::stop();
    }

    /// A Retry click refused because the first Retry is pending must not advance the shown banner's
    /// submission identity: after the user dismisses that banner, the first Retry's own typed failure
    /// still has to appear instead of being suppressed by the stale dismissal watermark.
    #[test]
    fn a_rejected_retry_click_does_not_suppress_the_inflight_retrys_later_failure() {
        let (_directory, window, events, opener, ledger) = recording_tray_window(test_library());
        fail_tray_mode(&window, &events, &ledger, "Normal");
        ledger.swallow_next_mode_write.store(true, SeqCst);
        window.global::<Actions>().invoke_retry();
        wait_until(
            "the first Retry's pending write to reach the transport",
            || ledger.mode_frames().len() == 2,
        );
        window.global::<Actions>().invoke_retry();
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "the second click while the Retry is pending sends no frame"
        );
        backend_value(|backend| backend.banner.dismiss(&window));
        assert!(
            window
                .global::<AppState>()
                .get_error_message()
                .key
                .is_empty(),
            "the user dismissed the old failure banner"
        );
        wait(
            &window,
            &events,
            "the pending Retry's own unconfirmed failure banner and tray notice",
            |window| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && !view.busy()
                    && view.notice == TrayPanelNotice::ModeUnconfirmed
                    && window.global::<AppState>().get_error_message().key.as_str()
                        == crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED
            },
        );
        assert_eq!(2, ledger.mode_frames().len());
        assert_eq!(1, opener.opens());
        super::stop();
    }

    /// A partial preset command error (PresetMismatch) already confirmed Normal before its failing
    /// equalizer field. Processing that AudioFinished before the matching ViewChanged must read the
    /// error's confirmed prefix and dismiss the deferred Normal Retry without a duplicate write.
    #[test]
    fn a_partial_preset_error_confirms_the_target_before_the_snapshot_dismisses_the_deferred_retry()
    {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let library = preset_library(directory.path(), true);
        let (_directory, window, events, opener, ledger) = recording_tray_window(library);
        fail_tray_mode(&window, &events, &ledger, "Normal");
        assert_eq!(1, ledger.mode_frames().len());
        let release = ledger.hold_next_reply();
        assert!(tray_apply_stored_quick_preset(PRESET));
        window.global::<Actions>().invoke_retry();
        assert_eq!(Some("Normal"), tray_panel_view().pending_mode.as_deref());
        release.send(()).expect("the held preset reply is released");

        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut held = Vec::new();
        let mut confirmed_normal = None;
        while confirmed_normal.is_none() {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let event = events
                .recv_timeout(remaining)
                .expect("the preset's confirmed Normal snapshot reaches the queue");
            if let Event::ViewChanged { view, .. } = &event
                && view.last_confirmed.and_then(|state| state.sound_mode) == Some(SoundMode::Normal)
            {
                let state = view
                    .last_confirmed
                    .expect("the confirmed Normal snapshot is present");
                confirmed_normal = Some((state, view.revision, view.generation));
            }
            held.push(event);
        }
        let (normal_state, snapshot_revision, generation) =
            confirmed_normal.expect("the Normal snapshot was captured");
        assert_eq!(2, ledger.mode_frames().len());
        let partial = CommandError::PresetMismatch {
            field: openscl4_session::PresetFieldMismatch::Equalizer {
                requested: EqualizerSetting {
                    preset_id: 0,
                    volume_adjustments: PRESET_GAINS,
                },
                observed: None,
            },
            confirmed: Box::new(normal_state),
        };
        dispatch(Event::AudioFinished {
            epoch: current_epoch(),
            report: crate::pilot::audio::Report {
                area: crate::pilot::audio::Area::Presets,
                name: Some(PRESET.to_owned()),
                generation,
                snapshot_revision,
                end: crate::pilot::commands::End::Command(partial),
            },
        });
        assert_eq!(
            2,
            ledger.mode_frames().len(),
            "the confirmed prefix of the partial preset dismisses the deferred Normal Retry before its snapshot"
        );
        let after_partial = tray_panel_view();
        assert_eq!(None, after_partial.pending_mode.as_deref());
        assert_eq!(None, after_partial.pending_preset.as_deref());
        for event in held {
            if !matches!(&event, Event::AudioFinished { .. }) {
                dispatch(event);
            }
        }
        wait(
            &window,
            &events,
            "the partial preset failure and dismissed deferred Retry settled",
            |_window| {
                let view = tray_panel_view();
                view.pending_mode.is_none()
                    && view.pending_preset.is_none()
                    && !view.busy()
                    && view
                        .mode_index
                        .is_some_and(|index| view.modes[index].key == "Normal")
            },
        );
        assert_eq!(2, ledger.mode_frames().len());
        assert_eq!(1, opener.opens());
        super::stop();
    }

    #[test]
    fn review_463_retry_busy() {
        let (_directory, window, events, _opener, ledger) = standard_fault_window();
        fail_prepared_preset(&window, &events, &ledger);
        ledger.swallow_next_mode_write.store(true, SeqCst);
        window.global::<Actions>().invoke_retry();
        wait_until("retry reaches transport", || {
            ledger.mode_frames().len() == 2
        });
        window.global::<Actions>().invoke_retry();
        window.global::<Actions>().invoke_dismiss_error();
        wait(&window, &events, "second failure settled", |_| {
            let view = tray_panel_view();
            view.pending_preset.is_none() && view.preset_result.is_some()
        });
        let has_action = backend_value(|b| {
            matches!(
                b.banner.retry_action(b.generation),
                Some(RetryAction::Preset(_))
            )
        });
        let has_text = !window
            .global::<AppState>()
            .get_error_message()
            .key
            .is_empty();
        super::stop();
        assert!(
            has_action && has_text,
            "missing preset Retry after failed retry: has_action={has_action} has_text={has_text}"
        );
    }

    #[test]
    fn review_463_profile_busy() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory
            .path()
            .join(crate::pilot::migration::DATABASE_FILE);
        drop(crate::pilot::migration::fixture::legacy_database(&source));
        let library = crate::pilot::open_library(directory.path());
        let (_directory, window, _events, _opener, ledger) = recording_tray_window(library);
        backend_value(|backend| backend.install_test_tray_panel());
        let release = ledger.hold_next_reply();
        window
            .global::<Actions>()
            .invoke_apply_equalizer_profile(PROFILE.into());
        // Wait until the profile command actually reaches the held transport reply, so no
        // frame from that command can land between the before/after comparison below.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while ledger.gate_next_mode_reply.load(SeqCst) {
            assert!(
                std::time::Instant::now() < deadline,
                "the profile apply reached its held reply"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let view = tray_panel_view();
        let preset = view
            .presets
            .iter()
            .find(|preset| preset.name == PRESET)
            .expect("the saved quick preset remains listed while the profile is applied");
        assert!(
            !preset.enabled
                && !view.accepts(&TrayPanelAction::ApplyStoredQuickPreset(preset.key.clone())),
            "the tray must not offer a quick preset it cannot admit while the profile apply is in flight"
        );
        let host = backend_value(|backend| backend.tray_panel_host_for_test())
            .expect("the test tray panel host is installed");
        let rendered = host.panel().get_presets();
        let rendered_preset = (0..rendered.row_count())
            .filter_map(|index| rendered.row_data(index))
            .find(|preset| preset.name.as_str() == PRESET)
            .expect("the rendered panel lists the quick preset");
        assert!(
            !rendered_preset.enabled,
            "an already rendered tray panel must disable presets immediately when the profile apply starts"
        );
        let frames_before = ledger.frames().len();
        let admitted = tray_apply_stored_quick_preset(PRESET);
        assert_eq!(
            frames_before,
            ledger.frames().len(),
            "a disabled preset click sends no application frame"
        );
        let _ = release.send(());
        super::stop();
        assert!(
            !admitted,
            "the busy library refuses the disabled preset action"
        );
    }

    #[test]
    fn review_463_older_snapshot() {
        let (_directory, window, events, _opener, _ledger) = recording_tray_window(test_library());
        window.global::<Actions>().invoke_set_scale(1);
        let older = loop {
            let event = events.recv_timeout(Duration::from_secs(8)).unwrap();
            if matches!(&event, Event::ViewChanged { view, .. } if view.last_confirmed.and_then(|s| s.sound_mode) == Some(SoundMode::Transparency))
            {
                break event;
            }
        };
        assert!(choose_tray_mode("Normal"));
        loop {
            let event = events.recv_timeout(Duration::from_secs(8)).unwrap();
            if matches!(&event, Event::TrayModeFinished { .. }) {
                dispatch(event);
                break;
            }
        }
        let mode = || {
            let view = tray_panel_view();
            view.modes[view.mode_index.unwrap()].key.clone()
        };
        assert_eq!(mode(), "Normal");
        dispatch(older);
        let shown = mode();
        let scale = window.global::<AppState>().get_scale_position();
        super::stop();
        assert_eq!(
            shown, "Normal",
            "confirmed tray mode regressed, main scale={scale}"
        );
    }
}
