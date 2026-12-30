pub mod peers;

use std::{collections::VecDeque, time::Duration};

use openscl4_models::{
    AmbientSoundModeCycleState, DeviceState, DualConnectionsPeers, ExtendedSoundModeSetting,
    IdentityFirmware, ModelDriver, ModelError,
};
use openscl4_protocol::ChecksumKind;
use openscl4_transport::TransportError;

pub use crate::machine_types::{
    ActiveAux, ActiveProbe, ActiveWrite, AuxExpected, AuxRead, AuxRequest, AuxStage,
    ConnectionState, Effect, Input, PeerAction, PeerActionKind, PeerSync, PeerSyncCompletion,
    PendingEq, QueuedCommand, ReconnectPolicy, Recovery, SessionView, SyncExtras,
    UnidentifiedReason, UnidentifiedState, WriteStage,
};
use crate::{CommandError, CommandId, IoStage, PresetFieldMismatch, SessionError, WriteTarget};

// The moved impl carried these product imports; the tests below still reach the names
// through `use super::*`, so they stay behind `#[cfg(test)]` in this module.
#[cfg(test)]
use crate::{CommandOutcome, QuickPresetValues, SessionCommand};
#[cfg(test)]
use openscl4_models::{
    AutoStopTimerSetting, DUAL_CONNECTIONS_CONNECT_COMMAND, DUAL_CONNECTIONS_FORGET_COMMAND,
    DUAL_CONNECTIONS_PEERS_COMMAND, EqualizerSetting, IDENTITY_COMMAND, LDAC_STATE_COMMAND,
    STATE_COMMAND,
};
#[cfg(test)]
use openscl4_protocol::{Direction, Frame};

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const SEND_TIMEOUT: Duration = Duration::from_secs(2);
pub const REPLY_TIMEOUT: Duration = Duration::from_millis(1500);
/// How long the legacy packet controller waits for a complete multi-page
/// response (`MULTI_RESPONSE_TIMEOUT`).
pub const MULTI_RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);
/// The wait one packet of a multi-page response grants, matching the legacy
/// `MULTI_RESPONSE_PACKET_TIMEOUT`.
pub const MULTI_RESPONSE_PACKET_TIMEOUT: Duration = Duration::from_secs(2);
pub const READ_BACK_INTERVAL: Duration = Duration::from_millis(100);
pub const QUEUE_TIMEOUT: Duration = Duration::from_secs(5);
pub const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
pub const RECOVERY_WINDOW: Duration = Duration::from_secs(30);
pub const RETRY_INTERVAL: Duration = Duration::from_millis(250);
/// How long the session waits for the expected end of the link after the
/// device acknowledged a power-off action.
///
/// The speaker drops its Bluetooth link once it has powered down, so the
/// expected end normally arrives at once. It needs a bound of its own because
/// it is not a reply: a transport that never reports the remote disconnect
/// would otherwise leave [`ConnectionState::PoweringOff`] with no timer at
/// all. Two seconds matches the legacy client's default confirmation window
/// (`DEFAULT_CONFIRMATION_TIMEOUT` in `lib/src/devices/soundcore/common/write.rs`):
/// enough for the teardown to reach the transport, short enough not to stall a
/// caller whose transport lost the device silently.
pub const POWER_OFF_LINK_END_TIMEOUT: Duration = Duration::from_secs(2);
/// The interval a live-equalizer value waits between writes, inside the
/// 50–80 ms window agreed with the Sans-IO session contract.
pub const EQ_WRITE_INTERVAL: Duration = Duration::from_millis(80);
/// The window in which the dedicated LDAC request confirms a flag write. The
/// legacy driver waits up to fifteen seconds for the switch to settle.
pub const TARGETED_CONFIRMATION_TIMEOUT: Duration = Duration::from_secs(15);
/// The window in which a peer connect/disconnect action must show on a fresh
/// peer list. Kept below `QUEUE_TIMEOUT` so commands queued behind the action
/// keep their own deadline while it polls the list.
pub const PEER_ACTION_CONFIRM_TIMEOUT: Duration = Duration::from_secs(4);
/// The wait between two list reads of a peer action the fresh list has not
/// confirmed yet. The device needs a moment to settle the connection before
/// its next list reports the action.
pub const PEER_ACTION_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Publishes the confirmed peer list with its connection flags and identities.
/// The state transition logic has no runtime or transport access.
pub struct SessionMachine {
    pub view: SessionView,
    pub reconnect_policy: ReconnectPolicy,
    /// Connection metadata that selects a public code with shared wire formats.
    pub model_hint: Option<ModelDriver>,
    pub recovery: Option<Recovery>,
    pub reply_deadline: Option<Duration>,
    pub receive_cutoff: u64,
    pub active: Option<ActiveWrite>,
    pub active_aux: Option<ActiveAux>,
    pub active_probe: Option<ActiveProbe>,
    pub pending_eq: Option<PendingEq>,
    pub last_eq_preset: CommandId,
    pub queue: VecDeque<QueuedCommand>,
    /// The framing of the current connection attempt.
    pub checksum_kind: ChecksumKind,
    /// Whether the alternate framing was already probed for this session.
    pub alternate_probe: bool,
    /// The identity failure that made the session retry with the alternate framing.
    pub fallback_reason: Option<SessionError>,
    /// Extra model-specific reads that run before the state is confirmed.
    pub syncing_extras: Option<SyncExtras>,
    /// Firmware read from the current connection's separate identity response.
    pub identity_firmware: Option<IdentityFirmware>,
    /// LDAC flag read from the current connection's separate LDAC response.
    pub ldac: Option<bool>,
    /// Masked peer list of the current confirmed connection, once read.
    ///
    /// The list describes the multipoint session of the confirmed state: it is
    /// dropped when a confirmed state cannot have peers and re-read when a
    /// confirmed toggle starts a new multipoint session.
    pub peer_list: Option<DualConnectionsPeers>,
    /// Peer-list synchronization in progress after a confirmed state.
    pub peer_sync: Option<PeerSync>,
    /// A forget command whose device response is still awaited.
    pub peer_action: Option<PeerAction>,
    /// Wire commands whose empty acknowledgement was left outstanding by a
    /// timed-out write on the current connection.
    ///
    /// An empty acknowledgement carries no request ID, so a matching frame that
    /// arrives after the timeout could belong to an earlier write using the
    /// same command. The A3909 equalizer command (`02 81`) is shared by factory
    /// presets and acknowledgement-only custom curves; the P40i immersive
    /// experience (`12 81`) is also acknowledgement-only. A later
    /// acknowledgement-only write with one of these commands is refused before
    /// its frame. The list is connection-scoped: it is bounded by the distinct
    /// acknowledgement contracts of the current link and cleared when a new
    /// connection generation opens.
    pub ambiguous_ack_commands: Vec<[u8; 2]>,
}

/// Whether the transport reported the end of the link rather than a local fault.
pub fn is_link_end(error: SessionError) -> bool {
    matches!(
        error,
        SessionError::Transport {
            error: TransportError::Disconnected | TransportError::Closed,
            ..
        }
    )
}

pub fn retryable(error: SessionError) -> bool {
    matches!(
        error,
        SessionError::Timeout(_)
            | SessionError::Transport {
                error: TransportError::Disconnected
                    | TransportError::Closed
                    | TransportError::DeviceNotFound
                    | TransportError::Unavailable
                    | TransportError::Busy
                    | TransportError::Io,
                ..
            }
    )
}

/// The typed failure for a write whose read-back did not match the request.
///
/// A preset field failure carries the last confirmed snapshot, so the fields
/// confirmed before it stay observable; a live-equalizer write has no
/// submitter and never reaches this mapping.
pub fn write_failure(write: ActiveWrite, state: DeviceState) -> CommandError {
    // Any remaining fields mean the command came from a quick preset. The
    // mode fields keep the preset stop result even when they were its only
    // enabled field; the equalizer uses it only after an earlier field was
    // already confirmed, so a single curve write reports its own mismatch.
    let preset_write = write.confirmed_preset.is_some() || write.preset.is_some();
    match write.target {
        WriteTarget::SoundMode(requested) | WriteTarget::SoundModeStrength(requested) => {
            let Some(observed) = state.sound_mode_setting() else {
                return CommandError::Model(ModelError::InvalidSoundModeWrite);
            };
            if preset_write {
                CommandError::PresetMismatch {
                    field: PresetFieldMismatch::SoundMode {
                        requested,
                        observed,
                    },
                    confirmed: Box::new(state),
                }
            } else {
                CommandError::ModeMismatch {
                    requested,
                    observed,
                }
            }
        }
        WriteTarget::AirplaneMode(requested) => CommandError::AirplaneModeMismatch {
            requested,
            observed: state.a3954_airplane_mode().and_then(|value| match value {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            }),
        },
        WriteTarget::AmbientMode(requested) => {
            let Some(observed) = state.sound_mode else {
                return CommandError::Model(ModelError::InvalidSoundModeWrite);
            };
            if preset_write {
                CommandError::PresetMismatch {
                    field: PresetFieldMismatch::AmbientMode {
                        requested,
                        observed,
                    },
                    confirmed: Box::new(state),
                }
            } else {
                CommandError::AmbientModeMismatch {
                    requested,
                    observed,
                }
            }
        }
        WriteTarget::AmbientNoiseCancelingMode(requested) => {
            let Some(ambient) = write
                .expected
                .ambient_noise_canceling
                .map(|expected| expected.ambient)
            else {
                return CommandError::Model(ModelError::InvalidNoiseCancelingModeWrite);
            };
            CommandError::AmbientNoiseCancelingMismatch {
                requested,
                observed: state.ambient_noise_canceling_mode(),
                ambient,
                observed_ambient: state.sound_mode,
            }
        }
        WriteTarget::AmbientCustomNoiseCanceling(requested) => {
            CommandError::AmbientCustomNoiseCancelingMismatch {
                requested,
                observed: state.ambient_custom_noise_canceling(),
            }
        }
        WriteTarget::Equalizer(requested) => {
            if write.confirmed_preset.is_some() {
                let field = if state.model.equalizer_is_stereo() {
                    PresetFieldMismatch::StereoEqualizer {
                        requested,
                        observed_left: state.equalizer_left,
                        observed_right: state.equalizer_right,
                    }
                } else {
                    PresetFieldMismatch::Equalizer {
                        requested,
                        observed: state.equalizer,
                    }
                };
                return CommandError::PresetMismatch {
                    field,
                    confirmed: Box::new(state),
                };
            }
            CommandError::EqualizerMismatch {
                requested,
                observed_left: state.equalizer_left,
                observed_right: state.equalizer_right,
            }
        }
        WriteTarget::A3909CustomPreset(_) => CommandError::Model(ModelError::InvalidEqualizerWrite),
        WriteTarget::GamingMode(requested) => CommandError::GamingModeMismatch {
            requested,
            observed: state.gaming_mode,
        },
        WriteTarget::AutoPowerOff(requested) => CommandError::AutoPowerOffMismatch {
            requested,
            observed: state.auto_power_off,
        },
        WriteTarget::CaseFeatures(requested) => CommandError::CaseFeaturesMismatch {
            requested,
            observed: state.case_features,
        },
        WriteTarget::SpatialAudio(requested) => CommandError::SpatialAudioMismatch {
            requested,
            observed: state.spatial_audio,
        },
        WriteTarget::SpatialAudioContent(requested) => CommandError::SpatialAudioContentMismatch {
            requested,
            observed: state.spatial_audio,
        },
        WriteTarget::SpatialAudioTracking(requested) => {
            CommandError::SpatialAudioTrackingMismatch {
                requested,
                observed: state.spatial_audio.and_then(|controls| controls.music_mode),
            }
        }
        WriteTarget::SoundLeakCompensation(requested) => {
            CommandError::SoundLeakCompensationMismatch {
                requested,
                observed: state.sound_leak_compensation,
            }
        }
        WriteTarget::CaseLanguage(requested) => CommandError::CaseLanguageMismatch {
            requested,
            observed: state.case_language,
        },
        WriteTarget::EasyChat(requested) => CommandError::EasyChatMismatch {
            requested,
            observed: state.easy_chat,
        },
        WriteTarget::PressSensitivity(requested) => CommandError::PressSensitivityMismatch {
            requested,
            observed: state.press_sensitivity,
        },
        WriteTarget::Volume(requested) => CommandError::VolumeMismatch {
            requested,
            observed: state.volume,
        },
        WriteTarget::DolbyAudio(requested) => CommandError::FlagMismatch {
            flag: "Dolby Audio",
            requested,
            observed: state.settings.dolby_audio,
        },
        WriteTarget::SideTone(requested) => CommandError::FlagMismatch {
            flag: "side tone",
            requested,
            observed: state.side_tone,
        },
        WriteTarget::VoicePrompt(requested) => {
            if state.model == ModelDriver::A3116 {
                CommandError::VoicePromptMismatch {
                    requested,
                    observed: state.voice_prompt,
                }
            } else {
                CommandError::FlagMismatch {
                    flag: "voice prompt",
                    requested,
                    observed: state.voice_prompt_enabled(),
                }
            }
        }
        WriteTarget::PowerOff => CommandError::PowerOffUnconfirmed,
        WriteTarget::ImmersiveExperience(_) => {
            CommandError::Unconfirmed(SessionError::Timeout(IoStage::Receive))
        }
        WriteTarget::ExtendedSoundMode(requested) => {
            if write.expected.ambient_transparency.is_some() {
                let ExtendedSoundModeSetting::Transparency(requested) = requested else {
                    return CommandError::Model(ModelError::InvalidTransparencyModeWrite);
                };
                CommandError::TransparencyModeMismatch {
                    requested,
                    observed: state.ambient_transparency_mode(),
                }
            } else {
                CommandError::ExtendedSoundModeMismatch {
                    requested,
                    observed: state.extended_sound_modes,
                }
            }
        }
        WriteTarget::AncPersonalized(requested) => CommandError::AncPersonalizedMismatch {
            requested,
            observed: state.anc_personalized_to_ear_canal,
        },
        WriteTarget::ButtonAction {
            button,
            gesture,
            action,
            ..
        } => CommandError::ButtonActionMismatch {
            button,
            gesture,
            requested: action,
            observed: write
                .expected
                .button
                .and_then(|expected| expected.observed_action(state))
                .or_else(|| {
                    write
                        .expected
                        .paired_button
                        .and_then(|expected| expected.observed(state))
                        .flatten()
                })
                .or_else(|| {
                    let tws_connected = state.tws_connected?;
                    state
                        .paired?
                        .buttons?
                        .status(button, gesture)?
                        .action(tws_connected)
                }),
        },
        WriteTarget::CallButtonAction {
            button,
            gesture,
            action,
        } => CommandError::ButtonActionMismatch {
            button,
            gesture,
            requested: action,
            observed: write
                .expected
                .paired_button
                .and_then(|expected| expected.observed(state))
                .flatten(),
        },
        WriteTarget::DualButtonAction { button, action } => CommandError::ButtonMismatch {
            button,
            requested: action,
            observed: state.dual_button_action(button),
        },
        WriteTarget::TouchTone(requested) => CommandError::TouchToneMismatch {
            requested,
            observed: state.touch_tone_enabled(),
        },
        WriteTarget::A3959Submode(requested) => CommandError::SoundModeSettingMismatch {
            requested,
            observed: state.a3959_submode_observed(requested),
        },
        WriteTarget::ManagedSoundMode(requested) => CommandError::ManagedSoundModeMismatch {
            requested,
            observed: state.managed_sound_mode_value(requested.field),
        },
        WriteTarget::FamilyButtonAction { button, action, .. } => {
            CommandError::FamilyButtonMismatch {
                button,
                requested: action,
                // Report the action half the write changed, not the half a reply
                // with another TWS status would select. A disabled entry reports no
                // effective action; a layout that ignores the legacy enabled flag is
                // disabled by its action nibble.
                observed: write.expected.family_button.and_then(|expected| {
                    let status = state.family_buttons?.status(expected.button)?;
                    if state.model.family_button_ignores_enabled_flag() {
                        (status.action(expected.tws_connected) != crate::DISABLED_ACTION)
                            .then_some(status.action(expected.tws_connected))
                    } else if status.is_disabled(expected.tws_connected) {
                        None
                    } else {
                        Some(status.action(expected.tws_connected))
                    }
                }),
            }
        }
        // A reset is only completed through `finish_write` with the recorded
        // acknowledgement, so a mismatching read-back never reaches this branch.
        WriteTarget::ResetButtons => {
            CommandError::Unconfirmed(SessionError::Timeout(IoStage::Receive))
        }
        WriteTarget::ButtonConfiguration(requested) => CommandError::ButtonConfigurationMismatch {
            requested,
            observed: state.settings.button_double_press,
        },
        WriteTarget::AmbientSoundModeCycle(requested) => {
            CommandError::AmbientSoundModeCycleMismatch {
                requested,
                observed: state.ambient_sound_mode_cycle.or(state
                    .settings
                    .ambient_sound_mode_cycle
                    .map(AmbientSoundModeCycleState::Shared)),
            }
        }
        WriteTarget::LimitHighVolume { .. } | WriteTarget::LimitHighVolumeRefreshRate(_) => {
            CommandError::LimitHighVolumeMismatch {
                requested: write.expected.limit_high_volume,
                observed: state.settings.limit_high_volume,
            }
        }
        WriteTarget::WearingDetection(requested) => CommandError::WearingDetectionMismatch {
            requested,
            observed: state.wearing_detection,
        },
        WriteTarget::DualConnections(requested) => CommandError::DualConnectionsMismatch {
            requested,
            observed: state.dual_connections_enabled(),
        },
        WriteTarget::Ldac(requested) => CommandError::LdacMismatch {
            requested,
            observed: state.ldac_enabled(),
        },
        WriteTarget::ButtonsEnabled(requested) => CommandError::ButtonsEnabledMismatch {
            requested,
            observed: state.buttons_enabled(),
        },
        WriteTarget::ColorfulLights(requested) => CommandError::ColorfulLightsMismatch {
            requested,
            observed: write
                .expected
                .colorful_lights
                .and_then(|expected| expected.observed(state)),
        },
        WriteTarget::VolumeBalance(requested) => CommandError::VolumeBalanceMismatch {
            requested,
            observed: write
                .expected
                .volume_balance
                .and_then(|expected| expected.observed(state)),
        },
        WriteTarget::AutoPlayPause(requested) => CommandError::FlagMismatch {
            flag: "auto play/pause",
            requested,
            observed: state.settings.auto_play_pause,
        },
        WriteTarget::BatteryAlert(requested) => CommandError::FlagMismatch {
            flag: "battery notice",
            requested,
            observed: state.settings.battery_alert,
        },
        WriteTarget::LowBatteryPrompt(requested) => CommandError::FlagMismatch {
            flag: "low battery prompt",
            requested,
            observed: state.low_battery_prompt_enabled(),
        },
        WriteTarget::WearingTone(requested) => CommandError::FlagMismatch {
            flag: "wearing tone",
            requested,
            observed: state.settings.wearing_tone,
        },
        WriteTarget::SurroundSound(requested) => CommandError::FlagMismatch {
            flag: "surround sound",
            requested,
            observed: state.reported_surround_sound(),
        },
        WriteTarget::TouchLock(requested) => CommandError::FlagMismatch {
            flag: "touch lock",
            requested,
            observed: state.touch_lock,
        },
        WriteTarget::AmbientSoundPrompt(requested) => CommandError::FlagMismatch {
            flag: "ambient sound prompt",
            requested,
            observed: state.settings.ambient_sound_prompt,
        },
        WriteTarget::D1301(requested) => CommandError::SleepSettingMismatch {
            requested,
            observed: requested.observed(state),
        },
    }
}

/// Keeps the last confirmed values of fields that are outside the bulk state.
pub fn preserve_extra_state(state: &mut DeviceState, connection: ConnectionState) {
    if let ConnectionState::Ready(previous) = connection
        && state.voice_prompt.is_none()
    {
        state.voice_prompt = previous.voice_prompt;
    }
}

/// Reads the one-byte flag body of the dedicated LDAC request.
///
/// Only the documented disabled (`0`) and enabled (`1`) values decode; any
/// other body reports no flag at all. An unknown flag cannot confirm either
/// direction, so the request is retried until its confirmation deadline.
pub fn parse_flag_body(body: &[u8]) -> Option<bool> {
    let [value] = body else {
        return None;
    };
    match value {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use openscl4_models::{
        A3062_LDAC, BUTTON_RESET_COMMAND, EQUALIZER_COMMAND, LDAC_COMMAND, SOUND_MODE_COMMAND,
        SoundMode, SoundModeSetting,
    };
    use openscl4_protocol::encode_frame;

    use super::*;

    const STATE: &[u8] = include_bytes!("../../../data/a3954-state.bin");
    const A3062_STATE: &[u8] = include_bytes!("../../../data/a3062-state.bin");
    const A3062_PEERS: &[u8] = include_bytes!("../../../data/a3062-dual-connections.bin");
    const A3062_NORMAL: &[u8] = include_bytes!("../../../data/a3062-mode-normal.bin");
    const A3062_TRANSPARENCY: &[u8] = include_bytes!("../../../data/a3062-mode-transparency.bin");
    // The a3062-anc/transparency frame from conformance.json.
    const A3062_TRANSPARENCY_WRITE: &[u8] =
        b"\x08\xee\0\0\0\x06\x81\x10\0\x01\x51\x01\x01\0\x05\xe6";
    const A3949_STATE: &[u8] = include_bytes!("../../../data/a3949-state.bin");
    const A3116_STATE: &[u8] = include_bytes!("../../../data/a3116-state.bin");
    /// The published A3028 body from `core/data/a3028-a3029-mode-reference.json`.
    const A3028_STATE: &[u8] = &[
        0x05, 0x00, 0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x30, 0x32, 0x2e, 0x33, 0x30, 0x33,
        0x30, 0x32, 0x38, 0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
    ];

    #[test]
    fn frame_and_timer_from_the_prior_generation_are_ignored_during_sync() {
        let mut machine = SessionMachine::new(ReconnectPolicy::Internal);
        let now = Duration::ZERO;
        let identity = b"04.2904.29A3954DEMO0000000";
        let state = state_without_peers();
        let sent = || Input::RequestSent { receive_cutoff: 0 };

        assert!(matches!(machine.open(now), Effect::Open { .. }));
        let old = machine.view().generation;
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, identity));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));

        let reason = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Disconnected,
        };
        assert!(matches!(
            machine.input(now, Input::Failed(reason)),
            Effect::Release { .. }
        ));
        assert!(matches!(
            machine.input(now, Input::Released),
            Effect::RetryAt(_)
        ));
        let now = RETRY_INTERVAL;
        assert!(matches!(
            machine.input(now, Input::RetryElapsed),
            Effect::Open { .. }
        ));
        let new = machine.view().generation;
        assert!(new > old);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, identity));
        machine.input(now, sent());

        let reconnecting = machine.view();
        assert!(
            machine
                .input_from(old, now, inbound(STATE_COMMAND, &state))
                .is_none()
        );
        assert!(machine.input_from(old, now, Input::TimerElapsed).is_none());
        assert_eq!(machine.view(), reconnecting);
        assert!(
            machine
                .input_from(new, now, inbound(STATE_COMMAND, &state))
                .is_some()
        );
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
    }

    #[test]
    fn keeps_the_deadline_from_send_success_across_unrelated_frames() {
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.set_opened_service(Some(openscl4_models::D1202_SERVICE_ID));
        assert_eq!(machine.model_hint, Some(ModelDriver::D1202));
        let request = machine.input(Duration::ZERO, Input::Opened);
        assert!(
            matches!(request, Effect::Request { command: IDENTITY_COMMAND, body, deadline } if body.is_empty() && deadline == SEND_TIMEOUT)
        );

        let sent = Duration::from_secs(1);
        let expected = sent + REPLY_TIMEOUT;
        let receive = machine.input(sent, Input::RequestSent { receive_cutoff: 0 });
        assert!(matches!(receive, Effect::Receive(Some(deadline)) if deadline == expected));

        let receive = machine.input(sent + Duration::from_millis(500), inbound([0, 0], &[]));
        assert!(matches!(receive, Effect::Receive(Some(deadline)) if deadline == expected));

        let fallback = machine.input(expected, Input::TimerElapsed);
        assert!(matches!(
            fallback,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        machine.input(expected, Input::RequestSent { receive_cutoff: 0 });
        // The alternate framing is probed before the session gives up.
        let fallback = machine.input(expected + REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(fallback, Effect::Release { .. }));
        let now = expected + REPLY_TIMEOUT;
        assert!(matches!(
            machine.input(now, Input::Released),
            Effect::RetryAt(_)
        ));
        let now = now + RETRY_INTERVAL;
        assert!(matches!(
            machine.input(now, Input::RetryElapsed),
            Effect::Open {
                checksum_kind: ChecksumKind::None,
                ..
            }
        ));
        // The previous service is already forgotten before the alternate link opens.
        assert_eq!(machine.model_hint, None);
        let probe = machine.input(now, Input::Opened);
        assert!(matches!(
            probe,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        let stopped = machine.input(now + REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(stopped, Effect::Stop));
        assert_eq!(
            machine.view().connection,
            ConnectionState::Failed(SessionError::Timeout(IoStage::Receive))
        );
    }

    #[test]
    fn ack_requests_read_back_and_never_completes_without_a_matching_mode() {
        let now = Duration::ZERO;
        let model = ModelDriver::A3954;
        let state = state_without_peers();
        let original = model.decode_state(&state).expect("decode baseline fixture");
        assert_eq!(
            original
                .sound_mode_write(SoundModeSetting::NORMAL)
                .expect("measured normal write")
                .bytes(),
            [2, 6, 0, 1],
        );
        let mut current = state.to_vec();
        openscl4_models::SoundModeWrite::decode(&[0, 11, 1, 0])
            .expect("controls changed at the headset")
            .apply_to_state(&mut current)
            .expect("apply changed controls to the state");
        let refreshed = model
            .decode_state(&current)
            .expect("decode refreshed state");
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        machine.input(
            now,
            inbound(IDENTITY_COMMAND, b"04.2904.29A3954DEMO0000000"),
        );
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        machine.input(now, inbound(model.state_command(), &state));

        let id = CommandId(1);
        let requested = SoundModeSetting::NORMAL;
        let refresh = machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::SetSoundMode(requested),
                submitted_at: now,
            }),
        );
        assert!(
            matches!(refresh, Effect::Request { command, body, .. } if command == model.state_command() && body.is_empty())
        );
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        let write = machine.input(now, inbound(model.state_command(), &current));
        assert!(
            matches!(write, Effect::Request { command: SOUND_MODE_COMMAND, body, .. } if body == [2, 6, 1, 0])
        );
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });

        let read_back = machine.input(now, inbound(SOUND_MODE_COMMAND, &[]));
        assert!(
            matches!(read_back, Effect::Request { command, body, .. } if command == model.state_command() && body.is_empty())
        );
        assert_eq!(machine.view().connection, ConnectionState::Ready(refreshed));

        let waiting = machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        assert!(matches!(waiting, Effect::Receive(Some(_))));
        let retry = machine.input(now, inbound(model.state_command(), &current));
        assert!(matches!(retry, Effect::Receive(Some(deadline)) if deadline == READ_BACK_INTERVAL));
        let completed = machine.input(REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(
            completed,
            Effect::Complete(completed_id, Err(CommandError::ModeMismatch {requested: expected, observed}))
                if completed_id == id && expected == requested && Some(observed) == original.sound_mode_setting()
        ));
    }

    #[test]
    fn rereads_until_the_written_mode_appears_without_sending_another_write() {
        let original = state_body(STATE);
        let model = ModelDriver::A3954;
        let requested = SoundModeSetting::NORMAL;
        let id = CommandId(1);
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.active = Some(ActiveWrite {
            stage: WriteStage::ReadBack {
                deadline: None,
                observed: None,
            },
            may_have_written: true,
            ..ActiveWrite::start(
                Some(id),
                model,
                WriteTarget::SoundMode(requested),
                None,
                None,
            )
        });
        machine.input(Duration::ZERO, Input::RequestSent { receive_cutoff: 0 });
        let retry = machine.input(Duration::ZERO, inbound(model.state_command(), &original));
        assert!(matches!(retry, Effect::Receive(Some(deadline)) if deadline == READ_BACK_INTERVAL));

        let request = machine.input(READ_BACK_INTERVAL, Input::TimerElapsed);
        assert!(
            matches!(request, Effect::Request { command, body, deadline }
                if command == model.state_command() && body.is_empty() && deadline == REPLY_TIMEOUT)
        );
        machine.input(READ_BACK_INTERVAL, Input::RequestSent { receive_cutoff: 0 });
        let mut changed = original.to_vec();
        model
            .decode_state(&original)
            .expect("baseline state")
            .sound_mode_write(requested)
            .expect("valid write")
            .apply_to_state(&mut changed)
            .expect("write has appeared");
        let completed = machine.input(READ_BACK_INTERVAL, inbound(model.state_command(), &changed));
        assert!(matches!(
            completed,
            Effect::Complete(completed_id, Ok(CommandOutcome::Applied(state)))
                if completed_id == id && state.sound_mode_setting() == Some(requested)
        ));
    }

    /// The A3954 fixture with multipoint disabled, so a confirmed state does
    /// not start the legacy peer-list read. Tests that do not exercise the peer
    /// list use it.
    fn state_without_peers() -> Vec<u8> {
        let mut body = state_body(STATE).to_vec();
        body[openscl4_models::A3954_DUAL_CONNECTIONS] = 0;
        body
    }

    /// The captured A3062 peer page, as the session receives it after a state
    /// that enables multipoint.
    fn a3062_peers_body() -> bytes::Bytes {
        let mut decoder = openscl4_protocol::FrameDecoder::default();
        decoder.push(A3062_PEERS);
        let frame = decoder
            .next_frame()
            .expect("valid A3062 peer frame")
            .expect("complete A3062 peer frame");
        assert_eq!(frame.command, DUAL_CONNECTIONS_PEERS_COMMAND);
        frame.body
    }

    fn state_body(fixture: &[u8]) -> bytes::Bytes {
        let mut decoder = openscl4_protocol::FrameDecoder::default();
        decoder.push(fixture);
        let frame = decoder
            .next_frame()
            .expect("valid state frame")
            .expect("complete state frame");
        assert_eq!(frame.command, STATE_COMMAND);
        assert_eq!(frame.direction, Direction::Inbound);
        frame.body
    }

    /// The A3116 state body from the checksum-less pilot fixture.
    fn a3116_state_body() -> Vec<u8> {
        let mut decoder = openscl4_protocol::FrameDecoder::new(ChecksumKind::None);
        decoder.push(A3116_STATE);
        let frame = decoder
            .next_frame()
            .expect("valid A3116 state frame")
            .expect("complete A3116 state frame");
        assert_eq!(frame.command, STATE_COMMAND);
        frame.body.to_vec()
    }

    #[test]
    fn a3062_write_preserves_fresh_controls_and_waits_for_observed_mode() {
        let now = Duration::ZERO;
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        // The measured state enables multipoint, so the peer list is read
        // before the connection is confirmed.
        machine.input(now, sent());
        machine.input(
            now,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );

        let id = CommandId(1);
        let refresh = machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::SetAmbientSoundMode(SoundMode::Transparency),
                submitted_at: now,
            }),
        );
        assert!(
            matches!(refresh, Effect::Request { command: STATE_COMMAND, body, .. } if body.is_empty())
        );
        machine.input(now, sent());

        // The two captures of normal mode have different ANC and transparency controls.
        let normal = state_body(A3062_NORMAL);
        let Effect::Request { command, body, .. } =
            machine.input(now, inbound(STATE_COMMAND, &normal))
        else {
            panic!("expected a transparency write after refreshing the state");
        };
        let wire = encode_frame(Direction::Outbound, command, &body).expect("encode mode write");
        assert_eq!(wire.as_ref(), A3062_TRANSPARENCY_WRITE);
        machine.input(now, sent());

        let read_back = machine.input(now, inbound(SOUND_MODE_COMMAND, &[]));
        assert!(
            matches!(read_back, Effect::Request { command: STATE_COMMAND, body, .. } if body.is_empty())
        );
        machine.input(now, sent());
        let waiting = machine.input(now, inbound(STATE_COMMAND, &normal));
        assert!(matches!(waiting, Effect::Receive(Some(at)) if at == READ_BACK_INTERVAL));

        let retry = machine.input(READ_BACK_INTERVAL, Input::TimerElapsed);
        assert!(
            matches!(retry, Effect::Request { command: STATE_COMMAND, body, .. } if body.is_empty())
        );
        machine.input(READ_BACK_INTERVAL, sent());
        let completed = machine.input(
            READ_BACK_INTERVAL,
            inbound(STATE_COMMAND, &state_body(A3062_TRANSPARENCY)),
        );
        assert!(matches!(
            completed,
            Effect::Complete(completed_id, Ok(CommandOutcome::Applied(state)))
                if completed_id == id && state.sound_mode == Some(SoundMode::Transparency)
        ));
    }

    #[test]
    fn a3062_state_probe_rejects_positioned_writes_without_another_request() {
        let mut decoder = openscl4_protocol::FrameDecoder::default();
        decoder.push(A3062_STATE);
        let frame = decoder
            .next_frame()
            .expect("valid state frame")
            .expect("complete state frame");
        let now = Duration::ZERO;
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        let probe = machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        assert!(matches!(
            probe,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        machine.input(now, Input::RequestSent { receive_cutoff: 1 });
        machine.input(
            now,
            Input::Frame {
                frame,
                first_read: 2,
            },
        );
        // The state enables multipoint; the peer read follows it.
        machine.input(now, Input::RequestSent { receive_cutoff: 2 });
        machine.input(
            now,
            inbound_at(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body(), 3),
        );

        let ConnectionState::Ready(snapshot) = machine.view().connection else {
            panic!("expected confirmed A3062 state");
        };
        assert_eq!(snapshot.model, ModelDriver::A3062);
        assert_eq!(snapshot.sound_mode_setting(), None);
        let id = CommandId(1);
        let rejected = machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::SetSoundMode(SoundModeSetting::NOISE_CANCELING),
                submitted_at: now,
            }),
        );
        assert!(matches!(
            rejected,
            Effect::Complete(completed, Err(CommandError::RejectedBeforeWrite(ModelError::InvalidSoundModeWrite)))
                if completed == id
        ));
        assert_eq!(machine.view().connection, ConnectionState::Ready(snapshot));
    }

    /// The captured A3062 peer list split into its two records: the page
    /// container is rebuilt around each record of the measured capture.
    fn a3062_peer_pages() -> (bytes::Bytes, bytes::Bytes) {
        let body = a3062_peers_body();
        assert_eq!(body.len(), 82);
        let mut first = vec![2, 1];
        first.extend_from_slice(&body[2..42]);
        let mut second = vec![2, 2];
        second.extend_from_slice(&body[42..82]);
        (first.into(), second.into())
    }

    /// A machine that answered the measured A3062 identity and state with
    /// multipoint enabled and is now waiting for the peer list pages.
    fn machine_awaiting_a3062_peers() -> SessionMachine {
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        start_a3062_peer_read(&mut machine, Duration::ZERO);
        machine
    }

    fn start_a3062_peer_read(machine: &mut SessionMachine, now: Duration) {
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        machine.input(now, sent());
    }

    /// The published connection flags of the captured A3062 peers.
    fn captured_a3062_flags() -> [bool; 2] {
        [true, false]
    }

    /// The published connection flags of a view's peer list.
    fn published_flags(view: &SessionView) -> Option<Vec<bool>> {
        view.peers
            .as_ref()
            .map(|peers| peers.iter().map(|peer| peer.connected).collect())
    }

    #[test]
    fn a3062_peer_list_is_confirmed_only_after_every_page_in_any_order() {
        let (first, second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();

        let waiting = machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &second),
        );
        assert!(
            matches!(waiting, Effect::Receive(Some(_))),
            "the last page must not confirm a list without the first page"
        );
        assert!(
            !matches!(machine.view().connection, ConnectionState::Ready(_)),
            "the connection is not confirmed before the complete list"
        );
        assert_eq!(machine.view().peers, None);

        machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &first),
        );
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(
            published_flags(&machine.view()).as_deref(),
            Some(&captured_a3062_flags()[..])
        );
        let debug = format!("{:?}", machine.view().peers);
        assert_eq!(
            debug,
            "Some([DualConnectionsPeer { id: <redacted-peer-id>, connected: true }, DualConnectionsPeer { id: <redacted-peer-id>, connected: false }])"
        );
        assert!(!debug.contains("Desktop"));
        assert!(!debug.contains("Phone model"));
        // The opaque identities are distinct, so a command can address one
        // captured peer and never the other.
        let peers = machine.view().peers.expect("the confirmed list");
        assert_ne!(peers[0].id, peers[1].id);
    }

    #[test]
    fn a3062_peer_page_duplicate_does_not_extend_the_read_deadline() {
        let (first, _second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();
        let waiting = machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &first),
        );
        let Effect::Receive(Some(first_deadline)) = waiting else {
            panic!("the first page must wait for the remaining page");
        };

        assert_eq!(first_deadline, 2 * MULTI_RESPONSE_PACKET_TIMEOUT);
        for ignored in [
            first.as_ref(), // repeated page
            &[2, 0],        // zero index
            &[2, 3],        // out of range
            &[2, 2, 0x28],  // truncated record
            &[3, 2],        // conflicting total
        ] {
            let waiting = machine.input(
                Duration::from_millis(500),
                inbound(DUAL_CONNECTIONS_PEERS_COMMAND, ignored),
            );
            assert!(matches!(waiting, Effect::Receive(Some(at)) if at == first_deadline));
            assert_eq!(machine.view().peers, None);
        }
        // The startup read is part of the synchronization: an unreadable list
        // leaves the connection confirmed without peers instead of blocking it.
        let stopped = machine.input(first_deadline, Input::TimerElapsed);
        assert!(!matches!(stopped, Effect::Stop));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(machine.view().peers, None);
    }

    #[test]
    fn an_incomplete_peer_list_times_out_at_the_shared_deadline() {
        let mut machine = machine_awaiting_a3062_peers();
        // Even fresh pages arriving just before each packet deadline cannot
        // extend the total read window. The fourth page never arrives.
        for (elapsed, index, deadline) in [(1, 2, 4), (3, 1, 5), (4, 3, 5)] {
            let waiting = machine.input(
                Duration::from_secs(elapsed),
                inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &[4, index]),
            );
            assert!(
                matches!(waiting, Effect::Receive(Some(at)) if at == Duration::from_secs(deadline))
            );
            assert_eq!(machine.view().peers, None);
        }
        let stopped = machine.input(MULTI_RESPONSE_TIMEOUT, Input::TimerElapsed);
        assert!(!matches!(stopped, Effect::Stop));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(machine.view().peers, None);
    }

    #[test]
    fn a_peer_page_with_a_different_page_count_does_not_complete_the_list() {
        let (first, second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();
        machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &first),
        );

        // The second response advertises a different number of pages than the
        // first one, so it cannot complete the captured two-page list.
        let mut inconsistent = second.to_vec();
        inconsistent[0] = 3;
        inconsistent[1] = 3;
        let waiting = machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &inconsistent),
        );
        assert!(
            matches!(waiting, Effect::Receive(Some(_))),
            "a page count mismatch must not confirm the list"
        );
        assert!(!matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));

        // The consistent page still completes the list.
        machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &second),
        );
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(
            published_flags(&machine.view()).as_deref(),
            Some(&captured_a3062_flags()[..])
        );
    }

    #[test]
    fn an_invalid_peer_page_index_neither_completes_nor_blocks_the_list() {
        let (first, second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();

        let mut invalid = first.to_vec();
        invalid[1] = 3;
        let ignored = machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &invalid),
        );
        assert!(matches!(ignored, Effect::Receive(Some(_))));

        machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &first),
        );
        machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &second),
        );
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(
            published_flags(&machine.view()).as_deref(),
            Some(&captured_a3062_flags()[..])
        );
    }

    #[test]
    fn a3949_state_probe_enables_reading_and_rejects_sound_mode_writes() {
        let now = Duration::ZERO;
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3949_STATE)));

        let ConnectionState::Ready(state) = machine.view().connection else {
            panic!("expected confirmed A3949 state");
        };
        assert_eq!(state.model, ModelDriver::A3949);
        assert_eq!(state.sound_mode, None);

        for (id, command) in [
            (
                CommandId(1),
                SessionCommand::SetSoundMode(SoundModeSetting::NORMAL),
            ),
            (
                CommandId(2),
                SessionCommand::SetAmbientSoundMode(SoundMode::Normal),
            ),
        ] {
            let effect = machine.input(
                now,
                Input::Command(QueuedCommand {
                    id,
                    command,
                    submitted_at: now,
                }),
            );
            assert!(matches!(
                effect,
                Effect::Complete(completed, Err(CommandError::RejectedBeforeWrite(ModelError::InvalidSoundModeWrite)))
                    if completed == id
            ));
        }
        assert_eq!(machine.view().connection, ConnectionState::Ready(state));
    }

    #[test]
    fn reset_buttons_needs_the_device_acknowledgement_to_be_accepted() {
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let id = CommandId(1);
        let reset = SessionCommand::ResetButtons;

        // The acknowledgement deadline expires.
        let mut machine = ready_a3949();
        let refresh = machine.input(
            Duration::ZERO,
            Input::Command(QueuedCommand {
                id,
                command: reset,
                submitted_at: Duration::ZERO,
            }),
        );
        assert!(
            matches!(refresh, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(Duration::ZERO, sent());
        let write = machine.input(
            Duration::ZERO,
            inbound(STATE_COMMAND, &state_body(A3949_STATE)),
        );
        assert!(
            matches!(write, Effect::Request { command, body, .. } if command == BUTTON_RESET_COMMAND && body.is_empty())
        );
        machine.input(Duration::ZERO, sent());
        // A reset without a readable value is decided only by the matching
        // acknowledgement: a missed one completes as unconfirmed without a
        // fallback read-back.
        let unconfirmed = machine.input(REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(
            unconfirmed,
            Effect::Complete(completed, Err(CommandError::Unconfirmed(SessionError::Timeout(IoStage::Receive))))
                if completed == id
        ));

        // A matching acknowledgement confirms the action and the following
        // state read publishes the fresh snapshot.
        let mut machine = ready_a3949();
        let refresh = machine.input(
            Duration::ZERO,
            Input::Command(QueuedCommand {
                id,
                command: reset,
                submitted_at: Duration::ZERO,
            }),
        );
        assert!(
            matches!(refresh, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(Duration::ZERO, sent());
        let write = machine.input(
            Duration::ZERO,
            inbound(STATE_COMMAND, &state_body(A3949_STATE)),
        );
        assert!(
            matches!(write, Effect::Request { command, body, .. } if command == BUTTON_RESET_COMMAND && body.is_empty())
        );
        machine.input(Duration::ZERO, sent());
        let read_back = machine.input(Duration::ZERO, inbound(BUTTON_RESET_COMMAND, &[]));
        assert!(
            matches!(read_back, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(Duration::ZERO, sent());
        let accepted = machine.input(
            Duration::ZERO,
            inbound(STATE_COMMAND, &state_body(A3949_STATE)),
        );
        assert!(matches!(
            accepted,
            Effect::Complete(completed, Ok(CommandOutcome::Accepted(state)))
                if completed == id && state.model == ModelDriver::A3949
        ));
    }

    fn ready_a3949() -> SessionMachine {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3949_STATE)));
        machine
    }

    #[test]
    fn a3028_malformed_sound_mode_read_back_keeps_the_confirmed_state_and_deadline() {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, A3028_STATE));
        let confirmed = machine.view().connection;
        assert!(matches!(confirmed, ConnectionState::Ready(_)));

        let id = CommandId(1);
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::SetAmbientSoundMode(SoundMode::NoiseCanceling),
                submitted_at: now,
            }),
        );
        machine.input(now, sent());
        let read_current_deadline = now + REPLY_TIMEOUT;

        let mut malformed_anc = A3028_STATE.to_vec();
        malformed_anc[36] = 0xff;
        let unusable_current = machine.input(
            now + Duration::from_millis(500),
            inbound(STATE_COMMAND, &malformed_anc),
        );
        assert!(
            matches!(unusable_current, Effect::Receive(Some(at)) if at == read_current_deadline)
        );
        assert_eq!(machine.view().connection, confirmed);

        let write = machine.input(
            now + Duration::from_millis(600),
            inbound(STATE_COMMAND, A3028_STATE),
        );
        assert!(matches!(
            write,
            Effect::Request { command: SOUND_MODE_COMMAND, ref body, .. }
                if body.as_slice() == [0x00, 0x00, 0x01, 0x00]
        ));
        machine.input(now + Duration::from_millis(600), sent());

        let ack = machine.input(
            now + Duration::from_millis(700),
            inbound(SOUND_MODE_COMMAND, &[]),
        );
        assert!(matches!(
            ack,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        machine.input(now + Duration::from_millis(700), sent());
        let read_back_deadline = now + Duration::from_millis(700) + REPLY_TIMEOUT;

        let mut malformed_transparency = A3028_STATE.to_vec();
        malformed_transparency[37] = 0x02;
        let unusable_read_back = machine.input(
            now + Duration::from_millis(800),
            inbound(STATE_COMMAND, &malformed_transparency),
        );
        assert!(matches!(
            unusable_read_back,
            Effect::Receive(Some(at)) if at == read_back_deadline
        ));
        assert_eq!(machine.view().connection, confirmed);

        let mut anc = A3028_STATE.to_vec();
        anc[35] = 0x00;
        let completed = machine.input(
            now + Duration::from_millis(900),
            inbound(STATE_COMMAND, &anc),
        );
        assert!(matches!(
            completed,
            Effect::Complete(completed, Ok(CommandOutcome::Applied(state)))
                if completed == id && state.sound_mode == Some(SoundMode::NoiseCanceling)
        ));
    }

    #[test]
    fn a_cancelled_send_marks_only_the_attempted_write_as_unconfirmed() {
        let attempted = CommandId(1);
        let queued = CommandId(2);
        for send_started in [false, true] {
            let mut machine = SessionMachine::new(ReconnectPolicy::External);
            machine.active = Some(ActiveWrite {
                stage: WriteStage::Ack,
                ..ActiveWrite::start(
                    Some(attempted),
                    ModelDriver::A3954,
                    WriteTarget::SoundMode(SoundModeSetting::NORMAL),
                    None,
                    None,
                )
            });
            let effect = machine.input(
                Duration::ZERO,
                Input::RequestFailed {
                    error: SessionError::Closed,
                    send_started,
                },
            );

            assert!(matches!(effect, Effect::Stop));
            let expected = if send_started {
                CommandError::Unconfirmed(SessionError::Closed)
            } else {
                CommandError::Session(SessionError::Closed)
            };
            assert_eq!(machine.terminal_command_error(attempted), expected);
            assert_eq!(
                machine.terminal_command_error(queued),
                CommandError::Session(SessionError::Closed)
            );
        }
    }

    #[test]
    fn closing_reports_only_the_forget_that_reached_the_transport_as_unconfirmed() {
        let id = CommandId(1);
        for sent in [false, true] {
            let mut machine = SessionMachine::new(ReconnectPolicy::External);
            machine.peer_action = Some(synthetic_forget(id, sent));
            let effect = machine.input(Duration::ZERO, Input::Close);
            assert!(matches!(effect, Effect::Stop));
            let expected = if sent {
                CommandError::Unconfirmed(SessionError::Closed)
            } else {
                CommandError::Session(SessionError::Closed)
            };
            assert_eq!(machine.terminal_command_error(id), expected);
        }
    }

    #[test]
    fn a_terminal_transport_failure_keeps_only_the_sent_forget_unconfirmed() {
        let id = CommandId(1);
        let failure = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Io,
        };
        for sent in [false, true] {
            let mut machine = SessionMachine::new(ReconnectPolicy::External);
            machine.peer_action = Some(synthetic_forget(id, sent));
            let effect = machine.input(Duration::ZERO, Input::Failed(failure));
            assert!(matches!(effect, Effect::Stop));
            assert_eq!(machine.view().connection, ConnectionState::Failed(failure));
            // The removal may have applied when the frame reached the
            // transport, so the terminal failure must keep that uncertainty
            // instead of replacing it with the session error. A forget that
            // never left the session is an ordinary error.
            let expected = if sent {
                CommandError::Unconfirmed(failure)
            } else {
                CommandError::Session(failure)
            };
            assert_eq!(machine.terminal_command_error(id), expected);
        }
    }

    #[test]
    fn a_disconnected_terminal_failure_keeps_peer_and_aux_on_the_original_contract() {
        let failure = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Disconnected,
        };
        let id = CommandId(1);
        for sent in [false, true] {
            let mut machine = SessionMachine::new(ReconnectPolicy::External);
            machine.peer_action = Some(synthetic_forget(id, sent));
            assert!(matches!(
                machine.input(Duration::ZERO, Input::Failed(failure)),
                Effect::Stop
            ));
            assert_eq!(
                machine.terminal_command_error(id),
                CommandError::Disconnected,
                "a peer action keeps the original Disconnected outcome whether or not its frame was handed to the transport"
            );
        }
        for stage in [AuxStage::ReadCurrent, AuxStage::Ack] {
            let mut machine = SessionMachine::new(ReconnectPolicy::External);
            machine.active_aux = Some(ActiveAux {
                id,
                request: AuxRequest::SetTimer(AutoStopTimerSetting {
                    enabled: true,
                    duration_minutes: 30,
                }),
                stage: stage.clone(),
                expected: None,
            });
            assert!(matches!(
                machine.input(Duration::ZERO, Input::Failed(failure)),
                Effect::Stop
            ));
            assert_eq!(
                machine.terminal_command_error(id),
                CommandError::Disconnected,
                "an auxiliary operation keeps the original Disconnected outcome at {stage:?}"
            );
        }
    }

    #[test]
    fn internal_recovery_clears_peer_and_aux_without_overriding_their_disconnected_contract() {
        let mut machine = ready_a3062(ReconnectPolicy::Internal);
        let peer_id = CommandId(1);
        let aux_id = CommandId(2);
        machine.peer_action = Some(synthetic_forget(peer_id, true));
        machine.active_aux = Some(ActiveAux {
            id: aux_id,
            request: AuxRequest::SetTimer(AutoStopTimerSetting {
                enabled: true,
                duration_minutes: 30,
            }),
            stage: AuxStage::Ack,
            expected: None,
        });
        let failure = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Disconnected,
        };
        let Effect::Release {
            interrupted_commands,
            ..
        } = machine.input(Duration::ZERO, Input::Failed(failure))
        else {
            panic!("a retryable disconnect under internal recovery releases the link");
        };
        assert!(
            interrupted_commands.is_empty(),
            "peer and auxiliary operations keep the original Disconnected completion after internal recovery: {interrupted_commands:?}"
        );
        assert!(machine.peer_action.is_none());
        assert!(machine.active_aux.is_none());
    }

    #[test]
    fn a_terminal_transport_failure_keeps_the_forget_verification_unconfirmed() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let id = CommandId(1);
        let peer = machine.view().peers.as_ref().expect("confirmed peer list")[1].id;
        let request = machine.input(
            Duration::ZERO,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::ForgetPeer { id: peer },
                submitted_at: Duration::ZERO,
            }),
        );
        assert!(matches!(
            request,
            Effect::Request { command, .. } if command == DUAL_CONNECTIONS_FORGET_COMMAND
        ));
        machine.input(Duration::ZERO, Input::RequestSent { receive_cutoff: 0 });
        // The acknowledgement starts the list read that confirms the removal.
        let read = machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_FORGET_COMMAND, &[]),
        );
        assert!(matches!(
            read,
            Effect::Request { command, .. } if command == DUAL_CONNECTIONS_PEERS_COMMAND
        ));
        machine.input(Duration::ZERO, Input::RequestSent { receive_cutoff: 0 });

        // The removal may have applied and the confirming read never finished,
        // so the terminal failure has to keep the verification's uncertainty.
        let failure = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Io,
        };
        assert!(matches!(
            machine.input(Duration::ZERO, Input::Failed(failure)),
            Effect::Stop
        ));
        assert_eq!(
            machine.terminal_command_error(id),
            CommandError::Unconfirmed(failure)
        );
    }

    fn ready_a3062(reconnect_policy: ReconnectPolicy) -> SessionMachine {
        let mut machine = SessionMachine::new(reconnect_policy);
        let now = Duration::ZERO;
        start_a3062_peer_read(&mut machine, now);
        machine.input(
            now,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );
        machine
    }

    #[test]
    fn a_late_peer_list_from_an_old_link_cannot_complete_a_new_refresh() {
        let mut machine = ready_a3062(ReconnectPolicy::Internal);
        let old = machine.view().generation;
        let now = Duration::ZERO;
        let refresh = |id, now| {
            Input::Command(QueuedCommand {
                id: CommandId(id),
                command: SessionCommand::RefreshPeers,
                submitted_at: now,
            })
        };
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        machine.input(now, refresh(1, now));
        machine.input(now, sent());
        let lost = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Disconnected,
        };
        assert!(matches!(
            machine.input(now, Input::Failed(lost)),
            Effect::Release { .. }
        ));
        machine.input(now, Input::Released);
        let now = RETRY_INTERVAL;
        assert!(matches!(
            machine.input(now, Input::RetryElapsed),
            Effect::Open { .. }
        ));
        start_a3062_peer_read(&mut machine, now);
        machine.input(
            now,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );

        let read = machine.input(now, refresh(2, now));
        assert!(
            matches!(read, Effect::Request { command, .. } if command == DUAL_CONNECTIONS_PEERS_COMMAND)
        );
        machine.input(now, sent());
        let before = machine.view();
        assert!(before.generation > old);
        let empty = || inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &[1, 1]);
        assert!(machine.input_from(old, now, empty()).is_none());
        assert_eq!(machine.view(), before);
        let result = machine.input_from(before.generation, now, empty());
        assert!(matches!(
            result,
            Some(Effect::Complete(
                CommandId(2),
                Ok(CommandOutcome::Applied(_))
            ))
        ));
        assert_eq!(published_flags(&machine.view()), Some(vec![]));
    }

    #[test]
    fn a_peer_action_never_reissues_an_unfinished_read() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let peer = machine.view().peers.expect("captured peer list")[1].id;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let now = Duration::ZERO;
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id: CommandId(1),
                command: SessionCommand::ConnectPeer { id: peer },
                submitted_at: now,
            }),
        );
        let pre_read = machine.input(now, sent());
        assert!(matches!(
            pre_read,
            Effect::Receive(Some(deadline)) if deadline == PEER_ACTION_CONFIRM_TIMEOUT
        ));
        machine.input(
            now,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );
        machine.input(now, sent());
        let confirmation = machine.input(now, sent());
        assert!(matches!(
            confirmation,
            Effect::Receive(Some(deadline)) if deadline == PEER_ACTION_CONFIRM_TIMEOUT
        ));
    }

    #[test]
    fn closing_during_peer_pre_read_reports_a_session_error() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let id = CommandId(1);
        let peer = machine.view().peers.expect("captured peer list")[1].id;
        let now = Duration::ZERO;
        let read = machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::ConnectPeer { id: peer },
                submitted_at: now,
            }),
        );
        assert!(matches!(
            read,
            Effect::Request {
                command: DUAL_CONNECTIONS_PEERS_COMMAND,
                ..
            }
        ));
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        machine.input(now, Input::Close);
        assert_eq!(
            machine.terminal_command_error(id),
            CommandError::Session(SessionError::Closed)
        );
    }

    #[test]
    fn the_first_confirmation_send_uses_the_remaining_overall_deadline() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let peer = machine.view().peers.expect("captured peer list")[1].id;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let now = Duration::ZERO;
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id: CommandId(1),
                command: SessionCommand::ConnectPeer { id: peer },
                submitted_at: now,
            }),
        );
        machine.input(now, sent());
        let write = machine.input(
            now,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );
        assert!(matches!(
            write,
            Effect::Request {
                command: DUAL_CONNECTIONS_CONNECT_COMMAND,
                ..
            }
        ));
        let verify = machine.input(Duration::from_millis(3900), sent());
        assert!(matches!(
            verify,
            Effect::Request { command: DUAL_CONNECTIONS_PEERS_COMMAND, deadline, .. }
                if deadline == PEER_ACTION_CONFIRM_TIMEOUT
        ));
    }

    #[test]
    fn a_peer_action_send_uses_the_remaining_overall_deadline() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let peer = machine.view().peers.expect("captured peer list")[1].id;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let now = Duration::ZERO;
        let read = machine.input(
            now,
            Input::Command(QueuedCommand {
                id: CommandId(1),
                command: SessionCommand::ConnectPeer { id: peer },
                submitted_at: now,
            }),
        );
        // The outstanding pre-read completes late, leaving less than the
        // standalone two-second send timeout in the action's budget.
        assert!(matches!(
            read,
            Effect::Request {
                command: DUAL_CONNECTIONS_PEERS_COMMAND,
                ..
            }
        ));
        machine.input(now, sent());
        let now = Duration::from_millis(2100);
        let connect = machine.input(
            now,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );
        assert!(matches!(
            connect,
            Effect::Request {
                command: DUAL_CONNECTIONS_CONNECT_COMMAND,
                deadline,
                ..
            } if deadline == PEER_ACTION_CONFIRM_TIMEOUT
        ));
    }

    fn synthetic_forget(id: CommandId, sent: bool) -> PeerAction {
        let page = openscl4_models::decode_dual_connections_page(&[
            1, 1, 0x28, 1, 0x02, 0x00, 0x00, 0x00, 0x00, 0x09,
        ])
        .expect("a synthetic page");
        let list = DualConnectionsPeers::from_pages(vec![page]);
        let peer = list.peer_id(0).expect("one synthetic peer");
        let (removal, _) = peers::PeerRemoval::prepare(&list, peer).expect("remembered peer");
        PeerAction {
            id,
            kind: PeerActionKind::Forget(removal),
            sent,
            deadline: PEER_ACTION_CONFIRM_TIMEOUT,
        }
    }

    fn a3062_state_with_ldac(enabled: bool) -> Vec<u8> {
        let mut body = state_body(A3062_STATE).to_vec();
        body[A3062_LDAC] = u8::from(enabled);
        body
    }

    /// Drives an accepted LDAC write to the dedicated `01 7F` confirmation and
    /// leaves the machine waiting for the state snapshot after it.
    fn ldac_write_awaiting_snapshot(machine: &mut SessionMachine, requested: bool) -> CommandId {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let id = CommandId(1);
        let refresh = machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::SetLdac(requested),
                submitted_at: now,
            }),
        );
        assert!(
            matches!(refresh, Effect::Request { command: STATE_COMMAND, body, .. } if body.is_empty())
        );
        machine.input(now, sent());
        let write = machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        assert!(
            matches!(write, Effect::Request { command: LDAC_COMMAND, ref body, .. }
                if body.as_slice() == [u8::from(requested)]),
            "the LDAC write body must carry the requested flag"
        );
        machine.input(now, sent());
        // Sending the LDAC write immediately requests the dedicated flag read;
        // sending that request arms its reply deadline.
        machine.input(now, sent());
        let targeted = machine.input(now, inbound(LDAC_STATE_COMMAND, &[u8::from(requested)]));
        assert!(
            matches!(targeted, Effect::Request { command: STATE_COMMAND, body, .. } if body.is_empty()),
            "a matching dedicated flag request must be followed by a snapshot read"
        );
        machine.input(now, sent());
        id
    }

    #[test]
    fn a3062_ldac_snapshot_must_agree_with_the_confirmed_flag() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        // The captured state reports LDAC disabled and the request enables it,
        // but the first snapshot contradicts the `01 7F` confirmation.
        let id = ldac_write_awaiting_snapshot(&mut machine, true);
        let waiting = machine.input(
            Duration::ZERO,
            inbound(STATE_COMMAND, &a3062_state_with_ldac(false)),
        );
        assert!(
            matches!(waiting, Effect::Receive(Some(at)) if at == READ_BACK_INTERVAL),
            "a contradicting snapshot must not complete the LDAC write"
        );

        let retry = machine.input(READ_BACK_INTERVAL, Input::TimerElapsed);
        assert!(
            matches!(retry, Effect::Request { command: STATE_COMMAND, body, .. } if body.is_empty())
        );
        machine.input(READ_BACK_INTERVAL, Input::RequestSent { receive_cutoff: 0 });
        let completed = machine.input(
            READ_BACK_INTERVAL,
            inbound(STATE_COMMAND, &a3062_state_with_ldac(true)),
        );
        assert!(matches!(
            completed,
            Effect::Complete(completed, Ok(CommandOutcome::Applied(state)))
                if completed == id && state.settings.ldac == Some(true)
        ));
    }

    #[test]
    fn a3062_ldac_snapshot_that_never_agrees_is_unconfirmed() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let id = ldac_write_awaiting_snapshot(&mut machine, true);
        let waiting = machine.input(
            Duration::ZERO,
            inbound(STATE_COMMAND, &a3062_state_with_ldac(false)),
        );
        assert!(matches!(waiting, Effect::Receive(Some(at)) if at == READ_BACK_INTERVAL));

        let contradictory = a3062_state_with_ldac(false);
        let mut now = READ_BACK_INTERVAL;
        loop {
            match machine.input(now, Input::TimerElapsed) {
                Effect::Request {
                    command: STATE_COMMAND,
                    body,
                    ..
                } if body.is_empty() => {
                    machine.input(now, Input::RequestSent { receive_cutoff: 0 });
                    match machine.input(now, inbound(STATE_COMMAND, &contradictory)) {
                        Effect::Receive(Some(at)) => now = at,
                        _ => panic!("unexpected effect after a snapshot"),
                    }
                }
                Effect::Receive(Some(at)) => now = at,
                Effect::Complete(completed, Err(error)) => {
                    assert_eq!(completed, id);
                    assert_eq!(
                        error,
                        CommandError::Unconfirmed(SessionError::Timeout(IoStage::Receive))
                    );
                    break;
                }
                _ => panic!("unexpected effect while waiting for the LDAC deadline"),
            }
        }

        // The published snapshot is the device's actual value, not the request.
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(state) if state.settings.ldac == Some(false)
        ));
    }

    /// One band byte in the measured A3062 wire scale.
    fn band_wire(gain: i16) -> u8 {
        (gain + 120) as u8
    }

    fn live_before_command(setting: EqualizerSetting) -> Input {
        Input::EqLive {
            after_command: CommandId(0),
            setting,
        }
    }

    fn curve(preset_id: u16, first_band: i16) -> EqualizerSetting {
        EqualizerSetting {
            preset_id,
            volume_adjustments: [first_band, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        }
    }

    /// Writes the curve into the A3062 state layout: preset at 23, bands at 25.
    fn apply_curve(body: &mut [u8], setting: EqualizerSetting) {
        body[23..25].copy_from_slice(&setting.preset_id.to_le_bytes());
        body[25..35].copy_from_slice(&setting.volume_adjustments.map(band_wire));
    }

    fn a3062_state_with_eq(setting: EqualizerSetting) -> Vec<u8> {
        let mut body = state_body(A3062_STATE).to_vec();
        apply_curve(&mut body, setting);
        body
    }

    fn a3062_transparency_state() -> Vec<u8> {
        let mut body = state_body(A3062_STATE).to_vec();
        body[69] = 1; // Transparency on the A3062 sound-mode byte.
        body
    }

    #[test]
    fn live_eq_coalesces_rapid_values_into_one_write() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let first = curve(0xfefe, 60);
        let second = curve(0xfefe, -60);

        let wait = machine.input(Duration::ZERO, live_before_command(first));
        assert!(matches!(wait, Effect::Receive(Some(at)) if at == EQ_WRITE_INTERVAL));
        // A value inside the interval replaces the pending curve and keeps the deadline.
        let wait = machine.input(Duration::from_millis(20), live_before_command(second));
        assert!(matches!(wait, Effect::Receive(Some(at)) if at == EQ_WRITE_INTERVAL));

        let refresh = machine.input(EQ_WRITE_INTERVAL, Input::TimerElapsed);
        assert!(
            matches!(refresh, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(EQ_WRITE_INTERVAL, sent());
        // The write carries the latest curve, not the first one.
        let Effect::Request {
            command,
            body,
            deadline,
        } = machine.input(
            EQ_WRITE_INTERVAL,
            inbound(STATE_COMMAND, &state_body(A3062_STATE)),
        )
        else {
            panic!("expected a live-equalizer write after the refresh");
        };
        assert_eq!(command, EQUALIZER_COMMAND);
        assert_eq!(deadline, EQ_WRITE_INTERVAL + SEND_TIMEOUT);
        assert_eq!(&body[0..2], &0xfefe_u16.to_le_bytes());
        assert_eq!(body[4..14], second.volume_adjustments.map(band_wire));
        machine.input(EQ_WRITE_INTERVAL, sent());

        let read_back = machine.input(EQ_WRITE_INTERVAL, inbound(EQUALIZER_COMMAND, &[]));
        assert!(
            matches!(read_back, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(EQ_WRITE_INTERVAL, sent());
        // A live write publishes the confirmed state and completes no command.
        let idle = machine.input(
            EQ_WRITE_INTERVAL,
            inbound(STATE_COMMAND, &a3062_state_with_eq(second)),
        );
        assert!(matches!(idle, Effect::Receive(None)));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(state) if state.equalizer == Some(second)
        ));
    }

    #[test]
    fn preset_with_equalizer_supersedes_the_pending_live_value() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let preset_curve = curve(5, -30);
        machine.input(now, live_before_command(curve(0xfefe, 60)));

        let id = CommandId(1);
        let accepted = machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    sound_mode: None,
                    ambient_sound_mode: Some(SoundMode::Transparency),
                    equalizer: Some(preset_curve),
                }),
                submitted_at: now,
            }),
        );
        assert!(
            matches!(accepted, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(now, sent());

        // The ambient field writes first, from a fresh state read. The normal
        // capture carries the controls of the golden transparency write.
        let Effect::Request { command, body, .. } =
            machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_NORMAL)))
        else {
            panic!("expected the ambient-mode write");
        };
        assert_eq!(command, SOUND_MODE_COMMAND);
        let wire = encode_frame(Direction::Outbound, command, &body).expect("encode mode write");
        assert_eq!(wire.as_ref(), A3062_TRANSPARENCY_WRITE);
        machine.input(now, sent());
        machine.input(now, inbound(SOUND_MODE_COMMAND, &[]));
        machine.input(now, sent());
        // The read-back confirms transparency; the preset continues with its curve.
        let next_field = machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()));
        assert!(
            matches!(next_field, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(now, sent());
        let Effect::Request { command, body, .. } =
            machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()))
        else {
            panic!("expected the preset's equalizer write");
        };
        assert_eq!(command, EQUALIZER_COMMAND);
        assert_eq!(&body[0..2], &5_u16.to_le_bytes());
        machine.input(now, sent());
        machine.input(now, inbound(EQUALIZER_COMMAND, &[]));
        machine.input(now, sent());
        let mut applied = a3062_transparency_state();
        apply_curve(&mut applied, preset_curve);
        let completed = machine.input(now, inbound(STATE_COMMAND, &applied));
        assert!(matches!(
            completed,
            Effect::Complete(completed_id, Ok(CommandOutcome::Applied(state)))
                if completed_id == id
                    && state.sound_mode == Some(SoundMode::Transparency)
                    && state.equalizer == Some(preset_curve)
        ));
        // The superseded live value never writes.
        assert!(matches!(
            machine.input(now, Input::TimerElapsed),
            Effect::Receive(None)
        ));
    }

    #[test]
    fn the_next_preset_field_starts_with_fresh_confirmation_state() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let generation = machine.view().generation;
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let id = CommandId(7);
        let preset_curve = curve(5, -30);
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    ambient_sound_mode: Some(SoundMode::Transparency),
                    equalizer: Some(preset_curve),
                    ..QuickPresetValues::default()
                }),
                submitted_at: now,
            }),
        );
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_NORMAL)));
        machine.input(now, sent());
        machine.input(now, inbound(SOUND_MODE_COMMAND, &[]));
        machine.input(now, sent());

        let first = machine.active.as_mut().expect("waiting for mode read-back");
        assert!(first.ack_received && first.may_have_written);
        assert_eq!(first.next_request, 1);
        assert_eq!(first.requests.len(), 1);
        // Ambient mode compares the mode directly. Seed unrelated expectations
        // so this transition also detects carry-over of fields it never reads.
        first.expected.equalizer = Some([None, None]);
        first.expected.anc_personalized = Some(true);
        first.targeted_observed = Some(false);

        let next = machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()));
        assert!(matches!(
            next,
            Effect::Request { command, body, deadline }
                if command == STATE_COMMAND && body.is_empty() && deadline == now + SEND_TIMEOUT
        ));
        let second = machine.active.as_ref().expect("pre-reading the equalizer");
        assert_eq!(second.id, Some(id));
        assert_eq!(machine.view().generation, generation);
        assert!(matches!(second.target, WriteTarget::Equalizer(value) if value == preset_curve));
        assert_eq!(second.preset, Some(QuickPresetValues::default()));
        let confirmed = second
            .confirmed_preset
            .expect("the first field is confirmed");
        assert_eq!(confirmed.sound_mode, Some(SoundMode::Transparency));
        assert_eq!(machine.view().connection, ConnectionState::Ready(confirmed));
        assert!(matches!(second.stage, WriteStage::ReadCurrent));
        assert!(!second.ack_received && !second.may_have_written);
        assert!(second.requests.is_empty());
        assert_eq!(second.next_request, 0);
        assert_eq!(second.expected, crate::command::ExpectedValues::default());
        assert_eq!(second.targeted_observed, None);
    }

    #[test]
    fn preset_without_equalizer_keeps_the_pending_live_value() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let live = curve(0xfefe, -60);
        machine.input(now, live_before_command(live));

        let id = CommandId(1);
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    sound_mode: None,
                    ambient_sound_mode: Some(SoundMode::Transparency),
                    equalizer: None,
                }),
                submitted_at: now,
            }),
        );
        machine.input(now, sent());
        let write = machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        assert!(matches!(
            write,
            Effect::Request {
                command: SOUND_MODE_COMMAND,
                ..
            }
        ));
        machine.input(now, sent());
        machine.input(now, inbound(SOUND_MODE_COMMAND, &[]));
        machine.input(now, sent());
        let completed = machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()));
        assert!(matches!(
            completed,
            Effect::Complete(completed_id, Ok(CommandOutcome::Applied(state)))
                if completed_id == id && state.sound_mode == Some(SoundMode::Transparency)
        ));
        // The deferred live value keeps its interval and writes after the preset.
        let wait = machine.input(now, Input::TimerElapsed);
        assert!(matches!(wait, Effect::Receive(Some(at)) if at == EQ_WRITE_INTERVAL));
        let live_write = machine.input(EQ_WRITE_INTERVAL, Input::TimerElapsed);
        assert!(
            matches!(live_write, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
    }

    #[test]
    fn a_lost_connection_clears_the_pending_live_value() {
        let mut machine = ready_a3062(ReconnectPolicy::Internal);
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        machine.input(Duration::ZERO, live_before_command(curve(0xfefe, 60)));

        let reason = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Disconnected,
        };
        assert!(matches!(
            machine.input(Duration::ZERO, Input::Failed(reason)),
            Effect::Release { .. }
        ));
        machine.input(Duration::ZERO, Input::Released);
        assert!(matches!(
            machine.input(RETRY_INTERVAL, Input::RetryElapsed),
            Effect::Open { .. }
        ));
        machine.input(RETRY_INTERVAL, Input::Opened);
        machine.input(RETRY_INTERVAL, sent());
        machine.input(RETRY_INTERVAL, inbound(IDENTITY_COMMAND, &[]));
        machine.input(RETRY_INTERVAL, sent());
        machine.input(
            RETRY_INTERVAL,
            inbound(STATE_COMMAND, &state_body(A3062_STATE)),
        );
        machine.input(RETRY_INTERVAL, sent());
        machine.input(
            RETRY_INTERVAL,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );

        // The deferred curve was cleared with the connection.
        let idle = machine.input(RETRY_INTERVAL, Input::TimerElapsed);
        assert!(matches!(idle, Effect::Receive(None)));
    }

    #[test]
    fn a_failed_preset_field_keeps_the_confirmed_fields() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let preset_curve = curve(0xfefe, -60);
        let id = CommandId(1);
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    sound_mode: None,
                    ambient_sound_mode: Some(SoundMode::Transparency),
                    equalizer: Some(preset_curve),
                }),
                submitted_at: now,
            }),
        );
        // The ambient field confirms first.
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        machine.input(now, sent());
        machine.input(now, inbound(SOUND_MODE_COMMAND, &[]));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()));

        // The equalizer field writes, but the read-back never shows the curve.
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()));
        machine.input(now, sent());

        // The unanswered write ACK and the repeated read-backs each wait their
        // turn on the virtual clock; the state never carries the preset's curve.
        let mut now = REPLY_TIMEOUT;
        loop {
            match machine.input(now, Input::TimerElapsed) {
                Effect::Request { command, body, .. }
                    if command == STATE_COMMAND && body.is_empty() =>
                {
                    machine.input(now, sent());
                    machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()));
                }
                Effect::Receive(Some(deadline)) => {
                    now = deadline;
                    continue;
                }
                Effect::Complete(
                    completed_id,
                    Err(CommandError::PresetMismatch {
                        field:
                            PresetFieldMismatch::Equalizer {
                                requested,
                                observed,
                            },
                        confirmed,
                    }),
                ) => {
                    assert_eq!(completed_id, id);
                    assert_eq!(requested, preset_curve);
                    // The fixture reports the Soundcore Signature curve.
                    assert_eq!(
                        observed,
                        Some(EqualizerSetting {
                            preset_id: 0,
                            volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
                        })
                    );
                    // The sound-mode field confirmed before the failure stays applied.
                    assert_eq!(confirmed.sound_mode, Some(SoundMode::Transparency));
                    break;
                }
                _ => panic!("unexpected effect while waiting for the preset deadline"),
            }
            now += READ_BACK_INTERVAL;
        }
    }

    #[test]
    fn unknown_identity_and_state_publish_a_read_only_view() {
        let now = Duration::ZERO;
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        let probe = machine.input(
            now,
            inbound(IDENTITY_COMMAND, b"04.3004.309999UNKNOWN00000"),
        );
        assert!(
            matches!(probe, Effect::Receive(None)),
            "an explicit unknown identity must not probe the state"
        );

        assert_eq!(
            machine.view().connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: None,
                reason: UnidentifiedReason::UnknownIdentity,
            })
        );

        // A valid A3062 state pushed without a request cannot select a driver.
        let view = machine.view();
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        assert_eq!(machine.view(), view);

        let view = machine.view();
        assert!(
            machine
                .input_from(view.generation.wrapping_sub(1), now, Input::TimerElapsed)
                .is_none()
        );
        assert_eq!(machine.view(), view);
    }

    #[test]
    fn an_identity_timeout_then_a_fresh_unrecognized_state_publishes_read_only() {
        let now = Duration::ZERO;
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });

        let probe = machine.input(REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(
            probe,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        assert_eq!(
            machine.view().connection,
            ConnectionState::ProbingState(SessionError::Timeout(IoStage::Receive))
        );
        machine.input(REPLY_TIMEOUT, Input::RequestSent { receive_cutoff: 1 });

        machine.input(
            REPLY_TIMEOUT,
            inbound_at(STATE_COMMAND, &state_body(STATE), 2),
        );
        assert_eq!(
            machine.view().connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: None,
                reason: UnidentifiedReason::UnknownIdentity,
            })
        );
    }

    #[test]
    fn an_identity_and_both_framing_state_timeouts_still_fail() {
        let now = Duration::ZERO;
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });

        let probe = machine.input(REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(
            probe,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        machine.input(REPLY_TIMEOUT, Input::RequestSent { receive_cutoff: 1 });

        assert!(matches!(
            machine.input(REPLY_TIMEOUT + REPLY_TIMEOUT, Input::TimerElapsed),
            Effect::Release { .. }
        ));
        let now = REPLY_TIMEOUT + REPLY_TIMEOUT;
        machine.input(now, Input::Released);
        let now = now + RETRY_INTERVAL;
        assert!(matches!(
            machine.input(now, Input::RetryElapsed),
            Effect::Open {
                checksum_kind: ChecksumKind::None,
                ..
            }
        ));
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });

        let stopped = machine.input(now + REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(stopped, Effect::Stop));
        assert_eq!(
            machine.view().connection,
            ConnectionState::Failed(SessionError::Timeout(IoStage::Receive))
        );
    }

    #[test]
    fn alternate_framing_state_probe_syncs_the_a3116_voice_prompt() {
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(Duration::ZERO, Input::Opened);
        machine.input(Duration::ZERO, Input::RequestSent { receive_cutoff: 0 });
        machine.input(REPLY_TIMEOUT, Input::TimerElapsed);
        machine.input(REPLY_TIMEOUT, Input::RequestSent { receive_cutoff: 1 });
        let now = REPLY_TIMEOUT + REPLY_TIMEOUT;
        machine.input(now, Input::TimerElapsed);
        machine.input(now, Input::Released);
        let now = now + RETRY_INTERVAL;
        machine.input(now, Input::RetryElapsed);
        let probe = machine.input(now, Input::Opened);
        assert!(matches!(
            probe,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });

        let state_body = a3116_state_body();
        let state_read = machine.input(now, inbound(STATE_COMMAND, &state_body));
        assert!(matches!(
            state_read,
            Effect::Request {
                command: [0x01, 0x10],
                ..
            }
        ));
        assert_eq!(
            machine.view().connection,
            ConnectionState::SyncingState(ModelDriver::A3116)
        );
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        let synced = machine.input(now, inbound([0x01, 0x10], &[1]));
        assert!(matches!(synced, Effect::Receive(None)));
        let ConnectionState::Ready(state) = machine.view().connection else {
            panic!("expected a confirmed A3116 state");
        };
        assert_eq!(state.model, ModelDriver::A3116);
        assert_eq!(state.voice_prompt, Some(true));
        assert_eq!(machine.checksum_kind, ChecksumKind::None);
    }

    #[test]
    fn a3954_state_with_a_contradictory_serial_is_read_only() {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let mut body = state_body(STATE).to_vec();
        body[16..32].copy_from_slice(b"3949TEST00000000");
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(
            now,
            inbound(IDENTITY_COMMAND, b"04.2904.29A3954DEMO0000000"),
        );
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &body));

        assert_eq!(
            machine.view().connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3954),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
    }

    #[test]
    fn a_prefix_valid_unconfirmed_state_layout_is_read_only_for_every_driver() {
        for (model, fixture, identity) in [
            (ModelDriver::A3062, A3062_STATE, b"".as_slice()),
            (ModelDriver::A3949, A3949_STATE, b"".as_slice()),
            (
                ModelDriver::A3954,
                STATE,
                b"04.2904.29A3954DEMO0000000".as_slice(),
            ),
        ] {
            let now = Duration::ZERO;
            let sent = || Input::RequestSent { receive_cutoff: 0 };
            let mut body = state_body(fixture).to_vec();
            body.push(0);
            let mut machine = SessionMachine::new(ReconnectPolicy::External);
            machine.input(now, Input::Opened);
            machine.input(now, sent());
            machine.input(now, inbound(IDENTITY_COMMAND, identity));
            machine.input(now, sent());
            machine.input(now, inbound(model.state_command(), &body));

            assert_eq!(
                machine.view().connection,
                ConnectionState::Unidentified(UnidentifiedState {
                    model: Some(model),
                    reason: UnidentifiedReason::IncompatibleState,
                }),
                "unconfirmed layout accepted for {}",
                model.code()
            );
        }
    }

    #[test]
    fn a_state_buffered_before_its_request_cannot_confirm_the_initial_sync() {
        let now = Duration::ZERO;
        let identity = b"04.2904.29A3954DEMO0000000";
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 1 });

        let stale_identity = machine.input(now, inbound_at(IDENTITY_COMMAND, identity, 1));
        assert!(matches!(stale_identity, Effect::Receive(Some(_))));
        assert_eq!(machine.view().connection, ConnectionState::ProbingIdentity);

        machine.input(now, inbound_at(IDENTITY_COMMAND, identity, 2));
        machine.input(now, Input::RequestSent { receive_cutoff: 3 });

        let stale_state = machine.input(now, inbound_at(STATE_COMMAND, &state_body(STATE), 3));
        assert!(matches!(stale_state, Effect::Receive(Some(_))));
        assert_eq!(
            machine.view().connection,
            ConnectionState::SyncingState(ModelDriver::A3954)
        );

        machine.input(now, inbound_at(STATE_COMMAND, &state_body(STATE)[..50], 4));
        assert_eq!(
            machine.view().connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3954),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
    }

    #[test]
    fn a_reconnect_with_an_incompatible_state_becomes_read_only_and_keeps_the_snapshot() {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let identity = b"04.2904.29A3954DEMO0000000";
        let mut machine = SessionMachine::new(ReconnectPolicy::Internal);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, identity));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_without_peers()));
        let ConnectionState::Ready(confirmed) = machine.view().connection else {
            panic!("expected a confirmed state");
        };

        let reason = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Disconnected,
        };
        assert!(matches!(
            machine.input(now, Input::Failed(reason)),
            Effect::Release { .. }
        ));
        machine.input(now, Input::Released);
        machine.input(RETRY_INTERVAL, Input::RetryElapsed);
        machine.input(RETRY_INTERVAL, Input::Opened);
        machine.input(RETRY_INTERVAL, sent());
        machine.input(RETRY_INTERVAL, inbound(IDENTITY_COMMAND, identity));
        machine.input(RETRY_INTERVAL, sent());
        machine.input(
            RETRY_INTERVAL,
            inbound(STATE_COMMAND, &state_body(STATE)[..50]),
        );

        let view = machine.view();
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3954),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
        assert_eq!(view.last_confirmed, Some(confirmed));
    }

    #[test]
    fn an_active_write_ignores_foreign_and_matching_unusable_state_frames() {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let state = state_without_peers();
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(
            now,
            inbound(IDENTITY_COMMAND, b"04.2904.29A3954DEMO0000000"),
        );
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state));
        let confirmed = machine.view().connection;

        let id = CommandId(1);
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::SetSoundMode(SoundModeSetting::NORMAL),
                submitted_at: now,
            }),
        );
        machine.input(now, sent());
        let deadline = now + REPLY_TIMEOUT;

        let mut unconfirmed = state.to_vec();
        unconfirmed.push(0);
        // A matching state response with a prefix-valid but unconfirmed layout
        // does not change the confirmed state or the original deadline.
        let unusable = machine.input(
            now + Duration::from_millis(500),
            inbound(STATE_COMMAND, &unconfirmed),
        );
        assert!(matches!(unusable, Effect::Receive(Some(at)) if at == deadline));
        assert_eq!(machine.view().connection, confirmed);

        // A valid response starts the write.
        let write = machine.input(
            now + Duration::from_millis(600),
            inbound(STATE_COMMAND, &state),
        );
        assert!(matches!(
            write,
            Effect::Request {
                command: SOUND_MODE_COMMAND,
                ..
            }
        ));
        machine.input(now + Duration::from_millis(600), sent());
        let write_deadline = now + Duration::from_millis(600) + REPLY_TIMEOUT;

        // A correct frame with an unknown opcode is ignored and the deadline stays.
        let foreign = machine.input(
            now + Duration::from_millis(700),
            inbound([0x7f, 0x74], b"unknown-payload"),
        );
        assert!(matches!(foreign, Effect::Receive(Some(at)) if at == write_deadline));
        assert_eq!(machine.view().connection, confirmed);

        // A valid ACK starts the read-back for the same command.
        let read_back = machine.input(
            now + Duration::from_millis(700),
            inbound(SOUND_MODE_COMMAND, &[]),
        );
        assert!(
            matches!(read_back, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(now + Duration::from_millis(700), sent());
        let read_back_deadline = now + Duration::from_millis(700) + REPLY_TIMEOUT;

        // Foreign frames and a prefix-valid unconfirmed layout keep the confirmed
        // state and the original read-back deadline.
        let foreign = machine.input(
            now + Duration::from_millis(800),
            inbound([0x7f, 0x74], b"unknown-payload"),
        );
        assert!(matches!(foreign, Effect::Receive(Some(at)) if at == read_back_deadline));
        assert_eq!(machine.view().connection, confirmed);

        let ignored = machine.input(
            now + Duration::from_millis(900),
            inbound(STATE_COMMAND, &unconfirmed),
        );
        assert!(matches!(ignored, Effect::Receive(Some(at)) if at == read_back_deadline));
        assert_eq!(machine.view().connection, confirmed);

        // A fresh confirmed read-back completes exactly this command.
        let mut applied = state.to_vec();
        openscl4_models::SoundModeWrite::decode(&[2, 6, 0, 1])
            .expect("measured normal write")
            .apply_to_state(&mut applied)
            .expect("apply the write to the state");
        let completed = machine.input(
            now + Duration::from_millis(1000),
            inbound(STATE_COMMAND, &applied),
        );
        assert!(matches!(
            completed,
            Effect::Complete(completed_id, Ok(CommandOutcome::Applied(state)))
                if completed_id == id && state.sound_mode_setting() == Some(SoundModeSetting::NORMAL)
        ));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(state) if state.sound_mode_setting() == Some(SoundModeSetting::NORMAL)
        ));
    }

    fn inbound(command: [u8; 2], body: &[u8]) -> Input {
        inbound_at(command, body, 1)
    }

    fn inbound_at(command: [u8; 2], body: &[u8], first_read: u64) -> Input {
        Input::Frame {
            frame: Frame {
                direction: Direction::Inbound,
                command,
                body: bytes::Bytes::copy_from_slice(body),
            },
            first_read,
        }
    }
}
