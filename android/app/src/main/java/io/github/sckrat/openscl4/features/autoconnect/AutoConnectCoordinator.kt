package io.github.sckrat.openscl4.features.autoconnect

import io.github.sckrat.openscl4.features.modular.DeviceSessionState
import io.github.sckrat.openscl4.features.modular.ModularDeviceService
import io.github.sckrat.openscl4.features.modular.ModularSavedTarget
import io.github.sckrat.openscl4.features.modular.ModularSessionDiagnostics
import io.github.sckrat.openscl4.features.modular.ModularSessionLifecycleTimeoutException
import io.github.sckrat.openscl4.features.modular.ModularSessionTarget
import io.github.sckrat.openscl4.features.modular.ModularSessionToken
import io.github.sckrat.openscl4.features.modular.SessionStageObservation
import io.github.sckrat.openscl4.features.modular.StoredPresetApplications
import io.github.sckrat.openscl4.features.modular.toSessionView
import io.github.sckrat.openscl4.features.modular.toStageObservation
import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkSignals
import io.github.sckrat.openscl4.features.phonelink.canonicalMacAddress
import io.github.sckrat.openscl4.features.soundcoredevice.ModularTargetResolution
import io.github.sckrat.openscl4.features.soundcoredevice.ModularTargetResolver
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularIoStage
import io.github.sckrat.openscl4.lib.bindings.ModularServiceException
import io.github.sckrat.openscl4.lib.bindings.ModularSessionFailure
import io.github.sckrat.openscl4.lib.bindings.ModularSessionView
import io.github.sckrat.openscl4.lib.bindings.ModularSnapshot
import io.github.sckrat.openscl4.lib.bindings.ModularTransportFailure
import java.util.concurrent.ConcurrentHashMap
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * The typed result of an explicit session disconnect request.
 *
 * A request names the surface revision it was built from and, when the surface had one, the session token
 * that owned that revision. [DISCONNECTED] means the coordinator stopped the shown session and released
 * what it could within the lifecycle budget: a native close that does not return in time stays in flight
 * and releases its own socket when it returns. A stale request leaves the current session and its service
 * untouched.
 */
enum class DisconnectOutcome {
    DISCONNECTED,
    STALE_REVISION,
    STALE_SESSION,
}

/**
 * The single owner of opening and recovering the device session. Manual and eligible OS events
 * enter through DeviceService, and session loss enters through the shared session subscription.
 * An attempt closes the previous session before opening another socket. Recovery keeps the last
 * confirmed snapshot readable and waits for a new Ready before any write is enabled.
 */
class AutoConnectCoordinator internal constructor(
    isAutoConnectEnabled: () -> Boolean,
    session: ModularDeviceService,
    scope: CoroutineScope,
    recoveryWindow: Duration = RECOVERY_WINDOW,
    retryDelays: List<Duration> = RETRY_DELAYS,
    attemptTimeout: Duration = ATTEMPT_TIMEOUT,
    targetResolver: ModularTargetResolver? = null,
    phoneLinkSignals: StateFlow<PhoneLinkSignals>? = null,
) {
    private val sessionOwner = SessionOwner(
        service = session,
        scope = scope,
        isAutoConnectEnabled = isAutoConnectEnabled,
        recoveryWindow = recoveryWindow,
        retryDelays = retryDelays,
        attemptTimeout = attemptTimeout,
        targetResolver = targetResolver,
        phoneLinkSignals = phoneLinkSignals,
    )

    internal val presetApplications: StoredPresetApplications
        get() = sessionOwner.presetApplications

    /** The session state the session renders, including the recovery window and its typed failure. */
    val sessionView: StateFlow<ModularSessionView>
        get() = sessionOwner.view

    /**
     * The one state flow the session's Compose screen, notification, widget and LDAC tile consume.
     *
     * It is derived from the service's single UniFFI subscription and the coordinator's recovery window, so
     * every surface shows the same confirmed snapshot, the same typed failure and the same write admission.
     * Collectors never open another session. The sequence never restarts, unlike the session generation, so a
     * new session that starts its generation from one is still the newest surface revision.
     */
    val sessionState: StateFlow<DeviceSessionState>
        get() = sessionOwner.sessionState

    /**
     * A manual open or retry request for the current target; the autoconnect toggle does not gate it.
     *
     * [expectedRevision] binds the request to the surface revision it was built from; a request that was
     * already replaced when it reaches the queue is dropped instead of opening a session of its own. The
     * request targets the device the coordinator opened last (the virtual A3954 demo before any other
     * target), so Retry retries the same device instead of switching to the demo.
     */
    fun requestSessionOpen(expectedRevision: Long? = null) = sessionOwner.requestOpen(expectedRevision)

    /** Only an explicit demo entry can switch away from a saved device to the virtual A3954. */
    internal fun requestDemoSessionOpen(expectedRevision: Long) = sessionOwner.requestDemoOpen(expectedRevision)

    /**
     * Re-establishes the active modular session after its phone Bluetooth link returned.
     *
     * The sender only asks after phone-link loss. An explicit disconnect wins, and a request is
     * dropped if its surface revision has been replaced. The session is released
     * before a fresh one opens so the surfaces and controls receive a newly confirmed snapshot
     * instead of the pre-loss Ready.
     */
    fun requestSessionReopen(expectedRevision: Long? = null, fromPhoneLinkReturn: Boolean = false) {
        sessionOwner.requestReopen(expectedRevision, fromPhoneLinkReturn)
    }

    /** The real saved RFCOMM address of the active campaign, or null for the virtual demo / no campaign. */
    fun activeTargetAddress(): String? = sessionOwner.activeTargetAddress()

    /**
     * Opens the selected saved device through the same queue as the demo and retries.
     * The autoconnect toggle does not gate a manual request.
     *
     * The coordinator resolves the target before any socket opens: an explicit demo record opens the
     * virtual A3954, every other device is a real RFCOMM target. A failed selection ends in a typed cause
     * without opening a different target, and selecting another device releases the previous session
     * and its socket before the next one opens.
     */
    fun requestSavedDeviceOpen(macAddress: String, expectedRevision: Long? = null, fromSystemEvent: Boolean = false) =
        sessionOwner.requestSavedOpen(canonicalMacAddress(macAddress), expectedRevision, fromSystemEvent)

    /** Lets the service claim ownership only when its saved-device request reaches the session queue. */
    internal fun requestServiceStart(
        macAddress: String,
        fromSystemEvent: Boolean,
        systemObservation: Long?,
        expectedRevision: Long?,
        confirm: (Boolean) -> Boolean,
    ) = sessionOwner.requestSavedOpen(
        canonicalMacAddress(macAddress),
        expectedRevision = expectedRevision,
        fromSystemEvent = fromSystemEvent,
        confirm = confirm,
        systemObservation = systemObservation,
    )

    /** A stale Bluetooth observation or an audio loss must not start DeviceService for this address. */
    internal fun systemOpenBlocked(macAddress: String, observedAt: Long): Boolean =
        sessionOwner.systemOpenBlocked(canonicalMacAddress(macAddress), observedAt)

    /**
     * Ends the device session and every pending attempt; the autoconnect toggle does not gate it.
     *
     * The call returns after the socket is released, so the screen cannot show a closed session while the
     * next open still waits for the previous link.
     */
    suspend fun disconnectSession(
        expectedSession: ModularSessionToken? = null,
        expectedRevision: Long? = null,
    ): DisconnectOutcome = sessionOwner.disconnect(expectedSession, expectedRevision)

    /**
     * Whether the last session ended because the user explicitly disconnected it.
     *
     * A screen that is entered after an explicit disconnect shows the closed session and offers Connect; it
     * must not silently open a new session on its own. The flag clears as soon as a manual or system request
     * starts an attempt, so the explicit Connect action still works.
     */
    fun wasExplicitlyDisconnected(): Boolean = sessionOwner.wasExplicitlyDisconnected()

    /**
     * The serialized owner of the session's session attempts.
     *
     * It is private to [AutoConnectCoordinator] so the one coordinator is the only owner of the decisions;
     * the queue and the window are implementation of that ownership.
     */
    private class SessionOwner(
        private val service: ModularDeviceService,
        private val scope: CoroutineScope,
        private val isAutoConnectEnabled: () -> Boolean,
        private val recoveryWindow: Duration,
        private val retryDelays: List<Duration>,
        private val attemptTimeout: Duration,
        private val targetResolver: ModularTargetResolver?,
        private val phoneLinkSignals: StateFlow<PhoneLinkSignals>?,
    ) {
        private val events = Channel<Event>(Channel.UNLIMITED)
        private val _view = MutableStateFlow(service.sessionView.value)

        /**
         * The session state the session renders.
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
        private var lastStage: SessionStageObservation? = null
        private val _sessionState = MutableStateFlow(DeviceSessionState(0, _view.value.toSessionView()))
        val presetApplications = StoredPresetApplications(service, _sessionState)
        val sessionState: StateFlow<DeviceSessionState> = _sessionState.asStateFlow()

        /** The session that currently owns the displayed state, if any. */
        private var currentToken: ModularSessionToken? = service.publishedSession.value.token

        @Volatile
        private var phase: Phase = Phase.Idle

        @Volatile
        private var epoch = 0L
        private var lastConfirmed: ModularSnapshot? = null
        private var lastFailure: ModularSessionFailure? = null
        private var retryIndex = 0
        private var attemptJob: Job? = null
        private var cleanupJob: Job? = null
        private var resolutionJob: Job? = null
        private var retryJob: Job? = null
        private var windowJob: Job? = null
        private var audioGraceJob: Job? = null
        private var audioRecoveryCampaign = false
        private var observedAudioLossEpoch = 0L
        private var campaignTarget: CampaignTarget = CampaignTarget.DemoA3954
        private var campaignRequiresRfcomm = false

        /** Opaque identity of the current campaign target; published with every state revision. */
        private var targetKey = 0L

        /** The target resolved for [campaignTarget]; attempts of the campaign never reselect it. */
        private var resolvedTarget: ModularSessionTarget? = null

        /** The saved record already selected RFCOMM while its UUID discovery is pending. */
        private var pendingRfcommSelection: PendingRfcommSelection? = null

        /** The read-only snapshot's target while a saved selection awaits successful resolution. */
        private var retrySnapshotTarget: ModularSessionTarget? = null

        /** Set by an explicit disconnect and cleared by any manual or system attempt request. */
        @Volatile
        private var explicitlyDisconnected = false

        /** The return of this audio link must not undo an explicit disconnect during the pause or recovery. */
        @Volatile
        private var explicitlyDisconnectedAudioAddress: String? = null

        /** The Closed revision of the last explicit disconnect of each saved target. */
        private val lastDisconnectSequence = ConcurrentHashMap<String, Long>()

        /** True while an explicit disconnect is releasing the session; revisions of that session are ignored. */
        private var disconnectInProgress = false

        init {
            // Widgets require a published (positive) sequence. Make Closed actionable before any
            // screen can read it, without exposing a pre-existing live session before adoption.
            val initial = service.publishedSession.value
            if (initial.token == null && initial.view.connection is ModularConnection.Closed) {
                publishServiceView(initial.view, null)
            }
            scope.launch {
                service.publishedSession.collect { events.send(Event.SessionChanged) }
            }
            if (phoneLinkSignals != null) {
                scope.launch {
                    phoneLinkSignals.collect { events.send(Event.AudioProfilesChanged) }
                }
            }
            scope.launch {
                for (event in events) {
                    process(event)
                }
            }
        }

        fun requestOpen(expectedRevision: Long? = null) {
            events.trySend(Event.ManualOpen(expectedRevision))
        }

        fun requestDemoOpen(expectedRevision: Long) {
            events.trySend(Event.DemoOpen(expectedRevision))
        }

        fun requestReopen(expectedRevision: Long?, fromPhoneLinkReturn: Boolean) {
            events.trySend(Event.Reopen(expectedRevision, fromPhoneLinkReturn))
        }

        fun activeTargetAddress(): String? = ((resolvedTarget ?: retrySnapshotTarget) as? ModularSessionTarget.Rfcomm)
            ?.macAddress

        fun requestSavedOpen(
            macAddress: String,
            expectedRevision: Long? = null,
            fromSystemEvent: Boolean = false,
            confirm: ((Boolean) -> Boolean)? = null,
            systemObservation: Long? = null,
        ) {
            events.trySend(
                Event.SavedDeviceOpen(macAddress, expectedRevision, fromSystemEvent, confirm, systemObservation),
            )
        }

        suspend fun disconnect(
            expectedSession: ModularSessionToken? = null,
            expectedRevision: Long? = null,
        ): DisconnectOutcome {
            val request = PendingDisconnect()
            events.send(Event.Disconnect(request, expectedSession, expectedRevision))
            // The Closed state is published as soon as the queue accepts the request; the release itself
            // must still answer within the attempt deadline even when a native close does not return.
            return withTimeoutOrNull(attemptTimeout) { request.result.await() } ?: run {
                val stillClosed = _view.value.connection is ModularConnection.Closed
                val outcome = if (request.acceptedEpoch == epoch && stillClosed) {
                    DisconnectOutcome.DISCONNECTED
                } else {
                    DisconnectOutcome.STALE_REVISION
                }
                request.result.complete(outcome)
                request.result.await()
            }
        }

        private suspend fun process(event: Event) {
            when (event) {
                is Event.ManualOpen -> {
                    // A queued request of a replaced surface revision must not start a session of its own.
                    if (event.expectedRevision != null && event.expectedRevision != surfaceSequence()) {
                        return
                    }
                    onManualOpen()
                }

                is Event.DemoOpen -> {
                    if (event.expectedRevision != surfaceSequence()) return
                    startResolvedCampaign(CampaignTarget.DemoA3954, ModularSessionTarget.DemoA3954)
                }

                is Event.SavedDeviceOpen -> {
                    if (event.expectedRevision != null && event.expectedRevision != surfaceSequence()) {
                        // A widget's old disconnected projection may be replaced
                        // after service admission but before this serialized queue.
                        event.confirm?.invoke(false)
                        return
                    }
                    onSavedDeviceOpen(event)
                }

                is Event.Reopen -> {
                    if (event.expectedRevision != null && event.expectedRevision != surfaceSequence()) {
                        return
                    }
                    onReopen(event.fromPhoneLinkReturn)
                }

                Event.SessionChanged -> onSessionChanged()

                Event.AudioProfilesChanged -> onAudioProfilesChanged()

                is Event.AudioGraceExpired -> onAudioGraceExpired(event.attempt)

                is Event.AttemptFinished -> onAttemptFinished(event.attempt, event.outcome)

                is Event.RetryDue -> onRetryDue(event.attempt)

                is Event.WindowExpired -> onWindowExpired(event.attempt)

                is Event.Disconnect -> {
                    if (event.request.result.isCompleted) return
                    // A stale action that was already queued when a newer revision was published is dropped
                    // before it can change the state the newer revision shows.
                    if (event.expectedRevision != null && event.expectedRevision != surfaceSequence()) {
                        event.request.result.complete(DisconnectOutcome.STALE_REVISION)
                        return
                    }
                    // A request that names another session than the one that owns the shown state is
                    // refused before any close. This closes the gap between the handler's snapshot check
                    // and the coordinator's serialized event processing.
                    if (event.expectedSession != null && event.expectedSession != currentToken) {
                        event.request.result.complete(DisconnectOutcome.STALE_SESSION)
                        return
                    }
                    onDisconnect(event.request, event.expectedSession)
                }

                is Event.DisconnectReleased -> onDisconnectReleased(event.done, event.attempt, event.released)

                is Event.RfcommSelected -> onRfcommSelected(event)

                is Event.TargetResolved -> onTargetResolved(event)
            }
        }

        private fun surfaceSequence(): Long = _sessionState.value.sequence

        fun wasExplicitlyDisconnected(): Boolean = explicitlyDisconnected

        private fun canStart(): Boolean = phase == Phase.Idle || phase == Phase.Lost

        private fun canOpenSavedDevice(
            macAddress: String,
            fromSystemEvent: Boolean,
            systemObservation: Long?,
        ): Boolean {
            if (fromSystemEvent) {
                return isAutoConnectEnabled() && canStart() && !systemOpenBlocked(macAddress, systemObservation)
            }
            return !explicitSelectionBlockedByAudio(macAddress)
        }

        fun systemOpenBlocked(macAddress: String, observedAt: Long?): Boolean =
            explicitlyDisconnectedAudioAddress == macAddress || isAudioDisconnected(macAddress) ||
                (observedAt != null && observedAt < (lastDisconnectSequence[macAddress] ?: 0L))

        private fun explicitSelectionBlockedByAudio(macAddress: String): Boolean =
            explicitlyDisconnectedAudioAddress == macAddress && isAudioDisconnected(macAddress)

        private fun isInProgress(): Boolean = when (phase) {
            Phase.Opening, Phase.Recovering, Phase.Active, Phase.AudioPaused -> true
            Phase.Idle, Phase.Lost -> false
        }

        /**
         * A retry reopens the target the coordinator owns (the virtual A3954
         * demo until a saved device was selected). A request during an attempt joins it; Retry after the
         * window or an explicit disconnect starts the same target again.
         */
        private fun onManualOpen() {
            if (phase == Phase.AudioPaused || pauseIfAudioDisconnected()) return
            if (isInProgress()) {
                // A duplicate manual open joins the running attempt and republishes its current state.
                // An active session that is not settled has no attempt of its own; a manual request
                // starts a fresh bounded recovery instead of republishing a stuck Connecting state.
                if (phase == Phase.Active && !_view.value.connection.isSettled()) {
                    beginUnsettledRecovery()
                } else {
                    targetKey += 1
                    publishView(_view.value)
                }
                return
            }
            val target = campaignTarget
            if (target is CampaignTarget.SavedDevice && explicitSelectionBlockedByAudio(target.macAddress)) return
            val known = resolvedTarget
            val immediate = if (known != null) {
                ModularTargetResolution.Selected(known)
            } else {
                immediateResolution(target)
            }
            when (immediate) {
                null -> beginPendingResolution(target)

                is ModularTargetResolution.Failed -> failSelection(target, immediate.failure)

                is ModularTargetResolution.Selected -> {
                    startResolvedCampaign(target, immediate.target)
                }
            }
        }

        /**
         * Releases the current session or in-progress attempt and opens the same campaign target
         * again. An explicit disconnect wins, and an idle coordinator has no live session to refresh.
         */
        private fun onReopen(fromPhoneLinkReturn: Boolean) {
            if (explicitlyDisconnected || phase == Phase.Idle) return
            if (phase == Phase.AudioPaused || pauseIfAudioDisconnected()) return
            if (fromPhoneLinkReturn && audioRecoveryCampaign) return
            val target = campaignTarget
            val known = resolvedTarget
            val immediate = if (known != null) {
                ModularTargetResolution.Selected(known)
            } else {
                immediateResolution(target)
            }
            when (immediate) {
                null -> beginPendingResolution(target)

                is ModularTargetResolution.Failed -> failSelection(target, immediate.failure)

                is ModularTargetResolution.Selected -> {
                    if (isInProgress()) {
                        releaseAttempt()
                        currentToken = null
                    }
                    campaignTarget = target
                    resolvedTarget = immediate.target
                    beginCampaign(
                        target,
                        immediate.target,
                        refreshRealTarget = immediate.target is ModularSessionTarget.Rfcomm,
                    )
                }
            }
        }

        /**
         * A saved device selected in the standard flow. The resolver is consulted once per request and its
         * target is kept for the whole campaign: a record that disappears meanwhile cannot turn the
         * selected demo into a real target.
         */
        private fun onSavedDeviceOpen(event: Event.SavedDeviceOpen) {
            val (macAddress, _, fromSystemEvent, confirm, systemObservation) = event
            val allowed = canOpenSavedDevice(macAddress, fromSystemEvent, systemObservation)
            if (confirm?.invoke(allowed) == false || !allowed) return
            val target = CampaignTarget.SavedDevice(macAddress)
            if (target == campaignTarget && isInProgress()) {
                if (phase == Phase.AudioPaused || pauseIfAudioDisconnected()) return
                // A duplicate OS event joins the attempt already running. A manual
                // reopen from a new Activity/ViewModel while the session is active
                // republishes the current state under a fresh campaign key and surface
                // sequence, without reopening the socket or dropping the confirmed snapshot.
                if (resolvedTarget == null) {
                    if (!fromSystemEvent) {
                        targetKey += 1
                        publishView(_view.value)
                    }
                    return
                }
                if (!fromSystemEvent) {
                    if (phase == Phase.Active && !_view.value.connection.isSettled()) {
                        beginUnsettledRecovery()
                    } else {
                        targetKey += 1
                        publishView(_view.value)
                    }
                }
                return
            }
            val immediate = immediateResolution(target)
            if (immediate is ModularTargetResolution.Failed) {
                failSelection(target, immediate.failure)
                return
            }
            if (immediate is ModularTargetResolution.Selected) {
                startResolvedCampaign(target, immediate.target)
                return
            }
            beginPendingResolution(target, requireRfcomm = fromSystemEvent)
        }

        private fun immediateResolution(target: CampaignTarget): ModularTargetResolution? = when (target) {
            CampaignTarget.DemoA3954 -> ModularTargetResolution.Selected(ModularSessionTarget.DemoA3954)

            is CampaignTarget.SavedDevice -> if (targetResolver == null) {
                ModularTargetResolution.Failed(TARGET_UNAVAILABLE)
            } else {
                null
            }
        }

        /**
         * Resolves one saved target off the event queue.
         *
         * The catalog read and the binder calls of the Android discovery are bounded by the attempt
         * deadline, so a resolver that never returns cannot leave the attempt without its window or hold
         * the queue. The queue publishes the pending connection and starts the window before this call begins.
         */
        private fun beginPendingResolution(
            target: CampaignTarget,
            resumeRfcomm: PendingRfcommSelection? = null,
            requireRfcomm: Boolean = resumeRfcomm != null || (target == campaignTarget && campaignRequiresRfcomm),
        ) {
            val previousTarget = (resolvedTarget ?: retrySnapshotTarget).takeIf { target == campaignTarget }
            val previousFailure = (_view.value.connection as? ModularConnection.Reconnecting)?.failure ?: lastFailure
            if (isInProgress()) releaseAttempt()
            if (previousTarget == null) {
                clearConfirmedTarget()
            }
            campaignTarget = target
            campaignRequiresRfcomm = requireRfcomm
            resolvedTarget = null
            pendingRfcommSelection = resumeRfcomm
            retrySnapshotTarget = previousTarget?.takeIf { lastConfirmed != null }
            currentToken = null
            targetKey += 1
            disconnectInProgress = false
            explicitlyDisconnected = false
            explicitlyDisconnectedAudioAddress = null
            audioRecoveryCampaign = resumeRfcomm != null
            observedAudioLossEpoch = (target as? CampaignTarget.SavedDevice)?.let { audioLossEpoch(it.macAddress) }
                ?: 0L
            phase = Phase.Opening
            if (pauseIfAudioDisconnected()) return
            retryIndex = 0
            lastFailure = null
            publishRecovering(previousFailure ?: ModularSessionFailure.Closed)
            val attempt = nextEpoch()
            startPendingResolution(attempt, target, requireRfcomm)
            startWindow(attempt)
        }

        private fun startPendingResolution(attempt: Long, target: CampaignTarget, requireRfcomm: Boolean) {
            val saved = target as? CampaignTarget.SavedDevice
            if (saved == null) {
                events.trySend(
                    Event.TargetResolved(
                        attempt = attempt,
                        target = target,
                        resolution = ModularTargetResolution.Failed(TARGET_UNAVAILABLE),
                    ),
                )
                return
            }
            resolutionJob?.cancel()
            resolutionJob = scope.launch {
                val resolver = targetResolver
                val resolution = if (resolver == null) {
                    ModularTargetResolution.Failed(TARGET_UNAVAILABLE)
                } else {
                    withTimeoutOrNull(attemptTimeout) {
                        resolver.resolve(saved.macAddress, requireRfcomm = requireRfcomm) { address ->
                            val selection = PendingRfcommSelection(address)
                            events.trySend(Event.RfcommSelected(attempt, selection))
                        }
                    } ?: ModularTargetResolution.Failed(TIMEOUT_FAILURE)
                }
                events.send(
                    Event.TargetResolved(
                        attempt = attempt,
                        target = target,
                        resolution = resolution,
                    ),
                )
            }
        }

        private fun onRfcommSelected(event: Event.RfcommSelected) {
            if (event.attempt != epoch || phase != Phase.Opening) return
            campaignRequiresRfcomm = true
            pendingRfcommSelection = event.selection
            if (pauseIfAudioDisconnected()) onAudioProfilesChanged()
        }

        private fun onTargetResolved(event: Event.TargetResolved) {
            if (event.attempt != epoch) return
            if (phase != Phase.Opening) return
            if (event.target != campaignTarget) return
            if (pauseIfAudioDisconnected()) return
            resolutionJob = null
            when (val resolution = event.resolution) {
                is ModularTargetResolution.Failed -> lose(resolution.failure)

                is ModularTargetResolution.Selected -> {
                    val targetChanged = retrySnapshotTarget != null && resolution.target != retrySnapshotTarget
                    resolvedTarget = resolution.target
                    pendingRfcommSelection = null
                    retrySnapshotTarget = null
                    if (targetChanged) {
                        clearConfirmedTarget()
                        publish(ModularConnection.Connecting)
                    }
                    if (pauseIfAudioDisconnected()) return
                    // This attempt opens the target just checked against the snapshot's owner.
                    startAttempt(event.attempt)
                }
            }
        }

        /**
         * Starts the campaign with an already resolved target, or joins the running one.
         *
         * Returns false when the request joined the running attempt. A different target always drops the
         * confirmed snapshot and token of the previous device, including when its window already ended in
         * [Phase.Lost]; a live session is released and its socket awaited first.
         */
        private fun startResolvedCampaign(target: CampaignTarget, resolved: ModularSessionTarget): Boolean {
            val reusedResolved = target == campaignTarget && resolved == resolvedTarget
            if (reusedResolved) {
                if (isInProgress()) return false
            } else {
                if (isInProgress()) {
                    releaseForSwitch()
                } else {
                    clearConfirmedTarget()
                }
                campaignTarget = target
                resolvedTarget = resolved
            }
            beginCampaign(
                target,
                resolved,
                refreshRealTarget = reusedResolved && resolved is ModularSessionTarget.Rfcomm,
            )
            return true
        }

        /**
         * A target could not be resolved before any socket opened: the old session and its snapshot go and
         * the typed cause is published without touching the simulator or another backend.
         */
        private fun failSelection(target: CampaignTarget, failure: ModularSessionFailure) {
            if (isInProgress()) {
                releaseForSwitch()
            } else {
                clearConfirmedTarget()
            }
            campaignTarget = target
            resolvedTarget = null
            targetKey += 1
            audioRecoveryCampaign = false
            lose(failure)
        }

        private fun clearConfirmedTarget() {
            lastConfirmed = null
            retrySnapshotTarget = null
            pendingRfcommSelection = null
            lastFailure = null
            currentToken = null
            explicitlyDisconnected = false
            explicitlyDisconnectedAudioAddress = null
        }

        private fun beginCampaign(
            target: CampaignTarget,
            resolved: ModularSessionTarget,
            refreshRealTarget: Boolean,
            fromAudioProfileReturn: Boolean = false,
        ) {
            resolutionJob?.cancel()
            resolutionJob = null
            cancelAudioGrace()
            targetKey += 1
            disconnectInProgress = false
            campaignTarget = target
            resolvedTarget = resolved
            pendingRfcommSelection = null
            // A manual or system request is the explicit way out of the disconnected state.
            explicitlyDisconnected = false
            explicitlyDisconnectedAudioAddress = null
            audioRecoveryCampaign = fromAudioProfileReturn
            observedAudioLossEpoch = profileGatedAddress()?.let(::audioLossEpoch) ?: 0L
            phase = Phase.Opening
            if (pauseIfAudioDisconnected()) return
            retryIndex = 0
            val previousFailure = (_view.value.connection as? ModularConnection.Reconnecting)?.failure ?: lastFailure
            lastFailure = null
            publishRecovering(previousFailure ?: ModularSessionFailure.Closed)
            val attempt = nextEpoch()
            startAttempt(attempt, refreshRealTarget)
            startWindow(attempt)
        }

        /**
         * Releases the session of the replaced target before another opens.
         *
         * The epoch moves on first, so every outcome and delayed revision of the replaced attempt is
         * ignored. The confirmed snapshot belongs to the old device and is cleared with the cause.
         * The socket release runs off the event queue; the next attempt waits for [cleanupJob] before
         * it opens its own session, so a slow native close never stops the queue from handling retries
         * and window deadlines.
         */
        private fun releaseForSwitch() {
            releaseAttempt()
            clearConfirmedTarget()
        }

        private fun releaseAttempt() {
            nextEpoch()
            cancelAudioGrace()
            resolutionJob?.cancel()
            resolutionJob = null
            retryJob?.cancel()
            retryJob = null
            windowJob?.cancel()
            windowJob = null
            val inFlight = attemptJob
            attemptJob = null
            inFlight?.cancel()
            val previousCleanup = cleanupJob
            cleanupJob = scope.launch {
                joinBounded(previousCleanup)
                joinBounded(inFlight)
                releaseForStop()
            }
        }

        private fun isAudioDisconnected(macAddress: String): Boolean =
            phoneLinkSignals?.value?.audioDisconnectedAddresses?.contains(macAddress) == true

        private fun profileGatedAddress(): String? =
            (resolvedTarget as? ModularSessionTarget.Rfcomm)?.macAddress ?: pendingRfcommSelection?.macAddress

        private fun audioLossEpoch(address: String): Long = phoneLinkSignals?.value?.audioLossEpochs?.get(address) ?: 0L

        private fun attemptBlockedByAudio(address: String, lossBaseline: Long): Boolean {
            val signals = phoneLinkSignals?.value ?: return false
            val lossEpoch = signals.audioLossEpochs[address] ?: 0L
            return address in signals.audioDisconnectedAddresses || lossEpoch > lossBaseline
        }

        private fun pauseIfAudioDisconnected(): Boolean {
            val address = profileGatedAddress() ?: return false
            if (phase == Phase.Idle) return false
            val signals = phoneLinkSignals?.value ?: return false
            val lossEpoch = signals.audioLossEpochs[address] ?: 0L
            if (address !in signals.audioDisconnectedAddresses && lossEpoch <= observedAudioLossEpoch) {
                return false
            }
            // Both the loss and return may have happened while StateFlow was waiting to deliver a snapshot.
            observedAudioLossEpoch = maxOf(observedAudioLossEpoch, lossEpoch)
            if (phase != Phase.AudioPaused) pauseForAudioLoss()
            return true
        }

        private fun onAudioProfilesChanged() {
            pauseIfAudioDisconnected()
            if (phase != Phase.AudioPaused) return
            val address = profileGatedAddress() ?: return
            val signals = phoneLinkSignals?.value ?: return
            // End the pause only when an audio profile is actually observed. ACL may never have gone away.
            if (signals.access != BluetoothAccess.Ready || address !in signals.profileAddresses ||
                address in signals.audioDisconnectedAddresses
            ) {
                return
            }
            if (audioGraceJob != null) releaseAttempt()
            currentToken = null
            val pending = pendingRfcommSelection
            if (pending != null) {
                beginPendingResolution(campaignTarget, resumeRfcomm = pending)
            } else {
                val target = resolvedTarget as? ModularSessionTarget.Rfcomm ?: return
                beginCampaign(campaignTarget, target, refreshRealTarget = true, fromAudioProfileReturn = true)
            }
        }

        private fun pauseForAudioLoss() {
            // Keep a settled socket briefly for codec transitions. A pending open or retry is cancelled at once.
            val holdSocket = phase == Phase.Active && service.isOpen
            phase = Phase.AudioPaused
            lastFailure = AUDIO_LINK_DISCONNECTED
            if (holdSocket) {
                val attempt = nextEpoch()
                audioGraceJob = scope.launch {
                    delay(AUDIO_DISCONNECT_GRACE)
                    events.send(Event.AudioGraceExpired(attempt))
                }
                publishRecovering(AUDIO_LINK_DISCONNECTED)
            } else {
                finishAudioPause()
            }
        }

        private fun onAudioGraceExpired(attempt: Long) {
            if (attempt != epoch || phase != Phase.AudioPaused) return
            onAudioProfilesChanged()
            if (attempt == epoch && phase == Phase.AudioPaused) finishAudioPause()
        }

        private fun finishAudioPause() {
            releaseAttempt()
            publish(ModularConnection.Failed(AUDIO_LINK_DISCONNECTED, lastConfirmed))
        }

        private fun cancelAudioGrace() {
            audioGraceJob?.cancel()
            audioGraceJob = null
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
            startAttempt(attempt, refreshRealTarget = true)
            startWindow(attempt)
        }

        /**
         * An active session that reports a non-settled state has no attempt or window of its own.
         *
         * Starting a recovery attempt puts the session under the same retry and window bounds as any
         * other loss, so an Active + Connecting combination can never stay without a deadline.
         */
        private fun beginUnsettledRecovery() {
            lastFailure = TIMEOUT_FAILURE
            phase = Phase.Recovering
            retryIndex = 0
            publishRecovering(TIMEOUT_FAILURE)
            val attempt = nextEpoch()
            startAttempt(attempt, refreshRealTarget = true)
            startWindow(attempt)
        }

        private fun onSessionChanged() {
            if (pauseIfAudioDisconnected()) return
            // The published pair carries the view and the session that owns it atomically; a queued
            // notification of a released registration therefore cannot pair an old view with a new token.
            val published = service.publishedSession.value
            val view = published.view
            // The final revision of a released session carries no token: it is the closing revision of a
            // session this queue already ended, not a new state to publish or recover from.
            if (published.token == null && view.connection !is ModularConnection.Closed) {
                return
            }
            // The opening attempt can publish Ready before its collector event reaches this queue.
            // Publishing the same revision twice would invalidate actions on the just-displayed view.
            if (phase == Phase.Active && view.connection is ModularConnection.Ready &&
                published.token == currentToken && view == _view.value
            ) {
                return
            }
            when (phase) {
                // While an attempt runs, the attempt observes the settled revision itself. Revisions of the
                // closing previous session would otherwise start a second recovery.
                Phase.Opening, Phase.Recovering, Phase.Lost, Phase.AudioPaused -> Unit

                Phase.Idle -> {
                    // A session being released by an explicit disconnect must not be adopted again from
                    // a revision that was already in flight when the disconnect was queued.
                    if (disconnectInProgress) return
                    // StateFlow replays the Closed view already shown at startup. Advancing its sequence
                    // here would reject a demo request made from that very view.
                    if (epoch == 0L && published.token == null &&
                        view.connection is ModularConnection.Closed && view == _view.value
                    ) {
                        return
                    }
                    if (view.connection is ModularConnection.Ready ||
                        view.connection is ModularConnection.ReadOnly
                    ) {
                        // A session that was already open when the coordinator was created is adopted.
                        phase = Phase.Active
                        explicitlyDisconnected = false
                    }
                    publishServiceView(view, published.token)
                }

                Phase.Active -> when (view.connection) {
                    is ModularConnection.Failed -> beginRecovery(view)

                    is ModularConnection.Connecting,
                    is ModularConnection.Reconnecting,
                    -> beginUnsettledRecovery()

                    is ModularConnection.Closed -> {
                        phase = Phase.Idle
                        publishServiceView(view, published.token)
                    }

                    else -> publishServiceView(view, published.token)
                }
            }
        }

        private fun onAttemptFinished(attempt: Long, outcome: AttemptOutcome) {
            if (attempt != epoch) return
            if (phase != Phase.Opening && phase != Phase.Recovering) return
            if (pauseIfAudioDisconnected()) return
            when (outcome) {
                is AttemptOutcome.Settled -> onSettled(outcome.target)

                is AttemptOutcome.Failed -> onAttemptFailed(outcome.failure)

                AttemptOutcome.BlockedByAudio -> {
                    pauseForAudioLoss()
                    onAudioProfilesChanged()
                }
            }
        }

        private fun onSettled(target: ModularSessionTarget) {
            // Ready can be followed by a loss before the completion reaches this queue. The published pair
            // is read atomically, so the settled view is never paired with a session that replaced it.
            val published = service.publishedSession.value
            val view = published.view
            if (published.token == null) {
                onAttemptFailed(TIMEOUT_FAILURE)
                return
            }
            if (resolvedTarget != target) {
                clearConfirmedTarget()
                resolvedTarget = target
            }
            when (val connection = view.connection) {
                is ModularConnection.Ready -> activate(view, connection.snapshot, published.token)

                is ModularConnection.ReadOnly -> activate(view, connection.lastConfirmed, published.token)

                is ModularConnection.Failed -> {
                    lastConfirmed = connection.lastConfirmed ?: lastConfirmed
                    onAttemptFailed(connection.failure)
                }

                is ModularConnection.PoweredOff, is ModularConnection.Closed -> {
                    phase = Phase.Idle
                    publishServiceView(view, published.token)
                }

                // A powering-off session is still the active one; its link ends into PoweredOff or Failed.
                is ModularConnection.PoweringOff -> activate(view, null, published.token)

                // The attempt waits only for a settled revision, so these cannot reach this point. Treating
                // one as a timeout keeps the queue moving instead of leaving it in the opening phase.
                is ModularConnection.Connecting,
                is ModularConnection.Reconnecting,
                -> onAttemptFailed(TIMEOUT_FAILURE)
            }
        }

        private fun activate(view: ModularSessionView, confirmed: ModularSnapshot?, token: ModularSessionToken?) {
            phase = Phase.Active
            explicitlyDisconnected = false
            audioRecoveryCampaign = false
            if (confirmed != null) {
                lastConfirmed = confirmed
            }
            lastFailure = null
            retryJob?.cancel()
            windowJob?.cancel()
            publishServiceView(view, token)
        }

        private fun onAttemptFailed(failure: ModularSessionFailure) {
            lastFailure = failure
            ModularSessionDiagnostics.attemptFailed(epoch, failure)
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
            if (pauseIfAudioDisconnected()) return
            startAttempt(attempt, refreshRealTarget = true)
        }

        private fun onWindowExpired(attempt: Long) {
            if (attempt != epoch) return
            if (pauseIfAudioDisconnected()) return
            if (phase == Phase.Active) {
                val connection = _view.value.connection
                if (connection is ModularConnection.Connecting || connection is ModularConnection.Reconnecting) {
                    ModularSessionDiagnostics.recoveryWindowExpired(attempt)
                    lose(lastFailure ?: TIMEOUT_FAILURE)
                }
                return
            }
            if (phase != Phase.Opening && phase != Phase.Recovering) return
            ModularSessionDiagnostics.recoveryWindowExpired(attempt)
            lose(lastFailure ?: TIMEOUT_FAILURE)
        }

        private fun lose(failure: ModularSessionFailure) {
            phase = Phase.Lost
            lastFailure = failure
            pendingRfcommSelection = null
            resolutionJob?.cancel()
            resolutionJob = null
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
                joinBounded(previousCleanup)
                joinBounded(inFlight)
                releaseForStop()
            }
            publish(
                ModularConnection.Failed(
                    failure = failure,
                    lastConfirmed = lastConfirmed,
                ),
            )
        }

        private fun onDisconnect(request: PendingDisconnect, expectedSession: ModularSessionToken?) {
            val address = profileGatedAddress()
            val awaitingAudio = phase == Phase.AudioPaused || audioRecoveryCampaign
            if (address != null && (awaitingAudio || attemptBlockedByAudio(address, observedAudioLossEpoch))) {
                explicitlyDisconnectedAudioAddress = address
            }
            // The new epoch rejects every outcome of an attempt that is still finishing.
            val attempt = nextEpoch()
            phase = Phase.Idle
            disconnectInProgress = true
            cancelAudioGrace()
            audioRecoveryCampaign = false
            resolutionJob?.cancel()
            resolutionJob = null
            retryJob?.cancel()
            retryJob = null
            windowJob?.cancel()
            windowJob = null
            // The attempt may already have opened its own socket before it is cancelled. The expected
            // session token belongs to the snapshot the action was built from, which can be the previous
            // session; closing only that token would leave the attempt's socket open.
            val cancellingAttempt = attemptJob != null
            val inFlight = attemptJob
            attemptJob = null
            inFlight?.cancel()
            val previousCleanup = cleanupJob
            explicitlyDisconnected = true
            lastFailure = null
            lastConfirmed = null
            retrySnapshotTarget = null
            resolvedTarget = null
            pendingRfcommSelection = null
            currentToken = null
            (campaignTarget as? CampaignTarget.SavedDevice)?.let {
                lastDisconnectSequence[it.macAddress] = surfaceSequence() + 1
            }
            publish(ModularConnection.Closed)
            request.acceptedEpoch = attempt
            // The socket release may cross a native call and must not block the serialized event queue.
            // The outcome returns through [Event.DisconnectReleased] after the release ran, so the
            // caller still observes one terminal answer and the next open still waits for the cleanup.
            cleanupJob = scope.launch {
                joinBounded(previousCleanup)
                joinBounded(inFlight)
                val released = if (cancellingAttempt) {
                    releaseForStop()
                } else {
                    releaseForStop(expectedSession)
                }
                events.send(Event.DisconnectReleased(request.result, attempt, released))
            }
        }

        private fun onDisconnectReleased(
            done: CompletableDeferred<DisconnectOutcome>,
            attempt: Long,
            released: Boolean,
        ) {
            if (attempt != epoch) {
                done.complete(DisconnectOutcome.STALE_REVISION)
                return
            }
            if (released) {
                disconnectInProgress = false
                val remaining = service.publishedSession.value
                if (remaining.token == null) {
                    currentToken = null
                    if (_view.value.connection !is ModularConnection.Closed) {
                        publish(ModularConnection.Closed)
                    }
                } else {
                    publishServiceView(remaining.view, remaining.token)
                    done.complete(DisconnectOutcome.STALE_SESSION)
                    return
                }
            } else {
                // A close that exceeded its deadline still owns the old session. Keep the guard and
                // the Closed surface until a later open or release.
                currentToken = null
                if (_view.value.connection !is ModularConnection.Closed) {
                    publish(ModularConnection.Closed)
                }
            }
            done.complete(DisconnectOutcome.DISCONNECTED)
        }

        private fun startAttempt(attempt: Long, refreshRealTarget: Boolean = false) {
            val previousAttempt = attemptJob
            val cleanup = cleanupJob
            val audioLossBaseline = observedAudioLossEpoch
            attemptJob = scope.launch {
                joinBounded(previousAttempt)
                joinBounded(cleanup)
                ModularSessionDiagnostics.attemptStarted(attempt)
                events.send(Event.AttemptFinished(attempt, runAttempt(attempt, refreshRealTarget, audioLossBaseline)))
            }
        }

        /**
         * Waits for a cleanup step up to the cleanup deadline.
         *
         * The service serializes close and open on its lifecycle lock, so an unfinished native call
         * cannot allow two sessions. Bounding the join keeps a stuck native close or open from holding
         * every later attempt behind the cleanup chain.
         */
        private suspend fun joinBounded(job: Job?) {
            if (job == null) return
            withTimeoutOrNull(CLEANUP_WAIT) { job.join() }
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
        private suspend fun runAttempt(
            attempt: Long,
            refreshRealTarget: Boolean,
            audioLossBaseline: Long,
        ): AttemptOutcome {
            var releaseFailure: ModularSessionFailure? = null
            return try {
                releaseFailure = releasePreviousSession()
                val base = resolvedTarget ?: return AttemptOutcome.Failed(releaseFailure ?: TARGET_UNAVAILABLE)
                val target = if (refreshRealTarget && base is ModularSessionTarget.Rfcomm) {
                    val resolver = targetResolver
                        ?: return AttemptOutcome.Failed(releaseFailure ?: TARGET_UNAVAILABLE)
                    val resolution = withTimeoutOrNull(attemptTimeout) {
                        resolver.refreshRfcommTarget(base.macAddress)
                    } ?: return AttemptOutcome.Failed(TIMEOUT_FAILURE)
                    when (resolution) {
                        is ModularTargetResolution.Selected -> resolution.target
                        is ModularTargetResolution.Failed -> return AttemptOutcome.Failed(resolution.failure)
                    }
                } else {
                    base
                }
                val opened = service.openSessionIfAllowed(target) {
                    val blocked = target is ModularSessionTarget.Rfcomm &&
                        attemptBlockedByAudio(target.macAddress, audioLossBaseline)
                    epoch == attempt && !blocked
                }
                if (!opened) return AttemptOutcome.BlockedByAudio
                val settled = withTimeoutOrNull(attemptTimeout) {
                    // The published pair is atomic: the attempt never observes a settled view before the
                    // session token that owns it has been published.
                    service.publishedSession.first { it.view.connection.isSettled() }
                }
                if (settled == null) {
                    ModularSessionDiagnostics.attemptTimedOut(attempt)
                    AttemptOutcome.Failed(TIMEOUT_FAILURE)
                } else {
                    AttemptOutcome.Settled(target)
                }
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: ModularSessionLifecycleTimeoutException) {
                AttemptOutcome.Failed(releaseFailure ?: TIMEOUT_FAILURE)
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
        private suspend fun releasePreviousSession(
            expectedSession: ModularSessionToken? = null,
        ): ModularSessionFailure? {
            if (!service.isOpen) return null
            return try {
                service.closeSession(expectedSession)
                null
            } catch (failure: ModularServiceException.CloseFailed) {
                if (service.isOpen) throw failure
                failure.failure
            }
        }

        private suspend fun releaseForStop(expectedSession: ModularSessionToken? = null): Boolean = try {
            releasePreviousSession(expectedSession)
            true
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            // The caller can still observe whether the service completed its release.
            false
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

        private fun publishServiceView(view: ModularSessionView, token: ModularSessionToken?) {
            if (view.connection is ModularConnection.Ready) {
                lastConfirmed = (view.connection as ModularConnection.Ready).snapshot
            }
            currentToken = token
            publishView(view)
        }

        private fun publish(connection: ModularConnection) {
            val current = _view.value
            publishView(
                ModularSessionView(
                    sessionToken = current.sessionToken,
                    revision = current.revision + 1uL,
                    generation = current.generation,
                    connection = connection,
                ),
            )
        }

        /** Publishes one revision with the next surface sequence. */
        private fun publishView(view: ModularSessionView) {
            logStage(view.connection)
            _view.value = view
            presetApplications.publish { sequence ->
                DeviceSessionState(
                    sequence = sequence,
                    view = view.toSessionView(),
                    sessionToken = currentToken,
                    targetKey = targetKey,
                    awaitingAudioProfile = phase == Phase.AudioPaused,
                    savedTarget = (campaignTarget as? CampaignTarget.SavedDevice)?.identity,
                )
            }
        }

        private fun logStage(connection: ModularConnection) {
            val observation = connection.toStageObservation()
            if (observation == lastStage) return
            lastStage = observation
            ModularSessionDiagnostics.stage(observation)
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
            data class ManualOpen(val expectedRevision: Long?) : Event

            data class DemoOpen(val expectedRevision: Long) : Event
            data class SavedDeviceOpen(
                val macAddress: String,
                val expectedRevision: Long?,
                val fromSystemEvent: Boolean,
                val confirm: ((Boolean) -> Boolean)?,
                val systemObservation: Long?,
            ) : Event
            data class Reopen(val expectedRevision: Long?, val fromPhoneLinkReturn: Boolean) : Event
            data object SessionChanged : Event
            data object AudioProfilesChanged : Event
            data class AudioGraceExpired(val attempt: Long) : Event
            data class AttemptFinished(val attempt: Long, val outcome: AttemptOutcome) : Event
            data class RetryDue(val attempt: Long) : Event
            data class WindowExpired(val attempt: Long) : Event
            data class Disconnect(
                val request: PendingDisconnect,
                val expectedSession: ModularSessionToken?,
                val expectedRevision: Long?,
            ) : Event
            data class DisconnectReleased(
                val done: CompletableDeferred<DisconnectOutcome>,
                val attempt: Long,
                val released: Boolean,
            ) : Event

            data class TargetResolved(
                val attempt: Long,
                val target: CampaignTarget,
                val resolution: ModularTargetResolution,
            ) : Event

            data class RfcommSelected(val attempt: Long, val selection: PendingRfcommSelection) : Event
        }

        private data class PendingRfcommSelection(val macAddress: String)

        private class PendingDisconnect {
            val result = CompletableDeferred<DisconnectOutcome>()

            @Volatile
            var acceptedEpoch: Long? = null
        }

        private sealed interface AttemptOutcome {
            data class Settled(val target: ModularSessionTarget) : AttemptOutcome

            data class Failed(val failure: ModularSessionFailure) : AttemptOutcome

            data object BlockedByAudio : AttemptOutcome
        }

        private enum class Phase {
            Idle,
            Opening,
            Active,
            Recovering,
            AudioPaused,
            Lost,
        }

        /** What one campaign opens; the same target is kept through its recovery attempts. */
        private sealed interface CampaignTarget {
            data object DemoA3954 : CampaignTarget

            data class SavedDevice(val macAddress: String) : CampaignTarget {
                val identity = ModularSavedTarget(macAddress)

                override fun toString(): String = "SavedDevice"
            }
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

        /** Bound for joining the cleanup chain before a later attempt or disconnect proceeds. */
        val CLEANUP_WAIT = 5.seconds

        /** A ceiling for the old socket when a codec transition briefly drops both audio profiles. */
        val AUDIO_DISCONNECT_GRACE = 1_500.milliseconds

        val AUDIO_LINK_DISCONNECTED = ModularSessionFailure.Transport(
            stage = ModularIoStage.RECEIVE,
            failure = ModularTransportFailure.DISCONNECTED,
        )

        val CONNECT_FAILURE = ModularSessionFailure.Transport(
            stage = ModularIoStage.CONNECT,
            failure = ModularTransportFailure.IO,
        )

        val TIMEOUT_FAILURE = ModularSessionFailure.Timeout(ModularIoStage.CONNECT)

        val TARGET_UNAVAILABLE = ModularSessionFailure.Transport(
            stage = ModularIoStage.CONNECT,
            failure = ModularTransportFailure.UNAVAILABLE,
        )
    }
}
