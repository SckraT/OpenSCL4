//! Typed values of the modular-session bridge.
//!
//! Every value here is a boundary shape: it carries confirmed session data to
//! Kotlin and maps the session's typed failures onto a small, stable surface.
//! The mappings are total — a new inner variant fails to compile here instead of
//! turning into an untyped string.

use openscl4_session::{
    CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError, IoStage,
    SessionError, SessionView, SoundMode, UnidentifiedReason,
};
use openscl4_transport::TransportError;

/// Battery percentages reported by the device.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularBattery {
    /// Battery percentage for a model with a single battery.
    pub device: Option<i32>,
    /// Left earbud percentage.
    pub left: Option<i32>,
    /// Right earbud percentage.
    pub right: Option<i32>,
    /// Charging case percentage.
    pub case: Option<i32>,
}

/// Sound mode reported by the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularSoundMode {
    /// Normal sound.
    Normal,
    /// Active noise canceling.
    NoiseCanceling,
    /// Transparency.
    Transparency,
    /// Airplane mode.
    AirplaneMode,
}

impl ModularSoundMode {
    pub const fn from_sound_mode(mode: SoundMode) -> Self {
        match mode {
            SoundMode::Normal => Self::Normal,
            SoundMode::NoiseCanceling => Self::NoiseCanceling,
            SoundMode::Transparency => Self::Transparency,
            SoundMode::AirplaneMode => Self::AirplaneMode,
        }
    }
}

/// Confirmed device state of the current connection.
///
/// Only the model and firmware identify the device; addresses, serials and peer
/// names never cross this boundary.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularSnapshot {
    /// Public model code, for example `A3954`.
    pub model: String,
    /// Reported firmware version, when the measured state carries one.
    pub firmware: Option<String>,
    /// Reported battery percentages.
    pub battery: ModularBattery,
    /// Whether the battery is charging, when the model reports it.
    pub charging: Option<bool>,
    /// Current sound mode, when the model reports one.
    pub mode: Option<ModularSoundMode>,
    /// Position of the mode on the device's sound-mode scale, when it has one.
    pub mode_position: Option<i32>,
}

/// One published revision of the session.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularSessionView {
    /// Revision of the confirmed snapshot; increases with every update.
    pub revision: u64,
    /// Generation of the current connection attempt, starting with one.
    pub generation: u64,
    /// Current connection state.
    pub connection: ModularConnection,
}

/// Why a session is read-only: its identity or measured state was not recognized.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularReadOnlyReason {
    /// The identity names no registered model.
    UnknownIdentity,
    /// The state names a family whose public code needs unavailable connection metadata.
    AmbiguousModel,
    /// The registered model's state did not match its measured format.
    IncompatibleState,
}

/// Typed connection state of the modular session.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularConnection {
    /// The transport, identity or initial state read is in progress.
    Connecting,
    /// A validated state response established a writable session.
    Ready {
        /// Confirmed state of the device.
        snapshot: ModularSnapshot,
    },
    /// Recovery is in progress and the last confirmed snapshot is still available.
    Reconnecting {
        /// Last confirmed state before the link was lost.
        last_confirmed: ModularSnapshot,
        /// Why recovery started.
        failure: ModularSessionFailure,
    },
    /// The device can be read safely but not driven.
    ReadOnly {
        /// Why only reads are available.
        reason: ModularReadOnlyReason,
        /// Registered model code, when the identity named one.
        model: Option<String>,
        /// Last confirmed snapshot, when an earlier connection had one.
        last_confirmed: Option<ModularSnapshot>,
    },
    /// The device confirmed a power-off action and the session waits for the link to end.
    PoweringOff,
    /// The device powered off and the link ended as expected.
    PoweredOff,
    /// The session released its link after an explicit close.
    Closed,
    /// The session ended with a typed failure.
    Failed {
        /// Cause of the failure.
        failure: ModularSessionFailure,
        /// Last confirmed snapshot, retained through link loss.
        last_confirmed: Option<ModularSnapshot>,
    },
}

/// Stage at which a session I/O operation failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularIoStage {
    /// Opening the transport.
    Connect,
    /// Transmitting a request.
    Send,
    /// Receiving a frame or its response.
    Receive,
    /// Releasing the transport.
    Close,
}

/// Classified transport failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularTransportFailure {
    /// The connection was lost.
    Disconnected,
    /// The link was closed.
    Closed,
    /// No connected device matched the selection.
    DeviceNotFound,
    /// More than one connected device matched the selection.
    AmbiguousDevice,
    /// Bluetooth access was denied.
    AccessDenied,
    /// The Bluetooth connection is in use.
    Busy,
    /// The requested transport is unavailable.
    Unavailable,
    /// An unclassified transport I/O failure.
    Io,
}

/// Typed session failure without device identifiers or raw frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularSessionFailure {
    /// A transport operation failed.
    Transport {
        /// Failed operation.
        stage: ModularIoStage,
        /// Classified transport failure.
        failure: ModularTransportFailure,
    },
    /// A deadline expired.
    Timeout {
        /// Operation whose deadline expired.
        stage: ModularIoStage,
    },
    /// A request could not be encoded.
    Encode,
    /// A model response did not produce a state.
    Model,
    /// The session ended before a requested observation became available.
    Closed,
}

/// Why the session refused a command before sending it.
///
/// Mirrors every typed dispatch rejection of the modular core.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularRejection {
    /// The session has not completed its initial state read.
    NotReady,
    /// The bounded command queue is full.
    QueueFull,
    /// The session is closing or has ended.
    Closed,
    /// The device identity or state is not recognized; only safe reads are available.
    ReadOnly,
    /// The connected model does not support the requested setting.
    UnsupportedSetting,
    /// The confirmed device state makes the requested setting unavailable.
    UnavailableSetting,
    /// A submitted value is outside the writable range of the setting.
    InvalidValue,
    /// The model has no measured confirmation contract for the action.
    UnconfirmedAction,
    /// No complete peer list is confirmed for the current connection.
    PeerListUnavailable,
    /// The requested peer is not in the confirmed peer list.
    PeerNotFound,
    /// The command expired before it could be sent.
    ExpiredInQueue,
    /// The bridge cannot express the requested sound mode as a measured write.
    UnsupportedSoundMode,
}

impl From<DispatchError> for ModularRejection {
    fn from(error: DispatchError) -> Self {
        match error {
            DispatchError::NotReady => Self::NotReady,
            DispatchError::QueueFull => Self::QueueFull,
            DispatchError::Closed => Self::Closed,
            DispatchError::ReadOnly => Self::ReadOnly,
            DispatchError::UnsupportedEqualizer | DispatchError::UnsupportedButtonConfiguration => {
                Self::UnsupportedSetting
            }
            DispatchError::EqualizerUnavailable
            | DispatchError::ButtonsUnavailable
            | DispatchError::LdacUnavailable
            | DispatchError::ColorfulLightsUnavailable
            | DispatchError::VolumeBalanceUnavailable
            | DispatchError::WearingDetectionUnavailable
            | DispatchError::TouchToneUnavailable
            | DispatchError::AmbientSoundModeCycleUnavailable => Self::UnavailableSetting,
            DispatchError::InvalidEqualizer => Self::InvalidValue,
            DispatchError::UnconfirmedPeerAction => Self::UnconfirmedAction,
            DispatchError::PeerListUnavailable => Self::PeerListUnavailable,
            DispatchError::PeerNotFound => Self::PeerNotFound,
        }
    }
}

/// Typed failure of an accepted command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularCommandFailure {
    /// The session ended with a session failure before the write was attempted.
    Session {
        /// Cause of the failure.
        failure: ModularSessionFailure,
    },
    /// A read needed to decide the operation timed out; no write was attempted.
    ReadTimeout {
        /// Cause of the failure.
        failure: ModularSessionFailure,
    },
    /// The device link was lost before the command could be confirmed.
    Disconnected,
    /// The write may have reached the device, but its confirmation was interrupted.
    ConfirmationInterrupted {
        /// Cause of the interruption.
        failure: ModularSessionFailure,
    },
    /// The device did not confirm the requested value.
    Unconfirmed,
}

impl From<CommandError> for ModularCommandFailure {
    fn from(error: CommandError) -> Self {
        match error {
            CommandError::QueueTimeout => Self::Unconfirmed,
            CommandError::Model(_) | CommandError::RejectedBeforeWrite(_) => Self::Unconfirmed,
            CommandError::ReadTimeout(error) => Self::ReadTimeout {
                failure: session_failure(error),
            },
            CommandError::Disconnected => Self::Disconnected,
            CommandError::Unconfirmed(error) => Self::ConfirmationInterrupted {
                failure: session_failure(error),
            },
            CommandError::Session(error) => Self::Session {
                failure: session_failure(error),
            },
            CommandError::GamingModeMismatch { .. }
            | CommandError::AcknowledgementAmbiguous { .. }
            | CommandError::ButtonActionMismatch { .. }
            | CommandError::ButtonMismatch { .. }
            | CommandError::AutoPowerOffMismatch { .. }
            | CommandError::VolumeMismatch { .. }
            | CommandError::ButtonsEnabledMismatch { .. }
            | CommandError::ColorfulLightsMismatch { .. }
            | CommandError::VolumeBalanceMismatch { .. }
            | CommandError::VoicePromptMismatch { .. }
            | CommandError::LimitHighVolumeMismatch { .. }
            | CommandError::ButtonConfigurationMismatch { .. }
            | CommandError::AmbientSoundModeCycleMismatch { .. }
            | CommandError::Unavailable
            | CommandError::WearingDetectionMismatch { .. }
            | CommandError::TouchToneMismatch { .. }
            | CommandError::SoundModeSettingMismatch { .. }
            | CommandError::FamilyButtonMismatch { .. }
            | CommandError::DualConnectionsMismatch { .. }
            | CommandError::PowerOffUnconfirmed
            | CommandError::PeerListUnavailable
            | CommandError::PeerListMismatch { .. }
            | CommandError::PeerListChanged
            | CommandError::TooManyConnectedPeers
            | CommandError::FlagMismatch { .. }
            | CommandError::LdacMismatch { .. }
            | CommandError::CaseFeaturesMismatch { .. }
            | CommandError::SpatialAudioMismatch { .. }
            | CommandError::SpatialAudioContentMismatch { .. }
            | CommandError::SpatialAudioTrackingMismatch { .. }
            | CommandError::SoundLeakCompensationMismatch { .. }
            | CommandError::CaseLanguageMismatch { .. }
            | CommandError::EasyChatMismatch { .. }
            | CommandError::PressSensitivityMismatch { .. }
            | CommandError::SleepSettingMismatch { .. }
            | CommandError::AutoStopTimerMismatch { .. }
            | CommandError::AlarmMismatch { .. }
            | CommandError::AlarmUnavailable { .. }
            | CommandError::ModeMismatch { .. }
            | CommandError::AmbientModeMismatch { .. }
            | CommandError::AmbientNoiseCancelingMismatch { .. }
            | CommandError::ExtendedSoundModeMismatch { .. }
            | CommandError::TransparencyModeMismatch { .. }
            | CommandError::AncPersonalizedMismatch { .. }
            | CommandError::PresetMismatch { .. }
            | CommandError::PresetInterrupted { .. } => Self::Unconfirmed,
        }
    }
}

/// Result of one accepted sound-mode write.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularWriteResult {
    /// A fresh read-back confirmed the requested mode.
    Applied {
        /// Confirmed snapshot that carries the requested mode.
        snapshot: ModularSnapshot,
    },
    /// The device already reported the requested mode; no frame was sent.
    AlreadyInState {
        /// Confirmed snapshot that carries the requested mode.
        snapshot: ModularSnapshot,
    },
    /// The device acknowledged an action that has no readable confirmation.
    Accepted {
        /// Confirmed snapshot of the acknowledged state.
        snapshot: ModularSnapshot,
    },
    /// The session refused the write before sending it.
    Rejected {
        /// Why the write was refused.
        reason: ModularRejection,
    },
    /// The write was accepted but did not complete.
    Failed {
        /// Why the write did not complete.
        failure: ModularCommandFailure,
    },
    /// The session returned an outcome the sound-mode write cannot produce.
    UnsupportedOutcome,
}

impl From<CommandOutcome> for ModularWriteResult {
    fn from(outcome: CommandOutcome) -> Self {
        match outcome {
            CommandOutcome::Applied(state) => Self::Applied {
                snapshot: snapshot_from_state(state),
            },
            CommandOutcome::AlreadyInState(state) => Self::AlreadyInState {
                snapshot: snapshot_from_state(state),
            },
            CommandOutcome::Accepted(state) => Self::Accepted {
                snapshot: snapshot_from_state(state),
            },
            // The mode write never produces a targeted read or a preset outcome.
            CommandOutcome::AutoStopTimer(_) | CommandOutcome::Alarms(_) => {
                Self::UnsupportedOutcome
            }
        }
    }
}

/// Both writes of the reversible mode cycle.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularModeCycle {
    /// The write that changed the mode.
    pub changed: ModularWriteResult,
    /// The write that restored the original mode.
    pub restored: ModularWriteResult,
}

/// Lifecycle failure of the bridge service.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum ModularServiceError {
    /// A session is already open in this service.
    #[error("a modular session is already open")]
    AlreadyOpen,
    /// No session is open in this service.
    #[error("no modular session is open")]
    NotOpen,
    /// The session has not published a confirmed device state yet.
    #[error("the modular session is not ready")]
    NotReady,
    /// The bridge could not start its asynchronous runtime.
    #[error("the modular bridge runtime is unavailable")]
    RuntimeUnavailable,
    /// The session could not be closed cleanly.
    #[error("the modular session did not close cleanly")]
    CloseFailed {
        /// Cause of the failed close.
        failure: ModularSessionFailure,
    },
    /// The connected device does not report the sound-mode scale.
    #[error("the connected device cannot write its sound mode")]
    SoundModeUnavailable,
    /// The reported mode cannot be expressed as a measured write.
    #[error("the reported sound mode cannot be written")]
    SoundModeUnsupported,
}

/// Failure of a foreign session listener.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum ModularListenerError {
    /// The foreign listener rejected the update.
    #[error("the foreign modular session listener rejected the update")]
    Rejected,
}

impl From<uniffi::UnexpectedUniFFICallbackError> for ModularListenerError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Rejected
    }
}

/// Maps a confirmed device state onto the boundary snapshot.
pub fn snapshot_from_state(state: DeviceState) -> ModularSnapshot {
    ModularSnapshot {
        model: state.model.code().to_owned(),
        firmware: state
            .firmware_device
            .or(state.firmware_left)
            .or(state.firmware_right)
            .or(state.firmware_case)
            .map(|version| version.to_string()),
        battery: ModularBattery {
            device: state.battery.device.map(i32::from),
            left: state.battery.left.map(i32::from),
            right: state.battery.right.map(i32::from),
            case: state.battery.case.map(i32::from),
        },
        charging: state.battery_charging,
        mode: state.sound_mode.map(ModularSoundMode::from_sound_mode),
        mode_position: state
            .sound_mode_setting()
            .map(|setting| i32::from(setting.position)),
    }
}

/// Maps one published session revision onto the boundary view.
pub fn view_from_session(view: &SessionView) -> ModularSessionView {
    use ModularConnection::{
        Closed, Connecting, Failed, PoweredOff, PoweringOff, ReadOnly, Ready, Reconnecting,
    };

    let connection = match view.connection {
        ConnectionState::Connecting
        | ConnectionState::ProbingIdentity
        | ConnectionState::ProbingState(_)
        | ConnectionState::SyncingLdac(_)
        | ConnectionState::SyncingState(_) => Connecting,
        ConnectionState::Ready(state) => Ready {
            snapshot: snapshot_from_state(state),
        },
        ConnectionState::Reconnecting {
            last_confirmed,
            reason,
        } => Reconnecting {
            last_confirmed: snapshot_from_state(last_confirmed),
            failure: session_failure(reason),
        },
        ConnectionState::Unidentified(state) => ReadOnly {
            reason: read_only_reason(state.reason),
            model: state.model.map(|model| model.code().to_owned()),
            last_confirmed: view.last_confirmed.map(snapshot_from_state),
        },
        ConnectionState::PoweringOff => PoweringOff,
        ConnectionState::PoweredOff => PoweredOff,
        ConnectionState::Closed => Closed,
        ConnectionState::Failed(failure) => Failed {
            failure: session_failure(failure),
            last_confirmed: view.last_confirmed.map(snapshot_from_state),
        },
    };
    ModularSessionView {
        revision: view.revision,
        generation: view.generation,
        connection,
    }
}

/// Maps the session's typed failure onto the boundary failure.
pub fn session_failure(failure: SessionError) -> ModularSessionFailure {
    match failure {
        SessionError::Transport { stage, error } => ModularSessionFailure::Transport {
            stage: io_stage(stage),
            failure: transport_failure(error),
        },
        SessionError::Timeout(stage) => ModularSessionFailure::Timeout {
            stage: io_stage(stage),
        },
        SessionError::Encode(_) => ModularSessionFailure::Encode,
        SessionError::Model(_) => ModularSessionFailure::Model,
        SessionError::Closed => ModularSessionFailure::Closed,
    }
}

const fn io_stage(stage: IoStage) -> ModularIoStage {
    match stage {
        IoStage::Connect => ModularIoStage::Connect,
        IoStage::Send => ModularIoStage::Send,
        IoStage::Receive => ModularIoStage::Receive,
        IoStage::Close => ModularIoStage::Close,
    }
}

const fn transport_failure(failure: TransportError) -> ModularTransportFailure {
    match failure {
        TransportError::Disconnected => ModularTransportFailure::Disconnected,
        TransportError::Closed => ModularTransportFailure::Closed,
        TransportError::DeviceNotFound => ModularTransportFailure::DeviceNotFound,
        TransportError::AmbiguousDevice => ModularTransportFailure::AmbiguousDevice,
        TransportError::AccessDenied => ModularTransportFailure::AccessDenied,
        TransportError::Busy => ModularTransportFailure::Busy,
        TransportError::Unavailable => ModularTransportFailure::Unavailable,
        TransportError::Io => ModularTransportFailure::Io,
        // The transport error is non-exhaustive; an unclassified platform
        // failure keeps the typed `Io` classification.
        _ => ModularTransportFailure::Io,
    }
}

const fn read_only_reason(reason: UnidentifiedReason) -> ModularReadOnlyReason {
    match reason {
        UnidentifiedReason::UnknownIdentity => ModularReadOnlyReason::UnknownIdentity,
        UnidentifiedReason::AmbiguousModel => ModularReadOnlyReason::AmbiguousModel,
        UnidentifiedReason::IncompatibleState => ModularReadOnlyReason::IncompatibleState,
    }
}
