package com.oppzippy.openscq30.features.modular

import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.phonelink.FakePhoneLinkMonitor
import com.oppzippy.openscq30.test.MainDispatcherRule
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * Screen-level regressions: clearing the view model (leaving the screen) during a mode cycle must not
 * cancel the accepted cycle, and the next screen shares the single service session.
 */
class SessionLifecycleTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    @After
    fun cancelCoordinator() {
        scope.cancel()
    }

    @Test
    fun leavingTheScreenDuringAModeCycleLetsTheAcceptedCycleFinish() = runBlocking {
        val bridge = FakeModularSessionBridge()
        val service = ModularDeviceService(Dispatchers.IO) { bridge }
        val coordinator = coordinator(service)
        val firstStore = ViewModelStore()
        val first = viewModel(firstStore, service, coordinator)
        try {
            awaitSubscription(bridge)
            bridge.emitReady()
            awaitState(first) { state -> state.canChangeMode }

            bridge.armCycleGate()
            first.changeModeAndRestore()
            assertTrue(bridge.awaitCycleEntered())

            // The screen leaves during the accepted cycle: the view model scope
            // is cancelled, the service keeps running the cycle.
            firstStore.clear()

            val secondStore = ViewModelStore()
            val second = viewModel(secondStore, service, coordinator)
            // The re-entered screen joins the session the coordinator already owns.
            awaitState(second) { state -> state.canChangeMode }

            // A cycle from the re-entered screen cannot overlap the accepted one.
            second.changeModeAndRestore()
            assertEquals(1, bridge.cycleCount)

            bridge.releaseCycles(2)
            val restored = awaitState(second) { state -> state.cycle != null }
            val cycle = requireNotNull(restored.cycle)

            assertEquals(2, bridge.finishedCycles)
            assertEquals("the accepted cycle finished after the screen left", 1, bridge.maxConcurrentCycles)
            assertEquals(1, bridge.openCount)
            assertEquals(1, bridge.subscribeCount)
            val restoredMode = (cycle.restored as SessionWriteOutcome.Applied).snapshot.mode
            assertEquals(SessionMode.NOISE_CANCELING, restoredMode)
            val visible = restored.view.connection as SessionConnection.Ready
            assertEquals(SessionMode.NOISE_CANCELING, visible.snapshot.mode)
            secondStore.clear()
        } finally {
            firstStore.clear()
            coordinator.disconnectSession()
            service.closeSession()
        }
    }

    private fun coordinator(service: ModularDeviceService) = AutoConnectCoordinator(
        session = service,
        isAutoConnectEnabled = { true },
        scope = scope,
    )

    private fun viewModel(
        store: ViewModelStore,
        service: ModularDeviceService,
        coordinator: AutoConnectCoordinator,
    ): DemoSessionViewModel {
        val factory = object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T = DemoSessionViewModel(
                service,
                coordinator,
                FakeStoredQuickPresetLibrary(),
                FakePhoneLinkMonitor(),
                SavedStateHandle(),
            ) as T
        }
        return ViewModelProvider(store, factory).get(DemoSessionViewModel::class.java)
    }

    private suspend fun awaitSubscription(bridge: FakeModularSessionBridge) = withTimeout(30.seconds) {
        while (bridge.subscribeCount == 0) {
            delay(1)
        }
    }

    private suspend fun awaitState(
        viewModel: DemoSessionViewModel,
        predicate: (DemoSessionUiState) -> Boolean,
    ): DemoSessionUiState = withTimeout(30.seconds) {
        viewModel.uiState.first(predicate)
    }
}
