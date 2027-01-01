package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.features.phonelink.canonicalMacAddress
import io.github.sckrat.openscl4.lib.bindings.AvailabilityReason
import io.github.sckrat.openscl4.lib.bindings.ClientSettingAvailability
import io.github.sckrat.openscl4.lib.bindings.ModularAvailability
import io.github.sckrat.openscl4.lib.bindings.ModularAvailabilityReason
import io.github.sckrat.openscl4.lib.bindings.ModularCatalogEntry
import io.github.sckrat.openscl4.lib.bindings.ModularCommandFailure
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularEqualizer
import io.github.sckrat.openscl4.lib.bindings.ModularEqualizerWrite
import io.github.sckrat.openscl4.lib.bindings.ModularIoStage
import io.github.sckrat.openscl4.lib.bindings.ModularLiveEqualizerOutcome
import io.github.sckrat.openscl4.lib.bindings.ModularModeCycle
import io.github.sckrat.openscl4.lib.bindings.ModularPeer
import io.github.sckrat.openscl4.lib.bindings.ModularPeerAction
import io.github.sckrat.openscl4.lib.bindings.ModularPostSleepAudio
import io.github.sckrat.openscl4.lib.bindings.ModularPresetStopReason
import io.github.sckrat.openscl4.lib.bindings.ModularProfileStoreFailure
import io.github.sckrat.openscl4.lib.bindings.ModularQuickPreset
import io.github.sckrat.openscl4.lib.bindings.ModularReadOnlyReason
import io.github.sckrat.openscl4.lib.bindings.ModularRejection
import io.github.sckrat.openscl4.lib.bindings.ModularServiceException
import io.github.sckrat.openscl4.lib.bindings.ModularSessionFailure
import io.github.sckrat.openscl4.lib.bindings.ModularSessionView
import io.github.sckrat.openscl4.lib.bindings.ModularSettingKind
import io.github.sckrat.openscl4.lib.bindings.ModularSleepAudio
import io.github.sckrat.openscl4.lib.bindings.ModularSnapshot
import io.github.sckrat.openscl4.lib.bindings.ModularSoundMode
import io.github.sckrat.openscl4.lib.bindings.ModularSoundModeSetting
import io.github.sckrat.openscl4.lib.bindings.ModularStoredPresetApply
import io.github.sckrat.openscl4.lib.bindings.ModularToggleSetting
import io.github.sckrat.openscl4.lib.bindings.ModularTransportFailure
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import io.github.sckrat.openscl4.lib.wrapper.Setting
import java.math.BigDecimal

/**
 * Typed session state of the modular session, independent of the generated bindings.
 *
 * The bridge already returns typed values; this mapping only turns the binding shapes into the small
 * vocabulary the Compose screen displays, with signed numbers and stable names.
 */
data class SessionView(
    val revision: Long,
    val generation: Long,
    val connection: SessionConnection,
    val peerReadRequiresReconnect: Boolean = false,
)

/**
 * One published session revision with a monotonically increasing surface sequence.
 *
 * The sequence belongs to the coordinator and never restarts, unlike the session
 * generation which each new `SessionRunner` starts from one. Consumers that must
 * drop a delayed revision use this value, so a replaced session with a lower
 * generation is still accepted as the new state.
 */
data class DeviceSessionState(
    val sequence: Long,
    val view: SessionView,
    /**
     * The session that published [view], or null when no session owns it.
     *
     * An action decided from this state carries this token, so it can never reach a session that replaced
     * the displayed snapshot.
     */
    val sessionToken: ModularSessionToken? = null,
    /**
     * Opaque identity of the coordinator's campaign target for [view].
     *
     * The coordinator increments it whenever it begins a new campaign or rejects a selection, and
     * publishes it atomically with the view and sequence. The service handover can already expose the
     * new saved address while the previous session is still publishing revisions; those revisions keep
     * the previous target's key. The standard screen uses it to keep an old device's snapshot out of a
     * new card. It is not an address and is never rendered.
     */
    val targetKey: Long = 0L,
    /** The coordinator is waiting for a confirmed audio profile before it can reopen the RFCOMM socket. */
    val awaitingAudioProfile: Boolean = false,
    /** In-process attribution for a saved campaign, including while its transport is unresolved. */
    internal val savedTarget: ModularSavedTarget? = null,
    /** The last confirmed stored record of this connection, independently of any current settings match. */
    val lastAppliedPreset: StoredQuickPresetIdentity? = null,
)

/** Compares a saved device with a campaign without exposing the campaign address. */
class ModularSavedTarget internal constructor(address: String) {
    private val canonicalAddress = canonicalMacAddress(address)

    internal fun matches(address: String): Boolean = canonicalAddress == canonicalMacAddress(address)

    override fun equals(other: Any?): Boolean =
        other is ModularSavedTarget && canonicalAddress == other.canonicalAddress

    override fun hashCode(): Int = canonicalAddress.hashCode()

    override fun toString(): String = "<redacted-saved-target>"
}

/** Confirmed device snapshot of the modular session. */
data class SessionSnapshot(
    val model: String,
    val firmware: String?,
    val battery: SessionBattery,
    val charging: Boolean?,
    val mode: SessionMode?,
    val modePosition: Int?,
    val modeAvailability: SessionAvailability = SessionAvailability.Available,
    val modeOptions: List<SessionModeOption> = emptyList(),
    val equalizer: SessionEqualizer? = null,
    val ldac: SessionToggle? = null,
    /** The shared settings catalog confirmed on this snapshot, in catalog category order. */
    val catalog: List<SessionCatalogEntry> = emptyList(),
    /** Why the configured profile store exists but its saved profiles cannot be read. */
    val profileStoreFailure: SessionProfileStoreFailure? = null,
    /**
     * Remembered multipoint sources of this confirmed revision, or null when no complete list is reported.
     *
     * Each entry carries only an opaque bridge token and its active flag. Names, addresses and any index are
     * deliberately absent: an action submits the token of the source the user saw.
     */
    val peers: List<SessionPeer>? = null,
)

/** Typed cause of an unavailable local profile read-out. */
enum class SessionProfileStoreFailure {
    UNREADABLE,
    UNSUPPORTED_VERSION,
    INVALID_DATA,
}

/** One selectable mode of a model with a positioned sound-mode scale. */
data class SessionModeOption(val mode: SessionMode, val position: Int)

/** Confirmed equalizer curve and its current write admission. */
data class SessionEqualizer(
    val presetId: Int,
    val gainsTenths: List<Int>,
    val minGainTenths: Int,
    val maxGainTenths: Int,
    val availability: SessionAvailability,
)

/** Confirmed value of a boolean setting and its current write admission. */
data class SessionToggle(val enabled: Boolean, val availability: SessionAvailability)

/** One remembered multipoint source, identified only by the bridge's opaque token. */
data class SessionPeer(
    val id: Long,
    val connected: Boolean,
    /** True when this source matched this phone, false when confirmed not to, null when unresolved. */
    val controlsThisDevice: Boolean? = false,
    val sourceName: String? = null,
) {
    override fun toString(): String {
        val renderedSourceName = sourceName?.let { "<redacted-source-name>" } ?: "null"
        return "SessionPeer(id=$id, connected=$connected, " +
            "controlsThisDevice=$controlsThisDevice, sourceName=$renderedSourceName)"
    }
}

/** The actions a remembered source supports without exposing a position or address. */
enum class SessionPeerAction {
    FORGET,
    CONNECT,
    DISCONNECT,
}

/** How a screen uses one row of the shared settings catalog. */
enum class SessionSettingKind {
    CONTROL,
    INFORMATION,
    ACTION,
}

/**
 * One row of the shared settings catalog on the displayed confirmed snapshot.
 *
 * [setting] is the shared typed value with its type, range or options and labels; the availability
 * is the shared state rule for the same revision. Information and action rows remain distinct from
 * controls instead of being flattened into one value shape.
 */
data class SessionCatalogEntry(
    val settingId: String,
    val category: String,
    val kind: SessionSettingKind,
    val setting: Setting,
    val availability: SessionAvailability,
)

/**
 * Whether the confirmed state admits a write of one setting.
 *
 * Derived in the Rust adapter from the shared core's capabilities and confirmed
 * state; the Kotlin screen only renders the value and the reason.
 */
sealed interface SessionAvailability {
    data object Available : SessionAvailability

    data class ReadOnly(val reason: SessionAvailabilityReason) : SessionAvailability

    data class Unavailable(val reason: SessionAvailabilityReason) : SessionAvailability
}

/** Why a setting has no writable value in the confirmed state. */
enum class SessionAvailabilityReason {
    MODEL_WITHOUT_WRITE,
    NOT_REPORTED,
    WRITE_NOT_ADMITTED,
    REQUIRES_BOTH_EARBUDS,
    NO_READ_BACK,
    NO_DEVICE_STATE,
}

/** A band gain in tenths of a decibel as a plain decimal, without device precision loss. */
internal fun formatGainTenths(tenths: Int): String = BigDecimal.valueOf(tenths.toLong(), 1).toPlainString()

/** One quick preset submitted to the session: mode and/or curve. */
data class SessionQuickPreset(val mode: SessionModeOption?, val equalizer: SessionEqualizerCurve?)

/** One equalizer curve a quick preset writes. */
data class SessionEqualizerCurve(val presetId: Int, val gainsTenths: List<Int>)

/** Result of publishing one live equalizer position; [Queued] never confirms the curve. */
sealed interface SessionLiveEqualizerOutcome {
    data object Queued : SessionLiveEqualizerOutcome

    data class Rejected(val reason: SessionRejection) : SessionLiveEqualizerOutcome
}

/** Battery percentages reported by the device. */
data class SessionBattery(val device: Int?, val left: Int?, val right: Int?, val case: Int?)

/** Sound mode reported by the device. */
enum class SessionMode {
    NORMAL,
    NOISE_CANCELING,
    TRANSPARENCY,
    AIRPLANE_MODE,
}

/** Typed connection state of the modular session. */
sealed interface SessionConnection {
    data object Connecting : SessionConnection

    data class Ready(val snapshot: SessionSnapshot) : SessionConnection

    data class Reconnecting(val lastConfirmed: SessionSnapshot, val failure: SessionFailure) : SessionConnection

    data class ReadOnly(val reason: SessionReadOnlyReason, val model: String?, val lastConfirmed: SessionSnapshot?) :
        SessionConnection

    data object PoweringOff : SessionConnection

    data object PoweredOff : SessionConnection

    data object Closed : SessionConnection

    data class Failed(val failure: SessionFailure, val lastConfirmed: SessionSnapshot?) : SessionConnection
}

/** Why the session is read-only. */
enum class SessionReadOnlyReason {
    UNKNOWN_IDENTITY,
    AMBIGUOUS_MODEL,
    INCOMPATIBLE_STATE,
}

/** Typed session failure without device identifiers or raw frames. */
sealed interface SessionFailure {
    data class Transport(val stage: SessionIoStage, val failure: SessionTransportFailure) : SessionFailure

    data class Timeout(val stage: SessionIoStage) : SessionFailure

    data object Encode : SessionFailure

    data object Model : SessionFailure

    data object Closed : SessionFailure
}

/** Stage at which a session I/O operation failed. */
enum class SessionIoStage {
    CONNECT,
    SEND,
    RECEIVE,
    CLOSE,
}

/** Classified transport failure. */
enum class SessionTransportFailure {
    DISCONNECTED,
    CLOSED,
    DEVICE_NOT_FOUND,
    AMBIGUOUS_DEVICE,
    ACCESS_DENIED,
    BUSY,
    UNAVAILABLE,
    IO,
}

/** Result of one accepted sound-mode write. */
sealed interface SessionWriteOutcome {
    data class Applied(val snapshot: SessionSnapshot) : SessionWriteOutcome

    data class AlreadyInState(val snapshot: SessionSnapshot) : SessionWriteOutcome

    data class Accepted(val snapshot: SessionSnapshot) : SessionWriteOutcome

    data class Rejected(val reason: SessionRejection) : SessionWriteOutcome

    data class Failed(val failure: SessionCommandFailure) : SessionWriteOutcome

    data class SleepAudioPartial(val observed: SessionSleepAudio?, val failure: SessionCommandFailure) :
        SessionWriteOutcome

    data class SleepAudioMismatch(val requested: SessionPostSleepAudio?, val observed: SessionSleepAudio?) :
        SessionWriteOutcome

    data object UnsupportedOutcome : SessionWriteOutcome
}

/** Post-sleep action of the D1301 sleep-audio choice. */
enum class SessionPostSleepAudio {
    PAUSE,
    PLAY_LOCAL,
}

/** Confirmed D1301 sleep-audio fields. */
data class SessionSleepAudio(val enabled: Boolean?, val action: SessionPostSleepAudio)

/** Why the session refused a command before sending it. */
enum class SessionRejection {
    NOT_READY,
    QUEUE_FULL,
    CLOSED,
    READ_ONLY,
    UNSUPPORTED_SETTING,
    UNAVAILABLE_SETTING,
    INVALID_VALUE,
    UNCONFIRMED_ACTION,
    PEER_LIST_UNAVAILABLE,
    PEER_NOT_FOUND,
    EXPIRED_IN_QUEUE,
    UNSUPPORTED_SOUND_MODE,
    STALE_SESSION,
    STALE_REVISION,
    STALE_STORED_PRESET,
}

/** Typed failure of an accepted command. */
sealed interface SessionCommandFailure {
    data class Session(val failure: SessionFailure) : SessionCommandFailure

    data class ReadTimeout(val failure: SessionFailure) : SessionCommandFailure

    data object Disconnected : SessionCommandFailure

    data class ConfirmationInterrupted(val failure: SessionFailure) : SessionCommandFailure

    /** The remembered-source list changed or the selected source is no longer listed. */
    data object PeerListChanged : SessionCommandFailure

    /** The fresh source list did not confirm removing the selected source. */
    data object PeerListMismatch : SessionCommandFailure

    /** The remembered-source list could not be read or is unsupported. */
    data object PeerListUnavailable : SessionCommandFailure

    /** A standalone equalizer write did not match the device read-back. */
    data object EqualizerMismatch : SessionCommandFailure

    data object Unconfirmed : SessionCommandFailure

    /** The session refused this write before sending it because an earlier acknowledgement is ambiguous. */
    data object AcknowledgementAmbiguous : SessionCommandFailure

    data class Rejected(val reason: SessionRejection) : SessionCommandFailure

    /** A multi-field quick preset stopped after the carried snapshot's fields were confirmed. */
    data class PresetStopped(val confirmed: SessionSnapshot, val reason: SessionPresetStopReason) :
        SessionCommandFailure
}

/** Why a multi-field quick preset stopped after confirming its earlier fields. */
sealed interface SessionPresetStopReason {
    /** The fresh read-back did not match the field being confirmed. */
    data object ReadBackMismatch : SessionPresetStopReason

    /** The link or session failed while a field was being confirmed. */
    data class ConfirmationInterrupted(val mayHaveWritten: Boolean, val failure: SessionFailure) :
        SessionPresetStopReason
}

/** Both writes of the reversible mode cycle. */
data class SessionCycle(val changed: SessionWriteOutcome, val restored: SessionWriteOutcome)

/**
 * The session's typed result of applying one quick preset migrated from 1.x.
 *
 * [omittedFields] counts the preset's enabled 1.x fields that stay in the profile
 * store but are outside the session's sound-mode and equalizer projection.
 */
data class SessionStoredPresetResult(
    val outcome: SessionWriteOutcome,
    val omittedFields: Int,
    /**
     * The version of the stored record the outcome belongs to.
     *
     * Only a confirmed outcome (Applied or AlreadyInState) names the version the session applied;
     * every other outcome reports 0, so a version is never read out of a refusal or a failure.
     */
    val presetRevision: Long,
)

internal fun ModularStoredPresetApply.toSessionStoredPresetResult(): SessionStoredPresetResult =
    SessionStoredPresetResult(
        outcome = result.toSessionWriteOutcome(),
        omittedFields = omittedFields.toInt(),
        presetRevision = presetRevision.toLong(),
    )

/** Typed lifecycle failure of a session operation. */
enum class SessionOperationError {
    ALREADY_OPEN,
    NOT_OPEN,
    NOT_READY,
    RUNTIME_UNAVAILABLE,
    CLOSE_FAILED,
    SOUND_MODE_UNAVAILABLE,
    SOUND_MODE_UNSUPPORTED,
    PROFILE_STORE_UNAVAILABLE,
    PROFILE_STORE_REVISION_EXHAUSTED,
    STORED_PRESET_NOT_FOUND,
    STORED_PRESET_MODEL_MISMATCH,
    LOCAL_STORAGE_UNAVAILABLE,
}

internal fun ModularSessionView.toSessionView(): SessionView = SessionView(
    revision = revision.toLong(),
    generation = generation.toLong(),
    connection = connection.toSessionConnection(),
    peerReadRequiresReconnect = peerReadRequiresReconnect,
)

internal fun ModularSnapshot.toSessionSnapshot(): SessionSnapshot = SessionSnapshot(
    model = model,
    firmware = firmware,
    battery = SessionBattery(
        device = battery.device,
        left = battery.left,
        right = battery.right,
        case = battery.case,
    ),
    charging = charging,
    mode = mode?.toSessionMode(),
    modePosition = modePosition,
    modeAvailability = modeAvailability.toSessionAvailability(),
    modeOptions = modeOptions.map { it.toSessionModeOption() },
    equalizer = equalizer?.toSessionEqualizer(),
    ldac = ldac?.toSessionToggle(),
    catalog = catalog.map { it.toSessionCatalogEntry() },
    profileStoreFailure = profileStoreFailure?.toSessionProfileStoreFailure(),
    peers = peers?.map { it.toSessionPeer() },
)

internal fun ModularProfileStoreFailure.toSessionProfileStoreFailure(): SessionProfileStoreFailure = when (this) {
    ModularProfileStoreFailure.UNREADABLE -> SessionProfileStoreFailure.UNREADABLE
    ModularProfileStoreFailure.UNSUPPORTED_VERSION -> SessionProfileStoreFailure.UNSUPPORTED_VERSION
    ModularProfileStoreFailure.INVALID_DATA -> SessionProfileStoreFailure.INVALID_DATA
}

internal fun ModularSoundModeSetting.toSessionModeOption(): SessionModeOption = SessionModeOption(
    mode = mode.toSessionMode(),
    position = position,
)

internal fun ModularCatalogEntry.toSessionCatalogEntry(): SessionCatalogEntry = SessionCatalogEntry(
    settingId = settingId,
    category = category,
    kind = kind.toSessionSettingKind(),
    setting = setting,
    availability = availability.toSessionAvailability(),
)

internal fun ModularPeer.toSessionPeer(): SessionPeer = SessionPeer(
    id = id.toLong(),
    connected = connected,
    controlsThisDevice = controlsThisDevice,
    sourceName = sourceName,
)

internal fun SessionPeerAction.toBinding(): ModularPeerAction = when (this) {
    SessionPeerAction.FORGET -> ModularPeerAction.FORGET
    SessionPeerAction.CONNECT -> ModularPeerAction.CONNECT
    SessionPeerAction.DISCONNECT -> ModularPeerAction.DISCONNECT
}

internal fun ModularSettingKind.toSessionSettingKind(): SessionSettingKind = when (this) {
    ModularSettingKind.CONTROL -> SessionSettingKind.CONTROL
    ModularSettingKind.INFORMATION -> SessionSettingKind.INFORMATION
    ModularSettingKind.ACTION -> SessionSettingKind.ACTION
}

internal fun ClientSettingAvailability.toSessionAvailability(): SessionAvailability = when (this) {
    is ClientSettingAvailability.Available -> SessionAvailability.Available

    is ClientSettingAvailability.ReadOnly ->
        SessionAvailability.ReadOnly(reason.toSessionAvailabilityReason())

    is ClientSettingAvailability.Unavailable ->
        SessionAvailability.Unavailable(reason.toSessionAvailabilityReason())
}

internal fun AvailabilityReason.toSessionAvailabilityReason(): SessionAvailabilityReason = when (this) {
    AvailabilityReason.REQUIRES_BOTH_EARBUDS -> SessionAvailabilityReason.REQUIRES_BOTH_EARBUDS
    AvailabilityReason.NO_READ_BACK -> SessionAvailabilityReason.NO_READ_BACK
    AvailabilityReason.NO_DEVICE_STATE -> SessionAvailabilityReason.NO_DEVICE_STATE
    AvailabilityReason.MODEL_WITHOUT_WRITE -> SessionAvailabilityReason.MODEL_WITHOUT_WRITE
}

internal fun ModularAvailability.toSessionAvailability(): SessionAvailability = when (this) {
    is ModularAvailability.Available -> SessionAvailability.Available

    is ModularAvailability.ReadOnly ->
        SessionAvailability.ReadOnly(reason.toSessionAvailabilityReason())

    is ModularAvailability.Unavailable ->
        SessionAvailability.Unavailable(reason.toSessionAvailabilityReason())
}

internal fun ModularAvailabilityReason.toSessionAvailabilityReason(): SessionAvailabilityReason = when (this) {
    ModularAvailabilityReason.MODEL_WITHOUT_WRITE -> SessionAvailabilityReason.MODEL_WITHOUT_WRITE
    ModularAvailabilityReason.NOT_REPORTED -> SessionAvailabilityReason.NOT_REPORTED
    ModularAvailabilityReason.WRITE_NOT_ADMITTED -> SessionAvailabilityReason.WRITE_NOT_ADMITTED
}

internal fun ModularEqualizer.toSessionEqualizer(): SessionEqualizer = SessionEqualizer(
    presetId = presetId.toInt(),
    gainsTenths = gainsTenths,
    minGainTenths = minGainTenths,
    maxGainTenths = maxGainTenths,
    availability = availability.toSessionAvailability(),
)

internal fun ModularToggleSetting.toSessionToggle(): SessionToggle = SessionToggle(
    enabled = enabled,
    availability = availability.toSessionAvailability(),
)

/**
 * The submitted shape of one quick preset.
 *
 * The session re-checks every field against its confirmed state and returns its
 * own typed result, so the screen displays what was confirmed rather than what
 * was requested. This shape only carries the request to the bridge.
 */
internal fun SessionQuickPreset.toBinding(): ModularQuickPreset = ModularQuickPreset(
    soundMode = mode?.let { option ->
        ModularSoundModeSetting(mode = option.mode.toBindingMode(), position = option.position)
    },
    equalizer = equalizer?.let { curve ->
        ModularEqualizerWrite(presetId = curve.presetId.toUShort(), gainsTenths = curve.gainsTenths)
    },
)

internal fun SessionMode.toBindingMode(): ModularSoundMode = when (this) {
    SessionMode.NORMAL -> ModularSoundMode.NORMAL
    SessionMode.NOISE_CANCELING -> ModularSoundMode.NOISE_CANCELING
    SessionMode.TRANSPARENCY -> ModularSoundMode.TRANSPARENCY
    SessionMode.AIRPLANE_MODE -> ModularSoundMode.AIRPLANE_MODE
}

internal fun ModularSoundMode.toSessionMode(): SessionMode = when (this) {
    ModularSoundMode.NORMAL -> SessionMode.NORMAL
    ModularSoundMode.NOISE_CANCELING -> SessionMode.NOISE_CANCELING
    ModularSoundMode.TRANSPARENCY -> SessionMode.TRANSPARENCY
    ModularSoundMode.AIRPLANE_MODE -> SessionMode.AIRPLANE_MODE
}

internal fun ModularConnection.toSessionConnection(): SessionConnection = when (this) {
    is ModularConnection.Connecting -> SessionConnection.Connecting

    is ModularConnection.Ready -> SessionConnection.Ready(snapshot.toSessionSnapshot())

    is ModularConnection.Reconnecting -> SessionConnection.Reconnecting(
        lastConfirmed = lastConfirmed.toSessionSnapshot(),
        failure = failure.toSessionFailure(),
    )

    is ModularConnection.ReadOnly -> SessionConnection.ReadOnly(
        reason = reason.toSessionReadOnlyReason(),
        model = model,
        lastConfirmed = lastConfirmed?.toSessionSnapshot(),
    )

    is ModularConnection.PoweringOff -> SessionConnection.PoweringOff

    is ModularConnection.PoweredOff -> SessionConnection.PoweredOff

    is ModularConnection.Closed -> SessionConnection.Closed

    is ModularConnection.Failed -> SessionConnection.Failed(
        failure = failure.toSessionFailure(),
        lastConfirmed = lastConfirmed?.toSessionSnapshot(),
    )
}

internal fun ModularReadOnlyReason.toSessionReadOnlyReason(): SessionReadOnlyReason = when (this) {
    ModularReadOnlyReason.UNKNOWN_IDENTITY -> SessionReadOnlyReason.UNKNOWN_IDENTITY
    ModularReadOnlyReason.AMBIGUOUS_MODEL -> SessionReadOnlyReason.AMBIGUOUS_MODEL
    ModularReadOnlyReason.INCOMPATIBLE_STATE -> SessionReadOnlyReason.INCOMPATIBLE_STATE
}

internal fun ModularSessionFailure.toSessionFailure(): SessionFailure = when (this) {
    is ModularSessionFailure.Transport -> SessionFailure.Transport(
        stage = stage.toSessionStage(),
        failure = failure.toSessionTransportFailure(),
    )

    is ModularSessionFailure.Timeout -> SessionFailure.Timeout(stage.toSessionStage())

    is ModularSessionFailure.Encode -> SessionFailure.Encode

    is ModularSessionFailure.Model -> SessionFailure.Model

    is ModularSessionFailure.Closed -> SessionFailure.Closed
}

internal fun ModularIoStage.toSessionStage(): SessionIoStage = when (this) {
    ModularIoStage.CONNECT -> SessionIoStage.CONNECT
    ModularIoStage.SEND -> SessionIoStage.SEND
    ModularIoStage.RECEIVE -> SessionIoStage.RECEIVE
    ModularIoStage.CLOSE -> SessionIoStage.CLOSE
}

internal fun ModularTransportFailure.toSessionTransportFailure(): SessionTransportFailure = when (this) {
    ModularTransportFailure.DISCONNECTED -> SessionTransportFailure.DISCONNECTED
    ModularTransportFailure.CLOSED -> SessionTransportFailure.CLOSED
    ModularTransportFailure.DEVICE_NOT_FOUND -> SessionTransportFailure.DEVICE_NOT_FOUND
    ModularTransportFailure.AMBIGUOUS_DEVICE -> SessionTransportFailure.AMBIGUOUS_DEVICE
    ModularTransportFailure.ACCESS_DENIED -> SessionTransportFailure.ACCESS_DENIED
    ModularTransportFailure.BUSY -> SessionTransportFailure.BUSY
    ModularTransportFailure.UNAVAILABLE -> SessionTransportFailure.UNAVAILABLE
    ModularTransportFailure.IO -> SessionTransportFailure.IO
}

internal fun ModularModeCycle.toSessionCycle(): SessionCycle = SessionCycle(
    changed = changed.toSessionWriteOutcome(),
    restored = restored.toSessionWriteOutcome(),
)

/**
 * Downgrades a write that may have reached the device across the phone-link loss.
 *
 * While the live phone-link gate blocks control, a confirmed or accepted result cannot be presented
 * as applied; the tile, the writer and the surface action receiver share this one mapping.
 */
internal fun SessionWriteOutcome.unconfirmedOnPhoneLinkBlock(blocked: Boolean): SessionWriteOutcome {
    if (!blocked) return this
    return when (this) {
        is SessionWriteOutcome.Applied,
        is SessionWriteOutcome.AlreadyInState,
        is SessionWriteOutcome.Accepted,
        -> SessionWriteOutcome.Failed(SessionCommandFailure.Unconfirmed)

        else -> this
    }
}

internal fun ModularWriteResult.toSessionWriteOutcome(): SessionWriteOutcome = when (this) {
    is ModularWriteResult.Applied -> SessionWriteOutcome.Applied(snapshot.toSessionSnapshot())

    is ModularWriteResult.AlreadyInState -> SessionWriteOutcome.AlreadyInState(
        snapshot.toSessionSnapshot(),
    )

    is ModularWriteResult.Accepted -> SessionWriteOutcome.Accepted(snapshot.toSessionSnapshot())

    is ModularWriteResult.Rejected -> SessionWriteOutcome.Rejected(reason.toSessionRejection())

    is ModularWriteResult.Failed -> SessionWriteOutcome.Failed(failure.toSessionCommandFailure())

    is ModularWriteResult.SleepAudioPartial -> SessionWriteOutcome.SleepAudioPartial(
        observed = observed?.toSessionSleepAudio(),
        failure = failure.toSessionCommandFailure(),
    )

    is ModularWriteResult.SleepAudioMismatch -> SessionWriteOutcome.SleepAudioMismatch(
        requested = requested?.toSessionPostSleepAudio(),
        observed = observed?.toSessionSleepAudio(),
    )

    is ModularWriteResult.UnsupportedOutcome -> SessionWriteOutcome.UnsupportedOutcome
}

internal fun ModularLiveEqualizerOutcome.toSessionLiveEqualizerOutcome(): SessionLiveEqualizerOutcome = when (this) {
    ModularLiveEqualizerOutcome.Queued -> SessionLiveEqualizerOutcome.Queued

    is ModularLiveEqualizerOutcome.Rejected ->
        SessionLiveEqualizerOutcome.Rejected(reason.toSessionRejection())
}

internal fun ModularPostSleepAudio.toSessionPostSleepAudio(): SessionPostSleepAudio = when (this) {
    ModularPostSleepAudio.PAUSE -> SessionPostSleepAudio.PAUSE
    ModularPostSleepAudio.PLAY_LOCAL -> SessionPostSleepAudio.PLAY_LOCAL
}

internal fun ModularSleepAudio.toSessionSleepAudio(): SessionSleepAudio = SessionSleepAudio(
    enabled = enabled,
    action = action.toSessionPostSleepAudio(),
)

internal fun ModularRejection.toSessionRejection(): SessionRejection = when (this) {
    ModularRejection.NOT_READY -> SessionRejection.NOT_READY
    ModularRejection.QUEUE_FULL -> SessionRejection.QUEUE_FULL
    ModularRejection.CLOSED -> SessionRejection.CLOSED
    ModularRejection.READ_ONLY -> SessionRejection.READ_ONLY
    ModularRejection.UNSUPPORTED_SETTING -> SessionRejection.UNSUPPORTED_SETTING
    ModularRejection.UNAVAILABLE_SETTING -> SessionRejection.UNAVAILABLE_SETTING
    ModularRejection.INVALID_VALUE -> SessionRejection.INVALID_VALUE
    ModularRejection.UNCONFIRMED_ACTION -> SessionRejection.UNCONFIRMED_ACTION
    ModularRejection.PEER_LIST_UNAVAILABLE -> SessionRejection.PEER_LIST_UNAVAILABLE
    ModularRejection.PEER_NOT_FOUND -> SessionRejection.PEER_NOT_FOUND
    ModularRejection.EXPIRED_IN_QUEUE -> SessionRejection.EXPIRED_IN_QUEUE
    ModularRejection.UNSUPPORTED_SOUND_MODE -> SessionRejection.UNSUPPORTED_SOUND_MODE
    ModularRejection.STALE_SESSION -> SessionRejection.STALE_SESSION
    ModularRejection.STALE_REVISION -> SessionRejection.STALE_REVISION
    ModularRejection.STALE_STORED_PRESET -> SessionRejection.STALE_STORED_PRESET
}

internal fun ModularCommandFailure.toSessionCommandFailure(): SessionCommandFailure = when (this) {
    is ModularCommandFailure.Session -> SessionCommandFailure.Session(failure.toSessionFailure())

    is ModularCommandFailure.ReadTimeout -> SessionCommandFailure.ReadTimeout(
        failure.toSessionFailure(),
    )

    is ModularCommandFailure.Disconnected -> SessionCommandFailure.Disconnected

    is ModularCommandFailure.ConfirmationInterrupted ->
        SessionCommandFailure.ConfirmationInterrupted(failure.toSessionFailure())

    is ModularCommandFailure.PeerListChanged -> SessionCommandFailure.PeerListChanged

    is ModularCommandFailure.PeerListMismatch -> SessionCommandFailure.PeerListMismatch

    is ModularCommandFailure.PeerListUnavailable -> SessionCommandFailure.PeerListUnavailable

    is ModularCommandFailure.EqualizerMismatch -> SessionCommandFailure.EqualizerMismatch

    is ModularCommandFailure.Unconfirmed -> SessionCommandFailure.Unconfirmed

    is ModularCommandFailure.AcknowledgementAmbiguous -> SessionCommandFailure.AcknowledgementAmbiguous

    is ModularCommandFailure.Rejected -> SessionCommandFailure.Rejected(reason.toSessionRejection())

    is ModularCommandFailure.PresetStopped -> SessionCommandFailure.PresetStopped(
        confirmed = confirmed.toSessionSnapshot(),
        reason = reason.toSessionPresetStopReason(),
    )
}

internal fun ModularPresetStopReason.toSessionPresetStopReason(): SessionPresetStopReason = when (this) {
    ModularPresetStopReason.ReadBackMismatch -> SessionPresetStopReason.ReadBackMismatch

    is ModularPresetStopReason.ConfirmationInterrupted -> SessionPresetStopReason.ConfirmationInterrupted(
        mayHaveWritten = mayHaveWritten,
        failure = failure.toSessionFailure(),
    )
}

/** Maps a typed bridge lifecycle failure onto the session vocabulary. */
internal fun ModularServiceException.toSessionOperationError(): SessionOperationError = when (this) {
    is ModularServiceException.AlreadyOpen -> SessionOperationError.ALREADY_OPEN

    is ModularServiceException.NotOpen -> SessionOperationError.NOT_OPEN

    is ModularServiceException.NotReady -> SessionOperationError.NOT_READY

    is ModularServiceException.RuntimeUnavailable -> SessionOperationError.RUNTIME_UNAVAILABLE

    is ModularServiceException.CloseFailed -> SessionOperationError.CLOSE_FAILED

    is ModularServiceException.SoundModeUnavailable ->
        SessionOperationError.SOUND_MODE_UNAVAILABLE

    is ModularServiceException.SoundModeUnsupported ->
        SessionOperationError.SOUND_MODE_UNSUPPORTED

    is ModularServiceException.ProfileStoreUnavailable ->
        SessionOperationError.PROFILE_STORE_UNAVAILABLE

    is ModularServiceException.ProfileStoreRevisionExhausted ->
        SessionOperationError.PROFILE_STORE_REVISION_EXHAUSTED

    is ModularServiceException.StoredPresetNotFound ->
        SessionOperationError.STORED_PRESET_NOT_FOUND

    is ModularServiceException.StoredPresetModelMismatch ->
        SessionOperationError.STORED_PRESET_MODEL_MISMATCH
}
