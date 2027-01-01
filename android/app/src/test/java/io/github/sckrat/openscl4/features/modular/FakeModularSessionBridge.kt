package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommConnector
import io.github.sckrat.openscl4.lib.bindings.ModularAvailability
import io.github.sckrat.openscl4.lib.bindings.ModularAvailabilityReason
import io.github.sckrat.openscl4.lib.bindings.ModularBattery
import io.github.sckrat.openscl4.lib.bindings.ModularCatalogEntry
import io.github.sckrat.openscl4.lib.bindings.ModularCommandFailure
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularEqualizer
import io.github.sckrat.openscl4.lib.bindings.ModularIoStage
import io.github.sckrat.openscl4.lib.bindings.ModularLiveEqualizerOutcome
import io.github.sckrat.openscl4.lib.bindings.ModularModeCycle
import io.github.sckrat.openscl4.lib.bindings.ModularPeer
import io.github.sckrat.openscl4.lib.bindings.ModularPeerAction
import io.github.sckrat.openscl4.lib.bindings.ModularQuickPreset
import io.github.sckrat.openscl4.lib.bindings.ModularRejection
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommTarget
import io.github.sckrat.openscl4.lib.bindings.ModularServiceException
import io.github.sckrat.openscl4.lib.bindings.ModularSessionFailure
import io.github.sckrat.openscl4.lib.bindings.ModularSessionListener
import io.github.sckrat.openscl4.lib.bindings.ModularSessionView
import io.github.sckrat.openscl4.lib.bindings.ModularSnapshot
import io.github.sckrat.openscl4.lib.bindings.ModularSoundMode
import io.github.sckrat.openscl4.lib.bindings.ModularSoundModeSetting
import io.github.sckrat.openscl4.lib.bindings.ModularStoredPresetApply
import io.github.sckrat.openscl4.lib.bindings.ModularStoredPresetTarget
import io.github.sckrat.openscl4.lib.bindings.ModularToggleSetting
import io.github.sckrat.openscl4.lib.bindings.ModularTransportFailure
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/** One catalog write submitted to the fake bridge. */
internal data class SettingWriteCall(
    val sessionToken: ULong,
    val snapshotRevision: ULong,
    val settingId: String,
    val valueJson: String,
)

/** One remembered-source action submitted through the fake bridge. */
internal data class PeerWriteCall(
    val sessionToken: ULong,
    val snapshotRevision: ULong,
    val peerId: ULong,
    val action: ModularPeerAction,
)

/** One stored quick preset submitted to the fake bridge with its revision contract. */
internal data class StoredPresetApplyCall(
    val sessionToken: ULong,
    val snapshotRevision: ULong,
    val store: String,
    val model: String,
    val name: String,
    val presetRevision: ULong,
)

/**
 * A controllable stand-in for the generated UniFFI session service.
 *
 * Operations the concurrency tests need to observe can be gated, and listener revisions are delivered only
 * when the test asks [emit] or [deliverToListener] to, so every event order is reproducible. It keeps the
 * listener reference after a close, which lets a test deliver a late revision of a replaced session.
 */
internal class FakeModularSessionBridge(
    private val initialMode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING,
    private val model: String = "A3954",
    internal val generation: Long = 1L,
) : ModularSessionBridge {
    var openCount = 0
        private set
    var openDemoCount = 0
        private set
    var openRealCount = 0
        private set
    var closeCount = 0
        private set
    var subscribeCount = 0
        private set
    var cycleCount = 0
        private set
    var finishedCycles = 0
        private set
    var cancelledCycles = 0
        private set
    var destroyed = false
        private set
    var activeRegistrations = 0
        private set
    var registrationUnsubscribes = 0
        private set
    var registrationDestroys = 0
        private set
    var maxConcurrentCycles = 0
        private set

    var listener: ModularSessionListener? = null
        private set

    /** Optional shared log of open/close/subscribe calls, set by [FakeModularSessions]. */
    var events: MutableList<String>? = null

    var current: ModularSessionView = closedView(0uL, generation.toULong())
        private set

    /** Settings writes the screen submitted, in order. */
    val soundModeWrites = mutableListOf<ModularSoundModeSetting>()
    val quickPresetWrites = mutableListOf<ModularQuickPreset>()
    val ldacWrites = mutableListOf<Boolean>()
    val settingWrites = mutableListOf<SettingWriteCall>()
    val peerWrites = mutableListOf<PeerWriteCall>()
    val peerRefreshes = mutableListOf<Pair<ULong, ULong>>()

    /** Live equalizer publications the screen submitted, in order. */
    val liveEqualizerWrites = mutableListOf<SettingWriteCall>()

    /** Result the next live equalizer publication returns. */
    var nextLiveEqualizerResult: ModularLiveEqualizerOutcome = ModularLiveEqualizerOutcome.Queued

    /** Stored presets that passed the revision checks and would send frames, in order. */
    val storedPresetApplies = mutableListOf<Pair<String, String>>()

    /**
     * Current stored record revisions by model and name, for emulating the Rust version check.
     *
     * A key present here rejects an application carrying another preset revision with
     * [ModularRejection.STALE_STORED_PRESET] before any frame is recorded; an absent key keeps the
     * permissive default for tests that only exercise the session revision contract.
     */
    val storedPresetRevisions = mutableMapOf<Pair<String, String>, ULong>()
    val storedPresetSaves = mutableListOf<Pair<ULong, String>>()
    val storedPresetToggles = mutableListOf<Triple<String, String, Boolean>>()
    val storedPresetDeletes = mutableListOf<Pair<String, String>>()

    /** Every stored preset call with its token/revision, including the refused ones. */
    val storedPresetApplyCalls = mutableListOf<StoredPresetApplyCall>()

    /** Result the next stored-preset application returns. */
    var nextStoredPresetResult: ModularStoredPresetApply? = null

    /** The real RFCOMM targets the bridge was asked to open, in order. */
    val openRealTargets = mutableListOf<ModularRfcommTarget>()

    /** The connectors passed with those real targets. */
    val openRealConnectors = mutableListOf<AndroidRfcommConnector>()

    /** The connector whose session is open, closed by [closeSession] like the production drop guard. */
    private var activeConnector: AndroidRfcommConnector? = null

    /** Overrides the next settings write result; the write still records the request. */
    var nextWriteResult: ModularWriteResult? = null

    private val concurrentCycles = AtomicInteger(0)
    private var cycleEntered = Semaphore(0)
    private var cyclePermits = Semaphore(0)
    private var closeEntered = Semaphore(0)
    private var closePermits = Semaphore(0)
    private var writeEntered = Semaphore(0)
    private var writePermits = Semaphore(0)
    private var cycleGateArmed = false
    private var closeGateArmed = false
    private var writeGateArmed = false
    private var closeStarted = false
    private var openFailure: Exception? = null
    private var closeFailure: ModularSessionFailure? = null
    private var openGateArmed = false
    private var openEntered = Semaphore(0)
    private var openPermits = Semaphore(0)
    private val destroyedLatch = CountDownLatch(1)
    private val subscribedLatch = CountDownLatch(1)

    /** Makes the next open call fail with [failure]; the service still reports no session. */
    fun failOpenWith(failure: Exception) {
        openFailure = failure
    }

    /**
     * Makes the close simulate the production bridge after a lost link: the final typed failed revision is
     * published and the original cause is reported as [ModularServiceException.CloseFailed].
     */
    fun failCloseWith(failure: ModularSessionFailure) {
        closeFailure = failure
    }

    /** Gates every cycle on a permit released by [releaseCycles]. */
    fun armCycleGate() {
        cycleGateArmed = true
        cycleEntered = Semaphore(0)
        cyclePermits = Semaphore(0)
    }

    /** Waits until one gated cycle has entered the bridge. */
    fun awaitCycleEntered(timeoutMillis: Long = 10_000): Boolean =
        cycleEntered.tryAcquire(timeoutMillis, TimeUnit.MILLISECONDS)

    /** Releases the given number of gated cycles. */
    fun releaseCycles(permits: Int) {
        cyclePermits.release(permits)
    }

    /** Gates the open on a permit released by [releaseOpen]. */
    fun armOpenGate() {
        openGateArmed = true
        openEntered = Semaphore(0)
        openPermits = Semaphore(0)
    }

    /** Waits until a gated open entered the bridge. */
    fun awaitOpenEntered(timeoutMillis: Long = 10_000): Boolean =
        openEntered.tryAcquire(timeoutMillis, TimeUnit.MILLISECONDS)

    /** Releases the gated open. */
    fun releaseOpen() {
        openPermits.release()
    }

    /** Waits until the bridge was destroyed. */
    fun awaitDestroyed(timeoutMillis: Long = 10_000): Boolean =
        destroyedLatch.await(timeoutMillis, TimeUnit.MILLISECONDS)

    /** Waits until the bridge registered its listener. */
    fun awaitSubscribed(timeoutMillis: Long = 10_000): Boolean =
        subscribedLatch.await(timeoutMillis, TimeUnit.MILLISECONDS)

    /** Gates the close on a permit released by [releaseClose]. */
    fun armCloseGate() {
        closeGateArmed = true
        closeEntered = Semaphore(0)
        closePermits = Semaphore(0)
    }

    /** Gates every settings write on a permit released by [releaseWrites]. */
    fun armWriteGate() {
        writeGateArmed = true
        writeEntered = Semaphore(0)
        writePermits = Semaphore(0)
    }

    /** Waits until one gated settings write has entered the bridge. */
    fun awaitWriteEntered(timeoutMillis: Long = 10_000): Boolean =
        writeEntered.tryAcquire(timeoutMillis, TimeUnit.MILLISECONDS)

    /** Releases the given number of gated settings writes. */
    fun releaseWrites(permits: Int) {
        writePermits.release(permits)
    }

    /** Waits until the close has entered the bridge, so the old link release is in progress. */
    fun awaitCloseEntered(timeoutMillis: Long = 10_000): Boolean =
        closeEntered.tryAcquire(timeoutMillis, TimeUnit.MILLISECONDS)

    /** Releases the gated close. */
    fun releaseClose() {
        closePermits.release()
    }

    /** Publishes one revision and delivers it to the registered listener. */
    fun emit(view: ModularSessionView) {
        current = view
        listener?.onView(view)
    }

    /** Publishes a ready revision in the given mode. */
    fun emitReady(revision: ULong = current.revision + 1uL, mode: ModularSoundMode = initialMode) {
        emit(readyView(revision, mode, model = model, generation = generation.toULong()))
    }

    /** Delivers a revision to the registered listener without publishing it. */
    fun deliverToListener(view: ModularSessionView) {
        listener?.onView(view)
    }

    override fun openDemo() {
        events?.add("openDemo")
        openCount++
        openDemoCount++
        awaitOpenGate()
        openFailure?.let { throw it }
        current = connectingView(1uL, generation.toULong())
    }

    override fun openReal(target: ModularRfcommTarget, connector: AndroidRfcommConnector) {
        events?.add("openReal")
        openCount++
        openRealCount++
        openRealTargets += target
        openRealConnectors += connector
        awaitOpenGate()
        openFailure?.let { throw it }
        activeConnector = connector
        current = connectingView(1uL, generation.toULong())
    }

    private fun awaitOpenGate() {
        if (openGateArmed) {
            openEntered.release()
            openPermits.acquire()
        }
    }

    override fun currentView(): ModularSessionView = current

    override fun subscribe(listener: ModularSessionListener): ModularSessionRegistration {
        events?.add("subscribe")
        subscribeCount++
        activeRegistrations++
        this.listener = listener
        // The production bridge delivers the cached revision before returning.
        listener.onView(current)
        subscribedLatch.countDown()
        return FakeRegistration(this)
    }

    override fun cycleSoundMode(): ModularModeCycle {
        cycleCount++
        val concurrent = concurrentCycles.incrementAndGet()
        maxConcurrentCycles = maxOf(maxConcurrentCycles, concurrent)
        try {
            if (cycleGateArmed) {
                cycleEntered.release()
                cyclePermits.acquire()
            }
            if (closeStarted) {
                // The real bridge ends the queue on an explicit close: the
                // accepted cycle reports typed results instead of restoring.
                cancelledCycles++
                return cancelledCycle()
            }
            val original = readyMode()
            val changed = ModularWriteResult.Applied(snapshot(ModularSoundMode.NORMAL, 6))
            val restored = ModularWriteResult.Applied(snapshot(original, 11))
            emitReady(current.revision + 1uL, original)
            finishedCycles++
            return ModularModeCycle(changed = changed, restored = restored)
        } finally {
            concurrentCycles.decrementAndGet()
        }
    }

    override fun setSoundMode(setting: ModularSoundModeSetting): ModularWriteResult {
        soundModeWrites += setting
        awaitWriteGate()
        return nextWriteResult ?: confirmedWrite(setting.mode, setting.position)
    }

    override fun applyQuickPreset(preset: ModularQuickPreset): ModularWriteResult {
        quickPresetWrites += preset
        awaitWriteGate()
        return nextWriteResult ?: confirmedWrite(readyMode(), readyPosition())
    }

    override fun applyStoredQuickPreset(
        sessionToken: ULong,
        snapshotRevision: ULong,
        store: String,
        model: String,
        name: String,
        presetRevision: ULong,
    ): ModularStoredPresetApply {
        storedPresetApplyCalls += StoredPresetApplyCall(
            sessionToken,
            snapshotRevision,
            store,
            model,
            name,
            presetRevision,
        )
        if (snapshotRevision != current.revision) {
            return ModularStoredPresetApply(
                result = ModularWriteResult.Rejected(ModularRejection.STALE_REVISION),
                omittedFields = 0u,
                presetRevision = 0uL,
            )
        }
        if (sessionToken != current.sessionToken) {
            return ModularStoredPresetApply(
                result = ModularWriteResult.Rejected(ModularRejection.STALE_SESSION),
                omittedFields = 0u,
                presetRevision = 0uL,
            )
        }
        val expectedPresetRevision = storedPresetRevisions[model to name]
        if (expectedPresetRevision != null && expectedPresetRevision != presetRevision) {
            return ModularStoredPresetApply(
                result = ModularWriteResult.Rejected(ModularRejection.STALE_STORED_PRESET),
                omittedFields = 0u,
                presetRevision = 0uL,
            )
        }
        storedPresetApplies += model to name
        awaitWriteGate()
        return nextStoredPresetResult ?: ModularStoredPresetApply(
            result = nextWriteResult ?: confirmedWrite(readyMode(), readyPosition()),
            omittedFields = 0u,
            presetRevision = presetRevision,
        )
    }

    override fun saveQuickPreset(
        store: String,
        sessionToken: ULong,
        snapshotRevision: ULong,
        name: String,
    ): ModularWriteResult {
        storedPresetSaves += snapshotRevision to name
        awaitWriteGate()
        return nextWriteResult
            ?: ModularWriteResult.Applied(snapshot(readyMode(), readyPosition(), model = model))
    }

    override fun setQuickPresetFieldEnabled(
        store: String,
        sessionToken: ULong,
        snapshotRevision: ULong,
        target: ModularStoredPresetTarget,
        settingId: String,
        isEnabled: Boolean,
    ): ModularWriteResult {
        storedPresetToggles += Triple(target.name, settingId, isEnabled)
        awaitWriteGate()
        return nextWriteResult
            ?: ModularWriteResult.Applied(snapshot(readyMode(), readyPosition(), model = target.model))
    }

    override fun deleteQuickPreset(
        store: String,
        sessionToken: ULong,
        snapshotRevision: ULong,
        target: ModularStoredPresetTarget,
    ): ModularWriteResult {
        storedPresetDeletes += target.model to target.name
        awaitWriteGate()
        return nextWriteResult
            ?: ModularWriteResult.Applied(snapshot(readyMode(), readyPosition(), model = target.model))
    }

    override fun setLdac(enabled: Boolean): ModularWriteResult {
        ldacWrites += enabled
        awaitWriteGate()
        return nextWriteResult ?: ModularWriteResult.Applied(snapshot(readyMode(), readyPosition(), ldac = enabled))
    }

    override fun writeSetting(
        sessionToken: ULong,
        snapshotRevision: ULong,
        settingId: String,
        valueJson: String,
    ): ModularWriteResult {
        settingWrites += SettingWriteCall(sessionToken, snapshotRevision, settingId, valueJson)
        awaitWriteGate()
        return nextWriteResult ?: ModularWriteResult.Rejected(ModularRejection.STALE_REVISION)
    }

    override fun setLiveEqualizer(
        sessionToken: ULong,
        snapshotRevision: ULong,
        valueJson: String,
    ): ModularLiveEqualizerOutcome {
        liveEqualizerWrites += SettingWriteCall(sessionToken, snapshotRevision, "volumeAdjustments", valueJson)
        return nextLiveEqualizerResult
    }

    override fun writePeer(
        sessionToken: ULong,
        snapshotRevision: ULong,
        peerId: ULong,
        action: ModularPeerAction,
    ): ModularWriteResult {
        peerWrites += PeerWriteCall(sessionToken, snapshotRevision, peerId, action)
        awaitWriteGate()
        return nextWriteResult ?: ModularWriteResult.Rejected(ModularRejection.STALE_REVISION)
    }

    override fun refreshPeers(sessionToken: ULong, snapshotRevision: ULong): ModularWriteResult {
        peerRefreshes += sessionToken to snapshotRevision
        awaitWriteGate()
        return nextWriteResult ?: ModularWriteResult.Rejected(ModularRejection.STALE_REVISION)
    }

    private fun awaitWriteGate() {
        if (writeGateArmed) {
            writeEntered.release()
            writePermits.acquire()
        }
    }

    /** Confirms one mode write by publishing the fresh confirmed state, as the production bridge does. */
    private fun confirmedWrite(mode: ModularSoundMode, position: Int): ModularWriteResult {
        val confirmed = snapshot(mode, position, model = model)
        emitReady(current.revision + 1uL, mode)
        return ModularWriteResult.Applied(confirmed)
    }

    override fun closeSession() {
        events?.add("close")
        closeStarted = true
        closeCount++
        if (closeGateArmed) {
            closeEntered.release()
            closePermits.acquire()
        }
        // The real Rust bridge drops its transport on close, which calls the connector's closeSocket.
        activeConnector?.closeSocket()
        activeConnector = null
        val failure = closeFailure
        val confirmed = lastConfirmedSnapshot()
        current = if (failure == null) {
            closedView(current.revision + 1uL, generation.toULong())
        } else {
            failedView(current.revision + 1uL, failure, confirmed, generation.toULong())
        }
        listener?.onView(current)
        if (failure != null) {
            // The production bridge released the transport before it reports the replaced session's cause.
            throw ModularServiceException.CloseFailed(failure)
        }
    }

    override fun destroy() {
        events?.add("destroy")
        destroyed = true
        destroyedLatch.countDown()
    }

    private fun readyMode(): ModularSoundMode {
        val ready = current.connection as? ModularConnection.Ready
        return ready?.snapshot?.mode ?: initialMode
    }

    private fun readyPosition(): Int {
        val ready = current.connection as? ModularConnection.Ready
        return ready?.snapshot?.modePosition ?: 11
    }

    /** The last confirmed snapshot the current revision still carries, if any. */
    private fun lastConfirmedSnapshot(): ModularSnapshot? = when (val connection = current.connection) {
        is ModularConnection.Ready -> connection.snapshot
        is ModularConnection.Reconnecting -> connection.lastConfirmed
        is ModularConnection.ReadOnly -> connection.lastConfirmed
        is ModularConnection.Failed -> connection.lastConfirmed
        else -> null
    }

    /** The typed outcomes of a cycle whose confirmation the explicit close interrupted. */
    private fun cancelledCycle(): ModularModeCycle = ModularModeCycle(
        changed = ModularWriteResult.Failed(
            ModularCommandFailure.ConfirmationInterrupted(ModularSessionFailure.Closed),
        ),
        restored = ModularWriteResult.Rejected(ModularRejection.CLOSED),
    )

    private class FakeRegistration(private val bridge: FakeModularSessionBridge) : ModularSessionRegistration {
        private var unsubscribed = false
        private var destroyed = false

        override fun unsubscribe() {
            if (!unsubscribed) {
                unsubscribed = true
                bridge.registrationUnsubscribes++
                bridge.activeRegistrations--
            }
        }

        override fun destroy() {
            if (!destroyed) {
                destroyed = true
                bridge.registrationDestroys++
            }
        }
    }
}

/** The recoverable RFCOMM loss the coordinator tests recover from. */
internal val DISCONNECTED_FAILURE = ModularSessionFailure.Transport(
    stage = ModularIoStage.RECEIVE,
    failure = ModularTransportFailure.DISCONNECTED,
)

internal fun closedView(
    revision: ULong,
    generation: ULong = 0uL,
    sessionToken: ULong = generation,
): ModularSessionView = ModularSessionView(
    sessionToken = sessionToken,
    revision = revision,
    generation = generation,
    connection = ModularConnection.Closed,
)

internal fun failedView(
    revision: ULong,
    failure: ModularSessionFailure,
    lastConfirmed: ModularSnapshot?,
    generation: ULong = 1uL,
    sessionToken: ULong = generation,
): ModularSessionView = ModularSessionView(
    sessionToken = sessionToken,
    revision = revision,
    generation = generation,
    connection = ModularConnection.Failed(failure = failure, lastConfirmed = lastConfirmed),
)

internal fun connectingView(
    revision: ULong,
    generation: ULong = 1uL,
    sessionToken: ULong = generation,
): ModularSessionView = ModularSessionView(
    sessionToken = sessionToken,
    revision = revision,
    generation = generation,
    connection = ModularConnection.Connecting,
)

internal fun readyView(
    revision: ULong,
    mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING,
    model: String = "A3954",
    generation: ULong = 1uL,
    sessionToken: ULong = generation,
): ModularSessionView = ModularSessionView(
    sessionToken = sessionToken,
    revision = revision,
    generation = generation,
    connection = ModularConnection.Ready(snapshot(mode, model = model)),
)

internal fun snapshot(
    mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING,
    position: Int = 11,
    ldac: Boolean = false,
    equalizerAvailability: ModularAvailability = ModularAvailability.Available,
    ldacAvailability: ModularAvailability = ModularAvailability.Available,
    model: String = "A3954",
    modeAvailability: ModularAvailability = if (model == "A3954") {
        ModularAvailability.Available
    } else {
        ModularAvailability.Unavailable(ModularAvailabilityReason.MODEL_WITHOUT_WRITE)
    },
    modeOptions: List<ModularSoundModeSetting> = if (model == "A3954") defaultModeOptions() else emptyList(),
    catalog: List<ModularCatalogEntry> = emptyList(),
    peers: List<ModularPeer>? = null,
): ModularSnapshot = ModularSnapshot(
    model = model,
    firmware = if (model == "A3954") "04.29" else null,
    battery = ModularBattery(device = null, left = 96, right = 98, case = 100),
    charging = false,
    mode = mode,
    modePosition = position,
    modeAvailability = modeAvailability,
    modeOptions = modeOptions,
    equalizer = ModularEqualizer(
        presetId = 0xfefe.toUShort(),
        gainsTenths = List(10) { 0 },
        minGainTenths = -120,
        maxGainTenths = 134,
        availability = equalizerAvailability,
    ),
    ldac = ModularToggleSetting(enabled = ldac, availability = ldacAvailability),
    peers = peers,
    catalog = catalog,
    profileStoreFailure = null,
)

internal fun defaultModeOptions(): List<ModularSoundModeSetting> = listOf(
    ModularSoundModeSetting(ModularSoundMode.NORMAL, 6),
    ModularSoundModeSetting(ModularSoundMode.NOISE_CANCELING, 11),
)

/**
 * One fake bridge per open, in the order the service creates them.
 *
 * A test can make the next bridge fail its open call and publish failures to the latest bridge, so the
 * coordinator tests control the exact event order.
 */
internal class FakeModularSessions(
    private val models: List<String> = emptyList(),
    private val generations: List<Long> = emptyList(),
) : () -> ModularSessionBridge {
    val created = mutableListOf<FakeModularSessionBridge>()
    val events = mutableListOf<String>()
    private var nextOpenFailure: Exception? = null
    private var nextModelIndex = 0
    private val createdLock = ReentrantLock()
    private val createdCondition = createdLock.newCondition()

    override fun invoke(): ModularSessionBridge = FakeModularSessionBridge(
        model = models.getOrNull(nextModelIndex) ?: "A3954",
        generation = generations.getOrNull(nextModelIndex) ?: 1L,
    ).also { bridge ->
        nextModelIndex += 1
        bridge.events = events
        createdLock.lock()
        try {
            created += bridge
            createdCondition.signalAll()
        } finally {
            createdLock.unlock()
        }
        nextOpenFailure?.let { failure ->
            bridge.failOpenWith(failure)
            nextOpenFailure = null
        }
    }

    /** Waits until [count] bridges were created, without polling or yielding the test thread. */
    fun awaitCreated(count: Int, timeoutMillis: Long = 10_000): Boolean {
        val deadline = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(timeoutMillis)
        createdLock.lock()
        try {
            while (created.size < count) {
                val remaining = deadline - System.nanoTime()
                if (remaining <= 0L) return created.size >= count
                createdCondition.awaitNanos(remaining)
            }
        } finally {
            createdLock.unlock()
        }
        return true
    }

    /** Wait for this bridge's listener, even if another session replaces it before the test resumes. */
    fun awaitNewSubscription(expectedBridges: Int, timeoutMillis: Long = 10_000): FakeModularSessionBridge {
        val started = System.nanoTime()
        check(awaitCreated(expectedBridges, timeoutMillis)) { "Session $expectedBridges was not created" }
        val bridge = createdLock.withLock { created[expectedBridges - 1] }
        val elapsed = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - started)
        check(bridge.awaitSubscribed(timeoutMillis - elapsed)) { "Session $expectedBridges did not subscribe" }
        return bridge
    }

    fun last(): FakeModularSessionBridge = created.last()

    /** Makes the next created bridge fail its [ModularSessionBridge.open] call. */
    fun failNextOpen(failure: Exception) {
        nextOpenFailure = failure
    }

    /** Publishes the typed loss of the session the latest bridge belongs to. */
    fun emitFailure(
        failure: ModularSessionFailure = DISCONNECTED_FAILURE,
        lastConfirmed: ModularSnapshot? = snapshot(),
    ) {
        val bridge = last()
        bridge.emit(failedView(bridge.current.revision + 1uL, failure, lastConfirmed, bridge.generation.toULong()))
    }
}
