package com.oppzippy.openscq30.features.modular

import android.bluetooth.BluetoothManager
import android.content.Context
import com.oppzippy.openscq30.features.migration.LegacyProfilePaths
import com.oppzippy.openscq30.features.soundcoredevice.AndroidRfcommConnectorImpl
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnector
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularLiveEqualizerOutcome
import com.oppzippy.openscq30.lib.bindings.ModularModeCycle
import com.oppzippy.openscq30.lib.bindings.ModularPeerAction
import com.oppzippy.openscq30.lib.bindings.ModularQuickPreset
import com.oppzippy.openscq30.lib.bindings.ModularRfcommTarget
import com.oppzippy.openscq30.lib.bindings.ModularSessionListener
import com.oppzippy.openscq30.lib.bindings.ModularSessionService
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSoundModeSetting
import com.oppzippy.openscq30.lib.bindings.ModularStoredPresetApply
import com.oppzippy.openscq30.lib.bindings.ModularStoredPresetTarget
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.wrapper.Value
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.Json

/**
 * Owns the modular session object and its single UniFFI subscription.
 *
 * The service outlives the Compose screen: leaving the screen only stops collecting [sessionView], while
 * the session and its listener stay open. [closeSession] releases both the link and the subscription and
 * cancels an accepted cycle that is still running.
 *
 * Lifecycle transitions and the whole mode cycle are serialized on the service. A reopen waits for the
 * previous close to release its link and registration, and a re-entered screen cannot start an overlapping
 * mode cycle. An accepted operation runs to completion even when the coroutine that called it is cancelled
 * with the screen; only the caller's result is lost, while [sessionView] still delivers the confirmed state.
 * An explicit [closeSession] is different: it ends the session's queue before it waits for the accepted
 * cycle, as the session contract requires for an explicit disconnect.
 */
class ModularDeviceService internal constructor(
    private val dispatcher: CoroutineDispatcher,
    private val createSession: () -> ModularSessionBridge,
    /** Builds a real session's Android connector with that session's authorization check. */
    private val createConnector: ((() -> Boolean) -> AndroidRfcommConnector)?,
    /** The migrated versioned profile store local profile actions operate on, when configured. */
    private val profileStorePath: String? = null,
    /** Reads the local adapter name used only to mark the controlling source row; never logged. */
    private val localSourceName: (() -> String?)? = null,
    /** Bound for waiting behind another lifecycle operation; tests set a short value. */
    private val lifecycleWait: Duration = LIFECYCLE_WAIT,
    /**
     * Dispatcher that owns the blocking native lifecycle calls.
     *
     * Production uses the same IO dispatcher. Tests that manage virtual time can supply a separate
     * real dispatcher for a call that never returns without blocking their test scheduler.
     */
    private val lifecycleDispatcher: CoroutineDispatcher = dispatcher,
) {
    internal constructor(
        dispatcher: CoroutineDispatcher,
        createSession: () -> ModularSessionBridge,
    ) : this(dispatcher, createSession, createConnector = null, profileStorePath = null)

    /** Creates a service whose local profile commands use [profileStorePath]. */
    internal constructor(
        dispatcher: CoroutineDispatcher,
        createSession: () -> ModularSessionBridge,
        profileStorePath: String?,
    ) : this(dispatcher, createSession, createConnector = null, profileStorePath = profileStorePath)

    /**
     * Creates the production service that opens the explicit virtual A3954 demo through the UniFFI bridge.
     *
     * This constructor has no Android context, so a real target cannot be opened with it; the Hilt module
     * uses [ModularDeviceService] with the application context.
     */
    constructor() : this(
        Dispatchers.IO,
        { sessionWithProfileStore(null) },
        createConnector = null,
        profileStorePath = null,
    )

    /** Creates the production service with the Android RFCOMM connector of a real target. */
    constructor(context: Context) : this(
        Dispatchers.IO,
        { sessionWithProfileStore(appProfileStorePath(context)) },
        { stillAuthorized ->
            AndroidRfcommConnectorImpl(
                context.applicationContext,
                CoroutineScope(SupervisorJob() + Dispatchers.IO),
                stillAuthorized = stillAuthorized,
            )
        },
        appProfileStorePath(context),
        localSourceName = { localBluetoothName(context.applicationContext) },
    )

    private val lock = Any()
    private val lifecycle = Mutex()
    private val cycle = Mutex()
    private val lifecycleScope = CoroutineScope(SupervisorJob() + lifecycleDispatcher)

    private val _sessionView = MutableStateFlow(closedView())
    val sessionView: StateFlow<ModularSessionView> = _sessionView.asStateFlow()

    /**
     * The published view with the identity of the session that produced it.
     *
     * A surface renders the snapshot and binds its actions to exactly this token, so an action decided from
     * a displayed snapshot can never reach a session that replaced it.
     */
    private val _publishedSession = MutableStateFlow(ModularPublishedSession(closedView(), null))
    val publishedSession: StateFlow<ModularPublishedSession> = _publishedSession.asStateFlow()

    private var session: ActiveSession? = null
    private var nextGeneration = 0L
    private var nextRegistrationId = 0L

    val isOpen: Boolean
        get() = synchronized(lock) { session != null }

    /**
     * Number of listener registrations this service has opened, including registrations of replaced sessions.
     *
     * The application-scoped instance keeps this value across screens and Activity recreation, so lifecycle
     * tests can prove that returning to the screen did not subscribe again. It is diagnostic only.
     */
    internal val subscriptionCount: Long
        get() = synchronized(lock) { nextRegistrationId }

    /** The current snapshot of the active registration, if the service owns one. */
    internal val activeSessionView: ModularSessionView?
        get() = synchronized(lock) { session?.let { _sessionView.value } }

    /**
     * Identifies the session that is open now, or null while the service is closed.
     *
     * A caller that releases a session it observed captures this token and passes it to [closeSession]; the
     * close then does nothing when the session was replaced in the meantime, so a delayed cleanup cannot close
     * the next session a Retry opened.
     */
    internal val activeSessionToken: ModularSessionToken?
        get() = synchronized(lock) { session?.let { ModularSessionToken(it.generation) } }

    /**
     * Opens the session for [target] through the bridge and registers its one listener.
     *
     * The target is already resolved by the caller before any socket opens: [ModularSessionTarget.DemoA3954]
     * is the explicit virtual A3954 demo, [ModularSessionTarget.Rfcomm] is a real Android RFCOMM target.
     * The call waits for a close that is still releasing the previous session, so a re-entered screen can
     * never observe two sessions. Repeated calls while the session is open are a no-op.
     *
     * A caller that gave up at the deadline releases the session it published, and a second open that
     * arrives before that release finishes finds the closing session still published and adopts it. A
     * write into a session that is closing is refused with a typed result, so the adopted session never
     * carries a command decided for the abandoned open.
     */
    suspend fun openSession(target: ModularSessionTarget = ModularSessionTarget.DemoA3954) {
        openSessionIfAllowed(target) { true }
    }

    /** Rechecks the coordinator's admission after waiting for the previous socket to close. */
    internal suspend fun openSessionIfAllowed(target: ModularSessionTarget, canOpen: () -> Boolean): Boolean {
        // The native open runs on its own job, so a call that never returns cannot keep the caller
        // waiting forever. When the caller gives up, the abandoned open skips the open before it starts,
        // destroys a bridge whose native call returned after the deadline without publishing it, or
        // releases the session it already published bound to this open's generation; the lifecycle
        // mutex still prevents a second session from overlapping.
        val abandoned = AtomicBoolean(false)
        val openedGeneration = AtomicLong(-1L)
        val operation = lifecycleScope.async {
            runCatching {
                lifecycle.withLock {
                    if (abandoned.get() || !canOpen()) {
                        return@withLock false
                    }
                    if (synchronized(lock) { session != null }) {
                        return@withLock true
                    }
                    val opened = openLocked(target, openedGeneration, abandoned, canOpen)
                    if (abandoned.get()) {
                        releaseActiveLocked()
                    }
                    opened
                }
            }
        }
        val completed = try {
            withTimeoutOrNull(lifecycleWait) { operation.await() }
        } catch (cancellation: CancellationException) {
            abandoned.set(true)
            releaseAbandonedOpen(openedGeneration.get())
            throw cancellation
        }
        if (completed == null) {
            abandoned.set(true)
            releaseAbandonedOpen(openedGeneration.get())
            throw ModularSessionLifecycleTimeoutException()
        }
        return completed.getOrThrow()
    }

    /**
     * Changes the sound mode and restores the confirmed original mode.
     *
     * The bridge reads the original mode only after the service grants the execution right, so a cycle
     * from a re-entered screen waits instead of turning another cycle's intermediate mode into the
     * original. Leaving the screen does not cancel an accepted cycle; an explicit close does.
     */
    suspend fun cycleSoundMode(expectedSession: ModularSessionToken? = null): ModularModeCycle =
        withContext(NonCancellable + dispatcher) {
            cycle.withLock {
                val opened = requireControllableSession(expectedSession)
                opened.bridge.cycleSoundMode()
            }
        }

    /**
     * Changes the confirmed sound mode to one of the snapshot's mode options.
     *
     * The Rust bridge validates the request against the session's confirmed state and returns the session's
     * typed result; a refusal is a value of [ModularWriteResult], not an exception. A write submitted while
     * no session is open is a [ModularSessionNotOpenException].
     */
    suspend fun setSoundMode(
        setting: ModularSoundModeSetting,
        expectedSession: ModularSessionToken? = null,
    ): ModularWriteResult = writeToActiveSession(expectedSession) { it.setSoundMode(setting) }

    /**
     * Applies the enabled fields of one quick preset.
     *
     * The session writes the fields one at a time in its acceptance order and reports the last confirmed
     * snapshot or its typed interruption. The screen displays that result, never the requested values.
     */
    suspend fun applyQuickPreset(
        preset: ModularQuickPreset,
        expectedSession: ModularSessionToken? = null,
    ): ModularWriteResult = writeToActiveSession(expectedSession) { it.applyQuickPreset(preset) }

    /**
     * Applies one quick preset migrated from the 1.x profile store.
     *
     * The preset is resolved by model and name from the migrated store; the
     * session writes the fields its projection expresses and reports how many
     * stored fields it left untouched. The action carries the same session token
     * as the other writes, so a preset decided for one session cannot reach the
     * next one.
     */
    suspend fun applyStoredQuickPreset(
        store: String,
        model: String,
        name: String,
        presetRevision: Long,
        expectedRevision: Long,
        expectedSession: ModularSessionToken? = null,
    ): ModularStoredPresetApply = withContext(NonCancellable + dispatcher) {
        val active = requireControllableSession(expectedSession)
        active.bridge.applyStoredQuickPreset(
            sessionToken = active.sessionToken,
            revision = expectedRevision.toULong(),
            store = store,
            model = model,
            name = name,
            presetRevision = presetRevision.toULong(),
        )
    }

    /**
     * Saves the confirmed catalog fields as a stored quick preset bound to the displayed revision.
     */
    suspend fun saveStoredQuickPreset(
        store: String,
        name: String,
        expectedRevision: Long,
        expectedSession: ModularSessionToken,
    ): ModularWriteResult = withContext(NonCancellable + dispatcher) {
        val active = requireActiveSession(expectedSession)
        active.bridge.saveStoredQuickPreset(
            store = store,
            sessionToken = active.sessionToken,
            revision = expectedRevision.toULong(),
            name = name,
        )
    }

    /** Toggles one stored quick-preset field bound to the displayed revision. */
    suspend fun toggleStoredQuickPresetField(
        store: String,
        target: ModularStoredPresetTarget,
        settingId: String,
        enabled: Boolean,
        expectedRevision: Long,
        expectedSession: ModularSessionToken,
    ): ModularWriteResult = withContext(NonCancellable + dispatcher) {
        val active = requireActiveSession(expectedSession)
        active.bridge.toggleStoredQuickPresetField(
            store = store,
            sessionToken = active.sessionToken,
            revision = expectedRevision.toULong(),
            target = target,
            settingId = settingId,
            isEnabled = enabled,
        )
    }

    /** Deletes one stored quick preset bound to the displayed revision. */
    suspend fun deleteStoredQuickPreset(
        store: String,
        target: ModularStoredPresetTarget,
        expectedRevision: Long,
        expectedSession: ModularSessionToken,
    ): ModularWriteResult = withContext(NonCancellable + dispatcher) {
        val active = requireActiveSession(expectedSession)
        active.bridge.deleteStoredQuickPreset(
            store = store,
            sessionToken = active.sessionToken,
            revision = expectedRevision.toULong(),
            target = target,
        )
    }

    /** Enables or disables LDAC and returns the session's typed result. */
    suspend fun setLdac(enabled: Boolean, expectedSession: ModularSessionToken? = null): ModularWriteResult =
        writeToActiveSession(expectedSession) { it.setLdac(enabled) }

    /**
     * Writes one setting of the shared settings catalog bound to the snapshot it was decided from.
     *
     * [settingId] is the stable catalog identifier and [value] the shared typed value, serialized
     * for the Rust adapter. [expectedRevision] is the revision of the displayed snapshot and
     * [expectedSession] its session token: the Rust service re-checks both before it validates the
     * value against the confirmed state, so a delayed action cannot write to a replaced session or
     * to a state that has already moved on. A refusal is the session's typed result, never an
     * assumption that the requested value was applied.
     */
    suspend fun writeSetting(
        settingId: String,
        value: Value,
        expectedRevision: Long,
        expectedSession: ModularSessionToken,
    ): ModularWriteResult = withContext(NonCancellable + dispatcher) {
        val active = requireActiveSession(expectedSession)
        val valueJson = Json.encodeToString<Value>(value)
        active.requireAuthorization()
        active.bridge.writeSetting(
            sessionToken = active.sessionToken,
            revision = expectedRevision.toULong(),
            settingId = settingId,
            valueJson = valueJson,
        )
    }

    /**
     * Publishes one live equalizer curve bound to the snapshot the bands were displayed from.
     *
     * The Rust service validates the same catalog value with the model's band layout, scale, bounds and
     * custom-curve rule, then hands the measured setting to the session's own live equalizer channel. The
     * session coalesces rapid positions and orders them against the accepted commands; there is no timer in
     * Kotlin. [ModularLiveEqualizerOutcome.Queued] is an admission, not a confirmation: the confirmed curve
     * is the one a later confirmed snapshot reports.
     */
    suspend fun setEqualizerLive(
        value: Value,
        expectedRevision: Long,
        expectedSession: ModularSessionToken,
    ): ModularLiveEqualizerOutcome = withContext(NonCancellable + dispatcher) {
        val active = requireActiveSession(expectedSession)
        val valueJson = Json.encodeToString<Value>(value)
        active.requireAuthorization()
        active.bridge.setEqualizerLive(
            sessionToken = active.sessionToken,
            revision = expectedRevision.toULong(),
            valueJson = valueJson,
        )
    }

    /**
     * Applies one action to a remembered multipoint source of the displayed snapshot.
     *
     * [peerId] is the opaque token from that snapshot's source list, never a position, address or name. The
     * service passes the displayed session token and revision to the bridge, which resolves the token against
     * the same confirmed list and returns the session's typed result; a stale selection is refused before any
     * frame.
     */
    suspend fun writePeer(
        peerId: Long,
        action: ModularPeerAction,
        expectedRevision: Long,
        expectedSession: ModularSessionToken,
    ): ModularWriteResult = withContext(NonCancellable + dispatcher) {
        val active = requireControllableSession(expectedSession)
        active.bridge.setLocalSourceName(localSourceName?.invoke())
        active.requireAuthorization()
        active.bridge.writePeer(
            sessionToken = active.sessionToken,
            revision = expectedRevision.toULong(),
            peerId = peerId.toULong(),
            action = action,
        )
    }

    /**
     * Re-reads the remembered multipoint source list of the displayed snapshot.
     *
     * The read is bound to the displayed session token and revision; the previous confirmed list stays
     * visible until a complete fresh page set replaces it.
     */
    suspend fun refreshPeers(expectedRevision: Long, expectedSession: ModularSessionToken): ModularWriteResult =
        withContext(NonCancellable + dispatcher) {
            val active = requireControllableSession(expectedSession)
            active.bridge.setLocalSourceName(localSourceName?.invoke())
            active.requireAuthorization()
            active.bridge.refreshPeers(
                sessionToken = active.sessionToken,
                revision = expectedRevision.toULong(),
            )
        }

    /**
     * Runs one write against the session that is open now.
     *
     * The Rust service serializes every write and the lifecycle, so a write submitted during an explicit
     * close returns the session's typed `Closed` result instead of touching the next session. The caller
     * keeps the session identity it observed so a late result of a replaced session can be dropped.
     */
    private suspend fun writeToActiveSession(
        expectedSession: ModularSessionToken?,
        write: (ModularSessionBridge) -> ModularWriteResult,
    ): ModularWriteResult = withContext(NonCancellable + dispatcher) {
        write(requireControllableSession(expectedSession).bridge)
    }

    private fun requireControllableSession(expectedSession: ModularSessionToken?): ActiveSession =
        requireActiveSession(expectedSession).also { it.requireAuthorization() }

    /**
     * The session the caller observed, or a typed refusal when it is gone or was replaced.
     *
     * A write that was decided for one device must never reach the next one: the session generation is
     * checked under the same lock that selects it, so an EQ restore queued before a device switch cannot be
     * applied to the new device.
     */
    private fun requireActiveSession(expectedSession: ModularSessionToken?): ActiveSession {
        val opened = synchronized(lock) { session } ?: throw ModularSessionNotOpenException()
        if (opened.closing) {
            throw ModularSessionNotOpenException()
        }
        if (expectedSession != null && opened.generation != expectedSession.generation) {
            throw ModularSessionReplacedException()
        }
        return opened
    }

    /**
     * Closes the session and releases the subscription.
     *
     * An explicit close ends the session's command queue through the bridge before it waits for the
     * accepted cycle, so the cycle returns its typed result instead of sending its restore write after the
     * click. A concurrent open waits until the link and the registration are released. The typed bridge
     * failure of a session that already failed is propagated after the subscription is released, so the
     * caller can present the cause while the service is still in a clean closed state.
     */
    suspend fun closeSession() = closeSession(expectedSession = null)

    /**
     * [closeSession] bound to a session the caller observed.
     *
     * When the active session was replaced in the meantime, the check and the close happen under the same
     * lock and the new session is left alone, so a queued cleanup cannot release the session a Retry opened.
     */
    internal suspend fun closeSession(expectedSession: ModularSessionToken?) {
        // The native close is committed on its own job: when it does not return, the caller still gets
        // the typed deadline while the late close finishes releasing the registration and the object.
        val operation = lifecycleScope.async {
            runCatching {
                lifecycle.withLock {
                    val closing = synchronized(lock) {
                        session
                            ?.takeIf { expectedSession == null || it.generation == expectedSession.generation }
                            ?.also { it.closing = true }
                    }
                    if (closing != null) {
                        finishCloseLocked(closing)
                    }
                }
            }
        }
        val completed = withTimeoutOrNull(lifecycleWait) { operation.await() }
        if (completed == null) {
            throw ModularSessionLifecycleTimeoutException()
        }
        completed.getOrThrow()
    }

    /**
     * Ends the bridge queue of [closing] and waits for an accepted cycle before releasing it.
     *
     * The caller holds the lifecycle right. The bridge close comes before the cycle right on purpose: it
     * ends the queue and rejects the restore write of a cycle that is still running. Waiting for the cycle
     * right first would let that write reach the device after the explicit close.
     */
    private suspend fun finishCloseLocked(closing: ActiveSession) {
        val failure = try {
            closing.bridge.closeSession()
            null
        } catch (error: Throwable) {
            error
        }
        // The cancelled cycle returns its typed result and releases the right before the
        // final state is published and the registration is released.
        cycle.withLock {
            finishClose(closing, failure)
        }
    }

    /** Releases a session that opened after its caller had already given up at the deadline. */
    private suspend fun releaseActiveLocked() {
        val closing = synchronized(lock) {
            session?.also { it.closing = true }
        } ?: return
        finishCloseLocked(closing)
    }

    /**
     * Releases the session an abandoned open published just before its caller gave up.
     *
     * The check runs under the state lock and the release is bound to [generation], so it can never
     * close a session that a later open created after this one was already released.
     */
    private fun releaseAbandonedOpen(generation: Long) {
        val published = synchronized(lock) {
            val active = session?.takeIf { it.generation == generation }
            if (active != null) {
                active.closing = true
                true
            } else {
                false
            }
        }
        if (!published) {
            return
        }
        lifecycleScope.launch {
            runCatching {
                lifecycle.withLock {
                    val closing = synchronized(lock) {
                        session?.takeIf { it.generation == generation }?.also { it.closing = true }
                    }
                    if (closing != null) {
                        finishCloseLocked(closing)
                    }
                }
            }
        }
    }

    private fun openLocked(
        target: ModularSessionTarget,
        openedGeneration: AtomicLong,
        abandoned: AtomicBoolean,
        canOpen: () -> Boolean,
    ): Boolean {
        val stillAuthorized = { !abandoned.get() && canOpen() }
        val opened = createSession()
        val generation = synchronized(lock) {
            val generation = nextGeneration
            nextGeneration += 1
            generation
        }
        openedGeneration.set(generation)
        try {
            val connector = if (target is ModularSessionTarget.Rfcomm) {
                val connector = createConnector?.invoke(stillAuthorized)
                    ?: throw IllegalStateException("this modular device service has no Android RFCOMM connector")
                opened.setLocalSourceName(localSourceName?.invoke())
                connector
            } else {
                null
            }
            if (!stillAuthorized()) {
                runCatching { opened.destroy() }
                return false
            }
            when (target) {
                ModularSessionTarget.DemoA3954 -> opened.openDemo()

                is ModularSessionTarget.Rfcomm -> opened.openReal(
                    ModularRfcommTarget(
                        macAddress = target.macAddress,
                        serviceUuid = target.serviceUuid,
                        ambiguousModel = target.ambiguousModel,
                    ),
                    requireNotNull(connector),
                )
            }
            val initial = opened.currentView()
            val registrationId = synchronized(lock) {
                if (!stillAuthorized()) {
                    // A session that lost its admission during the native open never becomes visible.
                    null
                } else {
                    val active = ActiveSession(
                        generation,
                        opened,
                        initial.revision,
                        initial.sessionToken,
                        stillAuthorized,
                    )
                    session = active
                    val registrationId = nextRegistrationId
                    nextRegistrationId += 1
                    active.registrationId = registrationId
                    publishLocked(initial, ModularSessionToken(generation))
                    registrationId
                }
            }
            if (registrationId == null) {
                runCatching { opened.destroy() }
                return false
            }
            // The bridge delivers the cached revision before subscribe returns; it is ignored as a
            // duplicate, and every later revision is accepted only for this generation and registration.
            val registration = opened.subscribe(SessionListener(generation, registrationId))
            synchronized(lock) {
                session?.takeIf { it.generation == generation }?.registration = registration
            }
            return true
        } catch (failure: Throwable) {
            synchronized(lock) {
                if (session?.generation == generation) {
                    session = null
                    publishLocked(closedView(), null)
                }
            }
            runCatching { opened.destroy() }
            throw failure
        }
    }

    /**
     * Releases the session the bridge already closed.
     *
     * The caller holds the cycle right, so the cancelled cycle has returned and no other cycle can touch the
     * bridge while its registration is released and the object is destroyed.
     */
    private fun finishClose(closing: ActiveSession, failure: Throwable?) {
        // Keep the session registered while the bridge finished, so the final
        // revision reaches the listener before the registration is released.
        val finalView = closing.bridge.currentView()
        val registration = synchronized(lock) {
            if (session?.generation == closing.generation) {
                session = null
                publishLocked(finalView, null)
            }
            closing.registration
        }
        try {
            registration?.unsubscribe()
        } finally {
            registration?.destroy()
            closing.bridge.destroy()
        }
        failure?.let { throw it }
    }

    private fun applyView(generation: Long, registrationId: Long, view: ModularSessionView) {
        synchronized(lock) {
            val active = session ?: return
            if (active.generation != generation || active.registrationId != registrationId) {
                // A revision of a replaced session or registration is released
                // with it and must not overwrite the active one.
                return
            }
            if (view.revision <= active.lastRevision) {
                // Revisions only move forward; a delayed initial snapshot cannot
                // replace a fresher revision of the same registration.
                return
            }
            active.lastRevision = view.revision
            publishLocked(view, ModularSessionToken(active.generation))
        }
    }

    /** Publishes one revision and the session token that owns it under the state lock. */
    private fun publishLocked(view: ModularSessionView, token: ModularSessionToken?) {
        // The pair is published before the view-only flow, so a collector of either one never observes a
        // view whose token has not been published yet.
        _publishedSession.value = ModularPublishedSession(view, token)
        _sessionView.value = view
    }

    private inner class SessionListener(private val generation: Long, private val registrationId: Long) :
        ModularSessionListener {
        override fun onView(view: ModularSessionView) {
            applyView(generation, registrationId, view)
        }
    }

    private class ActiveSession(
        val generation: Long,
        val bridge: ModularSessionBridge,
        var lastRevision: ULong,
        val sessionToken: ULong,
        private val stillAuthorized: () -> Boolean,
    ) {
        var registrationId: Long = 0
        var registration: ModularSessionRegistration? = null
        var closing: Boolean = false

        fun requireAuthorization() {
            if (!stillAuthorized()) throw ModularSessionNotOpenException()
        }
    }

    private companion object {
        /**
         * How long a lifecycle operation waits for another one that still owns the lifecycle right, and
         * how long its own native open or close call may run.
         *
         * Matches the core connect budget (5 s) and covers a normal close (2 s core close plus the 1 s
         * mirror drain) without spending the recovery window. A timeout is a typed connect failure; the
         * operation that still owns the right keeps running and the next attempt stays serialized behind
         * it, so no second session can overlap.
         */
        val LIFECYCLE_WAIT: Duration = 5.seconds

        fun sessionWithProfileStore(profileStorePath: String?): ModularSessionBridge {
            val service = ModularSessionService()
            if (profileStorePath != null) service.setProfileStore(profileStorePath)
            return UniFfiModularSessionBridge(service)
        }

        fun appProfileStorePath(context: Context): String =
            LegacyProfilePaths.forAppDataDir(File(context.applicationInfo.dataDir)).destination

        fun localBluetoothName(context: Context): String? = try {
            context.getSystemService(BluetoothManager::class.java)?.adapter?.name?.trim()?.takeIf { it.isNotEmpty() }
        } catch (_: SecurityException) {
            null
        } catch (_: RuntimeException) {
            null
        }

        fun closedView() = ModularSessionView(
            sessionToken = 0uL,
            revision = 0uL,
            generation = 0uL,
            connection = ModularConnection.Closed,
        )
    }
}

/** The service has no open session; the caller must open one before writing. */
class ModularSessionNotOpenException : IllegalStateException("the modular session is not open")

/** A lifecycle operation did not obtain the lifecycle right within the bounded wait. */
class ModularSessionLifecycleTimeoutException :
    IllegalStateException(
        "the modular session lifecycle did not become available",
    )

/** One published session view with the identity of the session that produced it. */
data class ModularPublishedSession(val view: ModularSessionView, val token: ModularSessionToken?)

/**
 * The session a caller observed was replaced before its write reached the bridge.
 *
 * The action was decided for one device; refusing the write keeps it from reaching the next device.
 */
class ModularSessionReplacedException : IllegalStateException("the modular session was replaced")

/**
 * Identifies one open session of a [ModularDeviceService].
 *
 * The generation is assigned when the service opens the session and is never reused, so a token of a
 * replaced session never matches a newer one. It is opaque: callers capture it from the service and pass it
 * back to the session-bound close instead of reading it.
 */
class ModularSessionToken internal constructor(val generation: Long) {
    override fun equals(other: Any?): Boolean = other is ModularSessionToken && other.generation == generation

    override fun hashCode(): Int = generation.hashCode()
}
