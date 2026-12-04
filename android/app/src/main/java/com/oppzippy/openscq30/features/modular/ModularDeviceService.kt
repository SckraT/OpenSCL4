package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularModeCycle
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
import com.oppzippy.openscq30.lib.bindings.ModularSessionListener
import com.oppzippy.openscq30.lib.bindings.ModularSessionService
import com.oppzippy.openscq30.lib.bindings.ModularSessionSubscription
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.withContext

/**
 * Owns the modular session object and its single UniFFI subscription.
 *
 * The service outlives the Compose screen: leaving the screen only stops collecting [sessionView], while
 * the session and its listener stay open. [closeSession] releases both the link and the subscription.
 */
class ModularDeviceService(
    private val dispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val createSession: () -> ModularSessionService = { ModularSessionService() },
) {
    private val lock = Any()

    private val _sessionView = MutableStateFlow(closedView())
    val sessionView: StateFlow<ModularSessionView> = _sessionView.asStateFlow()

    private var session: ModularSessionService? = null
    private var subscription: ModularSessionSubscription? = null

    val isOpen: Boolean
        get() = synchronized(lock) { session != null }

    /**
     * Opens the virtual A3954 session through the bridge and registers its one listener.
     *
     * Repeated calls while the session is open are a no-op, so re-entering the screen does not create a
     * second session.
     */
    suspend fun openSession() = withContext(dispatcher) {
        synchronized(lock) {
            if (session != null) {
                return@withContext
            }
            val created = createSession()
            val opened = try {
                created.open()
                created
            } catch (failure: ModularServiceException) {
                created.destroy()
                throw failure
            }
            val newSubscription = opened.subscribe(SessionListener())
            session = opened
            subscription = newSubscription
            _sessionView.value = opened.currentView()
            return@withContext
        }
    }

    /** Changes the sound mode and restores the confirmed original mode. */
    suspend fun cycleSoundMode(): ModularModeCycle = withContext(dispatcher) {
        val opened = synchronized(lock) {
            session ?: throw ModularSessionNotOpenException()
        }
        opened.cycleSoundMode()
    }

    /**
     * Closes the session and releases the subscription.
     *
     * The typed bridge failure of a session that already failed is propagated after the subscription is
     * released, so the caller can present the cause while the service is still in a clean closed state.
     */
    suspend fun closeSession() = withContext(dispatcher) {
        val (opened, currentSubscription) = synchronized(lock) {
            val current = session to subscription
            session = null
            subscription = null
            current
        }
        if (opened == null) {
            return@withContext
        }
        try {
            opened.closeSession()
        } finally {
            currentSubscription?.unsubscribe()
            currentSubscription?.destroy()
            opened.destroy()
        }
    }

    private inner class SessionListener : ModularSessionListener {
        override fun onView(view: ModularSessionView) {
            _sessionView.value = view
        }
    }

    private companion object {
        fun closedView() = ModularSessionView(
            revision = 0uL,
            generation = 0uL,
            connection = ModularConnection.Closed,
        )
    }
}

/** The service has no open session; the caller must open one before writing. */
class ModularSessionNotOpenException : IllegalStateException("the modular session is not open")
