//! Device sessions over model drivers and pluggable transports.

#![forbid(unsafe_code)]

mod command;
mod command_impl;
mod command_types;
mod command_writes;
mod diagnostics;
mod machine;
mod machine_impl;
mod machine_protocol;
mod machine_types;
mod runner;

use std::sync::Arc;

pub(crate) use command::WriteTarget;
pub use command::{
    AlarmChange, CommandError, CommandId, CommandOutcome, CommandResult, DispatchError,
    PresetFieldMismatch, QuickPresetValues, SessionCommand,
};
pub use diagnostics::{DiagnosticCaptureError, DiagnosticExportError, DiagnosticRunError};
pub use machine::{
    ConnectionState, ReconnectPolicy, SessionView, UnidentifiedReason, UnidentifiedState,
};
pub use openscl4_diagnostics::{
    DiagnosticSession, PROBES, Probe, ProbeId, ProbeResult, ProbeStatus,
};
pub use openscl4_models::{
    A3954_BUTTONS, A3959MultiScene, A3959NoiseCancelingMode, A3959SoundModeSetting, AirPressure,
    Alarm, AlarmRepeat, AlarmWakeUpTune, AmbientNoiseCancelingMode, AmbientSoundModeCycle,
    AmbientSoundModeCycleState, AutoPowerOff, AutoPowerOffSetting, AutoStopTimer,
    AutoStopTimerSetting, Button, ButtonAction, CaseFeatures, CaseLanguage, ColorfulLights,
    ColorfulLightsMode, ColorfulLightsSetting, DISABLED_ACTION, DeviceState,
    DoublePressConfiguration, DualButton, DualButtonConfiguration, DualButtonStatus,
    DualConnectionsPeer, EasyChat, EasyChatSetting, EasyChatWaitTime, EqualizerSetting,
    FamilyButton, Gesture, HostDevice, LimitHighVolume, ListeningMode, ModelDriver, PairedState,
    PeerId, PostSleepAudio, RgbColor, SettingsSnapshot, SleepAudio, SleepControlWrite, SoundMode,
    SoundModeSetting, SpatialAudioCommand, SpatialAudioMode, SpatialAudioMusicMode,
    SpatialAudioState, SpatialAudioWrite, TransparencyMode, TwsStatus, VolumeLimitRefreshRate,
    d1301::D1301Setting, registry,
};
use openscl4_protocol::{DecodeError, EncodeError};
use openscl4_transport::TransportError;
pub use runner::{DiagnosticCapture, PendingCommand, SessionHandle, SessionRunner};

/// Stage at which an I/O operation can fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoStage {
    /// Opening the transport.
    Connect,
    /// Transmitting a request.
    Send,
    /// Receiving a frame or waiting for its response.
    Receive,
    /// Releasing the transport.
    Close,
}

/// Typed session failure, without device identifiers or raw frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SessionError {
    /// A transport operation failed.
    #[error("transport failed during {stage:?}: {error}")]
    Transport {
        /// The failed operation.
        stage: IoStage,
        /// Its classified transport error.
        error: TransportError,
    },
    /// A deadline expired.
    #[error("session timed out during {0:?}")]
    Timeout(IoStage),
    /// A request could not be encoded.
    #[error(transparent)]
    Encode(#[from] EncodeError),
    /// A model response did not produce a state.
    #[error(transparent)]
    Model(#[from] openscl4_models::ModelError),
    /// The session ended before a requested observation became available.
    #[error("session closed")]
    Closed,
}

/// Notifications published separately from the last known state.
// The command outcome carries the confirmed snapshot every subscriber needs;
// a box would tax every construction site for a few hundred bytes on the
// internal event channel.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum SessionEvent {
    /// An updated connection state or confirmed device snapshot.
    ViewChanged(Arc<SessionView>),
    /// A frame was rejected without exposing its bytes.
    FrameRejected(DecodeError),
    /// Closing the transport failed. The final snapshot keeps any earlier failure.
    CleanupFailed(SessionError),
    /// The device confirmation or failure for an accepted command.
    CommandCompleted {
        /// The accepted command.
        id: CommandId,
        /// The command result, also sent directly to its submitter.
        result: CommandResult,
    },
}
