package io.github.sckrat.openscl4.features.modular

import androidx.lifecycle.SavedStateHandle
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.features.phonelink.FakePhoneLinkMonitor
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkMonitorCore
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkSignals
import io.github.sckrat.openscl4.features.phonelink.canonicalMacAddress
import io.github.sckrat.openscl4.lib.bindings.ModularSoundMode
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import io.github.sckrat.openscl4.test.MainDispatcherRule
import io.mockk.coEvery
import io.mockk.coVerify
import io.mockk.every
import io.mockk.mockk
import io.mockk.verify
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * The demo screen keeps the last confirmed snapshot while the phone link is gone, but an explicit
 * ACL disconnect blocks new writes, masks an in-flight success and asks for one fresh session.
 */
class SessionPhoneLinkTest {
    private val testDispatcher = StandardTestDispatcher()

    @get:Rule
    val mainDispatcherRule = MainDispatcherRule(testDispatcher)

    private val address = "AA:BB:CC:DD:EE:01"
    private val other = "AA:BB:CC:DD:EE:02"
    private val syntheticAddress = "synthetic-phone-target"
    private val token = ModularSessionToken(1L)
    private val state = MutableStateFlow(readyState(sequence = 5L, token = token))
    private val coordinator = mockk<AutoConnectCoordinator>(relaxed = true)
    private val service = mockk<ModularDeviceService>(relaxed = true)

    @Test
    fun aModeWriteCrossingAnAclDisconnectIsUnconfirmedAndBlocksFurtherWrites() = runTest(testDispatcher) {
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns address
        every { service.activeSessionToken } returns token
        val core = linkedCore()
        val monitor = FakePhoneLinkMonitor(core.snapshot.value)
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularWriteResult>()
        coEvery { service.setSoundMode(any(), any()) } coAnswers {
            entered.complete(Unit)
            release.await()
        }
        val viewModel = viewModel(monitor)
        pumpUntil { viewModel.uiState.value.canChangeMode }
        val option = requireNotNull(viewModel.uiState.value.snapshot?.modeOptions?.firstOrNull())

        viewModel.setSoundMode(option)
        pumpUntil { entered.isCompleted }
        core.onAclDisconnected(address)
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkBlocked }
        assertFalse("the lost phone link makes the session read-only", viewModel.uiState.value.isWritable)

        release.complete(ModularWriteResult.Applied(snapshot(ModularSoundMode.NORMAL, 6)))
        pumpUntil { !viewModel.uiState.value.busy }
        assertEquals(
            "a write returning after the loss is never presented as applied",
            SessionWriteOutcome.Failed(SessionCommandFailure.Unconfirmed),
            viewModel.uiState.value.lastWrite,
        )

        viewModel.setSoundMode(option)
        pumpUntil { true }
        coVerify(exactly = 1) { service.setSoundMode(any(), any()) }
    }

    @Test
    fun aWriteRequestedAfterAnUnpublishedAclDisconnectSendsNoNewWrite() = runTest(testDispatcher) {
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns syntheticAddress
        every { service.activeSessionToken } returns token
        val core = syntheticLinkedCore()
        val monitor = FakePhoneLinkMonitor(core.snapshot.value)
        var writes = 0
        coEvery { service.setSoundMode(any(), any()) } coAnswers {
            writes += 1
            ModularWriteResult.Applied(snapshot(ModularSoundMode.NORMAL, 6))
        }
        val viewModel = viewModel(monitor)
        pumpUntil { viewModel.uiState.value.canChangeMode }
        val option = requireNotNull(viewModel.uiState.value.snapshot?.modeOptions?.firstOrNull())

        // The monitor publishes the physical fact; the ViewModel collector has not published the flag.
        core.onAclDisconnected(syntheticAddress)
        monitor.signals.value = core.snapshot.value
        assertFalse(
            "the published ViewModel state still carries the old phone-link flag",
            viewModel.uiState.value.phoneLinkBlocked,
        )
        viewModel.setSoundMode(option)
        pumpUntil { viewModel.uiState.value.phoneLinkBlocked }
        assertEquals("the live gate refuses the new write before any frame", 0, writes)
        coVerify(exactly = 0) { service.setSoundMode(any(), any()) }
    }

    @Test
    fun aHeldWriteReturningAppliedAfterAnUnpublishedAclDisconnectIsUnconfirmed() = runTest(testDispatcher) {
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns syntheticAddress
        every { service.activeSessionToken } returns token
        val core = syntheticLinkedCore()
        val monitor = FakePhoneLinkMonitor(core.snapshot.value)
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularWriteResult>()
        coEvery { service.setSoundMode(any(), any()) } coAnswers {
            entered.complete(Unit)
            val result = release.await()
            // The monitor publishes the physical fact before this result is stored, while the
            // ViewModel collector has not published the phone-link flag yet.
            core.onAclDisconnected(syntheticAddress)
            monitor.signals.value = core.snapshot.value
            result
        }
        val viewModel = viewModel(monitor)
        pumpUntil { viewModel.uiState.value.canChangeMode }
        val option = requireNotNull(viewModel.uiState.value.snapshot?.modeOptions?.firstOrNull())

        viewModel.setSoundMode(option)
        pumpUntil { entered.isCompleted }
        assertFalse(viewModel.uiState.value.phoneLinkBlocked)
        release.complete(ModularWriteResult.Applied(snapshot(ModularSoundMode.NORMAL, 6)))
        pumpUntil { !viewModel.uiState.value.busy }
        assertEquals(
            "a held write returning Applied after the monitor saw the break is not presented as applied",
            SessionWriteOutcome.Failed(SessionCommandFailure.Unconfirmed),
            viewModel.uiState.value.lastWrite,
        )
    }

    @Test
    fun lastAudioProfileLossRefusesWritesWithLiveAclAndInvalidatesAnInflightSuccess() = runTest(testDispatcher) {
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns address
        every { service.activeSessionToken } returns token
        val canonical = canonicalMacAddress(address)
        val linked = PhoneLinkSignals(
            BluetoothAccess.Ready,
            profileAddresses = setOf(canonical),
            aclAddresses = setOf(canonical),
        )
        val monitor = FakePhoneLinkMonitor(linked)
        val entered = CompletableDeferred<Unit>()
        val finish = CompletableDeferred<ModularWriteResult>()
        coEvery { service.setSoundMode(any(), any()) } coAnswers {
            entered.complete(Unit)
            finish.await()
        }
        val viewModel = viewModel(monitor)
        pumpUntil { viewModel.uiState.value.canChangeMode }
        val option = requireNotNull(viewModel.uiState.value.snapshot?.modeOptions?.firstOrNull())
        viewModel.setSoundMode(option)
        pumpUntil { entered.isCompleted }

        // The socket and coordinator still report Ready. Only the monitor has observed the loss.
        monitor.signals.value = linked.copy(
            profileAddresses = emptySet(),
            audioDisconnectedAddresses = setOf(canonical),
            audioLossEpochs = mapOf(canonical to 1L),
        )
        assertTrue(state.value.view.connection is SessionConnection.Ready)
        assertFalse(viewModel.uiState.value.phoneLinkBlocked)
        finish.complete(ModularWriteResult.Applied(snapshot(ModularSoundMode.NORMAL, 6)))
        pumpUntil { !viewModel.uiState.value.busy }

        assertEquals(
            SessionWriteOutcome.Failed(SessionCommandFailure.Unconfirmed),
            viewModel.uiState.value.lastWrite,
        )
        viewModel.setSoundMode(option)
        pumpUntil { viewModel.uiState.value.phoneLinkBlocked }
        coVerify(exactly = 1) { service.setSoundMode(any(), any()) }
    }

    @Test
    fun repeatedBreakEventsRequestOneReopenAndAFreshReadyClearsTheBlock() = runTest(testDispatcher) {
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns address
        val core = linkedCore()
        val monitor = FakePhoneLinkMonitor(core.snapshot.value)
        val viewModel = viewModel(monitor)
        pumpUntil { viewModel.uiState.value.sequence == 5L && !viewModel.uiState.value.phoneLinkBlocked }

        core.onAclDisconnected(address)
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkBlocked }

        // Repeated break events and separate devices stay on the same blocked state.
        core.onAclConnected(other)
        core.onAclDisconnected(other)
        core.onAclDisconnected(address)
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkBlocked }
        verify(exactly = 0) { coordinator.requestSessionReopen(any(), true) }

        // The link returns: the old Ready needs one fresh session.
        core.onAclConnected(address)
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkSyncing }
        verify(exactly = 1) { coordinator.requestSessionReopen(any(), true) }

        // Further observations of the returned link do not start another reconnect.
        core.onProfileDevices(profile = 1, addresses = setOf(address))
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkSyncing }
        testDispatcher.scheduler.advanceUntilIdle()
        verify(exactly = 1) { coordinator.requestSessionReopen(any(), true) }

        // A new Ready session clears the gate.
        state.value = readyState(sequence = 6L, token = ModularSessionToken(2L))
        pumpUntil { !viewModel.uiState.value.phoneLinkBlocked && !viewModel.uiState.value.phoneLinkSyncing }
        verify(exactly = 1) { coordinator.requestSessionReopen(any(), true) }
        assertTrue(viewModel.uiState.value.isWritable)
    }

    @Test
    fun anUnknownScanAfterADisconnectKeepsTheGateBlockedWithoutReopening() = runTest(testDispatcher) {
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns address
        val core = linkedCore()
        val monitor = FakePhoneLinkMonitor(core.snapshot.value)
        val viewModel = viewModel(monitor)
        pumpUntil { viewModel.uiState.value.sequence == 5L && !viewModel.uiState.value.phoneLinkBlocked }

        core.onAclDisconnected(address)
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkBlocked }

        // The adapter cannot report its profiles right now: the confirmed disconnect stays blocked,
        // and no reopen is requested while the link cannot be observed.
        core.applyScan(BluetoothAccess.Unknown, emptySet())
        monitor.signals.value = core.snapshot.value
        testDispatcher.scheduler.advanceUntilIdle()
        assertTrue(
            "the confirmed disconnect survives the unobservable scan",
            viewModel.uiState.value.phoneLinkBlocked,
        )
        assertFalse(
            "no fresh sync is requested without a positive observation",
            viewModel.uiState.value.phoneLinkSyncing,
        )
        verify(exactly = 0) { coordinator.requestSessionReopen(any(), true) }

        // A later positive scan of the link requests exactly one fresh synchronization.
        core.applyScan(BluetoothAccess.Ready, setOf(address))
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkSyncing }
        verify(exactly = 1) { coordinator.requestSessionReopen(any(), true) }
    }

    @Test
    fun aFreshCoordinatorStateClearsTheLiveGateBeforeItsCollectorPublishesIt() = runTest(testDispatcher) {
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns address
        every { service.activeSessionToken } returns token
        val core = linkedCore()
        val monitor = FakePhoneLinkMonitor(core.snapshot.value)
        var writes = 0
        coEvery { service.setSoundMode(any(), any()) } coAnswers {
            writes += 1
            ModularWriteResult.Applied(snapshot(ModularSoundMode.NORMAL, 6))
        }
        val viewModel = viewModel(monitor)
        pumpUntil { viewModel.uiState.value.sequence == 5L && !viewModel.uiState.value.phoneLinkBlocked }
        val option = requireNotNull(viewModel.uiState.value.snapshot?.modeOptions?.firstOrNull())

        core.onAclDisconnected(address)
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkBlocked }
        core.onAclConnected(address)
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkSyncing }

        // The coordinator publishes a fresh Ready, but the screen's collector has not published it yet.
        state.value = readyState(sequence = 6L, token = ModularSessionToken(2L))
        assertEquals(5L, viewModel.uiState.value.sequence)
        assertTrue(viewModel.uiState.value.phoneLinkBlocked)

        viewModel.setSoundMode(option)
        pumpUntil { writes == 1 }
        assertEquals("the live gate admits the write to the new Ready session", 1, writes)
    }

    @Test
    fun aRepublishedSnapshotAndALocalRevisionBothRetryReopenAndKeepWritesBlocked() = runTest(testDispatcher) {
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns address
        val core = linkedCore()
        val monitor = FakePhoneLinkMonitor(core.snapshot.value)
        val viewModel = viewModel(monitor)
        pumpUntil { viewModel.uiState.value.sequence == 5L && !viewModel.uiState.value.phoneLinkBlocked }

        core.onAclDisconnected(address)
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkBlocked }

        core.onAclConnected(address)
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkSyncing }
        verify(exactly = 1) { coordinator.requestSessionReopen(expectedRevision = 5L, fromPhoneLinkReturn = true) }

        // A duplicate manual open republishes the same confirmed snapshot under a new sequence.
        state.value = readyState(sequence = 6L, token = token)
        pumpUntil { viewModel.uiState.value.sequence == 6L }
        assertTrue("the republished snapshot stays blocked", viewModel.uiState.value.phoneLinkBlocked)
        assertTrue("the republished snapshot still needs a fresh sync", viewModel.uiState.value.phoneLinkSyncing)
        verify(exactly = 1) { coordinator.requestSessionReopen(expectedRevision = 6L, fromPhoneLinkReturn = true) }

        // A delayed profile observation and a local-only publication keep the same session token.
        core.onProfileDevices(profile = 1, addresses = setOf(address))
        monitor.signals.value = core.snapshot.value
        state.value = state.value.copy(sequence = 7L, view = state.value.view.copy(revision = 2L))
        pumpUntil { viewModel.uiState.value.sequence == 7L }
        assertTrue("the local revision leaves the phone-link gate blocked", viewModel.uiState.value.phoneLinkBlocked)
        assertFalse("the local revision leaves writes disabled", viewModel.uiState.value.isWritable)
        verify(exactly = 1) { coordinator.requestSessionReopen(expectedRevision = 7L, fromPhoneLinkReturn = true) }

        // A fresh confirmed snapshot of another session clears the block without another request.
        state.value = readyState(sequence = 8L, token = ModularSessionToken(2L))
        pumpUntil { !viewModel.uiState.value.phoneLinkBlocked && !viewModel.uiState.value.phoneLinkSyncing }
        verify(exactly = 3) { coordinator.requestSessionReopen(any(), true) }
        assertTrue(viewModel.uiState.value.isWritable)
    }

    @Test
    fun aLinkReturningAfterTheRecoveryWindowStartsOneFreshAttempt() = runTest(testDispatcher) {
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns address
        val core = linkedCore()
        val monitor = FakePhoneLinkMonitor(core.snapshot.value)
        val viewModel = viewModel(monitor)
        pumpUntil { viewModel.uiState.value.sequence == 5L }

        core.applyScan(BluetoothAccess.Off, emptySet())
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkBlocked }
        val failure = SessionFailure.Timeout(SessionIoStage.CONNECT)
        val failed = SessionConnection.Failed(failure, viewModel.uiState.value.snapshot)
        state.value = state.value.copy(sequence = 6L, view = state.value.view.copy(revision = 2L, connection = failed))
        pumpUntil { viewModel.uiState.value.sequence == 6L }
        verify(exactly = 0) { coordinator.requestSessionReopen(any(), true) }

        core.applyScan(BluetoothAccess.Ready, setOf(address))
        core.onAclConnected(address)
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkSyncing }
        verify(exactly = 1) { coordinator.requestSessionReopen(expectedRevision = 6L, fromPhoneLinkReturn = true) }
        assertFalse(viewModel.uiState.value.isWritable)

        state.value = state.value.copy(sequence = 7L, view = state.value.view.copy(revision = 3L))
        pumpUntil { viewModel.uiState.value.sequence == 7L }
        verify(exactly = 1) { coordinator.requestSessionReopen(any(), true) }
        assertTrue(viewModel.uiState.value.canRetry)
    }

    @Test
    fun aLinkReturningDuringRecoveryLeavesThatWindowAndItsFailureInPlace() = runTest(testDispatcher) {
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns address
        val core = linkedCore()
        val monitor = FakePhoneLinkMonitor(core.snapshot.value)
        val viewModel = viewModel(monitor)
        pumpUntil { viewModel.uiState.value.sequence == 5L }
        val confirmed = requireNotNull(viewModel.uiState.value.snapshot)

        core.applyScan(BluetoothAccess.Off, emptySet())
        monitor.signals.value = core.snapshot.value
        val failure = SessionFailure.Timeout(SessionIoStage.CONNECT)
        val recovering = SessionConnection.Reconnecting(confirmed, failure)
        state.value = state.value.copy(
            sequence = 6L,
            view = state.value.view.copy(revision = 2L, connection = recovering),
        )
        pumpUntil { viewModel.uiState.value.sequence == 6L && viewModel.uiState.value.phoneLinkBlocked }

        core.applyScan(BluetoothAccess.Ready, setOf(address))
        core.onAclConnected(address)
        monitor.signals.value = core.snapshot.value
        pumpUntil { viewModel.uiState.value.phoneLinkSyncing }
        verify(exactly = 0) { coordinator.requestSessionReopen(any(), true) }

        val failed = SessionConnection.Failed(failure, confirmed)
        state.value = state.value.copy(sequence = 7L, view = state.value.view.copy(revision = 3L, connection = failed))
        pumpUntil { viewModel.uiState.value.sequence == 7L && viewModel.uiState.value.canRetry }
        verify(exactly = 0) { coordinator.requestSessionReopen(any(), true) }
        assertFalse(viewModel.uiState.value.isWritable)
    }

    private fun viewModel(monitor: FakePhoneLinkMonitor): DemoSessionViewModel = DemoSessionViewModel(
        service,
        coordinator,
        FakeStoredQuickPresetLibrary(),
        monitor,
        SavedStateHandle(),
    )

    private fun readyState(sequence: Long, token: ModularSessionToken) = DeviceSessionState(
        sequence = sequence,
        view = readyView(revision = 1uL, generation = 1uL).toSessionView(),
        sessionToken = token,
    )

    private fun linkedCore(): PhoneLinkMonitorCore = PhoneLinkMonitorCore().also { core ->
        core.applyScan(BluetoothAccess.Ready, setOf(address))
        core.onAclConnected(address)
    }

    private fun syntheticLinkedCore(): PhoneLinkMonitorCore = PhoneLinkMonitorCore().also { core ->
        core.applyScan(BluetoothAccess.Ready, setOf(syntheticAddress))
        core.onAclConnected(syntheticAddress)
    }

    /** Runs the queued view-model work to idle and asserts the expected state is reached. */
    private fun pumpUntil(predicate: () -> Boolean) {
        testDispatcher.scheduler.advanceUntilIdle()
        assertTrue("the expected view-model state was not reached", predicate())
    }
}
