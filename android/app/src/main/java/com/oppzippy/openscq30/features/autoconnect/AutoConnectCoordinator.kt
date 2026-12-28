package com.oppzippy.openscq30.features.autoconnect

import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularSessionDiagnostics
import com.oppzippy.openscq30.features.modular.ModularSessionLifecycleTimeoutException
import com.oppzippy.openscq30.features.modular.ModularSessionTarget
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.features.modular.SessionStageObservation
import com.oppzippy.openscq30.features.modular.toPilotView
import com.oppzippy.openscq30.features.modular.toStageObservation
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.PhoneLinkSignals
import com.oppzippy.openscq30.features.phonelink.canonicalMacAddress
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolution
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSnapshot
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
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
 * The single owner of opening and reopening connections.
 *
 * The legacy autoconnect path decides which associated and saved devices an OS event may connect and
 * starts their device service ([handleConnectedDevice], [handleConnectedProfile],
 * [reconcileConnectedDevices]). The modular pilot is the second face of the same owner: a manual request,
 * an allowed OS event and the typed loss reported by the session converge into one queue
 * ([requestSessionOpen], [requestSavedDeviceOpen], [requestSessionSystemEvent], [sessionView]). At most
 * one attempt runs at a time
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
 * An explicit pilot open binds events to a single saved A3954 for the virtual scenario. A saved-device
 * selection of the closed mode opens its resolved target: the real Android RFCOMM target or the explicit
 * A3954 demo. [requestSavedDeviceOpen] takes the address selected in the standard device list and the
 * resolver chooses the target before any socket opens; selecting another device releases the previous
 * session first. The Android platform transport is #297 and hardware acceptance remains #276.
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
        targetResolver: ModularTargetResolver? = null,
        closedMode: () -> Boolean = { false },
        submitPresenceOpen: ((String) -> Unit)? = null,
        phoneLinkSignals: StateFlow<PhoneLinkSignals>? = null,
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
            targetResolver = targetResolver,
            closedMode = closedMode,
            submitPresenceOpen = submitPresenceOpen,
            phoneLinkSignals = phoneLinkSignals,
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

    /**
     * A manual open or retry request from the pilot screen; the autoconnect toggle does not gate it.
     *
     * [expectedRevision] binds the request to the surface revision it was built from; a request that was
     * already replaced when it reaches the queue is dropped instead of opening a session of its own. The
     * request targets the device the coordinator opened last (the virtual A3954 demo before any other
     * target), so Retry retries the same device instead of switching to the demo.
     */
    fun requestSessionOpen(expectedRevision: Long? = null) = pilotSession().requestOpen(expectedRevision)

    /**
     * Re-establishes the active modular session after its phone Bluetooth link returned.
     *
     * The sender only asks when the phone link itself was lost; explicit disconnects and the
     * closed mode still gate the request. The request is bound to the surface revision it was
     * built from, so a request that was already replaced is dropped. The session is released
     * before a fresh one opens so the surfaces and controls receive a newly confirmed snapshot
     * instead of the pre-loss Ready.
     */
    fun requestSessionReopen(expectedRevision: Long? = null, fromPhoneLinkReturn: Boolean = false) {
        pilot?.requestReopen(expectedRevision, fromPhoneLinkReturn)
    }

    /** The real saved RFCOMM address of the active campaign, or null for the virtual demo / no campaign. */
    fun activeTargetAddress(): String? = pilot?.activeTargetAddress()

    /**
     * Opens the saved device the standard selection chose, through the same serialized owner as the pilot
     * session. The autoconnect toggle does not gate a manual request.
     *
     * The coordinator resolves the target before any socket opens: an explicit demo record opens the
     * virtual A3954, every other device is a real RFCOMM target. A failed selection ends in a typed cause
     * without a simulator or legacy fallback, and selecting another device releases the previous session
     * and its socket before the next one opens.
     */
    fun requestSavedDeviceOpen(macAddress: String, expectedRevision: Long? = null, fromSystemEvent: Boolean = false) =
        pilotSession().requestSavedOpen(canonicalMacAddress(macAddress), expectedRevision, fromSystemEvent)

    /**
     * Whether a saved-device open with this origin would pass the coordinator's admission checks now:
     * the closed mode is always required, an OS-event (system) request also needs the autoconnect switch
     * and an idle or lost phase, and a manual request is not gated by autoconnect.
     *
     * The service handover asks before it moves the shared surfaces and the ownership flag to modular,
     * so a request the coordinator would refuse leaves them with the legacy presenter.
     */
    internal fun canOpenSavedDevice(macAddress: String, fromSystemEvent: Boolean): Boolean =
        pilot?.canOpenSavedDevice(canonicalMacAddress(macAddress), fromSystemEvent) ?: false

    /** A profile loss must not start another DeviceService for the same real device. */
    internal fun systemOpenBlockedByAudio(macAddress: String): Boolean =
        pilot?.systemOpenBlockedByAudio(canonicalMacAddress(macAddress)) ?: false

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
    suspend fun disconnectSession(
        expectedSession: ModularSessionToken? = null,
        expectedRevision: Long? = null,
    ): DisconnectOutcome = pilotSession().disconnect(expectedSession, expectedRevision)

    /**
     * Whether the last session ended because the user explicitly disconnected it.
     *
     * A screen that is entered after an explicit disconnect shows the closed session and offers Connect; it
     * must not silently open a new session on its own. The flag clears as soon as a manual or system request
     * starts an attempt, so the explicit Connect action still works.
     */
    fun wasExplicitlyDisconnected(): Boolean = pilot?.wasExplicitlyDisconnected() ?: false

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
        private val targetResolver: ModularTargetResolver?,
        private val closedMode: () -> Boolean,
        private val submitPresenceOpen: ((String) -> Unit)?,
        private val phoneLinkSignals: StateFlow<PhoneLinkSignals>?,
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
        private var lastStage: SessionStageObservation? = null
        private val _pilotState = MutableStateFlow(ModularPilotState(0, _view.value.toPilotView()))
        val pilotState: StateFlow<ModularPilotState> = _pilotState.asStateFlow()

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
        private var profileLookup: Job? = null
        private var profileLookupId = 0L
        private var selectedAddress: String? = null
        private var retryJob: Job? = null
        private var windowJob: Job? = null
        private var audioGraceJob: Job? = null
        private var audioRecoveryCampaign = false
        private var observedAudioLossEpoch = 0L
        private var campaignTarget: CampaignTarget = CampaignTarget.DemoA3954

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

        /** True while an explicit disconnect is releasing the session; revisions of that session are ignored. */
        private var disconnectInProgress = false

        init {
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

        fun requestReopen(expectedRevision: Long?, fromPhoneLinkReturn: Boolean) {
            events.trySend(Event.Reopen(expectedRevision, fromPhoneLinkReturn))
        }

        fun activeTargetAddress(): String? = ((resolvedTarget ?: retrySnapshotTarget) as? ModularSessionTarget.Rfcomm)
            ?.macAddress

        fun requestSavedOpen(macAddress: String, expectedRevision: Long? = null, fromSystemEvent: Boolean = false) {
            events.trySend(Event.SavedDeviceOpen(macAddress, expectedRevision, fromSystemEvent))
        }

        fun requestSystemOpen(address: String) {
            events.trySend(Event.SystemOpen(address))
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
                    if (event.expectedRevision != null && event.expectedRevision != pilotSequence()) {
                        return
                    }
                    onPilotManualOpen()
                }

                is Event.SavedDeviceOpen -> {
                    if (event.expectedRevision != null && event.expectedRevision != pilotSequence()) {
                        return
                    }
                    onSavedDeviceOpen(event.macAddress, event.fromSystemEvent)
                }

                is Event.SystemOpen -> onSystemOpen(event.address)

                is Event.Reopen -> {
                    if (event.expectedRevision != null && event.expectedRevision != pilotSequence()) {
                        return
                    }
                    onReopen(event.fromPhoneLinkReturn)
                }

                is Event.ProfileResolved -> {
                    if (event.lookupId == profileLookupId) {
                        selectedAddress = event.address
                    }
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
                    if (event.expectedRevision != null && event.expectedRevision != pilotSequence()) {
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

        private fun pilotSequence(): Long = _pilotState.value.sequence

        fun wasExplicitlyDisconnected(): Boolean = explicitlyDisconnected

        private fun canStart(): Boolean = phase == Phase.Idle || phase == Phase.Lost

        /** The admission rule of a saved-device open; see [AutoConnectCoordinator.canOpenSavedDevice]. */
        fun canOpenSavedDevice(macAddress: String, fromSystemEvent: Boolean): Boolean {
            if (!closedMode()) return false
            if (fromSystemEvent) {
                return isAutoConnectEnabled() && canStart() && !systemOpenBlockedByAudio(macAddress)
            }
            return !explicitSelectionBlockedByAudio(macAddress)
        }

        fun systemOpenBlockedByAudio(macAddress: String): Boolean =
            explicitlyDisconnectedAudioAddress == macAddress || isAudioDisconnected(macAddress)

        private fun explicitSelectionBlockedByAudio(macAddress: String): Boolean =
            explicitlyDisconnectedAudioAddress == macAddress && isAudioDisconnected(macAddress)

        private fun isInProgress(): Boolean = when (phase) {
            Phase.Opening, Phase.Recovering, Phase.Active, Phase.AudioPaused -> true
            Phase.Idle, Phase.Lost -> false
        }

        /**
         * A manual request from the pilot screen reopens the target the coordinator owns (the virtual A3954
         * demo until a saved device was selected). A request during an attempt joins it; Retry after the
         * window or an explicit disconnect starts the same target again.
         */
        private fun onPilotManualOpen() {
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
                null -> {
                    clearProfileBinding()
                    beginPendingResolution(
                        target = target,
                        lookupProfile = true,
                    )
                }

                is ModularTargetResolution.Failed -> failSelection(target, immediate.failure)

                is ModularTargetResolution.Selected -> {
                    clearProfileBinding()
                    if (!startResolvedCampaign(target, immediate.target)) return
                    launchProfileLookup()
                }
            }
        }

        private fun launchProfileLookup() {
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

        /**
         * Releases the current session or in-progress attempt and opens the same campaign target
         * again. The closed-mode setting and an explicit disconnect still win; an idle coordinator
         * has no live session to refresh.
         */
        private fun onReopen(fromPhoneLinkReturn: Boolean) {
            if (!closedMode() || explicitlyDisconnected || phase == Phase.Idle) return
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
                null -> beginPendingResolution(
                    target = target,
                    lookupProfile = false,
                )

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
         * target is kept for the whole campaign, so its recovery attempts never pick the backend again: a
         * record that disappears meanwhile cannot turn the selected demo into a real target.
         */
        private fun onSavedDeviceOpen(macAddress: String, fromSystemEvent: Boolean = false) {
            // Re-read after the awaited handover: queued OS events and the closed-mode switch can change
            // while the legacy connection is released, and the request must not open a session then.
            if (!canOpenSavedDevice(macAddress, fromSystemEvent)) return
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
            beginPendingResolution(target, lookupProfile = false)
        }

        private fun onSystemOpen(address: String) {
            if (!canStart() || !isAutoConnectEnabled()) return
            if (closedMode()) {
                if (systemOpenBlockedByAudio(address)) return
                // In the app, AutoConnectService also starts DeviceService for this address.
                // A cold start must wait for that intent: opening before registration would
                // leave the service without ownership of the session it must later close.
                if (submitPresenceOpen != null) {
                    submitPresenceOpen(address)
                } else {
                    // Standalone pilot without a DeviceService handover.
                    onSavedDeviceOpen(address, fromSystemEvent = true)
                }
            } else if (address == selectedAddress) {
                startResolvedCampaign(CampaignTarget.DemoA3954, ModularSessionTarget.DemoA3954)
            }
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
            lookupProfile: Boolean,
            resumeRfcomm: PendingRfcommSelection? = null,
        ) {
            val previousTarget = (resolvedTarget ?: retrySnapshotTarget).takeIf { target == campaignTarget }
            val previousFailure = (_view.value.connection as? ModularConnection.Reconnecting)?.failure ?: lastFailure
            if (isInProgress()) releaseAttempt()
            if (previousTarget == null) {
                clearConfirmedTarget()
            }
            campaignTarget = target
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
            startPendingResolution(attempt, target, lookupProfile, requireRfcomm = resumeRfcomm != null)
            startWindow(attempt)
        }

        private fun startPendingResolution(
            attempt: Long,
            target: CampaignTarget,
            lookupProfile: Boolean,
            requireRfcomm: Boolean,
        ) {
            val saved = target as? CampaignTarget.SavedDevice
            if (saved == null) {
                events.trySend(
                    Event.TargetResolved(
                        attempt = attempt,
                        target = target,
                        resolution = ModularTargetResolution.Failed(TARGET_UNAVAILABLE),
                        lookupProfile = lookupProfile,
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
                            val selection = PendingRfcommSelection(address, lookupProfile)
                            events.trySend(Event.RfcommSelected(attempt, selection))
                        }
                    } ?: ModularTargetResolution.Failed(TIMEOUT_FAILURE)
                }
                events.send(
                    Event.TargetResolved(
                        attempt = attempt,
                        target = target,
                        resolution = resolution,
                        lookupProfile = lookupProfile,
                    ),
                )
            }
        }

        private fun onRfcommSelected(event: Event.RfcommSelected) {
            if (event.attempt != epoch || phase != Phase.Opening) return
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
                    if (event.lookupProfile) {
                        launchProfileLookup()
                    }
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

        private fun clearProfileBinding() {
            profileLookupId += 1
            profileLookup?.cancel()
            profileLookup = null
            selectedAddress = null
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
            if (phase != Phase.AudioPaused || !closedMode()) return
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
                beginPendingResolution(campaignTarget, pending.lookupProfile, resumeRfcomm = pending)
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
            when (phase) {
                // While an attempt runs, the attempt observes the settled revision itself. Revisions of the
                // closing previous session would otherwise start a second recovery.
                Phase.Opening, Phase.Recovering, Phase.Lost, Phase.AudioPaused -> Unit

                Phase.Idle -> {
                    // A session being released by an explicit disconnect must not be adopted again from
                    // a revision that was already in flight when the disconnect was queued.
                    if (disconnectInProgress) return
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
            clearProfileBinding()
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
            publishSequence += 1
            _pilotState.value = ModularPilotState(
                publishSequence,
                view.toPilotView(),
                currentToken,
                targetKey = targetKey,
                awaitingAudioProfile = phase == Phase.AudioPaused,
            )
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
            data class SavedDeviceOpen(
                val macAddress: String,
                val expectedRevision: Long?,
                val fromSystemEvent: Boolean,
            ) : Event
            data class SystemOpen(val address: String) : Event
            data class ProfileResolved(val lookupId: Long, val address: String?) : Event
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
                val lookupProfile: Boolean,
            ) : Event

            data class RfcommSelected(val attempt: Long, val selection: PendingRfcommSelection) : Event
        }

        private data class PendingRfcommSelection(val macAddress: String, val lookupProfile: Boolean)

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
