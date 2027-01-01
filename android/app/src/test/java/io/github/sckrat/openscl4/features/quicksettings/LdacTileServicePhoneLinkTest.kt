package io.github.sckrat.openscl4.features.quicksettings

import android.app.Application
import android.content.Context
import android.os.Looper
import android.service.quicksettings.Tile
import androidx.test.core.app.ApplicationProvider
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.modular.DeviceActionHandler
import io.github.sckrat.openscl4.features.modular.DeviceSessionState
import io.github.sckrat.openscl4.features.modular.DeviceSurface
import io.github.sckrat.openscl4.features.modular.DeviceSurfacePresenter
import io.github.sckrat.openscl4.features.modular.DeviceSurfaceRevision
import io.github.sckrat.openscl4.features.modular.DeviceSurfaceSink
import io.github.sckrat.openscl4.features.modular.DeviceTile
import io.github.sckrat.openscl4.features.modular.ModularDeviceService
import io.github.sckrat.openscl4.features.modular.ModularSessionToken
import io.github.sckrat.openscl4.features.modular.readyView
import io.github.sckrat.openscl4.features.modular.snapshot
import io.github.sckrat.openscl4.features.modular.toSessionView
import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.features.phonelink.FakePhoneLinkMonitor
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkMonitorCore
import io.github.sckrat.openscl4.lib.bindings.ModularSoundMode
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import io.mockk.coEvery
import io.mockk.coVerify
import io.mockk.every
import io.mockk.mockk
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowToast

/**
 * The LDAC tile asks the same live phone-link gate as the screen and the other system surfaces.
 *
 * A physical disconnect that the monitor already published, but the presenter has not yet republished
 * to the tile, must still refuse a click; a result of a write that crossed the loss is not presented as
 * applied. A returned link that still waits for a fresh confirmed state is reported as syncing, and a
 * gate read beyond the action budget keeps the neutral refusal wording instead of claiming a lost link.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], application = Application::class)
class LdacTileServicePhoneLinkTest {
    private val address = "synthetic-phone-target"
    private val token = ModularSessionToken(1L)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
    private val coordinator = mockk<AutoConnectCoordinator>(relaxed = true)
    private lateinit var modularService: ModularDeviceService
    private lateinit var core: PhoneLinkMonitorCore
    private lateinit var monitor: FakePhoneLinkMonitor
    private lateinit var presenter: DeviceSurfacePresenter
    private lateinit var service: LdacTileService
    private var suspendPresent: (suspend () -> Unit)? = null

    @Before
    fun setUp() {
        core = PhoneLinkMonitorCore().apply {
            applyScan(BluetoothAccess.Ready, setOf(address))
            onAclConnected(address)
        }
        monitor = FakePhoneLinkMonitor(core.snapshot.value)
        val state = MutableStateFlow(
            DeviceSessionState(
                sequence = 5L,
                view = readyView(revision = 1uL, generation = 1uL).toSessionView(),
                sessionToken = token,
            ),
        )
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns address
        modularService = mockk(relaxed = true)
        val sink = object : DeviceSurfaceSink {
            override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean {
                suspendPresent?.invoke()
                DeviceTile.update(surface, revision.sessionToken)
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        presenter = DeviceSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = scope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
            phoneLinkMonitor = monitor,
        )
        runBlocking { presenter.present(state.value) }
        assertEquals(true, DeviceTile.state.value?.writable)

        service = Robolectric.buildService(LdacTileService::class.java).get()
        attachContext(service, ApplicationProvider.getApplicationContext())
        service.modularService = modularService
        service.presenter = presenter
        // Exercise the same rendering path as the real tile host, not just the global latest state.
        service.update(DeviceTile.state.value, mockk<Tile>(relaxed = true))
    }

    @After
    fun tearDown() {
        DeviceTile.update(DeviceSurface.Inactive, null)
        scope.cancel()
    }

    @Test
    fun aRestoredTileCannotToggleBeforeItsCurrentProcessRender() {
        val restored = Robolectric.buildService(LdacTileService::class.java).get()
        attachContext(restored, ApplicationProvider.getApplicationContext())
        restored.modularService = modularService
        restored.presenter = presenter
        restored.onClick()
        shadowOf(Looper.getMainLooper()).idle()
        coVerify(exactly = 0) { modularService.writeSetting(any(), any(), any(), any()) }

        val tile = mockk<Tile>(relaxed = true)
        restored.update(DeviceTile.state.value, tile)
        coEvery { modularService.writeSetting(any(), any(), any(), any()) } returns
            ModularWriteResult.Applied(snapshot(ModularSoundMode.NORMAL, 6))
        restored.onClick()
        shadowOf(Looper.getMainLooper()).idle()
        coVerify(exactly = 1) { modularService.writeSetting(any(), any(), 1L, token) }
        restored.onTileRemoved()
        restored.onClick()
        shadowOf(Looper.getMainLooper()).idle()
        coVerify(exactly = 1) { modularService.writeSetting(any(), any(), any(), any()) }
    }

    @Test
    fun aClickAfterAnUnpublishedAclDisconnectSendsNoWrite() {
        core.onAclDisconnected(address)
        monitor.signals.value = core.snapshot.value
        assertEquals(
            "the tile still shows the previously published surface",
            true,
            DeviceTile.state.value?.writable,
        )

        service.onClick()
        shadowOf(Looper.getMainLooper()).idle()

        assertEquals(
            "a stale tile click is refused with the lost phone-link reason instead of being consumed silently",
            ApplicationProvider.getApplicationContext<Application>().getString(
                R.string.modular_phone_link_not_linked,
            ),
            awaitToast(),
        )
        coVerify(exactly = 0) { modularService.writeSetting(any(), any(), any(), any()) }
    }

    @Test
    fun aWriteReturningAppliedAfterAnUnpublishedAclDisconnectIsRejected() {
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularWriteResult>()
        coEvery { modularService.writeSetting(any(), any(), any(), any()) } coAnswers {
            entered.complete(Unit)
            release.await()
        }

        service.onClick()
        shadowOf(Looper.getMainLooper()).idle()
        assertTrue("the tile write started while the link was still linked", entered.isCompleted)

        core.onAclDisconnected(address)
        monitor.signals.value = core.snapshot.value
        release.complete(ModularWriteResult.Applied(snapshot(ModularSoundMode.NORMAL, 6)))

        assertEquals(
            ApplicationProvider.getApplicationContext<Application>().getString(
                R.string.device_action_tile_rejected,
            ),
            awaitToast(),
        )
        coVerify(exactly = 1) { modularService.writeSetting(any(), any(), any(), any()) }
    }

    @Test
    fun aClickAfterTheLinkReturnedWaitsForAFreshSyncAndReportsSyncing() {
        core.onAclDisconnected(address)
        monitor.signals.value = core.snapshot.value
        assertTrue(
            "the gate records the lost link before it returns",
            runBlocking { presenter.isControlBlocked() },
        )
        core.onAclConnected(address)
        monitor.signals.value = core.snapshot.value
        assertEquals(
            "the tile still shows the previously published writable surface",
            true,
            DeviceTile.state.value?.writable,
        )

        service.onClick()
        shadowOf(Looper.getMainLooper()).idle()

        assertEquals(
            "a returned link waiting for a fresh confirmed state is reported as syncing, not as still lost",
            ApplicationProvider.getApplicationContext<Application>().getString(
                R.string.modular_phone_link_syncing,
            ),
            awaitToast(),
        )
        coVerify(exactly = 0) { modularService.writeSetting(any(), any(), any(), any()) }
    }

    @Test
    fun aGateReadBeyondTheActionBudgetIsRefusedWithTheNeutralWording() {
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<Unit>()
        suspendPresent = {
            entered.complete(Unit)
            release.await()
        }
        val nextState = DeviceSessionState(
            sequence = 6L,
            view = readyView(revision = 2uL, generation = 1uL).toSessionView(),
            sessionToken = token,
        )
        scope.launch { presenter.present(nextState) }
        assertTrue("the publication holds the presenter lock while the sink waits", entered.isCompleted)
        assertEquals(
            "the tile still shows the previously published writable surface",
            true,
            DeviceTile.state.value?.writable,
        )

        service.onClick()
        shadowOf(Looper.getMainLooper()).idleFor(
            DeviceActionHandler.ACTION_BUDGET_MILLIS + 1L,
            TimeUnit.MILLISECONDS,
        )

        assertEquals(
            "a gate read that exceeds the action budget is refused without claiming the link is lost",
            ApplicationProvider.getApplicationContext<Application>().getString(
                R.string.session_operation_error,
            ),
            awaitToast(),
        )
        coVerify(exactly = 0) { modularService.writeSetting(any(), any(), any(), any()) }
        suspendPresent = null
        release.complete(Unit)
    }

    @Test
    fun aGateReadBeyondTheActionBudgetCountsAsBlockedAndAFastReadKeepsTheResult() = runTest {
        assertTrue(
            "a gate read that does not finish in the action budget cannot admit a write",
            phoneLinkGateBlockedWithinBudget(budgetMillis = 20L) {
                delay(10_000)
                false
            },
        )
        assertFalse(
            "a gate read within budget keeps its answer",
            phoneLinkGateBlockedWithinBudget(budgetMillis = 1_000L) { false },
        )
        assertTrue(phoneLinkGateBlockedWithinBudget(budgetMillis = 1_000L) { true })
    }

    private fun awaitToast(): String? {
        repeat(10) {
            shadowOf(Looper.getMainLooper()).idle()
            ShadowToast.getTextOfLatestToast()?.let { return it }
        }
        return ShadowToast.getTextOfLatestToast()
    }

    private fun attachContext(service: LdacTileService, context: Context) {
        var type: Class<*>? = service.javaClass
        while (type != null) {
            val field = type.declaredFields.firstOrNull { it.name == "mBase" }
            if (field != null) {
                field.isAccessible = true
                field.set(service, context)
                return
            }
            type = type.superclass
        }
        error("LdacTileService has no base context field")
    }
}
