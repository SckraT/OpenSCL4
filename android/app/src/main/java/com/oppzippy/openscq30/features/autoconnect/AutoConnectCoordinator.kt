package com.oppzippy.openscq30.features.autoconnect

import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.toPilotView
import com.oppzippy.openscq30.features.phonelink.canonicalMacAddress
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSnapshot
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * The single owner of opening and reopening connections.
 *
 * The legacy autoconnect path decides which associated and saved devices an OS event may connect and
 * starts their device service ([handleConnectedDevice], [handleConnectedProfile],
 * [reconcileConnectedDevices]). The modular pilot is the second face of the same owner: a manual request,
 * an allowed OS event and the typed loss reported by the session converge into one queue
 * ([requestSessionOpen], [requestSessionSystemEvent], [sessionView]). At most one attempt runs at a time
 * and the next one starts only after the previous attempt finished and the earlier session released its
 * socket: every attempt closes the session that is still open before it opens the next one, and
 * [ModularDeviceService] serializes close and open.
 *
 * A loss of the active pilot session starts a recovery without another OS event. The coordinator keeps the
 * last confirmed snapshot on screen through the recovery window, retries inside it, and only publishes the
 * session's own [ModularConnection.Ready] state, which the session reaches after a fresh synchronization, so
 * a write is available only after that synchronization. After the window, or on a terminal cause, the typed
 * cause and the retry action are published. The autoconnect toggle gates only OS-event starts: an already
 * active session recovers while the toggle is off, and an explicit [disconnectSession] cancels every pending
 * attempt and releases the session. Revisions of a replaced session are ignored by [ModularDeviceService],
 * and a late outcome of a cancelled attempt is ignored by its epoch.
 *
 * [ADR-0004](../../../../../docs/adr/0004-autoconnect-companion-presence.md) owns the autoconnect toggle and
 * the presence flow. [AutoConnectService] forwards the eligible address to [requestSessionSystemEvent].
 * An explicit pilot open binds events to a single saved A3954 for the virtual scenario. The Android
 * platform transport and its device selection are part of #276.
 */
class AutoConnectCoordinator private constructor(
    private val isAutoConnectEnabled: () -> Boolean,
    private val associatedAddresses: () -> List<String>,
    private val savedDevices: suspend () -> List<PairedDevice>,
    private val connect: (String) -> Unit,
    private val pilot: PilotSession?,
) {
    /** The legacy autoconnect path: decides and starts the device service for eligible connected devices. */
    constructor(
        isAutoConnectEnabled: () -> Boolean,
        associatedAddresses: () -> List<String>,
        savedDevices: suspend () -> List<PairedDevice>,
        connect: (String) -> Unit,
    ) : this(
        isAutoConnectEnabled = isAutoConnectEnabled,
        associatedAddresses = associatedAddresses,
        savedDevices = savedDevices,
        connect = connect,
        pilot = null,
    )

    /** The modular pilot path: the same owner opens, recovers and closes the one pilot session. */
    internal constructor(
        isAutoConnectEnabled: () -> Boolean,
        session: ModularDeviceService,
        scope: CoroutineScope,
        savedPilotAddress: suspend () -> String? = { null },
        recoveryWindow: Duration = RECOVERY_WINDOW,
        retryDelays: List<Duration> = RETRY_DELAYS,
        attemptTimeout: Duration = ATTEMPT_TIMEOUT,
    ) : this(
        isAutoConnectEnabled = isAutoConnectEnabled,
        associatedAddresses = { emptyList() },
        savedDevices = { emptyList() },
        connect = {},
        pilot = PilotSession(
            service = session,
            scope = scope,
            savedPilotAddress = savedPilotAddress,
            isAutoConnectEnabled = isAutoConnectEnabled,
            recoveryWindow = recoveryWindow,
            retryDelays = retryDelays,
            attemptTimeout = attemptTimeout,
        ),
    )

    // Devices this coordinator has started, by canonical address; the start reconcile and profile reports skip them.
    private val startedAddresses = mutableSetOf<String>()

    /** The session state the pilot renders, including the recovery window and its typed failure. */
    val sessionView: StateFlow<ModularSessionView>
        get() = pilotSession().view

    /**
     * The one state flow the pilot's Compose screen, notification, widget and LDAC tile consume.
     *
     * It is derived from the service's single UniFFI subscription and the coordinator's recovery window, so
     * every surface shows the same confirmed snapshot, the same typed failure and the same write admission.
     * Collectors never open another session. The sequence never restarts, unlike the session generation, so a
     * new session that starts its generation from one is still the newest surface revision.
     */
    val pilotState: StateFlow<ModularPilotState>
        get() = pilotSession().pilotState

    /** Connects a device on its ACL broadcast, also when it was started before: the broadcast means it reconnected. */
    suspend fun handleConnectedDevice(macAddress: String) {
        if (!isSystemEventAllowed()) return
        if (!isEligible(macAddress)) return
        if (!isSystemEventAllowed()) return
        start(macAddress)
    }

    /**
     * Connects a device whose A2DP or HEADSET profile connected, unless it was started already.
     *
     * This continues the start reconcile for a device whose profiles came up after it read them, which is what happens
     * when a presence event starts the service before the profiles connect. It never starts a device twice: the
     * profiles of a device that its ACL broadcast started connect right after it.
     */
    suspend fun handleConnectedProfile(macAddress: String) = reconcileConnectedDevices(listOf(macAddress))

    /**
     * Connects devices that were already connected when autoconnect started. Each profile reports separately and a
     * device connecting meanwhile is started by its broadcast, so a device is connected at most once however many
     * reports list it.
     */
    suspend fun reconcileConnectedDevices(connectedAddresses: List<String>) {
        if (!isSystemEventAllowed()) return
        val candidates = AutoConnectCandidates.resolve(
            connectedAddresses = connectedAddresses,
            associatedAddresses = associatedAddresses(),
            savedDevices = savedDevices(),
        )
        currentCoroutineContext().ensureActive()
        if (!isSystemEventAllowed()) return
        candidates.filterNot { canonicalMacAddress(it) in startedAddresses }.forEach(::start)
    }

    /** A manual open or retry request from the pilot screen; the autoconnect toggle does not gate it. */
    fun requestSessionOpen() = pilotSession().requestOpen()

    /**
     * An allowed OS Bluetooth or companion-presence event that asks for the pilot's session.
     *
     * The legacy autoconnect path calls this for the same event that starts the legacy device service, after
     * its eligibility rule accepted the device; the autoconnect toggle still gates the request here.
     */
    fun requestSessionSystemEvent(macAddress: String) {
        if (!isSystemEventAllowed()) return
        pilotSession().requestSystemOpen(canonicalMacAddress(macAddress))
    }

    /**
     * Ends the pilot session and every pending attempt; the autoconnect toggle does not gate it.
     *
     * The call returns after the socket is released, so the screen cannot show a closed session while the
     * next open still waits for the previous link.
     */
    suspend fun disconnectSession() = pilotSession().disconnect()

    /**
     * The one rule for OS-event starts: the autoconnect toggle. Manual and recovery requests are the user
     * and the owned session asking, so they are never gated; extracting the rule keeps the legacy path and
     * the pilot from drifting apart.
     */
    private fun isSystemEventAllowed(): Boolean = isAutoConnectEnabled()

    private fun start(macAddress: String) {
        connect(macAddress)
        // Marked only once started: a failed start leaves the device to the next report.
        startedAddresses += canonicalMacAddress(macAddress)
    }

    private suspend fun isEligible(macAddress: String): Boolean = AutoConnectCandidates.resolve(
        connectedAddresses = listOf(macAddress),
        associatedAddresses = associatedAddresses(),
        savedDevices = savedDevices(),
    ).isNotEmpty()

    private fun pilotSession(): PilotSession = pilot ?: error("this coordinator owns the legacy autoconnect path")

    /**
     * The serialized owner of the modular pilot's session attempts.
     *
     * It is private to [AutoConnectCoordinator] so the one coordinator is the only owner of the decisions;
     * the queue and the window are implementation of that ownership.
     */
    private class PilotSession(
        private val service: ModularDeviceService,
        private val scope: CoroutineScope,
        private val savedPilotAddress: suspend () -> String?,
        private val isAutoConnectEnabled: () -> Boolean,
        private val recoveryWindow: Duration,
        private val retryDelays: List<Duration>,
        private val attemptTimeout: Duration,
    ) {
        private val events = Channel<Event>(Channel.UNLIMITED)
        private val _view = MutableStateFlow(service.sessionView.value)

        /**
         * The session state the pilot renders.
         *
         * During recovery it carries the last confirmed snapshot with a [ModularConnection.Reconnecting]
         * stage; after the window it carries the typed cause and the last confirmed snapshot as
         * [ModularConnection.Failed]. A canceled attempt never overwrites a newer state.
         */
        val view: StateFlow<ModularSessionView> = _view.asStateFlow()

        /**
         * The shared surface projection of [view].
         *
         * The mapping is pure and the flow is shared, so no collector can see a revision another collector
         * missed and no surface causes an extra native subscription. The sequence increases on every
         * published revision and never restarts, so a surface can order revisions across session
         * replacements.
         */
        private var publishSequence = 0L
        private val _pilotState = MutableStateFlow(ModularPilotState(0, _view.value.toPilotView()))
        val pilotState: StateFlow<ModularPilotState> = _pilotState.asStateFlow()

        private var phase: Phase = Phase.Idle
        private var epoch = 0L
        private var lastConfirmed: ModularSnapshot? = null
        private var lastFailure: ModularSessionFailure? = null
        private var retryIndex = 0
        private var attemptJob: Job? = null
        private var cleanupJob: Job? = null
        private var profileLookup: Job? = null
        private var profileLookupId = 0L
        private var selectedAddress: String? = null
        private var retryJob: Job? = null
        private var windowJob: Job? = null

        init {
            scope.launch {
                service.sessionView.collect { events.send(Event.SessionChanged) }
            }
            scope.launch {
                for (event in events) {
                    process(event)
                }
            }
        }

        fun requestOpen() {
            events.trySend(Event.ManualOpen)
        }

        fun requestSystemOpen(address: String) {
            events.trySend(Event.SystemOpen(address))
        }

        suspend fun disconnect() {
            val done = CompletableDeferred<Unit>()
            events.send(Event.Disconnect(done))
            done.await()
        }

        private suspend fun process(event: Event) {
            when (event) {
                Event.ManualOpen -> onManualOpen()

                is Event.SystemOpen -> {
                    if (canStart() && isAutoConnectEnabled() && event.address == selectedAddress) {
                        beginCampaign()
                    }
                }

                is Event.ProfileResolved -> {
                    if (event.lookupId == profileLookupId) {
                        selectedAddress = event.address
                    }
                }

                Event.SessionChanged -> onSessionChanged()

                is Event.AttemptFinished -> onAttemptFinished(event.attempt, event.outcome)

                is Event.RetryDue -> onRetryDue(event.attempt)

                is Event.WindowExpired -> onWindowExpired(event.attempt)

                is Event.Disconnect -> onDisconnect(event.done)
            }
        }

        private fun canStart(): Boolean = phase == Phase.Idle || phase == Phase.Lost

        private fun onManualOpen() {
            if (!canStart()) return
            clearProfileBinding()
            beginCampaign()
            val lookupId = profileLookupId
            // The catalog only enables matching OS events. Opening and disconnecting use the session queue.
            profileLookup = scope.launch {
                val address = try {
                    savedPilotAddress()?.let(::canonicalMacAddress)
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (_: Exception) {
                    null
                }
                events.send(Event.ProfileResolved(lookupId, address))
            }
        }

        private fun clearProfileBinding() {
            profileLookupId += 1
            profileLookup?.cancel()
            profileLookup = null
            selectedAddress = null
        }

        private fun beginCampaign() {
            phase = Phase.Opening
            retryIndex = 0
            lastFailure = null
            publish(ModularConnection.Connecting)
            val attempt = nextEpoch()
            startAttempt(attempt)
            startWindow(attempt)
        }

        private fun beginRecovery(failed: ModularSessionView) {
            val connection = failed.connection as ModularConnection.Failed
            lastConfirmed = connection.lastConfirmed ?: lastConfirmed
            lastFailure = connection.failure
            if (isTerminal(connection.failure)) {
                // A cause that a new attempt cannot fix ends the session at once instead of spending the window.
                lose(connection.failure)
                return
            }
            phase = Phase.Recovering
            retryIndex = 0
            publishRecovering(connection.failure)
            val attempt = nextEpoch()
            startAttempt(attempt)
            startWindow(attempt)
        }

        private fun onSessionChanged() {
            // A queued notification may belong to a released registration.
            val view = service.activeSessionView ?: return
            when (phase) {
                // While an attempt runs, the attempt observes the settled revision itself. Revisions of the
                // closing previous session would otherwise start a second recovery.
                Phase.Opening, Phase.Recovering, Phase.Lost -> Unit

                Phase.Idle -> {
                    if (view.connection is ModularConnection.Ready ||
                        view.connection is ModularConnection.ReadOnly
                    ) {
                        // A session that was already open when the coordinator was created is adopted.
                        phase = Phase.Active
                    }
                    publishServiceView(view)
                }

                Phase.Active -> when (view.connection) {
                    is ModularConnection.Failed -> beginRecovery(view)

                    is ModularConnection.Closed -> {
                        phase = Phase.Idle
                        publishServiceView(view)
                    }

                    else -> publishServiceView(view)
                }
            }
        }

        private fun onAttemptFinished(attempt: Long, outcome: AttemptOutcome) {
            if (attempt != epoch) return
            if (phase != Phase.Opening && phase != Phase.Recovering) return
            when (outcome) {
                AttemptOutcome.Settled -> onSettled()
                is AttemptOutcome.Failed -> onAttemptFailed(outcome.failure)
            }
        }

        private fun onSettled() {
            // Ready can be followed by a loss before the completion reaches this queue.
            val view = service.activeSessionView
            if (view == null) {
                onAttemptFailed(TIMEOUT_FAILURE)
                return
            }
            when (val connection = view.connection) {
                is ModularConnection.Ready -> activate(view, connection.snapshot)

                is ModularConnection.ReadOnly -> activate(view, connection.lastConfirmed)

                is ModularConnection.Failed -> {
                    lastConfirmed = connection.lastConfirmed ?: lastConfirmed
                    onAttemptFailed(connection.failure)
                }

                is ModularConnection.PoweredOff, is ModularConnection.Closed -> {
                    phase = Phase.Idle
                    publishServiceView(view)
                }

                // A powering-off session is still the active one; its link ends into PoweredOff or Failed.
                is ModularConnection.PoweringOff -> activate(view, null)

                // The attempt waits only for a settled revision, so these cannot reach this point. Treating
                // one as a timeout keeps the queue moving instead of leaving it in the opening phase.
                is ModularConnection.Connecting,
                is ModularConnection.Reconnecting,
                -> onAttemptFailed(TIMEOUT_FAILURE)
            }
        }

        private fun activate(view: ModularSessionView, confirmed: ModularSnapshot?) {
            phase = Phase.Active
            if (confirmed != null) {
                lastConfirmed = confirmed
            }
            lastFailure = null
            retryJob?.cancel()
            windowJob?.cancel()
            publishServiceView(view)
        }

        private fun onAttemptFailed(failure: ModularSessionFailure) {
            lastFailure = failure
            if (isTerminal(failure)) {
                lose(failure)
                return
            }
            phase = Phase.Recovering
            publishRecovering(failure)
            val attempt = epoch
            val nextDelay = retryDelays[minOf(retryIndex, retryDelays.lastIndex)]
            retryIndex += 1
            retryJob?.cancel()
            retryJob = scope.launch {
                delay(nextDelay)
                events.send(Event.RetryDue(attempt))
            }
        }

        private fun onRetryDue(attempt: Long) {
            if (attempt != epoch || phase != Phase.Recovering) return
            startAttempt(attempt)
        }

        private fun onWindowExpired(attempt: Long) {
            if (attempt != epoch) return
            if (phase != Phase.Opening && phase != Phase.Recovering) return
            lose(lastFailure ?: TIMEOUT_FAILURE)
        }

        private fun lose(failure: ModularSessionFailure) {
            phase = Phase.Lost
            lastFailure = failure
            retryJob?.cancel()
            retryJob = null
            windowJob?.cancel()
            windowJob = null
            val previousCleanup = cleanupJob
            val inFlight = attemptJob
            attemptJob = null
            inFlight?.cancel()
            // The bridge may still open a link while cancellation crosses the native boundary.
            cleanupJob = scope.launch {
                previousCleanup?.join()
                inFlight?.join()
                releaseForStop()
            }
            publish(
                ModularConnection.Failed(
                    failure = failure,
                    lastConfirmed = lastConfirmed,
                ),
            )
        }

        private suspend fun onDisconnect(done: CompletableDeferred<Unit>) {
            try {
                // The new epoch rejects every outcome of an attempt that is still finishing.
                nextEpoch()
                phase = Phase.Idle
                clearProfileBinding()
                retryJob?.cancel()
                retryJob = null
                windowJob?.cancel()
                windowJob = null
                attemptJob?.cancelAndJoin()
                attemptJob = null
                cleanupJob?.join()
                cleanupJob = null
                releaseForStop()
                lastFailure = null
                lastConfirmed = null
                val remaining = service.activeSessionView
                if (remaining == null) {
                    publish(ModularConnection.Closed)
                } else {
                    publishServiceView(remaining)
                }
            } finally {
                done.complete(Unit)
            }
        }

        private fun startAttempt(attempt: Long) {
            val previousAttempt = attemptJob
            val cleanup = cleanupJob
            attemptJob = scope.launch {
                previousAttempt?.join()
                cleanup?.join()
                events.send(Event.AttemptFinished(attempt, runAttempt()))
            }
        }

        private fun startWindow(attempt: Long) {
            windowJob?.cancel()
            windowJob = scope.launch {
                delay(recoveryWindow)
                events.send(Event.WindowExpired(attempt))
            }
        }

        /**
         * Runs one attempt: releases the previous socket, opens a session and waits for its first settled
         * revision. The attempt owns no shared state; its outcome is delivered to the queue as an event.
         *
         * A release that reports the replaced session's typed cause is not an attempt failure: the bridge
         * releases the link before it returns that cause, so the attempt keeps opening. The typed cause is
         * kept for a failure of the attempt itself, so the original disconnect cause is never replaced by
         * the generic connect cause.
         */
        private suspend fun runAttempt(): AttemptOutcome {
            var releaseFailure: ModularSessionFailure? = null
            return try {
                releaseFailure = releasePreviousSession()
                service.openSession()
                val settled = withTimeoutOrNull(attemptTimeout) {
                    service.sessionView.first { it.connection.isSettled() }
                }
                if (settled == null) {
                    AttemptOutcome.Failed(TIMEOUT_FAILURE)
                } else {
                    AttemptOutcome.Settled
                }
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: ModularServiceException) {
                AttemptOutcome.Failed(releaseFailure ?: failure.toSessionFailure())
            } catch (_: Exception) {
                // A bridge or transport failure of one attempt must not end the coordinator: it becomes the
                // typed connect-stage cause and the recovery window retries it. The typed cause of the
                // session this attempt released is more informative than the generic connect cause.
                AttemptOutcome.Failed(releaseFailure ?: CONNECT_FAILURE)
            }
        }

        /**
         * Releases the session of the previous attempt and returns the cause it reported, if any.
         *
         * The bridge reports the original disconnect cause as a typed close failure after it released the
         * replaced transport; that is the normal outcome of replacing a lost session, not a reason to abort
         * the attempt before it opens the new socket. Other failures leave reopening to a later attempt.
         */
        private suspend fun releasePreviousSession(): ModularSessionFailure? {
            if (!service.isOpen) return null
            return try {
                service.closeSession()
                null
            } catch (failure: ModularServiceException.CloseFailed) {
                if (service.isOpen) throw failure
                failure.failure
            }
        }

        private suspend fun releaseForStop() {
            try {
                releasePreviousSession()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                // The caller can still observe whether the service completed its release.
            }
        }

        private fun publishRecovering(failure: ModularSessionFailure) {
            val confirmed = lastConfirmed
            if (confirmed == null) {
                // A first connection that has not confirmed a snapshot yet keeps the connecting stage; the
                // typed cause is published with the failed state once the window ends.
                publish(ModularConnection.Connecting)
            } else {
                publish(
                    ModularConnection.Reconnecting(
                        lastConfirmed = confirmed,
                        failure = failure,
                    ),
                )
            }
        }

        private fun publishServiceView(view: ModularSessionView) {
            if (view.connection is ModularConnection.Ready) {
                lastConfirmed = (view.connection as ModularConnection.Ready).snapshot
            }
            publishView(view)
        }

        private fun publish(connection: ModularConnection) {
            val current = _view.value
            publishView(
                ModularSessionView(
                    revision = current.revision + 1uL,
                    generation = current.generation,
                    connection = connection,
                ),
            )
        }

        /** Publishes one revision with the next surface sequence. */
        private fun publishView(view: ModularSessionView) {
            _view.value = view
            publishSequence += 1
            _pilotState.value = ModularPilotState(publishSequence, view.toPilotView())
        }

        private fun nextEpoch(): Long {
            epoch += 1
            return epoch
        }

        private fun isTerminal(failure: ModularSessionFailure): Boolean = when (failure) {
            is ModularSessionFailure.Closed -> true
            is ModularSessionFailure.Transport -> failure.failure == ModularTransportFailure.ACCESS_DENIED
            else -> false
        }

        private fun ModularServiceException.toSessionFailure(): ModularSessionFailure = when (this) {
            is ModularServiceException.RuntimeUnavailable -> ModularSessionFailure.Transport(
                stage = ModularIoStage.CONNECT,
                failure = ModularTransportFailure.UNAVAILABLE,
            )

            else -> CONNECT_FAILURE
        }

        private fun ModularConnection.isSettled(): Boolean = when (this) {
            is ModularConnection.Connecting, is ModularConnection.Reconnecting -> false
            else -> true
        }

        private sealed interface Event {
            data object ManualOpen : Event
            data class SystemOpen(val address: String) : Event
            data class ProfileResolved(val lookupId: Long, val address: String?) : Event
            data object SessionChanged : Event
            data class AttemptFinished(val attempt: Long, val outcome: AttemptOutcome) : Event
            data class RetryDue(val attempt: Long) : Event
            data class WindowExpired(val attempt: Long) : Event
            data class Disconnect(val done: CompletableDeferred<Unit>) : Event
        }

        private sealed interface AttemptOutcome {
            data object Settled : AttemptOutcome

            data class Failed(val failure: ModularSessionFailure) : AttemptOutcome
        }

        private enum class Phase {
            Idle,
            Opening,
            Active,
            Recovering,
            Lost,
        }
    }

    private companion object {
        /** The recovery window of the session contract: writes return only after a fresh synchronization. */
        val RECOVERY_WINDOW = 30.seconds

        /** Attempts at 0/1/3/7/15/23 s from the loss; the window ends before another eight-second interval. */
        val RETRY_DELAYS = listOf(1.seconds, 2.seconds, 4.seconds, 8.seconds)

        /**
         * A backstop for an attempt whose session never publishes a revision.
         *
         * The recovery window is the real cutoff and cancels an in-flight attempt, so this bound only has
         * to be longer than the window; the session's own connect and synchronization deadlines are
         * shorter than both.
         */
        val ATTEMPT_TIMEOUT = 60.seconds

        val CONNECT_FAILURE = ModularSessionFailure.Transport(
            stage = ModularIoStage.CONNECT,
            failure = ModularTransportFailure.IO,
        )

        val TIMEOUT_FAILURE = ModularSessionFailure.Timeout(ModularIoStage.CONNECT)
    }
}
