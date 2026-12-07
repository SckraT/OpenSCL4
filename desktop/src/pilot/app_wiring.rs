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
use openscl4_transport::TransportError;
use openscq30_i18n::Translate;
use openscq30_lib::{
    DeviceModel,
    client::{
        battery::{BatteryLabel, DeviceBattery, with_missing_earbud},
        sound_mode::{ambient_mode, ambient_mode_label, scale_mode},
    },
    settings::SettingId,
};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{
    app_eq::{EqBinding, RetryAction},
    build_runtime,
};
use crate::config::{Accent, AppTheme, Config};
use crate::model::device_art::{EarbudsColor, art_color};
use crate::{
    Actions, AppState, AppWindow, Battery, Connection as ConnectionView, DeviceCard, FailureKind,
    Page, Theme,
};

/// The typed failure tone of the existing failure banner for a session error.
///
/// A device the transport did not find keeps the window's own "not found" words instead of the generic cause; every
/// other non-timeout error is the typed `Other`, whose sentence the window shows from `FailureText.describe`.
fn failure_kind_for(error: &openscl4_session::SessionError) -> FailureKind {
    match error {
        openscl4_session::SessionError::Timeout(_) => FailureKind::TimedOut,
        openscl4_session::SessionError::Transport {
            error: TransportError::DeviceNotFound,
            ..
        } => FailureKind::NotFound,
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
    let language = crate::model::languages::apply(config.settings.language.as_deref());
    let numbers = crate::equalizer::Numbers {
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
    seed_state(&window, color);

    let handle = {
        let _entered = runtime.enter();
        super::lifecycle::start_virtual()
    };
    let generation = Arc::new(AtomicU64::new(1));
    // The error banner belongs to one typed request: Retry re-submits a refused sound-mode value or a refused
    // equalizer value, never the other one.
    let retry = Arc::new(Mutex::new(None::<RetryAction>));
    let eq = EqBinding::new(
        handle.clone(),
        runtime.handle().clone(),
        numbers,
        Arc::clone(&retry),
    );
    install_actions(&window, &handle, runtime.handle(), &generation, &retry, &eq);
    eq.install(&window);

    let mut view = handle.subscribe();
    {
        let initial = Arc::clone(&view.borrow_and_update());
        generation.store(initial.generation, Ordering::Relaxed);
        publish(&window, &initial, &eq, color);
    }
    {
        let weak = window.as_weak();
        let generation = Arc::clone(&generation);
        let eq = eq.clone();
        runtime.spawn(async move {
            while view.changed().await.is_ok() {
                let snapshot = Arc::clone(&view.borrow_and_update());
                generation.store(snapshot.generation, Ordering::Relaxed);
                let weak = weak.clone();
                let eq = eq.clone();
                if slint::invoke_from_event_loop(move || {
                    if let Some(window) = weak.upgrade() {
                        publish(&window, &snapshot, &eq, color);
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
    retry: &Arc<Mutex<Option<RetryAction>>>,
    eq: &EqBinding,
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
        let retry = Arc::clone(retry);
        actions.on_dismiss_error(move || {
            if let Some(window) = weak.upgrade() {
                let state = window.global::<AppState>();
                state.set_error_label("".into());
                state.set_failure_text("".into());
                state.set_failure_kind(FailureKind::None);
                // Dismissing the banner abandons the request it belonged to; Retry must not re-submit it later.
                *retry.lock().unwrap_or_else(|poison| poison.into_inner()) = None;
            }
        });
    }
    {
        let weak = window.as_weak();
        let handle = handle.clone();
        let runtime = runtime.clone();
        let generation = Arc::clone(generation);
        let retry = Arc::clone(retry);
        actions.on_set_scale(move |position| {
            let Some(setting) = scale_setting(position) else {
                return;
            };
            submit_mode(&weak, &handle, &runtime, &generation, &retry, setting);
        });
    }
    {
        let weak = window.as_weak();
        let handle = handle.clone();
        let runtime = runtime.clone();
        let generation = Arc::clone(generation);
        let retry = Arc::clone(retry);
        let eq = eq.clone();
        actions.on_retry(move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Retry re-submits the typed request whose failure the banner shows; a connection that is not ready
            // cannot take it, and a failed connection screen offers no Retry in the pilot (the pilot cannot reopen
            // the virtual session from the window).
            if window.global::<AppState>().get_connection() != ConnectionView::Connected {
                return;
            }
            let action = *retry.lock().unwrap_or_else(|poison| poison.into_inner());
            match action {
                Some(RetryAction::Mode(setting)) => {
                    submit_mode(&weak, &handle, &runtime, &generation, &retry, setting);
                }
                Some(RetryAction::Equalizer(_)) => {
                    eq.retry(&window);
                }
                None => {}
            }
        });
    }
}

/// Submits one scale position as a typed sound-mode command and shows its typed failure in the existing banner.
fn submit_mode(
    window: &slint::Weak<AppWindow>,
    handle: &SessionHandle,
    runtime: &tokio::runtime::Handle,
    generation: &Arc<AtomicU64>,
    retry: &Arc<Mutex<Option<RetryAction>>>,
    setting: SoundModeSetting,
) {
    *retry.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(RetryAction::Mode(setting));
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

/// Publishes a session snapshot to the existing window. `last_confirmed` is the only source of device values, and
/// the equalizer page publishes from the same confirmed snapshot.
fn publish(window: &AppWindow, view: &SessionView, eq: &EqBinding, color: EarbudsColor) {
    {
        let state = window.global::<AppState>();
        publish_connection(&state, &view.connection);
        if let Some(confirmed) = view.last_confirmed.as_ref() {
            publish_confirmed(&state, confirmed, color);
        }
    }
    eq.publish(window, view);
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

fn publish_confirmed(state: &AppState<'_>, confirmed: &DeviceState, color: EarbudsColor) {
    let storage = storage_model(confirmed.model);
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
    publish_mode_labels(state);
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

    use crate::ConnectionActions;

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
        super::super::app_eq::publish_snapshot(window, view, crate::equalizer::Numbers::default());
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
        // The desktop has one process-wide Slint platform, bound to the thread that initializes it: all window
        // scenarios of this test run on one thread in one window.
        let window = AppWindow::new().expect("the release window opens in tests");
        seed_state(&window, EarbudsColor::Silver);
        let state = a3954_state();

        // A view without a confirmed snapshot carries no device values, and the equalizer page has nothing to show.
        publish_for_test(&window, &view(ConnectionState::Connecting, None));
        {
            let app = window.global::<AppState>();
            assert_eq!("", app.get_device_name().as_str());
            assert_eq!("", app.get_device_firmware().as_str());
            assert_eq!(0, app.get_batteries().row_count());
            assert_eq!(-1, app.get_scale_position());
            assert_eq!(0, app.get_devices().row_count());
            assert_eq!(ConnectionView::Connecting, app.get_connection());
            assert!(!app.get_eq_available());
            assert_eq!(0, app.get_eq_bands().row_count());
        }

        // The pilot offers no connection action: it starts its one virtual session itself and cannot reopen it, so
        // the window's gate hides Connect and Cancel in every state. The gate is one pure function, so the states a
        // virtual link cannot produce (lost, recovering) are covered without a real fault.
        {
            let gates = window.global::<ConnectionActions>();
            assert!(
                gates.invoke_offers_connect(false, false),
                "the release window offers Connect on a card that is not live"
            );
            assert!(!gates.invoke_offers_connect(true, false));
            assert!(!gates.invoke_offers_connect(false, true));
            assert!(!gates.invoke_offers_connect(true, true));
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
            assert_eq!(app.get_devices().row_count(), 1);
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
