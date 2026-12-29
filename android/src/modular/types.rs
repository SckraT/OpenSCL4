//! Typed values of the modular-session bridge.
//!
//! Every value here is a boundary shape: it carries confirmed session data to
//! Kotlin and maps the session's typed failures onto a small, stable surface.
//! The mappings are total — a new inner variant fails to compile here instead of
//! turning into an untyped string.

use std::fmt;

use openscl4_models::{
    EQUALIZER_BANDS, EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN, EqualizerSetting, ModelError,
    PostSleepAudio, SleepAudio, SoundModeSetting,
};
use openscl4_session::{
    CommandError, ConnectionState, DeviceState, DispatchError, IoStage, QuickPresetValues,
    SessionError, SessionView, SoundMode, UnidentifiedReason,
};
use openscl4_transport::TransportError;
use openscq30_lib::client::catalog::Readout;

use super::catalog::{ModularCatalogEntry, catalog_from_state};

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

    /// The session spelling of this mode.
    pub const fn to_sound_mode(self) -> SoundMode {
        match self {
            Self::Normal => SoundMode::Normal,
            Self::NoiseCanceling => SoundMode::NoiseCanceling,
            Self::Transparency => SoundMode::Transparency,
            Self::AirplaneMode => SoundMode::AirplaneMode,
        }
    }
}

/// Whether the confirmed state admits a write of one setting.
///
/// The adapter derives this from the shared core: the model's declared
/// capabilities and the confirmed [`DeviceState`] admission rules decide it,
/// never a client-side copy. The Kotlin surface only renders the value and the
/// reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularAvailability {
    /// The value is shown and a write is admitted in the current state.
    Available,
    /// The value is shown, but the current state cannot confirm a write.
    ReadOnly {
        /// Why the write is not admitted now.
        reason: ModularAvailabilityReason,
    },
    /// The current state reports no usable value for the setting.
    Unavailable {
        /// Why there is no usable value.
        reason: ModularAvailabilityReason,
    },
}

/// Why a setting has no writable value in the confirmed state.
///
/// The variants name the public core predicate that decided the admission: the
/// adapter does not derive a reason of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularAvailabilityReason {
    /// The model's registered session operations do not include this write.
    ModelWithoutWrite,
    /// The confirmed state does not report the setting.
    NotReported,
    /// The core predicate that admits the write (`equalizer_write_available`,
    /// `ldac_write_available`) is false for the confirmed state.
    WriteNotAdmitted,
}

/// One measured sound mode and its position on the device's scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularSoundModeSetting {
    /// The sound mode.
    pub mode: ModularSoundMode,
    /// Position on the device's measured scale.
    pub position: i32,
}

/// Confirmed equalizer curve and the current write admission.
///
/// Gains are in tenths of a decibel, from the lowest measured band, exactly as
/// the shared core reports them. Only the bands the model carries are exposed.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularEqualizer {
    /// The preset the curve belongs to, such as the custom-profile marker.
    pub preset_id: u16,
    /// Band gains from the lowest band, in tenths of a decibel.
    pub gains_tenths: Vec<i32>,
    /// Lowest writable gain, in tenths of a decibel.
    pub min_gain_tenths: i32,
    /// Highest writable gain, in tenths of a decibel.
    pub max_gain_tenths: i32,
    /// Whether the current state admits an equalizer write.
    pub availability: ModularAvailability,
}

/// Confirmed value of a boolean setting and whether it can be written now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularToggleSetting {
    /// The reported value.
    pub enabled: bool,
    /// Whether the current state admits a write.
    pub availability: ModularAvailability,
}

/// One remembered multipoint source of the confirmed connection.
///
/// The identity is an opaque token allocated by this bridge for one remembered
/// peer. It stays the same while the device reorders its list and is never the
/// peer's address or name; the session resolves the token back to its private
/// [`openscl4_models::PeerId`] and rejects a token the confirmed list no longer
/// holds before sending a frame. The source name is only a sanitized display
/// label from the device's peer record; it never identifies the addressed peer
/// and is redacted from `Debug` and diagnostic forms.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct ModularPeer {
    /// Opaque service-local identity of the remembered peer.
    pub id: u64,
    /// Whether the device reports this source as currently connected.
    pub connected: bool,
    /// Whether the confirmed list identifies this source as this phone's control.
    ///
    /// `Some(true)` is only the unique connected source whose sanitized label
    /// matches the phone's own Bluetooth adapter name. `Some(false)` is a
    /// disconnected source or a connected source confirmed to be another device
    /// once that unique match exists. `None` means the identity is unresolved
    /// (the phone may have been renamed, a name is unavailable, or duplicate
    /// connected names match the local name), so the UI warns before Disconnect
    /// instead of assuming the source is another device.
    pub controls_this_device: Option<bool>,
    /// Sanitized label the UI can show for this source; presentation only.
    ///
    /// Missing when the device reported an empty, malformed or oversized name;
    /// the UI then uses its localized fallback instead of raw bytes.
    pub source_name: Option<String>,
}

impl fmt::Debug for ModularPeer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModularPeer")
            .field("id", &self.id)
            .field("connected", &self.connected)
            .field("controls_this_device", &self.controls_this_device)
            .field(
                "source_name",
                &self.source_name.as_ref().map(|_| "<redacted-source-name>"),
            )
            .finish()
    }
}

/// One user action on a remembered multipoint source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularPeerAction {
    /// Remove the source from the remembered list.
    Forget,
    /// Connect the remembered source.
    Connect,
    /// Disconnect the remembered source without forgetting it.
    Disconnect,
}

/// One quick preset field submitted to the session.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularQuickPreset {
    /// A positioned sound-mode change, when the preset changes the mode.
    pub sound_mode: Option<ModularSoundModeSetting>,
    /// An equalizer curve change, when the preset changes the curve.
    pub equalizer: Option<ModularEqualizerWrite>,
}

/// One equalizer curve a quick preset writes.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularEqualizerWrite {
    /// The preset the curve belongs to; the custom-profile marker writes a
    /// user curve.
    pub preset_id: u16,
    /// Band gains from the lowest band, in tenths of a decibel.
    pub gains_tenths: Vec<i32>,
}

/// Why the local profile store read-out is unavailable, when the store exists but cannot be read.
///
/// A missing store is the empty library of a fresh install, not a failure.
/// Every existing but unreadable, newer-schema or damaged store keeps its typed
/// cause on the snapshot instead of looking like an empty library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularProfileStoreFailure {
    /// The store file could not be opened or parsed.
    Unreadable,
    /// The store declares a schema version this client does not know.
    UnsupportedVersion,
    /// The store carries invalid profile or preset data.
    InvalidData,
}

/// Confirmed device state of the current connection.
///
/// The device's public identity consists of its model and firmware. Addresses
/// and serials stay inside the bridge. Multipoint peers can carry sanitized
/// UI display labels under ADR-0006; diagnostics omit those labels. Setting
/// values and their write admission come from the same confirmed state.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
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
    /// Whether the confirmed mode can be changed now.
    pub mode_availability: ModularAvailability,
    /// Modes the model exposes on its positioned scale, in display order.
    ///
    /// Empty for a model without a positioned mode write; every entry is a
    /// value [`ModularSessionService::set_sound_mode`] accepts.
    pub mode_options: Vec<ModularSoundModeSetting>,
    /// Confirmed equalizer curve, when the model reports one.
    pub equalizer: Option<ModularEqualizer>,
    /// Confirmed LDAC flag, when the model reports one.
    pub ldac: Option<ModularToggleSetting>,
    /// Remembered multipoint sources and their active flags, when the model
    /// reports the list for the current connection.
    ///
    /// `None` distinguishes an unavailable list (the model does not read
    /// peers, multipoint is off, or a complete list is not confirmed) from a
    /// confirmed empty list. Entries carry an opaque service token, active and
    /// control flags, and an optional sanitized display label. A snapshot carried
    /// only by a command outcome leaves this `None`; the published session view
    /// of the confirmed revision carries the list.
    pub peers: Option<Vec<ModularPeer>>,
    /// The state-backed rows of the shared settings catalog for this confirmed
    /// snapshot.
    ///
    /// Every row's value, type, range/options, category and availability were
    /// read from the same confirmed [`DeviceState`]; a screen shows the catalog
    /// of the revision it displays and submits writes bound to that revision.
    /// Targeted reads and local profile operations stay with their child tasks
    /// and are absent here rather than synthesized.
    pub catalog: Vec<ModularCatalogEntry>,
    /// Why the local profile read-out is absent while the configured store exists.
    pub profile_store_failure: Option<ModularProfileStoreFailure>,
}

/// One published revision of the session.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ModularSessionView {
    /// Opaque token of the service session this revision belongs to.
    ///
    /// The token increases with every open and is never reused, so a snapshot
    /// retains its identity across a close and reopen even though a new
    /// `SessionRunner` restarts its own generation from one. A write binds to
    /// this token together with [`Self::revision`].
    pub session_token: u64,
    /// Revision of the confirmed snapshot; increases with every update.
    pub revision: u64,
    /// Generation of the current connection attempt, starting with one.
    pub generation: u64,
    /// Current connection state.
    pub connection: ModularConnection,
    /// An incomplete read made source operations unavailable until reconnecting.
    #[uniffi(default = false)]
    pub peer_read_requires_reconnect: bool,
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
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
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
/// Mirrors every typed dispatch rejection of the modular core and the
/// boundary's own checks before a command is dispatched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularRejection {
    /// The session has not completed its initial state read.
    NotReady,
    /// The bounded command queue is full.
    QueueFull,
    /// The session is closing or has ended.
    Closed,
    /// The device identity or state is not recognized; no typed command is confirmed.
    ReadOnly,
    /// The connected model does not support the requested setting.
    UnsupportedSetting,
    /// The confirmed device state makes the requested setting unavailable.
    UnavailableSetting,
    /// The submitted value cannot be decoded or does not fit the setting the
    /// catalog reported: wrong type, out of range or step, an option outside
    /// the reported options, or the wrong count or bounds of equalizer bands.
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
    /// The write was decided from a snapshot of another or an earlier service
    /// session while this service has a newer session open; the current session
    /// token does not match. After an explicit close there is no session to
    /// answer, so the write is [`ModularServiceError::NotOpen`] instead.
    StaleSession,
    /// The confirmed state advanced past the revision the write was decided
    /// from; read the fresh snapshot before writing again.
    StaleRevision,
    /// The stored quick preset record is not the one the request was formed
    /// from: it was edited, replaced or created again under the same name.
    /// Read the library again before acting.
    StaleStoredPreset,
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

/// Result of publishing one live equalizer position from the displayed curve.
///
/// `Queued` is the admission of the shared rule and the session's own live
/// equalizer publication, not a confirmation of the write: the confirmed curve
/// is the one a later confirmed snapshot reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularLiveEqualizerOutcome {
    /// The shared rule admitted the curve and the session queued it; the
    /// session coalesces rapid positions and writes the latest after its own
    /// live-equalizer interval and any earlier accepted command.
    Queued,
    /// The shared rule refused the curve before any frame was sent.
    Rejected {
        /// Why the curve was refused.
        reason: ModularRejection,
    },
}

/// Why a multi-field quick preset stopped after some of its fields were confirmed.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularPresetStopReason {
    /// The fresh read-back did not match the field being confirmed.
    ReadBackMismatch,
    /// The link or the session failed while a field was being confirmed.
    ConfirmationInterrupted {
        /// Whether the unfinished field may have reached the device.
        may_have_written: bool,
        /// The session failure that interrupted the confirmation.
        failure: ModularSessionFailure,
    },
}

/// Typed failure of an accepted command.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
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
    /// The remembered-source list changed or the source is no longer listed.
    PeerListChanged,
    /// The fresh list did not confirm the requested source removal.
    PeerListMismatch,
    /// The remembered-source list could not be read or is unsupported.
    PeerListUnavailable,
    /// A standalone equalizer write did not match the device read-back.
    ///
    /// Unlike [`Self::PresetStopped`], this is not a multi-field quick preset
    /// that stopped after confirming earlier fields.
    EqualizerMismatch,
    /// The device did not confirm the requested value.
    Unconfirmed,
    /// An earlier acknowledgement for this command is still ambiguous.
    ///
    /// The session refused the new write before transmitting its frame: an
    /// empty acknowledgement carries no request id and may belong to the
    /// earlier write of the same command. Reconnecting starts a clean
    /// connection generation without that ambiguity.
    AcknowledgementAmbiguous,
    /// The session refused the write before transmitting a frame.
    ///
    /// The session re-checks the model and the fresh pre-read after admission;
    /// this keeps the refusal typed and distinct from an unconfirmed write.
    Rejected {
        /// Why the write was refused.
        reason: ModularRejection,
    },
    /// A quick preset stopped after the carried snapshot's fields were confirmed.
    ///
    /// The snapshot is the last confirmed device state (every field confirmed
    /// before the stop); the reason names why the next field stopped.
    PresetStopped {
        /// Confirmed snapshot with the fields confirmed before the stop.
        confirmed: ModularSnapshot,
        /// Why the preset stopped at the next field.
        reason: ModularPresetStopReason,
    },
}

/// Maps one command failure, keeping a preset's confirmed snapshot and stop reason.
#[allow(dead_code)]
pub fn command_failure_with_readout(
    error: CommandError,
    readout: &Readout,
) -> ModularCommandFailure {
    command_failure_with_readout_and_failure(error, readout, None)
}

/// Maps one command failure with the profile read-out and its typed failure cause.
pub fn command_failure_with_readout_and_failure(
    error: CommandError,
    readout: &Readout,
    profile_store_failure: Option<ModularProfileStoreFailure>,
) -> ModularCommandFailure {
    match error {
        CommandError::PresetMismatch {
            field: _,
            confirmed,
        } => ModularCommandFailure::PresetStopped {
            confirmed: snapshot_from_state_with_readout_and_failure(
                *confirmed,
                readout,
                profile_store_failure,
            ),
            reason: ModularPresetStopReason::ReadBackMismatch,
        },
        CommandError::PresetInterrupted {
            error,
            may_have_written,
            confirmed,
        } => ModularCommandFailure::PresetStopped {
            confirmed: snapshot_from_state_with_readout_and_failure(
                *confirmed,
                readout,
                profile_store_failure,
            ),
            reason: ModularPresetStopReason::ConfirmationInterrupted {
                may_have_written,
                failure: session_failure(error),
            },
        },
        other => ModularCommandFailure::from(other),
    }
}

impl From<CommandError> for ModularCommandFailure {
    fn from(error: CommandError) -> Self {
        match error {
            CommandError::QueueTimeout => Self::Unconfirmed,
            CommandError::RejectedBeforeWrite(error) => Self::Rejected {
                reason: rejection_from_model(error),
            },
            CommandError::Model(error) => Self::Rejected {
                reason: rejection_from_model(error),
            },
            CommandError::ReadTimeout(error) => Self::ReadTimeout {
                failure: session_failure(error),
            },
            CommandError::Disconnected => Self::Disconnected,
            CommandError::Unconfirmed(error) => Self::ConfirmationInterrupted {
                failure: session_failure(error),
            },
            CommandError::AcknowledgementAmbiguous { .. } => Self::AcknowledgementAmbiguous,
            CommandError::Session(error) => Self::Session {
                failure: session_failure(error),
            },
            CommandError::PeerListChanged => Self::PeerListChanged,
            CommandError::PeerListMismatch { .. } => Self::PeerListMismatch,
            CommandError::PeerListUnavailable => Self::PeerListUnavailable,
            CommandError::EqualizerMismatch { .. } => Self::EqualizerMismatch,
            CommandError::GamingModeMismatch { .. }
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
            | CommandError::ManagedSoundModeMismatch { .. }
            | CommandError::FamilyButtonMismatch { .. }
            | CommandError::DualConnectionsMismatch { .. }
            | CommandError::PowerOffUnconfirmed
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
            | CommandError::AirplaneModeMismatch { .. }
            | CommandError::AmbientModeMismatch { .. }
            | CommandError::AmbientNoiseCancelingMismatch { .. }
            | CommandError::AmbientCustomNoiseCancelingMismatch { .. }
            | CommandError::ExtendedSoundModeMismatch { .. }
            | CommandError::TransparencyModeMismatch { .. }
            | CommandError::AncPersonalizedMismatch { .. }
            | CommandError::PresetMismatch { .. }
            | CommandError::PresetInterrupted { .. } => Self::Unconfirmed,
        }
    }
}

/// Post-sleep action of the D1301 sleep-audio choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularPostSleepAudio {
    /// Pause playback.
    Pause,
    /// Play the audio stored on the device.
    PlayLocal,
}

impl From<PostSleepAudio> for ModularPostSleepAudio {
    fn from(action: PostSleepAudio) -> Self {
        match action {
            PostSleepAudio::Pause => Self::Pause,
            PostSleepAudio::PlayLocal => Self::PlayLocal,
        }
    }
}

/// Confirmed D1301 sleep-audio fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularSleepAudio {
    /// Whether audio switches when the device detects sleep.
    pub enabled: Option<bool>,
    /// The action applied when it does.
    pub action: ModularPostSleepAudio,
}

impl From<SleepAudio> for ModularSleepAudio {
    fn from(audio: SleepAudio) -> Self {
        Self {
            enabled: audio.enabled,
            action: audio.action.into(),
        }
    }
}

/// Result of one accepted sound-mode or catalog setting write.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum ModularWriteResult {
    /// A fresh read-back confirmed the requested value.
    Applied {
        /// Confirmed snapshot that carries the requested mode.
        snapshot: ModularSnapshot,
    },
    /// The device already reported the requested value; no frame was sent.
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
    /// The enable flag changed, but the sleep-audio action command failed
    /// afterwards. `observed` is the last confirmed sleep-audio state.
    SleepAudioPartial {
        /// Last confirmed sleep-audio state after the enable flag step.
        observed: Option<ModularSleepAudio>,
        /// Why the post-sleep action command failed.
        failure: ModularCommandFailure,
    },
    /// The two-command sleep-audio write completed, but the fresh state does
    /// not carry the requested enable flag and action.
    SleepAudioMismatch {
        /// Requested post-sleep action, or none for `KeepAudio`.
        requested: Option<ModularPostSleepAudio>,
        /// Sleep-audio state the device actually confirms.
        observed: Option<ModularSleepAudio>,
    },
    /// The session returned an outcome the sound-mode write cannot produce.
    UnsupportedOutcome,
}

/// The exact stored record and connection displayed when an editor or dialog was opened.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularStoredPresetTarget {
    /// Public or legacy spelling of the displayed model.
    pub model: String,
    /// Name on the selected card.
    pub name: String,
    /// Version of this record, independent of the session snapshot.
    pub preset_revision: u64,
    /// Connection generation inside the selected session.
    pub generation: u64,
}

/// Result of applying one quick preset loaded from the migrated profile store.
///
/// The pilot projection writes the stored sound mode and equalizer; every other
/// 1.x field stays in the profile store and is reported as omitted rather than
/// applied silently or removed.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ModularStoredPresetApply {
    /// The session's typed result for the projected preset fields.
    pub result: ModularWriteResult,
    /// Enabled 1.x fields outside the pilot projection.
    pub omitted_fields: u32,
    /// The version of the stored record this result belongs to.
    ///
    /// Only a confirmed outcome — [`ModularWriteResult::Applied`] or
    /// [`ModularWriteResult::AlreadyInState`] — reports the version the
    /// session applied. Every other outcome, including a typed refusal,
    /// reports `0`, so a version is never read out of a result that did not
    /// apply a record. Because a record of a store written before record
    /// versions existed carries version `0` as well, a caller tells a refusal
    /// from a confirmed write by the outcome, never by this field alone.
    pub preset_revision: u64,
}

/// Both writes of the reversible mode cycle.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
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
    /// The migrated profile store cannot be read.
    #[error("the stored profile library cannot be read")]
    ProfileStoreUnavailable,
    /// The migrated profile store cannot assign a new record version.
    #[error("the stored profile library cannot assign a new record version")]
    ProfileStoreRevisionExhausted,
    /// The migrated store holds no quick preset with the requested model and name.
    #[error("the stored quick preset cannot be found")]
    StoredPresetNotFound,
    /// The stored quick preset belongs to another model than the confirmed connection.
    #[error("the stored quick preset belongs to another model")]
    StoredPresetModelMismatch,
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

/// Maps a confirmed device state and its targeted report onto the boundary snapshot.
///
/// All setting values and their write admission come from the shared core's
/// confirmed [`DeviceState`]; this mapping is the Android boundary adapter and
/// keeps no client-side copy of the core rules.
#[allow(dead_code)]
pub fn snapshot_from_state(state: DeviceState) -> ModularSnapshot {
    snapshot_from_state_with_readout(state, &Readout::default())
}

/// Maps a confirmed state together with the local profile read-out onto the boundary snapshot.
#[allow(dead_code)]
pub fn snapshot_from_state_with_readout(state: DeviceState, readout: &Readout) -> ModularSnapshot {
    snapshot_from_state_with_readout_and_failure(state, readout, None)
}

/// Maps a confirmed state, its local profile read-out and the typed read-out failure.
pub fn snapshot_from_state_with_readout_and_failure(
    state: DeviceState,
    readout: &Readout,
    profile_store_failure: Option<ModularProfileStoreFailure>,
) -> ModularSnapshot {
    snapshot_from_state_with_readout_failure_and_peers(state, readout, profile_store_failure, None)
}

/// Maps a confirmed state, its local profile read-out, typed failure and projected remembered sources.
pub fn snapshot_from_state_with_readout_failure_and_peers(
    state: DeviceState,
    readout: &Readout,
    profile_store_failure: Option<ModularProfileStoreFailure>,
    peers: Option<Vec<ModularPeer>>,
) -> ModularSnapshot {
    let catalog = catalog_from_state(&state, readout);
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
        mode_availability: mode_availability(state),
        mode_options: mode_options(state),
        equalizer: state.equalizer.map(|curve| ModularEqualizer {
            preset_id: curve.preset_id,
            gains_tenths: curve.volume_adjustments[..state.model.equalizer_bands()]
                .iter()
                .map(|gain| i32::from(*gain))
                .collect(),
            min_gain_tenths: i32::from(EQUALIZER_MIN_GAIN),
            max_gain_tenths: i32::from(EQUALIZER_MAX_GAIN),
            availability: equalizer_availability(state),
        }),
        ldac: state.ldac_enabled().map(|enabled| ModularToggleSetting {
            enabled,
            availability: ldac_availability(state),
        }),
        peers,
        catalog,
        profile_store_failure,
    }
}

/// Whether the confirmed mode can be written now.
fn mode_availability(state: DeviceState) -> ModularAvailability {
    if !state.model.capabilities().positioned_sound_mode_write {
        return ModularAvailability::Unavailable {
            reason: ModularAvailabilityReason::ModelWithoutWrite,
        };
    }
    if state.sound_mode.is_none() || state.sound_mode_setting().is_none() {
        return ModularAvailability::Unavailable {
            reason: ModularAvailabilityReason::NotReported,
        };
    }
    ModularAvailability::Available
}

/// Whether the confirmed curve can be written now.
fn equalizer_availability(state: DeviceState) -> ModularAvailability {
    if !state.model.capabilities().equalizer_write {
        return ModularAvailability::Unavailable {
            reason: ModularAvailabilityReason::ModelWithoutWrite,
        };
    }
    if state.equalizer.is_none() {
        return ModularAvailability::Unavailable {
            reason: ModularAvailabilityReason::NotReported,
        };
    }
    if !state.equalizer_write_available() {
        return ModularAvailability::ReadOnly {
            reason: ModularAvailabilityReason::WriteNotAdmitted,
        };
    }
    ModularAvailability::Available
}

/// Whether the confirmed LDAC flag can be written now.
fn ldac_availability(state: DeviceState) -> ModularAvailability {
    if !state.model.capabilities().ldac_write {
        return ModularAvailability::Unavailable {
            reason: ModularAvailabilityReason::ModelWithoutWrite,
        };
    }
    if state.ldac_enabled().is_none() {
        return ModularAvailability::Unavailable {
            reason: ModularAvailabilityReason::NotReported,
        };
    }
    if !state.ldac_write_available() {
        return ModularAvailability::ReadOnly {
            reason: ModularAvailabilityReason::WriteNotAdmitted,
        };
    }
    ModularAvailability::Available
}

/// The modes the shared core offers as writable positioned settings.
///
/// The options are exactly the public [`SoundModeSetting`] constants of the
/// core; the adapter names no position of its own. Transparency has no public
/// writable position in the shared core, so it stays a read value that the
/// measured mode reports and is not offered as a write target.
fn mode_options(state: DeviceState) -> Vec<ModularSoundModeSetting> {
    if !state.model.capabilities().positioned_sound_mode_write {
        return Vec::new();
    }
    vec![
        ModularSoundModeSetting {
            mode: ModularSoundMode::Normal,
            position: i32::from(SoundModeSetting::NORMAL.position),
        },
        ModularSoundModeSetting {
            mode: ModularSoundMode::NoiseCanceling,
            position: i32::from(SoundModeSetting::NOISE_CANCELING.position),
        },
    ]
}

/// Converts a submitted positioned mode onto the session's measured setting.
///
/// The position is the one a [`ModularSnapshot::mode_options`] entry carries;
/// a value that does not fit the wire byte is a typed rejection before any
/// frame is sent.
pub fn sound_mode_setting(
    request: ModularSoundModeSetting,
) -> Result<SoundModeSetting, ModularRejection> {
    let position = u8::try_from(request.position).map_err(|_| ModularRejection::InvalidValue)?;
    Ok(SoundModeSetting {
        mode: request.mode.to_sound_mode(),
        position,
    })
}

/// Converts a submitted quick preset onto the session's typed fields.
///
/// A preset without any enabled field confirms the current state, exactly as
/// the session contract defines. A curve whose band count exceeds the shared
/// measured curve is refused before any frame.
pub fn quick_preset_values(
    preset: &ModularQuickPreset,
) -> Result<QuickPresetValues, ModularRejection> {
    let sound_mode = preset.sound_mode.map(sound_mode_setting).transpose()?;
    let equalizer = preset
        .equalizer
        .as_ref()
        .map(equalizer_setting)
        .transpose()?;
    Ok(QuickPresetValues {
        sound_mode,
        ambient_sound_mode: None,
        equalizer,
    })
}

/// Converts one submitted equalizer curve onto the session's measured setting.
///
/// The shared [`EqualizerSetting`] always carries [`EQUALIZER_BANDS`] values while
/// a model may measure fewer bands. The submitted curve comes from the same
/// projection, so its values fill the leading bands and the core's padding rule
/// keeps the remaining bands at zero; a curve longer than the shared setting or
/// a non-zero band the model does not carry is refused by the session's own
/// admission (`equalizer_is_writable`), never rewritten here.
fn equalizer_setting(write: &ModularEqualizerWrite) -> Result<EqualizerSetting, ModularRejection> {
    let mut volume_adjustments = [0_i16; EQUALIZER_BANDS];
    if write.gains_tenths.is_empty() || write.gains_tenths.len() > EQUALIZER_BANDS {
        return Err(ModularRejection::InvalidValue);
    }
    for (slot, gain) in volume_adjustments.iter_mut().zip(&write.gains_tenths) {
        *slot = i16::try_from(*gain).map_err(|_| ModularRejection::InvalidValue)?;
    }
    Ok(EqualizerSetting {
        preset_id: write.preset_id,
        volume_adjustments,
    })
}

/// Classifies a core model refusal into the boundary rejection vocabulary.
///
/// The adapter only translates the session's typed refusal; it does not add an
/// admission rule of its own. The core re-checks the model and the fresh
/// pre-read after the projection was published, so the surfaces display this
/// reason and retry from a fresh confirmed state.
fn rejection_from_model(error: ModelError) -> ModularRejection {
    match error {
        ModelError::EqualizerUnavailable => ModularRejection::UnavailableSetting,
        // A fresh pre-read can reveal that the confirmed model or button state
        // no longer admits the write the displayed snapshot appeared to allow
        // (for example an A3949 one-earbud host side that changed). This is an
        // unavailable setting, not a malformed requested value.
        ModelError::ButtonUnavailable => ModularRejection::UnavailableSetting,
        ModelError::InvalidEqualizerWrite => ModularRejection::InvalidValue,
        ModelError::InvalidSoundModeWrite => ModularRejection::UnsupportedSoundMode,
        ModelError::SoundModeChanged { .. } => ModularRejection::UnconfirmedAction,
        ModelError::InvalidLdacWrite => ModularRejection::UnsupportedSetting,
        _ => ModularRejection::InvalidValue,
    }
}

/// Maps one published session revision onto the boundary view.
///
/// `revision` is the service's monotonically increasing displayed revision and
/// `readout` is the local profile and targeted report of the same confirmed
/// connection. Both are applied together so every catalog row, availability
/// reason and targeted setting of one snapshot belong to the same displayed
/// revision.
#[allow(dead_code)]
pub fn view_from_session(
    view: &SessionView,
    session_token: u64,
    revision: u64,
    readout: &Readout,
) -> ModularSessionView {
    view_from_session_with_readout_failure_and_peers(
        view,
        session_token,
        revision,
        readout,
        None,
        None,
    )
}

/// Maps a published session revision together with the local profile read-out.
#[allow(dead_code)]
pub fn view_from_session_with_readout(
    view: &SessionView,
    session_token: u64,
    readout: &Readout,
) -> ModularSessionView {
    view_from_session_with_readout_and_failure(view, session_token, readout, None)
}

/// Maps a published session revision with the local profile read-out and its typed failure cause.
#[allow(dead_code)]
pub fn view_from_session_with_readout_and_failure(
    view: &SessionView,
    session_token: u64,
    readout: &Readout,
    profile_store_failure: Option<ModularProfileStoreFailure>,
) -> ModularSessionView {
    view_from_session_with_readout_failure_and_peers(
        view,
        session_token,
        view.revision,
        readout,
        profile_store_failure,
        None,
    )
}

/// Maps a published session revision with its read-out, typed failure and projected remembered sources.
pub fn view_from_session_with_readout_failure_and_peers(
    view: &SessionView,
    session_token: u64,
    revision: u64,
    readout: &Readout,
    profile_store_failure: Option<ModularProfileStoreFailure>,
    peers: Option<Vec<ModularPeer>>,
) -> ModularSessionView {
    use ModularConnection::{
        Closed, Connecting, Failed, PoweredOff, PoweringOff, ReadOnly, Ready, Reconnecting,
    };
    let snapshot = |state| {
        snapshot_from_state_with_readout_failure_and_peers(
            state,
            readout,
            profile_store_failure,
            peers.clone(),
        )
    };

    let connection = match view.connection {
        ConnectionState::Connecting
        | ConnectionState::ProbingIdentity
        | ConnectionState::ProbingState(_)
        | ConnectionState::SyncingLdac(_)
        | ConnectionState::SyncingState(_) => Connecting,
        ConnectionState::Ready(state) => Ready {
            snapshot: snapshot(state),
        },
        ConnectionState::Reconnecting {
            last_confirmed,
            reason,
        } => Reconnecting {
            last_confirmed: snapshot(last_confirmed),
            failure: session_failure(reason),
        },
        ConnectionState::Unidentified(state) => ReadOnly {
            reason: read_only_reason(state.reason),
            model: state.model.map(|model| model.code().to_owned()),
            last_confirmed: view.last_confirmed.map(snapshot),
        },
        ConnectionState::PoweringOff => PoweringOff,
        ConnectionState::PoweredOff => PoweredOff,
        ConnectionState::Closed => Closed,
        ConnectionState::Failed(failure) => Failed {
            failure: session_failure(failure),
            last_confirmed: view.last_confirmed.map(snapshot),
        },
    };
    ModularSessionView {
        session_token,
        revision,
        generation: view.generation,
        connection,
        peer_read_requires_reconnect: view.peer_read_requires_reconnect,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modular_peer_debug_redacts_its_display_label() {
        let peer = ModularPeer {
            id: 1,
            connected: true,
            controls_this_device: None,
            source_name: Some("Pixel 8 Pro".to_owned()),
        };
        let debug = format!("{peer:?}");
        assert!(debug.contains("<redacted-source-name>"));
        assert!(!debug.contains("Pixel"));
    }

    #[test]
    fn peer_list_failures_stay_distinct_from_generic_unconfirmed() {
        assert_eq!(
            ModularCommandFailure::from(CommandError::PeerListChanged),
            ModularCommandFailure::PeerListChanged
        );
        assert_eq!(
            ModularCommandFailure::from(CommandError::PeerListMismatch {
                position: 1,
                expected: 1,
                observed: 2,
            }),
            ModularCommandFailure::PeerListMismatch
        );
        assert_eq!(
            ModularCommandFailure::from(CommandError::PeerListUnavailable),
            ModularCommandFailure::PeerListUnavailable
        );
        assert_eq!(
            ModularCommandFailure::from(CommandError::QueueTimeout),
            ModularCommandFailure::Unconfirmed
        );
    }
}
