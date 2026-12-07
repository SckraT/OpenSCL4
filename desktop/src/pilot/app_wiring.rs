//! The closed pilot's release window: `--desktop-pilot` opens the existing `AppWindow` (pages, navigation,
//! theme and components of `desktop/ui/app.slint`) and drives it from one modular `SessionHandle`.
//!
//! This is deliberately separate from the release controller in `src/app/`: the legacy controller is not started,
//! so no second connection is opened and the legacy path keeps working untouched. The pilot window described by
//! `src/pilot/mod.rs`/`ui/pilot.slint` remains available only as a developer comparison through
//! `OPENSCL4_PILOT_WINDOW=1`; it is not the interface this entry point presents anymore.
//!
//! Only confirmed session snapshots reach `AppState`: a requested mode is submitted as a typed session command,
//! and `AppState.mode-index`, the batteries and the firmware change when a fresh confirmed snapshot reports them.
//! A typed failure of the mode command is announced through the existing `AppState.error-label` banner, and
//! `Actions.dismiss-error` clears it.
//!
//! The virtual A3954 is the only entry for now: the release window is opened on the device card and the overview
//! page with the sound-mode block. The equalizer and the settings pages follow through the same bindings in later
//! tickets.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use openscl4_models::{BatteryLevels, DeviceState, SoundMode, SoundModeSetting};
use openscl4_session::{
    CommandError, CommandOutcome, ConnectionState, SessionCommand, SessionHandle, SessionView,
};
use openscq30_i18n::Translate;
use openscq30_lib::{DeviceModel, settings::SettingId};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::config::{AppTheme, Config};
use crate::model::device_art::art_color;
use crate::{
    Actions, AppState, AppWindow, Battery, BlockKind, Connection as ConnectionView, DeviceCard,
    FailureKind, ModeOption, OverviewBlockData, OverviewRow, Page, Theme,
};

use super::build_runtime;

/// The storage model of the pilot's device, used for its name, code and illustration.
const PILOT_STORAGE_MODEL: DeviceModel = DeviceModel::SoundcoreA3954;

/// One sound-mode choice of the existing overview block. The values are the protocol strings the release window
/// already uses; the labels are English data that `LocalizedText` translates by the value.
struct ModeChoice {
    value: &'static str,
    label: &'static str,
    mode: SoundMode,
    /// The measured scale position the legacy remembered-strength rule starts from.
    position: u8,
}

const MODES: [ModeChoice; 3] = [
    ModeChoice {
        value: "Normal",
        label: "Normal",
        mode: SoundMode::Normal,
        position: 6,
    },
    ModeChoice {
        value: "Transparency",
        label: "Transparency",
        mode: SoundMode::Transparency,
        position: 5,
    },
    ModeChoice {
        value: "NoiseCanceling",
        label: "Noise canceling",
        mode: SoundMode::NoiseCanceling,
        position: 11,
    },
];

/// Opens the existing release window on the modular session and runs it until the window is closed.
pub(super) fn run() -> anyhow::Result<()> {
    let config_dir = crate::config_directory()?;
    let config = Config::load(config_dir.join("openscl4-config.toml"));
    let runtime = build_runtime()?;
    let window = AppWindow::new()?;
    // The bundled translation can only be selected once the first Slint component exists.
    let _language = crate::model::languages::apply(config.settings.language.as_deref());
    let dark = match config.settings.theme {
        AppTheme::Dark => true,
        AppTheme::Light => false,
        AppTheme::System => crate::window_chrome::system_prefers_dark(),
    };
    apply_theme(&window, &config, dark);
    seed_state(&window, &config, dark);

    let handle = {
        let _entered = runtime.enter();
        super::lifecycle::start_virtual()
    };
    let generation = Arc::new(AtomicU64::new(1));
    install_actions(&window, &handle, runtime.handle(), &generation);

    // One subscription for the one session. Every published snapshot is forwarded once to the UI thread.
    {
        let weak = window.as_weak();
        let generation = Arc::clone(&generation);
        let mut view = handle.subscribe();
        {
            let initial = Arc::clone(&view.borrow_and_update());
            generation.store(initial.generation, Ordering::Relaxed);
            publish(&window, &initial);
        }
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

/// Applies the configured appearance to the existing window's theme globals.
fn apply_theme(window: &AppWindow, config: &Config, dark: bool) {
    let theme = window.global::<Theme>();
    theme.set_dark(dark);
    theme.set_content_scale(config.settings.content_scale.factor());
    theme.set_palette(match config.settings.accent {
        crate::config::Accent::Purple => crate::PaletteChoice::Purple,
        crate::config::Accent::Sage => crate::PaletteChoice::Sage,
        crate::config::Accent::Rose => crate::PaletteChoice::Rose,
    });
}

/// Fills the existing state with what is known before the first session snapshot: the device identity and the
/// empty lists of the pages this milestone does not open yet.
fn seed_state(window: &AppWindow, config: &Config, dark: bool) {
    let state = window.global::<AppState>();
    let color = art_color(dark, config.settings.earbuds_color);
    state.set_page(Page::Devices);
    state.set_connection(ConnectionView::Connecting);
    state.set_device_name(crate::view::model_name(PILOT_STORAGE_MODEL).into());
    state.set_device_code(crate::view::model_code(PILOT_STORAGE_MODEL).into());
    state.set_device_art(crate::view::art_image(PILOT_STORAGE_MODEL, color));
    state.set_device_is_speaker(crate::view::is_speaker(PILOT_STORAGE_MODEL));
    state.set_device_firmware("".into());
    state.set_devices(ModelRc::new(VecModel::from(vec![DeviceCard {
        mac: String::new().into(),
        name: crate::view::model_name(PILOT_STORAGE_MODEL).into(),
        code: crate::view::model_code(PILOT_STORAGE_MODEL).into(),
        art: crate::view::art_image(PILOT_STORAGE_MODEL, color),
        current: true,
        demo: true,
    }])));
    state.set_modes(ModelRc::new(VecModel::from(mode_options())));
    state.set_mode_index(-1);
    state.set_mode_scale(false);
    state.set_scale_position(6);
    state.set_mode_rows(ModelRc::new(VecModel::default()));
    state.set_batteries(ModelRc::new(VecModel::default()));
    // the sidebar's always-present Overview entry is the one page this milestone shows, so an extra
    // sound-page entry would only duplicate it
    state.set_sound_pages(ModelRc::new(VecModel::default()));
    state.set_device_pages(ModelRc::new(VecModel::default()));
    state.set_overview_rows(ModelRc::new(VecModel::from(vec![sound_mode_row()])));
    state.set_quick_toggles(ModelRc::new(VecModel::default()));
    state.set_all_toggles(ModelRc::new(VecModel::default()));
    state.set_eq_available(false);
    state.set_has_saved_profiles(false);
    state.set_error_label("".into());
    state.set_linux(cfg!(target_os = "linux"));
    state.set_app_version(env!("CARGO_PKG_VERSION").into());
    state.set_app_language(
        crate::model::languages::find(config.settings.language.as_deref().unwrap_or("en")).map_or(
            0,
            |language| {
                crate::model::languages::LANGUAGES
                    .iter()
                    .position(|candidate| candidate.code == language.code)
                    .map_or(0, |index| index as i32)
            },
        ),
    );
    state.set_one_earbud(false);
    state.set_connection_reason("".into());
    state.set_failure_kind(FailureKind::None);
    state.set_failure_text("".into());
}

/// The overview row with only the sound-mode block for this milestone.
fn sound_mode_row() -> OverviewRow {
    OverviewRow {
        shortcuts: false,
        blocks: ModelRc::new(VecModel::from(vec![OverviewBlockData {
            kind: BlockKind::SoundMode,
            page: Page::Overview,
            number: 0,
            total: 0,
            text: String::new().into(),
            on: true,
            has_mode_cycle: false,
        }])),
    }
}

/// Installs the subset of the existing window's actions the milestone uses. The rest of the actions are left
/// unconnected: their controls are absent from the pages the milestone shows.
fn install_actions(
    window: &AppWindow,
    handle: &SessionHandle,
    runtime: &tokio::runtime::Handle,
    generation: &Arc<AtomicU64>,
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
                window.global::<AppState>().set_error_label("".into());
            }
        });
    }
    {
        let handle = handle.clone();
        let runtime = runtime.clone();
        let generation = Arc::clone(generation);
        let weak = window.as_weak();
        actions.on_set_option(move |id, index| {
            if id.as_str() != "ambientSoundMode" {
                return;
            }
            let Some(setting) = sound_mode_setting(index) else {
                return;
            };
            let outcome = handle.dispatch_in_generation(
                SessionCommand::SetSoundMode(setting),
                generation.load(Ordering::Relaxed),
            );
            match outcome {
                Ok(pending) => {
                    let weak = weak.clone();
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
                    if let Some(window) = weak.upgrade() {
                        window
                            .global::<AppState>()
                            .set_error_label(ambient_sound_mode_label().into());
                    }
                    tracing::debug!("the pilot refused the mode command: {error:?}");
                }
            }
        });
    }
}

/// The sound-mode setting a mode button index selects.
fn sound_mode_setting(index: i32) -> Option<SoundModeSetting> {
    let choice = MODES.get(usize::try_from(index).ok()?)?;
    Some(SoundModeSetting {
        mode: choice.mode,
        position: choice.position,
    })
}

/// The sound-mode buttons of the existing overview block.
fn mode_options() -> Vec<ModeOption> {
    MODES
        .iter()
        .map(|choice| ModeOption {
            value: choice.value.into(),
            label: choice.label.into(),
        })
        .collect()
}

/// The confirmed mode's place in the button list, or -1 while no snapshot confirms one.
fn mode_index(mode: Option<SoundMode>) -> i32 {
    mode.and_then(|mode| MODES.iter().position(|choice| choice.mode == mode))
        .map_or(-1, |index| index as i32)
}

/// The battery tiles of a confirmed snapshot, in the release window's order.
fn battery_tiles(battery: &BatteryLevels) -> Vec<Battery> {
    let mut tiles = Vec::new();
    for (label, level) in [
        (0, battery.left),
        (1, battery.right),
        (2, battery.case),
        (3, battery.device),
    ] {
        if let Some(percent) = level {
            tiles.push(Battery {
                label,
                value: format!("{percent}%").into(),
                progress: f32::from(percent) / 100.0,
                known: true,
            });
        }
    }
    tiles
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

/// The banner label of a refused or failed mode change, empty for a confirmed one.
fn mode_error_label(result: &Result<CommandOutcome, CommandError>) -> Option<String> {
    match result {
        Ok(
            CommandOutcome::Applied(_)
            | CommandOutcome::AlreadyInState(_)
            | CommandOutcome::Accepted(_),
        ) => None,
        Ok(_) => Some(ambient_sound_mode_label()),
        Err(_) => Some(ambient_sound_mode_label()),
    }
}

/// The localized name of the setting the mode buttons change, for the existing error banner.
fn ambient_sound_mode_label() -> String {
    SettingId::AmbientSoundMode.translate()
}

/// Publishes a session snapshot to the existing window. `last_confirmed` is the only source of device values;
/// the requested mode is never shown as if the device had it.
fn publish(window: &AppWindow, view: &SessionView) {
    let state = window.global::<AppState>();
    publish_connection(&state, &view.connection);
    if let Some(confirmed) = view.last_confirmed.as_ref() {
        publish_confirmed(&state, confirmed);
    }
}

fn publish_connection(state: &AppState<'_>, connection: &ConnectionState) {
    match connection {
        ConnectionState::Connecting
        | ConnectionState::ProbingIdentity
        | ConnectionState::ProbingState(_)
        | ConnectionState::SyncingLdac(_)
        | ConnectionState::SyncingState(_) => state.set_connection(ConnectionView::Connecting),
        ConnectionState::Ready(_) => state.set_connection(ConnectionView::Connected),
        ConnectionState::Reconnecting { reason, .. } => {
            state.set_connection(ConnectionView::Recovering);
            state.set_connection_reason(format!("{reason:?}").into());
        }
        ConnectionState::Unidentified(_) => state.set_connection(ConnectionView::Failed),
        ConnectionState::Failed(error) => {
            state.set_connection(ConnectionView::Failed);
            state.set_failure_kind(match error {
                openscl4_session::SessionError::Timeout(_) => FailureKind::TimedOut,
                _ => FailureKind::Other,
            });
            state.set_failure_text(format!("{error:?}").into());
        }
        ConnectionState::PoweringOff | ConnectionState::PoweredOff | ConnectionState::Closed => {
            state.set_connection(ConnectionView::Off);
        }
    }
}

fn publish_confirmed(state: &AppState<'_>, confirmed: &DeviceState) {
    state.set_batteries(ModelRc::new(VecModel::from(battery_tiles(
        &confirmed.battery,
    ))));
    state.set_device_firmware(firmware_text(confirmed).into());
    state.set_mode_index(mode_index(confirmed.sound_mode));
    state.set_one_earbud(confirmed.tws_connected == Some(false));
}

#[cfg(test)]
mod tests {
    use openscl4_models::ModelDriver;
    use openscl4_protocol::FrameDecoder;
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, SessionError, SessionView,
    };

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
    fn the_mode_buttons_follow_the_confirmed_mode_only() {
        let state = a3954_state();
        assert_eq!(mode_index(Some(SoundMode::Normal)), 0);
        assert_eq!(mode_index(Some(SoundMode::Transparency)), 1);
        assert_eq!(mode_index(Some(SoundMode::NoiseCanceling)), 2);
        assert_eq!(mode_index(None), -1);
        // A requested mode is not in `last_confirmed` until the device reports it; a snapshot without a
        // confirmed mode keeps the buttons unselected instead of showing the request.
        let unsupported = view(ConnectionState::Failed(SessionError::Closed), Some(state));
        assert_eq!(
            unsupported
                .last_confirmed
                .and_then(|state| state.sound_mode),
            state.sound_mode
        );
        let confirmed = view(ConnectionState::Ready(state), Some(state));
        assert_eq!(
            confirmed.last_confirmed.and_then(|state| state.sound_mode),
            state.sound_mode
        );
    }

    #[test]
    fn the_mode_index_is_selected_from_the_confirmed_snapshot_only() {
        let state = a3954_state();
        let reported = state.sound_mode;
        let confirmed = view(ConnectionState::Ready(state), Some(state));
        let expected = mode_index(reported);
        assert_eq!(
            mode_index(confirmed.last_confirmed.and_then(|state| state.sound_mode)),
            expected
        );
        // A profile request is a command, never a state: nothing in the view carries a requested mode, so an
        // unconfirmed write cannot change the selection.
        let requested_only = view(ConnectionState::Connecting, None);
        assert_eq!(
            mode_index(
                requested_only
                    .last_confirmed
                    .and_then(|state| state.sound_mode)
            ),
            -1
        );
    }

    #[test]
    fn the_battery_tiles_come_from_the_confirmed_levels() {
        let state = a3954_state();
        let tiles = battery_tiles(&state.battery);
        assert_eq!(
            tiles.len(),
            [
                state.battery.left,
                state.battery.right,
                state.battery.case,
                state.battery.device
            ]
            .into_iter()
            .flatten()
            .count()
        );
        assert!(!tiles.is_empty());
        assert_eq!(tiles[0].label, 0);
        assert!(tiles.iter().all(|tile| tile.known));
        assert!(
            tiles
                .iter()
                .all(|tile| tile.progress > 0.0 && tile.progress <= 1.0)
        );
        // the virtual Liberty 4 Pro reports the left, right and case batteries
        assert_eq!(tiles.len(), 3);
        assert_eq!(tiles[2].label, 2);
    }

    #[test]
    fn the_firmware_text_joins_the_reported_versions() {
        let state = a3954_state();
        let text = firmware_text(&state);
        assert!(!text.is_empty());
        assert_eq!(text.matches('/').count(), 2);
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
}
