//! The model error type shared by the model drivers.

use crate::SoundMode;

/// A model probe or state response that cannot be used by the pilot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ModelError {
    /// The identity payload does not have the supported wire layout.
    #[error("invalid device identity response")]
    InvalidIdentity,
    /// The serial names a model family whose public code needs a discriminating
    /// feature this probe does not carry, so the session stays read-only.
    #[error("ambiguous device model")]
    AmbiguousModel,
    /// The serial prefix is outside the supported registry.
    #[error("unknown device model")]
    UnknownModel,
    /// The state payload does not contain the model's measured fields.
    #[error("incomplete device state response")]
    IncompleteState,
    /// A battery level is outside its model scale.
    #[error("invalid device battery level")]
    InvalidBattery,
    /// The device returned an unrecognized mode.
    #[error("unknown device sound mode")]
    UnknownSoundMode,
    /// The selected mode or its controls do not match the measured write format.
    #[error("unsupported device sound mode write")]
    InvalidSoundModeWrite,
    /// The device changed sound mode before a strength-only write.
    #[error(
        "sound mode changed before the strength write (expected {expected:?}, observed {observed:?})"
    )]
    SoundModeChanged {
        /// Mode whose strength the caller changed.
        expected: SoundMode,
        /// Mode reported by the fresh device state.
        observed: Option<SoundMode>,
    },
    /// The selected curve does not match the measured equalizer write format.
    #[error("unsupported device equalizer write")]
    InvalidEqualizerWrite,
    /// The equalizer is unavailable in the confirmed TWS state.
    #[error("device equalizer is unavailable in the current TWS state")]
    EqualizerUnavailable,
    /// The selected button gesture, action or layout is not writable.
    #[error("unsupported device button action write")]
    InvalidButtonWrite,
    /// The confirmed state cannot support a single-frame button action write.
    ///
    /// A disabled button, an unrecognized enabled flag or an unrecognized TWS
    /// status would need the separate `04 83` frame to express the change.
    #[error("device button state is unavailable for a single-frame change")]
    ButtonUnavailable,
    /// The fresh state selects a different button-action half from the caller.
    #[error("TWS changed before the gesture write (expected {expected}, observed {observed:?})")]
    ButtonTwsChanged {
        /// TWS state from the snapshot that selected the action half.
        expected: bool,
        /// TWS state in the response immediately before the write.
        observed: Option<bool>,
    },
    /// The device does not register the reset-buttons action.
    #[error("unsupported device button reset")]
    InvalidButtonReset,
    /// The device does not report a writable gaming-mode flag.
    #[error("unsupported device gaming mode write")]
    InvalidGamingModeWrite,
    /// The device does not report a writable auto power off value.
    #[error("unsupported device auto power off write")]
    InvalidAutoPowerOffWrite,
    /// The device does not support the write-only immersive experience.
    #[error("unsupported device immersive experience write")]
    InvalidImmersiveExperienceWrite,
    /// The state does not report a recognized value for a field the write needs.
    #[error("the {0} field is not a recognized device value")]
    UnknownSoundModeField(&'static str),
    /// The device does not support the P40i ear-canal ANC write.
    #[error("unsupported device ear-canal ANC write")]
    InvalidAncPersonalizedWrite,
    /// The device does not report writable spatial-audio controls.
    #[error("unsupported device spatial audio write")]
    InvalidSpatialAudioWrite,
    /// The device does not report a writable spatial-audio content profile.
    #[error("unsupported device spatial audio content write")]
    InvalidSpatialAudioContentWrite,
    /// The device does not report writable case-feature toggles.
    #[error("unsupported device case features write")]
    InvalidCaseFeaturesWrite,
    /// The device does not report a writable sound leak compensation flag.
    #[error("unsupported device sound leak compensation write")]
    InvalidSoundLeakCompensationWrite,
    /// The device does not report a writable case language.
    #[error("unsupported device case language write")]
    InvalidCaseLanguageWrite,
    /// The device does not report a writable Easy Chat value, or the confirmed
    /// state does not carry recognized values for the field a one-field change
    /// has to preserve.
    #[error("unsupported device Easy Chat write")]
    InvalidEasyChatWrite,
    /// The requested press sensitivity is outside the documented scale.
    #[error("unsupported device press sensitivity write")]
    InvalidPressSensitivityWrite,
    /// The device does not report a writable wearing-detection flag.
    #[error("unsupported device wearing detection write")]
    InvalidWearingDetectionWrite,
    /// The device does not register the requested noise-canceling sub-mode, or
    /// the confirmed state does not carry the shared ambient block.
    #[error("unsupported device noise-canceling sub-mode write")]
    InvalidNoiseCancelingModeWrite,
    /// The device does not register the requested transparency sub-mode, or the
    /// confirmed state does not carry the shared ambient block.
    #[error("unsupported device transparency sub-mode write")]
    InvalidTransparencyModeWrite,
    /// The device does not report a writable touch-tone flag.
    #[error("unsupported device touch tone write")]
    InvalidTouchToneWrite,
    /// The TWS status fields do not match the supported wire values.
    #[error("invalid device TWS status")]
    InvalidTwsStatus,
    /// The sub-mode needs the ordered legacy sound-mode migration sequence,
    /// which the one-command session contract cannot express.
    #[error("the {0} change needs the legacy ordered sound-mode migration")]
    AncSubmodeMigration(&'static str),
    /// The device does not report a writable volume or the value is out of range.
    #[error("unsupported device volume write")]
    InvalidVolumeWrite,
    /// The device does not report a writable voice prompt flag.
    #[error("unsupported device voice prompt write")]
    InvalidVoicePromptWrite,
    /// The model does not implement the power off action.
    #[error("unsupported device power off action")]
    InvalidPowerOffAction,
    /// The separately reported LDAC response does not carry a flag.
    #[error("invalid device LDAC state response")]
    InvalidLdacState,
    /// The device does not report a writable button configuration.
    #[error("unsupported device button configuration write")]
    InvalidButtonConfigurationWrite,
    /// The device does not report a writable ambient sound mode cycle.
    #[error("unsupported device ambient sound mode cycle write")]
    InvalidAmbientSoundModeCycleWrite,
    /// The device does not report a writable high-volume limiter.
    #[error("unsupported device high-volume limiter write")]
    InvalidLimitHighVolumeWrite,
    /// The device does not report a writable dual-connections flag.
    #[error("unsupported device dual connections write")]
    InvalidDualConnectionsWrite,
    /// A peer-list page does not follow the measured container layout.
    #[error("invalid device dual connections peer page")]
    InvalidDualConnectionsPage,
    /// The device cannot address the requested peer position.
    #[error("invalid device dual connections peer")]
    InvalidDualConnectionsPeer,
    /// The device does not report a writable LDAC flag.
    #[error("unsupported device LDAC write")]
    InvalidLdacWrite,
    /// The device does not report a writable auto play/pause flag.
    #[error("unsupported device auto play/pause write")]
    InvalidAutoPlayPauseWrite,
    /// The device does not report a writable battery notice flag.
    #[error("unsupported device battery notice write")]
    InvalidBatteryAlertWrite,
    /// The device does not report a writable low battery prompt flag.
    #[error("unsupported device low battery prompt write")]
    InvalidLowBatteryPromptWrite,
    /// The device does not report a writable wearing-tone flag.
    #[error("unsupported device wearing tone write")]
    InvalidWearingToneWrite,
    /// The device does not report a writable ambient sound mode prompt flag.
    #[error("unsupported device ambient sound prompt write")]
    InvalidAmbientSoundPromptWrite,
    /// The device does not report a writable Dolby Audio flag.
    #[error("unsupported device Dolby Audio write")]
    InvalidDolbyAudioWrite,
    /// The device does not report a writable side tone flag.
    #[error("unsupported device side tone write")]
    InvalidSideToneWrite,
    /// The device does not report a writable surround sound flag.
    #[error("unsupported device surround sound write")]
    InvalidSurroundSoundWrite,
    /// The device does not report a writable touch lock flag.
    #[error("unsupported device touch lock write")]
    InvalidTouchLockWrite,
    /// The device does not report a writable buttons-enabled flag.
    #[error("unsupported device buttons write")]
    InvalidButtonsEnabledWrite,
    /// The selected colorful-light field or its state is not writable.
    #[error("unsupported device colorful lights write")]
    InvalidColorfulLightsWrite,
    /// The selected volume balance or its state is not writable.
    #[error("unsupported device volume balance write")]
    InvalidVolumeBalanceWrite,
    /// The confirmed state cannot support an LDAC write because only one earbud
    /// is connected.
    #[error("device LDAC state is unavailable for a write")]
    LdacUnavailable,
    /// A state field carries an unrecognized value.
    #[error("invalid device state value")]
    InvalidStateValue,
    /// The selected D1301 sleep setting does not match the measured write format.
    #[error("unsupported device sleep setting write")]
    InvalidSleepSettingWrite,
    /// The selected timer, alarm or post-sleep operation is not supported here.
    #[error("unsupported device sleep operation")]
    InvalidSleepOperation,
    /// A `15 85` body is neither a confirmed timer write nor a confirmed action write.
    #[error("invalid device sleep control write")]
    InvalidSleepControl,
    /// The requested alarm record is outside the measured write format.
    #[error("unsupported device alarm write")]
    InvalidAlarmWrite,
    /// An auto-stop timer reply or requested value is outside the measured format.
    #[error("invalid device auto stop timer")]
    InvalidAutoStopTimer,
    /// An alarm list does not consist of whole measured records.
    #[error("invalid device alarm list")]
    InvalidAlarmList,
    /// A firmware string does not follow the reported version format.
    #[error("invalid device firmware version")]
    InvalidFirmware,
}
