package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.phonelink.canonicalMacAddress
import com.oppzippy.openscq30.lib.bindings.AvailabilityReason
import com.oppzippy.openscq30.lib.bindings.ClientSettingAvailability
import com.oppzippy.openscq30.lib.bindings.ModularAvailability
import com.oppzippy.openscq30.lib.bindings.ModularAvailabilityReason
import com.oppzippy.openscq30.lib.bindings.ModularCatalogEntry
import com.oppzippy.openscq30.lib.bindings.ModularCommandFailure
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularEqualizer
import com.oppzippy.openscq30.lib.bindings.ModularEqualizerWrite
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularLiveEqualizerOutcome
import com.oppzippy.openscq30.lib.bindings.ModularModeCycle
import com.oppzippy.openscq30.lib.bindings.ModularPeer
import com.oppzippy.openscq30.lib.bindings.ModularPeerAction
import com.oppzippy.openscq30.lib.bindings.ModularPostSleepAudio
import com.oppzippy.openscq30.lib.bindings.ModularPresetStopReason
import com.oppzippy.openscq30.lib.bindings.ModularProfileStoreFailure
import com.oppzippy.openscq30.lib.bindings.ModularQuickPreset
import com.oppzippy.openscq30.lib.bindings.ModularReadOnlyReason
import com.oppzippy.openscq30.lib.bindings.ModularRejection
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSettingKind
import com.oppzippy.openscq30.lib.bindings.ModularSleepAudio
import com.oppzippy.openscq30.lib.bindings.ModularSnapshot
import com.oppzippy.openscq30.lib.bindings.ModularSoundMode
import com.oppzippy.openscq30.lib.bindings.ModularSoundModeSetting
import com.oppzippy.openscq30.lib.bindings.ModularStoredPresetApply
import com.oppzippy.openscq30.lib.bindings.ModularToggleSetting
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.wrapper.Setting
import java.math.BigDecimal

/**
 * Typed pilot state of the modular session, independent of the generated bindings.
 *
 * The bridge already returns typed values; this mapping only turns the binding shapes into the small
 * vocabulary the Compose screen displays, with signed numbers and stable names.
 */
data class ModularPilotView(
    val revision: Long,
    val generation: Long,
    val connection: ModularPilotConnection,
    val peerReadRequiresReconnect: Boolean = false,
)

/**
 * One published pilot revision with a monotonically increasing surface sequence.
 *
 * The sequence belongs to the coordinator and never restarts, unlike the session
 * generation which each new `SessionRunner` starts from one. Consumers that must
 * drop a delayed revision use this value, so a replaced session with a lower
 * generation is still accepted as the new state.
 */
data class ModularPilotState(
    val sequence: Long,
    val view: ModularPilotView,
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
data class ModularPilotSnapshot(
    val model: String,
    val firmware: String?,
    val battery: ModularPilotBattery,
    val charging: Boolean?,
    val mode: ModularPilotMode?,
    val modePosition: Int?,
    val modeAvailability: ModularPilotAvailability = ModularPilotAvailability.Available,
    val modeOptions: List<ModularPilotModeOption> = emptyList(),
    val equalizer: ModularPilotEqualizer? = null,
    val ldac: ModularPilotToggle? = null,
    /** The shared settings catalog confirmed on this snapshot, in catalog category order. */
    val catalog: List<ModularPilotCatalogEntry> = emptyList(),
    /** Why the configured profile store exists but its saved profiles cannot be read. */
    val profileStoreFailure: ModularPilotProfileStoreFailure? = null,
    /**
     * Remembered multipoint sources of this confirmed revision, or null when no complete list is reported.
     *
     * Each entry carries only an opaque bridge token and its active flag. Names, addresses and any index are
     * deliberately absent: an action submits the token of the source the user saw.
     */
    val peers: List<ModularPilotPeer>? = null,
)

/** Typed cause of an unavailable local profile read-out. */
enum class ModularPilotProfileStoreFailure {
    UNREADABLE,
    UNSUPPORTED_VERSION,
    INVALID_DATA,
}

/** One selectable mode of a model with a positioned sound-mode scale. */
data class ModularPilotModeOption(val mode: ModularPilotMode, val position: Int)

/** Confirmed equalizer curve and its current write admission. */
data class ModularPilotEqualizer(
    val presetId: Int,
    val gainsTenths: List<Int>,
    val minGainTenths: Int,
    val maxGainTenths: Int,
    val availability: ModularPilotAvailability,
)

/** Confirmed value of a boolean setting and its current write admission. */
data class ModularPilotToggle(val enabled: Boolean, val availability: ModularPilotAvailability)

/** One remembered multipoint source, identified only by the bridge's opaque token. */
data class ModularPilotPeer(
    val id: Long,
    val connected: Boolean,
    /** True when this source matched this phone, false when confirmed not to, null when unresolved. */
    val controlsThisDevice: Boolean? = false,
    val sourceName: String? = null,
) {
    override fun toString(): String {
        val renderedSourceName = sourceName?.let { "<redacted-source-name>" } ?: "null"
        return "ModularPilotPeer(id=$id, connected=$connected, " +
            "controlsThisDevice=$controlsThisDevice, sourceName=$renderedSourceName)"
    }
}

/** The actions a remembered source supports without exposing a position or address. */
enum class ModularPilotPeerAction {
    FORGET,
    CONNECT,
    DISCONNECT,
}

/** How a screen uses one row of the shared settings catalog. */
enum class ModularPilotSettingKind {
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
data class ModularPilotCatalogEntry(
    val settingId: String,
    val category: String,
    val kind: ModularPilotSettingKind,
    val setting: Setting,
    val availability: ModularPilotAvailability,
)

/**
 * Whether the confirmed state admits a write of one setting.
 *
 * Derived in the Rust adapter from the shared core's capabilities and confirmed
 * state; the Kotlin screen only renders the value and the reason.
 */
sealed interface ModularPilotAvailability {
    data object Available : ModularPilotAvailability

    data class ReadOnly(val reason: ModularPilotAvailabilityReason) : ModularPilotAvailability

    data class Unavailable(val reason: ModularPilotAvailabilityReason) : ModularPilotAvailability
}

/** Why a setting has no writable value in the confirmed state. */
enum class ModularPilotAvailabilityReason {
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
data class ModularPilotQuickPreset(val mode: ModularPilotModeOption?, val equalizer: ModularPilotEqualizerCurve?)

/** One equalizer curve a quick preset writes. */
data class ModularPilotEqualizerCurve(val presetId: Int, val gainsTenths: List<Int>)

/** Result of publishing one live equalizer position; [Queued] never confirms the curve. */
sealed interface ModularPilotLiveEqualizerOutcome {
    data object Queued : ModularPilotLiveEqualizerOutcome

    data class Rejected(val reason: ModularPilotRejection) : ModularPilotLiveEqualizerOutcome
}

/** Battery percentages reported by the device. */
data class ModularPilotBattery(val device: Int?, val left: Int?, val right: Int?, val case: Int?)

/** Sound mode reported by the device. */
enum class ModularPilotMode {
    NORMAL,
    NOISE_CANCELING,
    TRANSPARENCY,
    AIRPLANE_MODE,
}

/** Typed connection state of the modular session. */
sealed interface ModularPilotConnection {
    data object Connecting : ModularPilotConnection

    data class Ready(val snapshot: ModularPilotSnapshot) : ModularPilotConnection

    data class Reconnecting(val lastConfirmed: ModularPilotSnapshot, val failure: ModularPilotFailure) :
        ModularPilotConnection

    data class ReadOnly(
        val reason: ModularPilotReadOnlyReason,
        val model: String?,
        val lastConfirmed: ModularPilotSnapshot?,
    ) : ModularPilotConnection

    data object PoweringOff : ModularPilotConnection

    data object PoweredOff : ModularPilotConnection

    data object Closed : ModularPilotConnection

    data class Failed(val failure: ModularPilotFailure, val lastConfirmed: ModularPilotSnapshot?) :
        ModularPilotConnection
}

/** Why the session is read-only. */
enum class ModularPilotReadOnlyReason {
    UNKNOWN_IDENTITY,
    AMBIGUOUS_MODEL,
    INCOMPATIBLE_STATE,
}

/** Typed session failure without device identifiers or raw frames. */
sealed interface ModularPilotFailure {
    data class Transport(val stage: ModularPilotIoStage, val failure: ModularPilotTransportFailure) :
        ModularPilotFailure

    data class Timeout(val stage: ModularPilotIoStage) : ModularPilotFailure

    data object Encode : ModularPilotFailure

    data object Model : ModularPilotFailure

    data object Closed : ModularPilotFailure
}

/** Stage at which a session I/O operation failed. */
enum class ModularPilotIoStage {
    CONNECT,
    SEND,
    RECEIVE,
    CLOSE,
}

/** Classified transport failure. */
enum class ModularPilotTransportFailure {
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
sealed interface ModularPilotWriteOutcome {
    data class Applied(val snapshot: ModularPilotSnapshot) : ModularPilotWriteOutcome

    data class AlreadyInState(val snapshot: ModularPilotSnapshot) : ModularPilotWriteOutcome

    data class Accepted(val snapshot: ModularPilotSnapshot) : ModularPilotWriteOutcome

    data class Rejected(val reason: ModularPilotRejection) : ModularPilotWriteOutcome

    data class Failed(val failure: ModularPilotCommandFailure) : ModularPilotWriteOutcome

    data class SleepAudioPartial(val observed: ModularPilotSleepAudio?, val failure: ModularPilotCommandFailure) :
        ModularPilotWriteOutcome

    data class SleepAudioMismatch(val requested: ModularPilotPostSleepAudio?, val observed: ModularPilotSleepAudio?) :
        ModularPilotWriteOutcome

    data object UnsupportedOutcome : ModularPilotWriteOutcome
}

/** Post-sleep action of the D1301 sleep-audio choice. */
enum class ModularPilotPostSleepAudio {
    PAUSE,
    PLAY_LOCAL,
}

/** Confirmed D1301 sleep-audio fields. */
data class ModularPilotSleepAudio(val enabled: Boolean?, val action: ModularPilotPostSleepAudio)

/** Why the session refused a command before sending it. */
enum class ModularPilotRejection {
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
sealed interface ModularPilotCommandFailure {
    data class Session(val failure: ModularPilotFailure) : ModularPilotCommandFailure

    data class ReadTimeout(val failure: ModularPilotFailure) : ModularPilotCommandFailure

    data object Disconnected : ModularPilotCommandFailure

    data class ConfirmationInterrupted(val failure: ModularPilotFailure) : ModularPilotCommandFailure

    /** The remembered-source list changed or the selected source is no longer listed. */
    data object PeerListChanged : ModularPilotCommandFailure

    /** The fresh source list did not confirm removing the selected source. */
    data object PeerListMismatch : ModularPilotCommandFailure

    /** The remembered-source list could not be read or is unsupported. */
    data object PeerListUnavailable : ModularPilotCommandFailure

    /** A standalone equalizer write did not match the device read-back. */
    data object EqualizerMismatch : ModularPilotCommandFailure

    data object Unconfirmed : ModularPilotCommandFailure

    /** The session refused this write before sending it because an earlier acknowledgement is ambiguous. */
    data object AcknowledgementAmbiguous : ModularPilotCommandFailure

    data class Rejected(val reason: ModularPilotRejection) : ModularPilotCommandFailure

    /** A multi-field quick preset stopped after the carried snapshot's fields were confirmed. */
    data class PresetStopped(val confirmed: ModularPilotSnapshot, val reason: ModularPilotPresetStopReason) :
        ModularPilotCommandFailure
}

/** Why a multi-field quick preset stopped after confirming its earlier fields. */
sealed interface ModularPilotPresetStopReason {
    /** The fresh read-back did not match the field being confirmed. */
    data object ReadBackMismatch : ModularPilotPresetStopReason

    /** The link or session failed while a field was being confirmed. */
    data class ConfirmationInterrupted(val mayHaveWritten: Boolean, val failure: ModularPilotFailure) :
        ModularPilotPresetStopReason
}

/** Both writes of the reversible mode cycle. */
data class ModularPilotCycle(val changed: ModularPilotWriteOutcome, val restored: ModularPilotWriteOutcome)

/**
 * The session's typed result of applying one quick preset migrated from 1.x.
 *
 * [omittedFields] counts the preset's enabled 1.x fields that stay in the profile
 * store but are outside the pilot's sound-mode and equalizer projection.
 */
data class ModularPilotStoredPresetResult(
    val outcome: ModularPilotWriteOutcome,
    val omittedFields: Int,
    /**
     * The version of the stored record the outcome belongs to.
     *
     * Only a confirmed outcome (Applied or AlreadyInState) names the version the session applied;
     * every other outcome reports 0, so a version is never read out of a refusal or a failure.
     */
    val presetRevision: Long,
)

internal fun ModularStoredPresetApply.toPilotStoredPresetResult(): ModularPilotStoredPresetResult =
    ModularPilotStoredPresetResult(
        outcome = result.toPilotWriteOutcome(),
        omittedFields = omittedFields.toInt(),
        presetRevision = presetRevision.toLong(),
    )

/** Typed lifecycle failure of a pilot operation. */
enum class ModularPilotOperationError {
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

internal fun ModularSessionView.toPilotView(): ModularPilotView = ModularPilotView(
    revision = revision.toLong(),
    generation = generation.toLong(),
    connection = connection.toPilotConnection(),
    peerReadRequiresReconnect = peerReadRequiresReconnect,
)

internal fun ModularSnapshot.toPilotSnapshot(): ModularPilotSnapshot = ModularPilotSnapshot(
    model = model,
    firmware = firmware,
    battery = ModularPilotBattery(
        device = battery.device,
        left = battery.left,
        right = battery.right,
        case = battery.case,
    ),
    charging = charging,
    mode = mode?.toPilotMode(),
    modePosition = modePosition,
    modeAvailability = modeAvailability.toPilotAvailability(),
    modeOptions = modeOptions.map { it.toPilotModeOption() },
    equalizer = equalizer?.toPilotEqualizer(),
    ldac = ldac?.toPilotToggle(),
    catalog = catalog.map { it.toPilotCatalogEntry() },
    profileStoreFailure = profileStoreFailure?.toPilotProfileStoreFailure(),
    peers = peers?.map { it.toPilotPeer() },
)

internal fun ModularProfileStoreFailure.toPilotProfileStoreFailure(): ModularPilotProfileStoreFailure = when (this) {
    ModularProfileStoreFailure.UNREADABLE -> ModularPilotProfileStoreFailure.UNREADABLE
    ModularProfileStoreFailure.UNSUPPORTED_VERSION -> ModularPilotProfileStoreFailure.UNSUPPORTED_VERSION
    ModularProfileStoreFailure.INVALID_DATA -> ModularPilotProfileStoreFailure.INVALID_DATA
}

internal fun ModularSoundModeSetting.toPilotModeOption(): ModularPilotModeOption = ModularPilotModeOption(
    mode = mode.toPilotMode(),
    position = position,
)

internal fun ModularCatalogEntry.toPilotCatalogEntry(): ModularPilotCatalogEntry = ModularPilotCatalogEntry(
    settingId = settingId,
    category = category,
    kind = kind.toPilotSettingKind(),
    setting = setting,
    availability = availability.toPilotAvailability(),
)

internal fun ModularPeer.toPilotPeer(): ModularPilotPeer = ModularPilotPeer(
    id = id.toLong(),
    connected = connected,
    controlsThisDevice = controlsThisDevice,
    sourceName = sourceName,
)

internal fun ModularPilotPeerAction.toBinding(): ModularPeerAction = when (this) {
    ModularPilotPeerAction.FORGET -> ModularPeerAction.FORGET
    ModularPilotPeerAction.CONNECT -> ModularPeerAction.CONNECT
    ModularPilotPeerAction.DISCONNECT -> ModularPeerAction.DISCONNECT
}

internal fun ModularSettingKind.toPilotSettingKind(): ModularPilotSettingKind = when (this) {
    ModularSettingKind.CONTROL -> ModularPilotSettingKind.CONTROL
    ModularSettingKind.INFORMATION -> ModularPilotSettingKind.INFORMATION
    ModularSettingKind.ACTION -> ModularPilotSettingKind.ACTION
}

internal fun ClientSettingAvailability.toPilotAvailability(): ModularPilotAvailability = when (this) {
    is ClientSettingAvailability.Available -> ModularPilotAvailability.Available

    is ClientSettingAvailability.ReadOnly ->
        ModularPilotAvailability.ReadOnly(reason.toPilotAvailabilityReason())

    is ClientSettingAvailability.Unavailable ->
        ModularPilotAvailability.Unavailable(reason.toPilotAvailabilityReason())
}

internal fun AvailabilityReason.toPilotAvailabilityReason(): ModularPilotAvailabilityReason = when (this) {
    AvailabilityReason.REQUIRES_BOTH_EARBUDS -> ModularPilotAvailabilityReason.REQUIRES_BOTH_EARBUDS
    AvailabilityReason.NO_READ_BACK -> ModularPilotAvailabilityReason.NO_READ_BACK
    AvailabilityReason.NO_DEVICE_STATE -> ModularPilotAvailabilityReason.NO_DEVICE_STATE
    AvailabilityReason.MODEL_WITHOUT_WRITE -> ModularPilotAvailabilityReason.MODEL_WITHOUT_WRITE
}

internal fun ModularAvailability.toPilotAvailability(): ModularPilotAvailability = when (this) {
    is ModularAvailability.Available -> ModularPilotAvailability.Available

    is ModularAvailability.ReadOnly ->
        ModularPilotAvailability.ReadOnly(reason.toPilotAvailabilityReason())

    is ModularAvailability.Unavailable ->
        ModularPilotAvailability.Unavailable(reason.toPilotAvailabilityReason())
}

internal fun ModularAvailabilityReason.toPilotAvailabilityReason(): ModularPilotAvailabilityReason = when (this) {
    ModularAvailabilityReason.MODEL_WITHOUT_WRITE -> ModularPilotAvailabilityReason.MODEL_WITHOUT_WRITE
    ModularAvailabilityReason.NOT_REPORTED -> ModularPilotAvailabilityReason.NOT_REPORTED
    ModularAvailabilityReason.WRITE_NOT_ADMITTED -> ModularPilotAvailabilityReason.WRITE_NOT_ADMITTED
}

internal fun ModularEqualizer.toPilotEqualizer(): ModularPilotEqualizer = ModularPilotEqualizer(
    presetId = presetId.toInt(),
    gainsTenths = gainsTenths,
    minGainTenths = minGainTenths,
    maxGainTenths = maxGainTenths,
    availability = availability.toPilotAvailability(),
)

internal fun ModularToggleSetting.toPilotToggle(): ModularPilotToggle = ModularPilotToggle(
    enabled = enabled,
    availability = availability.toPilotAvailability(),
)

/**
 * The submitted shape of one quick preset.
 *
 * The session re-checks every field against its confirmed state and returns its
 * own typed result, so the screen displays what was confirmed rather than what
 * was requested. This shape only carries the request to the bridge.
 */
internal fun ModularPilotQuickPreset.toBinding(): ModularQuickPreset = ModularQuickPreset(
    soundMode = mode?.let { option ->
        ModularSoundModeSetting(mode = option.mode.toBindingMode(), position = option.position)
    },
    equalizer = equalizer?.let { curve ->
        ModularEqualizerWrite(presetId = curve.presetId.toUShort(), gainsTenths = curve.gainsTenths)
    },
)

internal fun ModularPilotMode.toBindingMode(): ModularSoundMode = when (this) {
    ModularPilotMode.NORMAL -> ModularSoundMode.NORMAL
    ModularPilotMode.NOISE_CANCELING -> ModularSoundMode.NOISE_CANCELING
    ModularPilotMode.TRANSPARENCY -> ModularSoundMode.TRANSPARENCY
    ModularPilotMode.AIRPLANE_MODE -> ModularSoundMode.AIRPLANE_MODE
}

internal fun ModularSoundMode.toPilotMode(): ModularPilotMode = when (this) {
    ModularSoundMode.NORMAL -> ModularPilotMode.NORMAL
    ModularSoundMode.NOISE_CANCELING -> ModularPilotMode.NOISE_CANCELING
    ModularSoundMode.TRANSPARENCY -> ModularPilotMode.TRANSPARENCY
    ModularSoundMode.AIRPLANE_MODE -> ModularPilotMode.AIRPLANE_MODE
}

internal fun ModularConnection.toPilotConnection(): ModularPilotConnection = when (this) {
    is ModularConnection.Connecting -> ModularPilotConnection.Connecting

    is ModularConnection.Ready -> ModularPilotConnection.Ready(snapshot.toPilotSnapshot())

    is ModularConnection.Reconnecting -> ModularPilotConnection.Reconnecting(
        lastConfirmed = lastConfirmed.toPilotSnapshot(),
        failure = failure.toPilotFailure(),
    )

    is ModularConnection.ReadOnly -> ModularPilotConnection.ReadOnly(
        reason = reason.toPilotReadOnlyReason(),
        model = model,
        lastConfirmed = lastConfirmed?.toPilotSnapshot(),
    )

    is ModularConnection.PoweringOff -> ModularPilotConnection.PoweringOff

    is ModularConnection.PoweredOff -> ModularPilotConnection.PoweredOff

    is ModularConnection.Closed -> ModularPilotConnection.Closed

    is ModularConnection.Failed -> ModularPilotConnection.Failed(
        failure = failure.toPilotFailure(),
        lastConfirmed = lastConfirmed?.toPilotSnapshot(),
    )
}

internal fun ModularReadOnlyReason.toPilotReadOnlyReason(): ModularPilotReadOnlyReason = when (this) {
    ModularReadOnlyReason.UNKNOWN_IDENTITY -> ModularPilotReadOnlyReason.UNKNOWN_IDENTITY
    ModularReadOnlyReason.AMBIGUOUS_MODEL -> ModularPilotReadOnlyReason.AMBIGUOUS_MODEL
    ModularReadOnlyReason.INCOMPATIBLE_STATE -> ModularPilotReadOnlyReason.INCOMPATIBLE_STATE
}

internal fun ModularSessionFailure.toPilotFailure(): ModularPilotFailure = when (this) {
    is ModularSessionFailure.Transport -> ModularPilotFailure.Transport(
        stage = stage.toPilotStage(),
        failure = failure.toPilotTransportFailure(),
    )

    is ModularSessionFailure.Timeout -> ModularPilotFailure.Timeout(stage.toPilotStage())

    is ModularSessionFailure.Encode -> ModularPilotFailure.Encode

    is ModularSessionFailure.Model -> ModularPilotFailure.Model

    is ModularSessionFailure.Closed -> ModularPilotFailure.Closed
}

internal fun ModularIoStage.toPilotStage(): ModularPilotIoStage = when (this) {
    ModularIoStage.CONNECT -> ModularPilotIoStage.CONNECT
    ModularIoStage.SEND -> ModularPilotIoStage.SEND
    ModularIoStage.RECEIVE -> ModularPilotIoStage.RECEIVE
    ModularIoStage.CLOSE -> ModularPilotIoStage.CLOSE
}

internal fun ModularTransportFailure.toPilotTransportFailure(): ModularPilotTransportFailure = when (this) {
    ModularTransportFailure.DISCONNECTED -> ModularPilotTransportFailure.DISCONNECTED
    ModularTransportFailure.CLOSED -> ModularPilotTransportFailure.CLOSED
    ModularTransportFailure.DEVICE_NOT_FOUND -> ModularPilotTransportFailure.DEVICE_NOT_FOUND
    ModularTransportFailure.AMBIGUOUS_DEVICE -> ModularPilotTransportFailure.AMBIGUOUS_DEVICE
    ModularTransportFailure.ACCESS_DENIED -> ModularPilotTransportFailure.ACCESS_DENIED
    ModularTransportFailure.BUSY -> ModularPilotTransportFailure.BUSY
    ModularTransportFailure.UNAVAILABLE -> ModularPilotTransportFailure.UNAVAILABLE
    ModularTransportFailure.IO -> ModularPilotTransportFailure.IO
}

internal fun ModularModeCycle.toPilotCycle(): ModularPilotCycle = ModularPilotCycle(
    changed = changed.toPilotWriteOutcome(),
    restored = restored.toPilotWriteOutcome(),
)

/**
 * Downgrades a write that may have reached the device across the phone-link loss.
 *
 * While the live phone-link gate blocks control, a confirmed or accepted result cannot be presented
 * as applied; the tile, the writer and the surface action receiver share this one mapping.
 */
internal fun ModularPilotWriteOutcome.unconfirmedOnPhoneLinkBlock(blocked: Boolean): ModularPilotWriteOutcome {
    if (!blocked) return this
    return when (this) {
        is ModularPilotWriteOutcome.Applied,
        is ModularPilotWriteOutcome.AlreadyInState,
        is ModularPilotWriteOutcome.Accepted,
        -> ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed)

        else -> this
    }
}

internal fun ModularWriteResult.toPilotWriteOutcome(): ModularPilotWriteOutcome = when (this) {
    is ModularWriteResult.Applied -> ModularPilotWriteOutcome.Applied(snapshot.toPilotSnapshot())

    is ModularWriteResult.AlreadyInState -> ModularPilotWriteOutcome.AlreadyInState(
        snapshot.toPilotSnapshot(),
    )

    is ModularWriteResult.Accepted -> ModularPilotWriteOutcome.Accepted(snapshot.toPilotSnapshot())

    is ModularWriteResult.Rejected -> ModularPilotWriteOutcome.Rejected(reason.toPilotRejection())

    is ModularWriteResult.Failed -> ModularPilotWriteOutcome.Failed(failure.toPilotCommandFailure())

    is ModularWriteResult.SleepAudioPartial -> ModularPilotWriteOutcome.SleepAudioPartial(
        observed = observed?.toPilotSleepAudio(),
        failure = failure.toPilotCommandFailure(),
    )

    is ModularWriteResult.SleepAudioMismatch -> ModularPilotWriteOutcome.SleepAudioMismatch(
        requested = requested?.toPilotPostSleepAudio(),
        observed = observed?.toPilotSleepAudio(),
    )

    is ModularWriteResult.UnsupportedOutcome -> ModularPilotWriteOutcome.UnsupportedOutcome
}

internal fun ModularLiveEqualizerOutcome.toPilotLiveEqualizerOutcome(): ModularPilotLiveEqualizerOutcome = when (this) {
    ModularLiveEqualizerOutcome.Queued -> ModularPilotLiveEqualizerOutcome.Queued

    is ModularLiveEqualizerOutcome.Rejected ->
        ModularPilotLiveEqualizerOutcome.Rejected(reason.toPilotRejection())
}

internal fun ModularPostSleepAudio.toPilotPostSleepAudio(): ModularPilotPostSleepAudio = when (this) {
    ModularPostSleepAudio.PAUSE -> ModularPilotPostSleepAudio.PAUSE
    ModularPostSleepAudio.PLAY_LOCAL -> ModularPilotPostSleepAudio.PLAY_LOCAL
}

internal fun ModularSleepAudio.toPilotSleepAudio(): ModularPilotSleepAudio = ModularPilotSleepAudio(
    enabled = enabled,
    action = action.toPilotPostSleepAudio(),
)

internal fun ModularRejection.toPilotRejection(): ModularPilotRejection = when (this) {
    ModularRejection.NOT_READY -> ModularPilotRejection.NOT_READY
    ModularRejection.QUEUE_FULL -> ModularPilotRejection.QUEUE_FULL
    ModularRejection.CLOSED -> ModularPilotRejection.CLOSED
    ModularRejection.READ_ONLY -> ModularPilotRejection.READ_ONLY
    ModularRejection.UNSUPPORTED_SETTING -> ModularPilotRejection.UNSUPPORTED_SETTING
    ModularRejection.UNAVAILABLE_SETTING -> ModularPilotRejection.UNAVAILABLE_SETTING
    ModularRejection.INVALID_VALUE -> ModularPilotRejection.INVALID_VALUE
    ModularRejection.UNCONFIRMED_ACTION -> ModularPilotRejection.UNCONFIRMED_ACTION
    ModularRejection.PEER_LIST_UNAVAILABLE -> ModularPilotRejection.PEER_LIST_UNAVAILABLE
    ModularRejection.PEER_NOT_FOUND -> ModularPilotRejection.PEER_NOT_FOUND
    ModularRejection.EXPIRED_IN_QUEUE -> ModularPilotRejection.EXPIRED_IN_QUEUE
    ModularRejection.UNSUPPORTED_SOUND_MODE -> ModularPilotRejection.UNSUPPORTED_SOUND_MODE
    ModularRejection.STALE_SESSION -> ModularPilotRejection.STALE_SESSION
    ModularRejection.STALE_REVISION -> ModularPilotRejection.STALE_REVISION
    ModularRejection.STALE_STORED_PRESET -> ModularPilotRejection.STALE_STORED_PRESET
}

internal fun ModularCommandFailure.toPilotCommandFailure(): ModularPilotCommandFailure = when (this) {
    is ModularCommandFailure.Session -> ModularPilotCommandFailure.Session(failure.toPilotFailure())

    is ModularCommandFailure.ReadTimeout -> ModularPilotCommandFailure.ReadTimeout(
        failure.toPilotFailure(),
    )

    is ModularCommandFailure.Disconnected -> ModularPilotCommandFailure.Disconnected

    is ModularCommandFailure.ConfirmationInterrupted ->
        ModularPilotCommandFailure.ConfirmationInterrupted(failure.toPilotFailure())

    is ModularCommandFailure.PeerListChanged -> ModularPilotCommandFailure.PeerListChanged

    is ModularCommandFailure.PeerListMismatch -> ModularPilotCommandFailure.PeerListMismatch

    is ModularCommandFailure.PeerListUnavailable -> ModularPilotCommandFailure.PeerListUnavailable

    is ModularCommandFailure.EqualizerMismatch -> ModularPilotCommandFailure.EqualizerMismatch

    is ModularCommandFailure.Unconfirmed -> ModularPilotCommandFailure.Unconfirmed

    is ModularCommandFailure.AcknowledgementAmbiguous -> ModularPilotCommandFailure.AcknowledgementAmbiguous

    is ModularCommandFailure.Rejected -> ModularPilotCommandFailure.Rejected(reason.toPilotRejection())

    is ModularCommandFailure.PresetStopped -> ModularPilotCommandFailure.PresetStopped(
        confirmed = confirmed.toPilotSnapshot(),
        reason = reason.toPilotPresetStopReason(),
    )
}

internal fun ModularPresetStopReason.toPilotPresetStopReason(): ModularPilotPresetStopReason = when (this) {
    ModularPresetStopReason.ReadBackMismatch -> ModularPilotPresetStopReason.ReadBackMismatch

    is ModularPresetStopReason.ConfirmationInterrupted -> ModularPilotPresetStopReason.ConfirmationInterrupted(
        mayHaveWritten = mayHaveWritten,
        failure = failure.toPilotFailure(),
    )
}

/** Maps a typed bridge lifecycle failure onto the pilot vocabulary. */
internal fun ModularServiceException.toPilotOperationError(): ModularPilotOperationError = when (this) {
    is ModularServiceException.AlreadyOpen -> ModularPilotOperationError.ALREADY_OPEN

    is ModularServiceException.NotOpen -> ModularPilotOperationError.NOT_OPEN

    is ModularServiceException.NotReady -> ModularPilotOperationError.NOT_READY

    is ModularServiceException.RuntimeUnavailable -> ModularPilotOperationError.RUNTIME_UNAVAILABLE

    is ModularServiceException.CloseFailed -> ModularPilotOperationError.CLOSE_FAILED

    is ModularServiceException.SoundModeUnavailable ->
        ModularPilotOperationError.SOUND_MODE_UNAVAILABLE

    is ModularServiceException.SoundModeUnsupported ->
        ModularPilotOperationError.SOUND_MODE_UNSUPPORTED

    is ModularServiceException.ProfileStoreUnavailable ->
        ModularPilotOperationError.PROFILE_STORE_UNAVAILABLE

    is ModularServiceException.ProfileStoreRevisionExhausted ->
        ModularPilotOperationError.PROFILE_STORE_REVISION_EXHAUSTED

    is ModularServiceException.StoredPresetNotFound ->
        ModularPilotOperationError.STORED_PRESET_NOT_FOUND

    is ModularServiceException.StoredPresetModelMismatch ->
        ModularPilotOperationError.STORED_PRESET_MODEL_MISMATCH
}
