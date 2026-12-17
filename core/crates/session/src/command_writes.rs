//! The write-target implementation: wire steps, read-back expectations and command resolution.

use openscl4_models::{
    A3062_LOW_BATTERY_PROMPT_COMMAND, A3116_VOICE_PROMPT_READ_COMMAND,
    A3947_SOUND_LEAK_COMPENSATION_COMMAND, A3947_TOUCH_LOCK_COMMAND,
    A3957_SOUND_LEAK_COMPENSATION_COMMAND, A3959SoundModeSetting, AMBIENT_SOUND_PROMPT_COMMAND,
    ANC_PERSONALIZED_TO_EAR_CANAL_COMMAND, AUTO_PLAY_PAUSE_COMMAND, BATTERY_PROMPT_COMMAND,
    BUTTON_CONFIGURATION_COMMAND, BUTTON_ENABLED_COMMAND, BUTTON_RESET_COMMAND,
    BUTTONS_ENABLED_COMMAND, ButtonAction, CALL_BUTTON_CONFIGURATION_COMMAND,
    CASE_FEATURES_COMMAND, CASE_LANGUAGE_COMMAND, DOLBY_AUDIO_COMMAND, DUAL_CONNECTIONS_COMMAND,
    DoublePressConfiguration, EASY_CHAT_COMMAND, ExtendedSoundModeSetting, ExtendedSubmodeControls,
    IMMERSIVE_EXPERIENCE_COMMAND, LDAC_COMMAND, LDAC_STATE_COMMAND, LEGACY_CUSTOM_PRESET_ID,
    LIMIT_HIGH_VOLUME_COMMAND, LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND, LOW_BATTERY_PROMPT_COMMAND,
    LimitHighVolume, ModelError, PRESS_SENSITIVITY_COMMAND, SIDE_TONE_COMMAND,
    SOUND_LEAK_COMPENSATION_COMMAND, SOUND_MODE_COMMAND, SOUND_MODE_CYCLE_COMMAND,
    SURROUND_SOUND_COMMAND, SpatialAudioCommand, SpatialAudioState, SpatialAudioWrite,
    TOUCH_TONE_COMMAND, VOICE_PROMPT_COMMAND, VOLUME_BALANCE_COMMAND, WEARING_DETECTION_COMMAND,
    WEARING_TONE_COMMAND, WireRequest, d1301::D1301Setting,
};

use crate::command::{Confirmation, ExpectedValues, ResolvedWrite, WriteTarget};
use crate::{DeviceState, ModelDriver, SoundMode};

/// One step of a resolved write.
///
/// Most writes are one frame resolved from the accepted state response. The
/// A3954 composite spatial transition is two steps: the enable frame is built
/// from the accepted state, and the disable frame resends the equalizer and
/// hear-id configuration, so it must be built from the state that confirms the
/// enable step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteStep {
    /// A frame resolved from the accepted state response.
    Frame {
        /// The wire command of the frame.
        command: [u8; 2],
        /// The frame body.
        body: Vec<u8>,
    },
    /// A step resolved from the state response that confirms the preceding
    /// frame; a response that does not report that frame's controls is a stale
    /// or contradictory answer and completes the command with a typed mismatch.
    Resolve {
        /// The write resolved against the confirming state response.
        target: WriteTarget,
        /// The spatial-audio controls the confirming response must report for
        /// the preceding frame.
        expected: SpatialAudioState,
    },
}

impl WriteStep {
    /// A frame ready to transmit.
    fn frame(command: [u8; 2], body: Vec<u8>) -> Self {
        Self::Frame { command, body }
    }

    /// A frame from the model's wire representation.
    fn from_wire((command, body): WireRequest) -> Self {
        Self::frame(command, body)
    }

    /// The command of the frame this step transmits, if it is already resolved.
    pub(crate) fn command(&self) -> Option<[u8; 2]> {
        match self {
            Self::Frame { command, .. } => Some(*command),
            Self::Resolve { .. } => None,
        }
    }
}

/// The final controls a resolved spatial-audio sequence must confirm.
fn spatial_audio_expectation(
    commands: &[SpatialAudioCommand],
) -> Result<SpatialAudioState, ModelError> {
    commands
        .last()
        .map(SpatialAudioCommand::expected)
        .ok_or(ModelError::InvalidSpatialAudioWrite)
}

/// Converts a resolved spatial-audio sequence into wire steps.
///
/// The A3953 rewrites the measured control block in one frame, so its sequence
/// is one frame. The A3954 composite is the enable frame followed by the
/// disable frame, which is resolved from the state response that confirms the
/// enable step: it resends the equalizer and hear-id configuration, so it cannot
/// be built from the state that predates the enable. `disable` is the requested
/// write with its enabled flag off, which the resolver rebuilds against the
/// confirming state.
fn spatial_audio_steps(
    commands: Vec<SpatialAudioCommand>,
    disable: SpatialAudioWrite,
) -> Vec<WriteStep> {
    let mut commands = commands.into_iter();
    let Some(enable) = commands.next() else {
        return Vec::new();
    };
    let enable_expected = enable.expected();
    let enable = WriteStep::frame(enable.command(), enable.body().to_vec());
    if commands.next().is_none() {
        return vec![enable];
    }
    // The A3954 composite is exactly the enable frame and the disable frame.
    debug_assert!(
        commands.next().is_none(),
        "a spatial-audio sequence has at most two frames"
    );
    vec![
        enable,
        WriteStep::Resolve {
            target: WriteTarget::SpatialAudio(SpatialAudioWrite {
                enabled: false,
                ..disable
            }),
            expected: enable_expected,
        },
    ]
}

/// The sub-mode and final model-specific controls a read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtendedSoundModeExpectation {
    /// The requested sub-mode.
    setting: ExtendedSoundModeSetting,
    /// The complete final control block of the sub-mode migration, whichever
    /// width the model reports.
    writable_controls: Option<ExtendedSubmodeControls>,
}

/// The ambient mode and noise-canceling sub-mode a read-back must report.
///
/// The legacy workaround temporarily switches the ambient mode to noise
/// canceling, so the confirmation requires the complete final four-byte block:
/// the requested sub-mode, the restored ambient mode and the neighbouring
/// transparency and custom bytes echoed from the fresh state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientNoiseCancelingExpectation {
    /// The ambient mode the state reported before the write.
    pub(crate) ambient: SoundMode,
    /// The complete final `[ambient, sub-mode, transparency, custom]` block.
    pub(crate) block: [u8; 4],
}

/// The four-byte ambient block a transparency sub-mode read-back must report.
///
/// The legacy modifier changes a transparency sub-mode in one write that keeps
/// the reported ambient mode, so the confirmation requires the complete final
/// block: the requested sub-mode and the echoed neighbouring bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientTransparencyExpectation {
    /// The complete final `[ambient, sub-mode, transparency, custom]` block.
    pub(crate) block: [u8; 4],
}

/// The A3959 sub-field and final block a read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct A3959SubmodeExpectation {
    /// The requested sub-field.
    setting: A3959SoundModeSetting,
    /// The complete final seven-byte block.
    controls: [u8; 7],
}

impl WriteTarget {
    /// Whether this write is an action without a readable confirmation.
    pub(crate) fn is_action(self) -> bool {
        matches!(self, Self::PowerOff)
    }

    /// Whether a matching acknowledgement alone confirms this write.
    ///
    /// The P40i immersive experience and the A3909 custom EQ gains are
    /// unavailable in the state response.
    pub(crate) fn is_ack_only(self, model: ModelDriver) -> bool {
        match self {
            Self::ImmersiveExperience(_) => true,
            Self::Equalizer(setting) => model.equalizer_write_is_ack_only(setting),
            _ => false,
        }
    }

    /// The command whose response confirms the write.
    ///
    /// The A3116 voice prompt flag is read by its own targeted request; every
    /// other acknowledged write is confirmed by the bulk state response.
    pub(crate) fn read_back_command(self, model: ModelDriver) -> [u8; 2] {
        match self {
            Self::VoicePrompt(_) if model == ModelDriver::A3116 => A3116_VOICE_PROMPT_READ_COMMAND,
            Self::SoundMode(_)
            | Self::AirplaneMode(_)
            | Self::SoundModeStrength(_)
            | Self::AmbientMode(_)
            | Self::ManagedSoundMode(_)
            | Self::AmbientNoiseCancelingMode(_)
            | Self::AmbientCustomNoiseCanceling(_)
            | Self::GamingMode(_)
            | Self::AutoPowerOff(_)
            | Self::CaseFeatures(_)
            | Self::SpatialAudio(_)
            | Self::SpatialAudioContent(_)
            | Self::SpatialAudioTracking(_)
            | Self::SoundLeakCompensation(_)
            | Self::CaseLanguage(_)
            | Self::EasyChat(_)
            | Self::SurroundSound(_)
            | Self::PressSensitivity(_)
            | Self::Volume(_)
            | Self::PowerOff
            | Self::Equalizer(_)
            | Self::A3909CustomPreset(_)
            | Self::ButtonAction { .. }
            | Self::CallButtonAction { .. }
            | Self::DualButtonAction { .. }
            | Self::FamilyButtonAction { .. }
            | Self::TouchTone(_)
            | Self::A3959Submode(_)
            | Self::ResetButtons
            | Self::ButtonConfiguration(_)
            | Self::AmbientSoundModeCycle(_)
            | Self::LimitHighVolume { .. }
            | Self::LimitHighVolumeRefreshRate(_)
            | Self::WearingDetection(_)
            | Self::DualConnections(_)
            | Self::Ldac(_)
            | Self::AutoPlayPause(_)
            | Self::BatteryAlert(_)
            | Self::VoicePrompt(_)
            | Self::LowBatteryPrompt(_)
            | Self::WearingTone(_)
            | Self::AmbientSoundPrompt(_)
            | Self::DolbyAudio(_)
            | Self::TouchLock(_)
            | Self::SideTone(_)
            | Self::ButtonsEnabled(_)
            | Self::ColorfulLights(_)
            | Self::VolumeBalance(_)
            | Self::ExtendedSoundMode(_)
            | Self::AncPersonalized(_) => model.state_command(),
            // The immersive experience is write-only: the acknowledgement is
            // the confirmation, so no state read confirms it.
            Self::ImmersiveExperience(_) => model.state_command(),
            Self::D1301(_) => model.state_command(),
        }
    }

    /// How the device reports the write's result.
    ///
    /// The legacy driver writes the flag-only commands of the A3035/A3040
    /// family without waiting for a response and confirms the LDAC flag with the
    /// dedicated `01 7F` request. The A3116 voice prompt is acknowledged and
    /// then read by its own targeted request.
    pub(crate) fn confirmation(self, model: ModelDriver) -> Confirmation {
        match self {
            // The A3035/A3040 family sets the flag without waiting and confirms
            // it with the dedicated request; a paired model reports the flag in
            // its bulk state and acknowledges the write.
            Self::Ldac(_) if !model.has_paired_layout() => {
                Confirmation::Targeted(LDAC_STATE_COMMAND)
            }
            Self::VoicePrompt(_) if model == ModelDriver::A3116 => Confirmation::Acknowledged,
            Self::TouchTone(_) if model.has_paired_layout() => Confirmation::StateRead,
            // The A3947 touch tone and sound leak compensation are written by
            // the legacy flag module, which sends without waiting for a reply.
            Self::TouchTone(_) | Self::SoundLeakCompensation(_)
                if matches!(model, ModelDriver::A3947 | ModelDriver::A3955) =>
            {
                Confirmation::StateRead
            }
            Self::AutoPlayPause(_)
            | Self::BatteryAlert(_)
            | Self::VoicePrompt(_)
            | Self::LowBatteryPrompt(_)
            | Self::WearingTone(_)
            | Self::AmbientSoundPrompt(_)
            | Self::DolbyAudio(_)
            | Self::SurroundSound(_)
            | Self::TouchLock(_)
            | Self::SideTone(_) => Confirmation::StateRead,
            // The D1301 legacy flag registration sends the prompt and
            // buttons-enabled writes without waiting for a response and
            // confirms them from the bulk state, so a missing acknowledgement
            // must not turn an applied write into a failure.
            Self::D1301(setting) if setting.confirms_with_state_read() => Confirmation::StateRead,
            Self::ButtonsEnabled(_) if model == ModelDriver::D1301 => Confirmation::StateRead,
            _ => Confirmation::Acknowledged,
        }
    }

    /// Whether the write's body is the enabled flag alone, sent without a state
    /// echo; used for the targeted LDAC confirmation.
    pub(crate) fn targeted_expected(self) -> Option<bool> {
        match self {
            Self::Ldac(enabled) => Some(enabled),
            _ => None,
        }
    }

    /// Builds the write requests from a fresh state response and its raw bytes.
    ///
    /// The equalizer write echoes the state's hear-id fields, so it needs the
    /// raw response next to the decoded one. The high-volume limiter resolves
    /// the field it leaves unchanged from the same response.
    pub(crate) fn write_body(
        self,
        state: DeviceState,
        raw_state: &[u8],
    ) -> Result<ResolvedWrite, ModelError> {
        let mut resolved = ResolvedWrite {
            requests: Vec::new(),
            expected_auto_power_off: None,
            expected_easy_chat: None,
            expected_ambient_noise_canceling: None,
            expected_managed_sound_mode: None,
            expected_ambient_transparency: None,
            expected_spatial_audio: None,
            expected_equalizer: None,
            expected_button: None,
            expected_paired_button: None,
            expected_colorful_lights: None,
            expected_volume_balance: None,
            expected_family_button: None,
            expected_dual_button: None,
            expected_cycle: None,
            expected_limit_high_volume: None,
            expected_extended_sound_mode: None,
            expected_a3959_submode: None,
            expected_anc_personalized: None,
        };
        let request = |command: [u8; 2], body: Vec<u8>| vec![WriteStep::frame(command, body)];
        resolved.requests = match self {
            Self::SoundMode(setting) | Self::SoundModeStrength(setting) => request(
                SOUND_MODE_COMMAND,
                state.sound_mode_write(setting)?.bytes().to_vec(),
            ),
            Self::AirplaneMode(automatic) => request(
                SOUND_MODE_COMMAND,
                state
                    .a3954_airplane_mode_write(u8::from(automatic))?
                    .bytes()
                    .to_vec(),
            ),
            Self::AmbientMode(mode)
                if matches!(state.model, ModelDriver::A3947 | ModelDriver::A3955) =>
            {
                request(
                    SOUND_MODE_COMMAND,
                    state.extended_sound_mode_write(mode)?.to_vec(),
                )
            }
            Self::AmbientMode(mode)
                if matches!(
                    state.model,
                    ModelDriver::A3027
                        | ModelDriver::A3030
                        | ModelDriver::A3028
                        | ModelDriver::A3029
                        | ModelDriver::A3031
                        | ModelDriver::A3931
                        | ModelDriver::A3933
                        | ModelDriver::A3935
                        | ModelDriver::A3939
                ) =>
            {
                request(SOUND_MODE_COMMAND, state.sound_modes_write(mode)?.to_vec())
            }
            Self::AmbientMode(mode)
                if matches!(
                    state.model,
                    ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968
                ) =>
            {
                request(SOUND_MODE_COMMAND, state.dual_sound_mode_write(mode)?)
            }
            Self::AmbientMode(mode) if state.model == ModelDriver::A3959 => request(
                SOUND_MODE_COMMAND,
                state.a3959_sound_mode_write(mode)?.to_vec(),
            ),
            Self::AmbientMode(mode)
                if matches!(state.model, ModelDriver::D1202 | ModelDriver::D1202C) =>
            {
                request(
                    SOUND_MODE_COMMAND,
                    state.d1202_sound_mode_write(mode)?.to_vec(),
                )
            }
            Self::AmbientMode(mode) => {
                request(SOUND_MODE_COMMAND, state.ambient_sound_mode_write(mode)?)
            }
            Self::ManagedSoundMode(write) => {
                resolved.expected_managed_sound_mode = Some(write);
                request(SOUND_MODE_COMMAND, state.managed_sound_mode_write(write)?)
            }
            Self::AmbientNoiseCancelingMode(mode) => {
                let current_block = state
                    .ambient_sound_mode_block()
                    .ok_or(ModelError::InvalidNoiseCancelingModeWrite)?;
                let bodies = state.ambient_noise_canceling_write_steps(mode)?;
                // A request for the reported sub-mode sends no frame; the fresh
                // pre-read already reports the target block.
                let block = bodies.last().copied().unwrap_or(current_block);
                resolved.expected_ambient_noise_canceling =
                    Some(AmbientNoiseCancelingExpectation {
                        ambient: state
                            .sound_mode
                            .ok_or(ModelError::InvalidNoiseCancelingModeWrite)?,
                        block,
                    });
                bodies
                    .into_iter()
                    .map(|body| WriteStep::frame(SOUND_MODE_COMMAND, body.to_vec()))
                    .collect()
            }
            Self::AmbientCustomNoiseCanceling(level) => {
                let current_block = state
                    .ambient_sound_mode_block()
                    .ok_or(ModelError::InvalidSoundModeWrite)?;
                let bodies = state.ambient_custom_noise_canceling_write_steps(level)?;
                let block = bodies.last().copied().unwrap_or(current_block);
                resolved.expected_ambient_transparency =
                    Some(AmbientTransparencyExpectation { block });
                bodies
                    .into_iter()
                    .map(|body| WriteStep::frame(SOUND_MODE_COMMAND, body.to_vec()))
                    .collect()
            }
            Self::GamingMode(enabled) => request(
                state.model.gaming_mode_command(),
                state.gaming_mode_write(enabled)?.to_vec(),
            ),
            Self::AutoPowerOff(setting) => {
                let write = state.auto_power_off_write(setting)?;
                resolved.expected_auto_power_off = Some(write.expected());
                request(write.command(), write.body().to_vec())
            }
            Self::CaseFeatures(setting) => request(
                CASE_FEATURES_COMMAND,
                state.case_features_write(setting)?.to_vec(),
            ),
            Self::SpatialAudio(write) => {
                let commands = state.spatial_audio_commands(write, raw_state)?;
                resolved.expected_spatial_audio = Some(spatial_audio_expectation(&commands)?);
                spatial_audio_steps(commands, write)
            }
            Self::SpatialAudioContent(content) => {
                let commands = state.spatial_audio_content_commands(content, raw_state)?;
                resolved.expected_spatial_audio = Some(spatial_audio_expectation(&commands)?);
                // The disable step keeps the requested profile and the
                // confirmed stage variant, and forces the enabled flag off.
                let disable = SpatialAudioWrite {
                    enabled: false,
                    mode: Some(content),
                    music_mode: None,
                };
                spatial_audio_steps(commands, disable)
            }
            Self::SpatialAudioTracking(tracking) => {
                let current = state
                    .spatial_audio
                    .ok_or(ModelError::InvalidSpatialAudioWrite)?;
                let write = SpatialAudioWrite {
                    enabled: current.enabled,
                    mode: None,
                    music_mode: Some(tracking),
                };
                let commands = state.spatial_audio_commands(write, raw_state)?;
                resolved.expected_spatial_audio = Some(spatial_audio_expectation(&commands)?);
                spatial_audio_steps(commands, write)
            }
            Self::SoundLeakCompensation(enabled) => {
                let command = match state.model {
                    ModelDriver::A3947 => A3947_SOUND_LEAK_COMPENSATION_COMMAND,
                    ModelDriver::A3954 => SOUND_LEAK_COMPENSATION_COMMAND,
                    ModelDriver::A3957 => A3957_SOUND_LEAK_COMPENSATION_COMMAND,
                    _ => return Err(ModelError::InvalidSoundLeakCompensationWrite),
                };
                request(
                    command,
                    state.sound_leak_compensation_write(enabled)?.to_vec(),
                )
            }
            Self::SurroundSound(enabled) => request(
                SURROUND_SOUND_COMMAND,
                state.surround_sound_write(enabled)?.to_vec(),
            ),
            Self::TouchLock(enabled) => request(
                A3947_TOUCH_LOCK_COMMAND,
                state.touch_lock_write(enabled)?.to_vec(),
            ),
            Self::CaseLanguage(language) => request(
                CASE_LANGUAGE_COMMAND,
                state.case_language_write(language)?.to_vec(),
            ),
            Self::EasyChat(setting) => {
                // The legacy state modifier sends both measured fields; the
                // confirmed state supplies the field this change keeps. A state
                // without recognized values admits no frame.
                let current = state.easy_chat.ok_or(ModelError::InvalidEasyChatWrite)?;
                resolved.expected_easy_chat = Some(setting.expected(current));
                request(EASY_CHAT_COMMAND, setting.write_body(current).to_vec())
            }
            Self::PressSensitivity(value) => request(
                PRESS_SENSITIVITY_COMMAND,
                state.press_sensitivity_write(value)?.to_vec(),
            ),
            Self::Volume(volume) => {
                let (command, body) = state.volume_write(volume)?;
                request(command, body)
            }
            Self::VoicePrompt(enabled) if state.model == ModelDriver::A3116 => {
                let (command, body) = state.voice_prompt_write(enabled)?;
                request(command, body)
            }
            Self::VoicePrompt(enabled) if state.model == ModelDriver::A3876 => {
                // The V20i reports the flag in its bulk state and writes the
                // same `01 90` command; a fresh state response confirms it.
                let (command, body) = state.voice_prompt_write(enabled)?;
                request(command, body)
            }
            Self::VoicePrompt(enabled) => {
                // The single-family flag is part of the state response; an
                // unrecognized byte leaves it unavailable and admits no write.
                if state.settings.voice_prompt.is_none() {
                    return Err(ModelError::InvalidVoicePromptWrite);
                }
                request(VOICE_PROMPT_COMMAND, vec![u8::from(enabled)])
            }
            Self::PowerOff => {
                let (command, body) = state.power_off_request()?;
                request(command, body)
            }
            Self::Equalizer(setting) => {
                if !self.is_ack_only(state.model) {
                    resolved.expected_equalizer =
                        Some(state.model.equalizer_expected_channels(setting));
                }
                state
                    .model
                    .equalizer_write_requests(setting, raw_state)?
                    .into_iter()
                    .map(WriteStep::from_wire)
                    .collect()
            }
            Self::A3909CustomPreset(setting) => state
                .model
                .equalizer_write_requests(setting, raw_state)?
                .into_iter()
                .map(WriteStep::from_wire)
                .collect(),
            Self::ButtonAction {
                button,
                gesture,
                action,
                ..
            } => {
                if state.model.has_paired_layout() {
                    let action = action.ok_or(ModelError::InvalidButtonWrite)?;
                    let write = state.paired_button_write(button, gesture, action)?;
                    resolved.expected_paired_button = Some(write.expected());
                    request(BUTTON_CONFIGURATION_COMMAND, write.body().to_vec())
                } else {
                    let write = state.button_write(button, gesture, action)?;
                    resolved.expected_button = Some(write.expected());
                    let mut requests = vec![WriteStep::frame(
                        BUTTON_CONFIGURATION_COMMAND,
                        write.body().to_vec(),
                    )];
                    // Enabling a disabled button is the legacy two-frame sequence:
                    // the action frame, then the `04 83` enabled-flag frame. Both
                    // frames are one operation, each waits for its own
                    // acknowledgement and the fresh read-back confirms the result;
                    // a missed acknowledgement stops the sequence.
                    if let Some(enabled) = write.enabled() {
                        requests.push(WriteStep::frame(BUTTON_ENABLED_COMMAND, enabled.to_vec()));
                    }
                    requests
                }
            }
            Self::CallButtonAction {
                button,
                gesture,
                action,
            } => {
                let write = state.call_button_write(button, gesture, action)?;
                resolved.expected_paired_button = Some(write.expected());
                request(CALL_BUTTON_CONFIGURATION_COMMAND, write.body().to_vec())
            }
            Self::DualButtonAction { button, action } => {
                let write = state.dual_button_write(button, action)?;
                resolved.expected_dual_button = Some(write.expected);
                let mut requests = vec![WriteStep::frame(write.command, write.body.to_vec())];
                if let Some(follow_up) = write.follow_up {
                    requests.push(WriteStep::frame(follow_up.command, follow_up.body.to_vec()));
                }
                requests
            }
            Self::ResetButtons => {
                state.button_reset()?;
                request(BUTTON_RESET_COMMAND, Vec::new())
            }
            Self::ButtonConfiguration(action) => {
                // An unknown or absent configuration cannot admit a write.
                if state.settings.button_double_press.is_none() {
                    return Err(ModelError::InvalidButtonConfigurationWrite);
                }
                request(
                    BUTTON_CONFIGURATION_COMMAND,
                    vec![
                        0,
                        0,
                        action.map_or(ButtonAction::DISABLED, ButtonAction::wire),
                    ],
                )
            }
            Self::AmbientSoundModeCycle(cycle) => {
                if state.ambient_sound_mode_cycle.is_some() {
                    // The dual-battery models report a TWS-aware cycle and
                    // preserve the variant of the other TWS state.
                    let write = state.ambient_sound_mode_cycle_write(cycle)?;
                    resolved.expected_cycle = Some(write.expected);
                    request(SOUND_MODE_CYCLE_COMMAND, write.body.to_vec())
                } else {
                    if state.settings.ambient_sound_mode_cycle.is_none() {
                        return Err(ModelError::InvalidAmbientSoundModeCycleWrite);
                    }
                    request(SOUND_MODE_CYCLE_COMMAND, vec![cycle.encode()])
                }
            }
            Self::LimitHighVolume { enabled, db_limit } => {
                let current = state
                    .settings
                    .limit_high_volume
                    .ok_or(ModelError::InvalidLimitHighVolumeWrite)?;
                if !state.model.high_volume_limit_is_writable(db_limit) {
                    return Err(ModelError::InvalidLimitHighVolumeWrite);
                }
                resolved.expected_limit_high_volume = Some(LimitHighVolume {
                    enabled,
                    db_limit,
                    refresh_rate: current.refresh_rate,
                });
                request(LIMIT_HIGH_VOLUME_COMMAND, vec![u8::from(enabled), db_limit])
            }
            Self::LimitHighVolumeRefreshRate(refresh_rate) => {
                let current = state
                    .settings
                    .limit_high_volume
                    .ok_or(ModelError::InvalidLimitHighVolumeWrite)?;
                resolved.expected_limit_high_volume = Some(LimitHighVolume {
                    enabled: current.enabled,
                    db_limit: current.db_limit,
                    refresh_rate,
                });
                request(
                    LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND,
                    vec![refresh_rate.encode()],
                )
            }
            Self::DualConnections(enabled) => {
                let body = state.dual_connections_write(enabled)?;
                request(DUAL_CONNECTIONS_COMMAND, body.to_vec())
            }
            Self::Ldac(enabled) => {
                // Paired models report the flag in the bulk state; the
                // A3035/A3040 family reports it in the settings snapshot and
                // confirms the write with the dedicated request.
                let body = state.ldac_write(enabled)?;
                request(LDAC_COMMAND, body.to_vec())
            }
            Self::AutoPlayPause(enabled) => {
                if state.settings.auto_play_pause.is_none() {
                    return Err(ModelError::InvalidAutoPlayPauseWrite);
                }
                request(AUTO_PLAY_PAUSE_COMMAND, vec![u8::from(enabled)])
            }
            Self::BatteryAlert(enabled) => {
                if state.settings.battery_alert.is_none() {
                    return Err(ModelError::InvalidBatteryAlertWrite);
                }
                request(BATTERY_PROMPT_COMMAND, vec![u8::from(enabled)])
            }
            Self::LowBatteryPrompt(enabled) => {
                let body = state.low_battery_prompt_write(enabled)?;
                let command = if matches!(
                    state.model,
                    ModelDriver::A3062
                        | ModelDriver::A3330
                        | ModelDriver::A3388
                        | ModelDriver::A3947
                        | ModelDriver::A3953
                        | ModelDriver::A3954
                        | ModelDriver::A3955
                        | ModelDriver::A3957
                        | ModelDriver::A3959
                        | ModelDriver::D1101
                        | ModelDriver::D1202
                        | ModelDriver::D1202C
                        | ModelDriver::D1301
                ) {
                    A3062_LOW_BATTERY_PROMPT_COMMAND
                } else {
                    LOW_BATTERY_PROMPT_COMMAND
                };
                request(command, body.to_vec())
            }
            Self::WearingTone(enabled) => {
                let body = state.wearing_tone_write(enabled)?;
                request(WEARING_TONE_COMMAND, body.to_vec())
            }
            Self::AmbientSoundPrompt(enabled) => {
                let body = state.ambient_sound_prompt_write(enabled)?;
                request(AMBIENT_SOUND_PROMPT_COMMAND, body.to_vec())
            }
            Self::DolbyAudio(enabled) => {
                if state.settings.dolby_audio.is_none() {
                    return Err(ModelError::InvalidDolbyAudioWrite);
                }
                request(DOLBY_AUDIO_COMMAND, vec![u8::from(enabled)])
            }
            Self::SideTone(enabled) => {
                // The side tone flag is published as part of the bulk state.
                if state.side_tone.is_none() {
                    return Err(ModelError::InvalidSideToneWrite);
                }
                request(SIDE_TONE_COMMAND, vec![u8::from(enabled)])
            }
            Self::WearingDetection(enabled) => {
                let body = state.wearing_detection_write(enabled)?;
                request(WEARING_DETECTION_COMMAND, body.to_vec())
            }
            Self::TouchTone(enabled) => {
                let body = state.touch_tone_write(enabled)?;
                request(TOUCH_TONE_COMMAND, body.to_vec())
            }
            Self::A3959Submode(setting) => {
                resolved.expected_a3959_submode = Some(A3959SubmodeExpectation {
                    setting,
                    controls: state
                        .a3959_submode_write_target(setting)?
                        .ok_or(ModelError::InvalidSoundModeWrite)?,
                });
                state
                    .a3959_submode_writes(setting)?
                    .into_iter()
                    .map(|body| WriteStep::frame(SOUND_MODE_COMMAND, body.to_vec()))
                    .collect()
            }
            Self::FamilyButtonAction { button, action, .. } => {
                let write = state.family_button_write(button, action)?;
                resolved.expected_family_button = Some(write.expected());
                let mut requests = vec![WriteStep::frame(
                    BUTTON_CONFIGURATION_COMMAND,
                    write.body().to_vec(),
                )];
                // The legacy modifier sends the enabled flag as a second frame
                // when enabling a disabled button; both frames are one operation
                // and the fresh read-back confirms the result.
                if let Some(enabled) = write.enabled() {
                    requests.push(WriteStep::frame(BUTTON_ENABLED_COMMAND, enabled.to_vec()));
                }
                requests
            }
            Self::ButtonsEnabled(enabled) => {
                let body = state.buttons_enabled_write(enabled)?;
                request(BUTTONS_ENABLED_COMMAND, body.to_vec())
            }
            Self::ColorfulLights(setting) => {
                let write = state.colorful_lights_write(setting)?;
                resolved.expected_colorful_lights = Some(write);
                request(setting.command(), write.body().to_vec())
            }
            Self::VolumeBalance(balance) => {
                let write = state.volume_balance_write(balance)?;
                resolved.expected_volume_balance = Some(write);
                request(VOLUME_BALANCE_COMMAND, write.body().to_vec())
            }
            Self::ImmersiveExperience(experience) => request(
                IMMERSIVE_EXPERIENCE_COMMAND,
                state.immersive_experience_write(experience)?.to_vec(),
            ),
            Self::ExtendedSoundMode(setting) => {
                // The shared four-byte ambient block selects a transparency
                // sub-mode on the A3931/A3935 and A3933/A3939; every other
                // extended sub-mode uses the measured control block.
                if let ExtendedSoundModeSetting::Transparency(target) = setting
                    && state.model.capabilities().ambient_transparency_mode_write
                {
                    let current_block = state
                        .ambient_sound_mode_block()
                        .ok_or(ModelError::InvalidTransparencyModeWrite)?;
                    let bodies = state.ambient_transparency_write_steps(target)?;
                    // A request for the reported sub-mode sends no frame; the
                    // fresh pre-read already reports the target block.
                    let block = bodies.last().copied().unwrap_or(current_block);
                    resolved.expected_ambient_transparency =
                        Some(AmbientTransparencyExpectation { block });
                    bodies
                        .into_iter()
                        .map(|body| WriteStep::frame(SOUND_MODE_COMMAND, body.to_vec()))
                        .collect()
                } else {
                    resolved.expected_extended_sound_mode = Some(ExtendedSoundModeExpectation {
                        setting,
                        writable_controls: state.extended_submode_write_target(setting)?,
                    });
                    state
                        .extended_submode_writes(setting)?
                        .into_iter()
                        .map(|body| WriteStep::frame(SOUND_MODE_COMMAND, body))
                        .collect()
                }
            }
            Self::AncPersonalized(enabled) => {
                resolved.expected_anc_personalized = Some(enabled);
                request(
                    ANC_PERSONALIZED_TO_EAR_CANAL_COMMAND,
                    state.anc_personalized_to_ear_canal_write(enabled)?.to_vec(),
                )
            }
            Self::D1301(setting) => {
                if !setting.is_reported(state) {
                    return Err(ModelError::InvalidSleepSettingWrite);
                }
                if matches!(setting, D1301Setting::AutoSwitchOnceAsleep(_))
                    && setting.matches(state)
                {
                    Vec::new()
                } else {
                    request(setting.command(), setting.write_body())
                }
            }
        };
        Ok(resolved)
    }

    /// Whether the confirmed state already carries this write's requested value.
    pub(crate) fn matches(self, state: DeviceState, expected: ExpectedValues) -> bool {
        match self {
            Self::SoundMode(setting) | Self::SoundModeStrength(setting) => {
                state.sound_mode_setting() == Some(setting)
            }
            Self::AirplaneMode(automatic) => {
                state.a3954_airplane_mode() == Some(u8::from(automatic))
            }
            Self::AmbientMode(mode) => state.sound_mode == Some(mode),
            Self::ManagedSoundMode(_) => expected
                .managed_sound_mode
                .is_some_and(|expected| state.managed_sound_mode_matches(expected)),
            Self::AmbientNoiseCancelingMode(_) => expected
                .ambient_noise_canceling
                .is_some_and(|expected| state.ambient_sound_mode_block() == Some(expected.block)),
            Self::AmbientCustomNoiseCanceling(_) => expected
                .ambient_transparency
                .is_some_and(|expected| state.ambient_sound_mode_block() == Some(expected.block)),
            Self::GamingMode(enabled) => state.gaming_mode == Some(enabled),
            Self::AutoPowerOff(_) => expected
                .auto_power_off
                .is_some_and(|expected| state.auto_power_off == Some(expected)),
            Self::CaseFeatures(setting) => state.case_features == Some(setting),
            Self::SpatialAudio(_) | Self::SpatialAudioTracking(_) => expected
                .spatial_audio
                .is_some_and(|expected| state.spatial_audio == Some(expected)),
            Self::SpatialAudioContent(_) => expected
                .spatial_audio
                .is_some_and(|expected| state.spatial_audio == Some(expected)),
            Self::SoundLeakCompensation(enabled) => state.sound_leak_compensation == Some(enabled),
            Self::SurroundSound(enabled) => state.reported_surround_sound() == Some(enabled),
            Self::TouchLock(enabled) => state.touch_lock == Some(enabled),
            Self::CaseLanguage(language) => state.case_language == Some(language),
            Self::EasyChat(_) => expected
                .easy_chat
                .is_some_and(|expected| state.easy_chat == Some(expected)),
            Self::PressSensitivity(value) => state.press_sensitivity == Some(value),
            Self::Volume(volume) => state.volume == Some(volume),
            Self::VoicePrompt(enabled) => state.voice_prompt_enabled() == Some(enabled),
            Self::WearingDetection(enabled) => state.wearing_detection == Some(enabled),
            Self::TouchTone(enabled) => state.touch_tone_enabled() == Some(enabled),
            Self::A3959Submode(_setting) => expected.a3959_submode.is_some_and(|expected| {
                state.a3959_submode_controls_match(expected.setting, expected.controls)
            }),
            Self::FamilyButtonAction { .. } => expected
                .family_button
                .is_some_and(|expected| state.family_button_write_matches(expected)),
            Self::Equalizer(_) => expected
                .equalizer
                .is_some_and(|expected| state.equalizer_matches(expected)),
            Self::A3909CustomPreset(_) => {
                matches!(state.model, ModelDriver::A3909)
                    && state
                        .equalizer
                        .is_some_and(|setting| setting.preset_id == LEGACY_CUSTOM_PRESET_ID)
            }
            Self::ButtonAction { .. } => {
                if let Some(expected) = expected.paired_button {
                    state.paired_button_write_matches(expected)
                } else {
                    expected
                        .button
                        .is_some_and(|expected| state.button_write_matches(expected))
                }
            }
            Self::CallButtonAction { .. } => expected
                .paired_button
                .is_some_and(|expected| state.paired_button_write_matches(expected)),
            Self::DualButtonAction { button, .. } => expected.dual_button.is_some_and(|expected| {
                state.dual_button_write_matches(button, expected) == Some(true)
            }),
            // The power off action has no readable state; its acknowledgement
            // completes the command instead of a read-back.
            Self::PowerOff => false,
            // The reset has no readable setting and is accepted by the device
            // acknowledgement only; a state read never confirms it.
            Self::ResetButtons => false,
            Self::ButtonConfiguration(action) => {
                button_configuration_matches(action, state.settings.button_double_press)
            }
            Self::AmbientSoundModeCycle(cycle) => match expected.cycle {
                Some(expected) => state.ambient_sound_mode_cycle_matches(expected),
                None => state.settings.ambient_sound_mode_cycle == Some(cycle),
            },
            Self::LimitHighVolume { .. } | Self::LimitHighVolumeRefreshRate(_) => expected
                .limit_high_volume
                .is_some_and(|expected| state.settings.limit_high_volume == Some(expected)),
            Self::DualConnections(enabled) => state.dual_connections_enabled() == Some(enabled),
            Self::Ldac(enabled) => state.ldac_enabled() == Some(enabled),
            Self::AutoPlayPause(enabled) => state.settings.auto_play_pause == Some(enabled),
            Self::BatteryAlert(enabled) => state.settings.battery_alert == Some(enabled),
            Self::LowBatteryPrompt(enabled) => state.low_battery_prompt_enabled() == Some(enabled),
            Self::WearingTone(enabled) => state.settings.wearing_tone == Some(enabled),
            Self::AmbientSoundPrompt(enabled) => {
                state.settings.ambient_sound_prompt == Some(enabled)
            }
            Self::DolbyAudio(enabled) => state.settings.dolby_audio == Some(enabled),
            Self::SideTone(enabled) => state.side_tone == Some(enabled),
            Self::ButtonsEnabled(enabled) => state.buttons_enabled() == Some(enabled),
            Self::ColorfulLights(_) => expected
                .colorful_lights
                .is_some_and(|expected| expected.matches(state)),
            Self::VolumeBalance(_) => expected
                .volume_balance
                .is_some_and(|expected| expected.matches(state)),
            // An acknowledgement-only write never reaches read-back confirmation.
            Self::ImmersiveExperience(_) => false,
            Self::ExtendedSoundMode(_) => match expected.ambient_transparency {
                Some(expected) => state.ambient_sound_mode_block() == Some(expected.block),
                None => expected.extended_sound_mode.is_some_and(|expected| {
                    expected
                        .writable_controls
                        .is_none_or(|controls| state.extended_submode_controls_match(controls))
                        && state.extended_submode_matches(expected.setting)
                }),
            },
            Self::AncPersonalized(enabled) => state.anc_personalized_to_ear_canal_matches(enabled),
            Self::D1301(setting) => setting.matches(state),
        }
    }

    /// Whether the fresh state can support this write, before any frame is sent.
    ///
    /// The equalizer is unavailable with one earbud, and a write needs a state
    /// that reports every separately measured channel it confirms. LDAC is
    /// read-only with one earbud.
    pub(crate) fn write_admission(self, state: DeviceState) -> Option<ModelError> {
        match self {
            Self::SoundModeStrength(setting) if state.sound_mode != Some(setting.mode) => {
                Some(ModelError::SoundModeChanged {
                    expected: setting.mode,
                    observed: state.sound_mode,
                })
            }
            Self::Equalizer(setting) => {
                if !state.equalizer_write_available() {
                    return Some(ModelError::EqualizerUnavailable);
                }
                let expected = state.model.equalizer_expected_state(setting);
                if !state.reports_equalizer_channels(expected) {
                    return Some(ModelError::EqualizerUnavailable);
                }
                None
            }
            Self::A3909CustomPreset(_) => {
                if !state.equalizer_write_available() {
                    Some(ModelError::EqualizerUnavailable)
                } else {
                    None
                }
            }
            Self::Ldac(_) if !state.ldac_write_available() => Some(ModelError::LdacUnavailable),
            Self::ButtonAction {
                expected_tws: Some(expected),
                ..
            }
            | Self::FamilyButtonAction {
                expected_tws: Some(expected),
                ..
            } if state.tws_connected != Some(expected) => Some(ModelError::ButtonTwsChanged {
                expected,
                observed: state.tws_connected,
            }),
            _ => None,
        }
    }

    /// Whether only a matching empty acknowledgement accepts this target.
    pub(crate) fn confirms_with_ack(self) -> bool {
        matches!(self, Self::ResetButtons)
    }
}

/// Whether a read-back confirms the requested double-press configuration.
///
/// A disable request is confirmed only by the explicit disabled marker. An
/// unknown byte is reported as `None`, which never confirms a request.
fn button_configuration_matches(
    requested: Option<ButtonAction>,
    observed: Option<DoublePressConfiguration>,
) -> bool {
    match (requested, observed) {
        (None, Some(DoublePressConfiguration::Disabled)) => true,
        (Some(requested), Some(DoublePressConfiguration::Action(observed))) => {
            requested == observed
        }
        _ => false,
    }
}
