package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.ModularBattery
import com.oppzippy.openscq30.lib.bindings.ModularCommandFailure
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularModeCycle
import com.oppzippy.openscq30.lib.bindings.ModularRejection
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularSessionListener
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSnapshot
import com.oppzippy.openscq30.lib.bindings.ModularSoundMode
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

/**
 * A controllable stand-in for the generated UniFFI session service.
 *
 * Operations the concurrency tests need to observe can be gated, and listener revisions are delivered only
 * when the test asks [emit] or [deliverToListener] to, so every event order is reproducible. It keeps the
 * listener reference after a close, which lets a test deliver a late revision of a replaced session.
 */
internal class FakeModularSessionBridge(private val initialMode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING) :
    ModularSessionBridge {
    var openCount = 0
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

    var current: ModularSessionView = closedView(0uL)
        private set

    private val concurrentCycles = AtomicInteger(0)
    private var cycleEntered = Semaphore(0)
    private var cyclePermits = Semaphore(0)
    private var closeEntered = Semaphore(0)
    private var closePermits = Semaphore(0)
    private var cycleGateArmed = false
    private var closeGateArmed = false
    private var closeStarted = false
    private var openFailure: Exception? = null
    private var closeFailure: ModularSessionFailure? = null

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

    /** Gates the close on a permit released by [releaseClose]. */
    fun armCloseGate() {
        closeGateArmed = true
        closeEntered = Semaphore(0)
        closePermits = Semaphore(0)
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
        emit(readyView(revision, mode))
    }

    /** Delivers a revision to the registered listener without publishing it. */
    fun deliverToListener(view: ModularSessionView) {
        listener?.onView(view)
    }

    override fun open() {
        openCount++
        openFailure?.let { throw it }
        current = connectingView(1uL)
    }

    override fun currentView(): ModularSessionView = current

    override fun subscribe(listener: ModularSessionListener): ModularSessionRegistration {
        subscribeCount++
        activeRegistrations++
        this.listener = listener
        // The production bridge delivers the cached revision before returning.
        listener.onView(current)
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

    override fun closeSession() {
        closeStarted = true
        closeCount++
        if (closeGateArmed) {
            closeEntered.release()
            closePermits.acquire()
        }
        val failure = closeFailure
        val confirmed = lastConfirmedSnapshot()
        current = if (failure == null) {
            closedView(current.revision + 1uL)
        } else {
            failedView(current.revision + 1uL, failure, confirmed)
        }
        listener?.onView(current)
        if (failure != null) {
            // The production bridge released the transport before it reports the replaced session's cause.
            throw ModularServiceException.CloseFailed(failure)
        }
    }

    override fun destroy() {
        destroyed = true
    }

    private fun readyMode(): ModularSoundMode {
        val ready = current.connection as? ModularConnection.Ready
        return ready?.snapshot?.mode ?: initialMode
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

internal fun closedView(revision: ULong): ModularSessionView = ModularSessionView(
    revision = revision,
    generation = 0uL,
    connection = ModularConnection.Closed,
)

internal fun failedView(
    revision: ULong,
    failure: ModularSessionFailure,
    lastConfirmed: ModularSnapshot?,
): ModularSessionView = ModularSessionView(
    revision = revision,
    generation = 1uL,
    connection = ModularConnection.Failed(failure = failure, lastConfirmed = lastConfirmed),
)

internal fun connectingView(revision: ULong): ModularSessionView = ModularSessionView(
    revision = revision,
    generation = 1uL,
    connection = ModularConnection.Connecting,
)

internal fun readyView(
    revision: ULong,
    mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING,
): ModularSessionView = ModularSessionView(
    revision = revision,
    generation = 1uL,
    connection = ModularConnection.Ready(snapshot(mode)),
)

internal fun snapshot(mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING, position: Int = 11): ModularSnapshot =
    ModularSnapshot(
        model = "A3954",
        firmware = "04.29",
        battery = ModularBattery(device = null, left = 96, right = 98, case = 100),
        charging = false,
        mode = mode,
        modePosition = position,
    )

/**
 * One fake bridge per open, in the order the service creates them.
 *
 * A test can make the next bridge fail its open call and publish failures to the latest bridge, so the
 * coordinator tests control the exact event order.
 */
internal class FakeModularSessions : () -> ModularSessionBridge {
    val created = mutableListOf<FakeModularSessionBridge>()
    private var nextOpenFailure: Exception? = null

    override fun invoke(): ModularSessionBridge = FakeModularSessionBridge().also { bridge ->
        created += bridge
        nextOpenFailure?.let { failure ->
            bridge.failOpenWith(failure)
            nextOpenFailure = null
        }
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
        bridge.emit(failedView(bridge.current.revision + 1uL, failure, lastConfirmed))
    }
}
