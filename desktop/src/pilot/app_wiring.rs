//! The closed pilot's release window: `--desktop-pilot` opens the existing `AppWindow` (pages, navigation,
//! theme and components of `desktop/ui/app.slint`) and drives it from one modular `SessionHandle`.
//!
//! The legacy controller in `src/app/` is not started, so no second connection is opened and the legacy release
//! path is untouched. Only confirmed session snapshots reach `AppState`: a requested sound-mode scale position is
//! submitted as a typed `SessionCommand`, and the scale, the mode text, the batteries, the firmware and the device
//! card change when a fresh confirmed snapshot reports them. A typed failure is shown by the existing error banner,
//! whose Retry re-submits the last typed request. The pages this milestone does not wire are not offered: unsupported
//! actions are hidden through `AppState.pilot-limited` instead of looking functional.
//!
//! The release default launch stays with #278; this module only provides the `--desktop-pilot` backend.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use openscl4_models::{DeviceState, ModelDriver, SoundMode, SoundModeSetting};
use openscl4_session::{
    CommandError, CommandOutcome, ConnectionState, SessionCommand, SessionHandle, SessionView,
};
use openscq30_i18n::Translate;
use openscq30_lib::{
    DeviceModel,
    client::{
        battery::{BatteryLabel, DeviceBattery, with_missing_earbud},
        sound_mode::scale_mode,
    },
    settings::SettingId,
};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::config::{Accent, AppTheme, Config};
use crate::model::device_art::art_color;
use crate::{
    Actions, AppState, AppWindow, Battery, Connection as ConnectionView, DeviceCard, FailureKind,
    Page, Theme,
};

use super::build_runtime;

/// The typed failure tone of the existing failure banner for a session error.
fn failure_kind_for(error: &openscl4_session::SessionError) -> FailureKind {
    match error {
        openscl4_session::SessionError::Timeout(_) => FailureKind::TimedOut,
        _ => FailureKind::Other,
    }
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
    let _language = crate::model::languages::apply(config.settings.language.as_deref());
    let dark = match config.settings.theme {
        AppTheme::Dark => true,
        AppTheme::Light => false,
        AppTheme::System => crate::window_chrome::system_prefers_dark(),
    };
    apply_theme(&window, &config, dark);
    seed_state(&window);

    let handle = {
        let _entered = runtime.enter();
        super::lifecycle::start_virtual()
    };
    let generation = Arc::new(AtomicU64::new(1));
    let last_request = Arc::new(Mutex::new(None::<SoundModeSetting>));
    install_actions(
        &window,
        &handle,
        runtime.handle(),
        &generation,
        &last_request,
    );

    let mut view = handle.subscribe();
    {
        let initial = Arc::clone(&view.borrow_and_update());
        generation.store(initial.generation, Ordering::Relaxed);
        publish(&window, &initial);
    }
    {
        let weak = window.as_weak();
        let generation = Arc::clone(&generation);
        runtime.spawn(async move {
            while view.changed().await.is_ok() {
                let snapshot = Arc::clone(&view.borrow_and_update());
                generation.store(snapshot.generation, Ordering::Relaxed);
                let weak = weak.clone();
                if slint::invoke_from_event_loop(move || {
                    if let Some(window) = weak.upgrade() {
                        publish(&window, &snapshot);
                    }
                })
                .is_err()
                {
                    break;
                }
            }
        });
    }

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
    let _ = runtime
        .block_on(async { tokio::time::timeout(Duration::from_secs(5), handle.close()).await });
    result
}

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
fn seed_state(window: &AppWindow) {
    let state = window.global::<AppState>();
    state.set_page(Page::Devices);
    state.set_connection(ConnectionView::Connecting);
    state.set_device_name("".into());
    state.set_device_code("".into());
    state.set_device_firmware("".into());
    state.set_device_art(crate::art::image(
        crate::model::device_art::DeviceArt::Headphones,
        art_color(false, None),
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
    state.set_sound_pages(ModelRc::new(VecModel::default()));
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
    state.set_has_saved_profiles(false);
    state.set_error_label("".into());
    state.set_linux(cfg!(target_os = "linux"));
    state.set_app_version(env!("CARGO_PKG_VERSION").into());
    state.set_app_language(0);
    state.set_one_earbud(false);
    state.set_connection_reason("".into());
    state.set_failure_kind(FailureKind::None);
    state.set_failure_text("".into());
    state.set_pilot_limited(true);
}

/// Installs the actions the milestone supports: page navigation, the sound-mode scale, the error banner's retry
/// and dismiss, and hiding what is not wired. The other actions are not installed, and the controls that would
/// call them are hidden by `AppState.pilot-limited`.
fn install_actions(
    window: &AppWindow,
    handle: &SessionHandle,
    runtime: &tokio::runtime::Handle,
    generation: &Arc<AtomicU64>,
    last_request: &Arc<Mutex<Option<SoundModeSetting>>>,
) {
    let actions = window.global::<Actions>();

    {
        let weak = window.as_weak();
        actions.on_navigate(move |page| {
            if let Some(window) = weak.upgrade() {
                window.global::<AppState>().set_page(page);
            }
        });
    }
    {
        let weak = window.as_weak();
        actions.on_dismiss_error(move || {
            if let Some(window) = weak.upgrade() {
                let state = window.global::<AppState>();
                state.set_error_label("".into());
                state.set_failure_text("".into());
                state.set_failure_kind(FailureKind::None);
            }
        });
    }
    {
        let weak = window.as_weak();
        let handle = handle.clone();
        let runtime = runtime.clone();
        let generation = Arc::clone(generation);
        let last_request = Arc::clone(last_request);
        actions.on_set_scale(move |position| {
            let Some(setting) = scale_setting(position) else {
                return;
            };
            submit_mode(
                &weak,
                &handle,
                &runtime,
                &generation,
                &last_request,
                setting,
            );
        });
    }
    {
        let weak = window.as_weak();
        let handle = handle.clone();
        let runtime = runtime.clone();
        let generation = Arc::clone(generation);
        let last_request = Arc::clone(last_request);
        actions.on_retry(move || {
            let Some(setting) = *last_request
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
            else {
                return;
            };
            submit_mode(
                &weak,
                &handle,
                &runtime,
                &generation,
                &last_request,
                setting,
            );
        });
    }
}

/// Submits one scale position as a typed sound-mode command and shows its typed failure in the existing banner.
fn submit_mode(
    window: &slint::Weak<AppWindow>,
    handle: &SessionHandle,
    runtime: &tokio::runtime::Handle,
    generation: &Arc<AtomicU64>,
    last_request: &Arc<Mutex<Option<SoundModeSetting>>>,
    setting: SoundModeSetting,
) {
    *last_request
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) = Some(setting);
    let outcome = handle.dispatch_in_generation(
        SessionCommand::SetSoundMode(setting),
        generation.load(Ordering::Relaxed),
    );
    match outcome {
        Ok(pending) => {
            let weak = window.clone();
            runtime.spawn(async move {
                let (result, _revision) = pending.wait_with_revision().await;
                let label = mode_error_label(&result);
                let weak = weak.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(window) = weak.upgrade() {
                        window
                            .global::<AppState>()
                            .set_error_label(label.unwrap_or_default().into());
                    }
                });
            });
        }
        Err(error) => {
            if let Some(window) = window.upgrade() {
                window
                    .global::<AppState>()
                    .set_error_label(ambient_sound_mode_label().into());
            }
            tracing::debug!("the pilot refused the sound-mode command: {error:?}");
        }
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
fn confirmed_scale_position(state: &DeviceState) -> i32 {
    state
        .sound_mode_setting()
        .map_or(-1, |setting| i32::from(setting.position))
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

/// The banner label of a refused or failed mode change, empty for a confirmed one.
fn mode_error_label(result: &Result<CommandOutcome, CommandError>) -> Option<String> {
    match result {
        Ok(
            CommandOutcome::Applied(_)
            | CommandOutcome::AlreadyInState(_)
            | CommandOutcome::Accepted(_),
        ) => None,
        Ok(_) | Err(_) => Some(ambient_sound_mode_label()),
    }
}

fn ambient_sound_mode_label() -> String {
    SettingId::AmbientSoundMode.translate()
}

/// Publishes a session snapshot to the existing window. `last_confirmed` is the only source of device values.
fn publish(window: &AppWindow, view: &SessionView) {
    let state = window.global::<AppState>();
    publish_connection(&state, &view.connection);
    if let Some(confirmed) = view.last_confirmed.as_ref() {
        publish_confirmed(&state, confirmed);
    }
}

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

fn publish_confirmed(state: &AppState<'_>, confirmed: &DeviceState) {
    let storage = storage_model(confirmed.model);
    let color = art_color(false, None);
    if let Some(model) = storage {
        state.set_device_name(crate::view::model_name(model).into());
        state.set_device_code(crate::view::model_code(model).into());
        state.set_device_art(crate::view::art_image(model, color));
        state.set_device_is_speaker(crate::view::is_speaker(model));
        let firmware = firmware_text(confirmed);
        state.set_device_firmware(firmware.clone().into());
        state.set_devices(ModelRc::new(VecModel::from(vec![DeviceCard {
            mac: String::new().into(),
            name: crate::view::model_name(model).into(),
            code: crate::view::model_code(model).into(),
            firmware: firmware.into(),
            art: crate::view::art_image(model, color),
            current: true,
            demo: true,
        }])));
    }
    state.set_batteries(ModelRc::new(VecModel::from(battery_tiles(confirmed))));
    state.set_scale_position(confirmed_scale_position(confirmed));
    state.set_one_earbud(confirmed.tws_connected == Some(false));
}

#[cfg(test)]
mod tests {
    use openscl4_models::ModelDriver;
    use openscl4_protocol::FrameDecoder;
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, SessionError, SessionView,
    };
    use openscq30_lib::client::sound_mode::SCALE_NORMAL;

    use slint::{ComponentHandle, Model};

    use super::*;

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
    fn the_window_shows_only_confirmed_snapshots_and_typed_failures() {
        // A window needs a display; the Linux CI runner has none, and the Windows CI job runs this test.
        if cfg!(target_os = "linux")
            && std::env::var_os("DISPLAY").is_none()
            && std::env::var_os("WAYLAND_DISPLAY").is_none()
        {
            eprintln!("skipping the window test: no display");
            return;
        }
        // The desktop has one process-wide Slint platform, bound to the thread that initializes it: all window
        // scenarios of this test run on one thread in one window.
        let window = AppWindow::new().expect("the release window opens in tests");
        seed_state(&window);
        let state = a3954_state();

        // A view without a confirmed snapshot carries no device values.
        publish(&window, &view(ConnectionState::Connecting, None));
        {
            let app = window.global::<AppState>();
            assert_eq!("", app.get_device_name().as_str());
            assert_eq!("", app.get_device_firmware().as_str());
            assert_eq!(0, app.get_batteries().row_count());
            assert_eq!(-1, app.get_scale_position());
            assert_eq!(0, app.get_devices().row_count());
            assert_eq!(ConnectionView::Connecting, app.get_connection());
        }

        // The confirmed snapshot publishes the release window's values.
        publish(&window, &view(ConnectionState::Ready(state), Some(state)));
        {
            let app = window.global::<AppState>();
            assert_eq!("Liberty 4 Pro", app.get_device_name().as_str());
            assert_eq!("A3954", app.get_device_code().as_str());
            assert_eq!(firmware_text(&state), app.get_device_firmware().to_string());
            assert_eq!(3, app.get_batteries().row_count());
            assert_eq!(confirmed_scale_position(&state), app.get_scale_position());
            assert!(app.get_mode_scale());
            assert_eq!(app.get_devices().row_count(), 1);
            assert!(app.get_pilot_limited());
        }

        // An unidentified device is a typed cause, without a debug dump of the internal state.
        let unidentified = openscl4_session::UnidentifiedState {
            model: None,
            reason: openscl4_session::UnidentifiedReason::UnknownIdentity,
        };
        publish(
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
        publish(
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
    }

    #[test]
    fn only_a_confirmed_mode_change_has_no_banner() {
        let state = a3954_state();
        assert!(mode_error_label(&Ok(CommandOutcome::Applied(state))).is_none());
        assert!(mode_error_label(&Ok(CommandOutcome::AlreadyInState(state))).is_none());
        assert!(mode_error_label(&Ok(CommandOutcome::Accepted(state))).is_none());
        assert!(mode_error_label(&Err(CommandError::QueueTimeout)).is_some());
        assert!(!ambient_sound_mode_label().is_empty());
    }

    #[test]
    fn the_battery_tiles_follow_the_confirmed_levels_and_the_missing_earbud_rule() {
        let state = a3954_state();
        let tiles = battery_tiles(&state);
        assert_eq!(tiles.len(), 3);
        assert!(tiles.iter().all(|tile| tile.known));
        assert_eq!(tiles[0].label, 0);
        assert_eq!(tiles[2].label, 2);
    }
}
