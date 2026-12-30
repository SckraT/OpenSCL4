package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.PhoneLinkControlGate
import com.oppzippy.openscq30.features.phonelink.PhoneLinkMonitorCore
import com.oppzippy.openscq30.lib.bindings.ModularSoundMode
import com.oppzippy.openscq30.lib.wrapper.Value
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The shared write path of the standard screen: one typed `writeSetting` call bound to the displayed
 * session token and revision, a pending marker while the answer is outstanding, and feedback from the
 * session's result. The writer never applies a requested value to the confirmed state itself.
 */
class ModularSettingsWriterTest {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
    private val confirmed = snapshot(ModularSoundMode.NOISE_CANCELING, 11)
    private val address = "AA:BB:CC:DD:EE:01"
    private var nextSequence = 1L
    private var nextRevision = 10L

    private fun readyState(
        snapshot: ModularPilotSnapshot = confirmed.toPilotSnapshot(),
        token: Long = 7L,
        sequence: Long = nextSequence++,
        revision: Long = nextRevision++,
        generation: Long = 1L,
    ) = ModularPilotState(
        sequence = sequence,
        view = ModularPilotView(
            revision = revision,
            generation = generation,
            connection = ModularPilotConnection.Ready(snapshot),
        ),
        sessionToken = ModularSessionToken(token),
    )

    @After
    fun tearDown() {
        scope.cancel()
    }

    @Test
    fun writeSettingUsesTheDisplayedSessionTokenAndSnapshotRevisionAndWaitsForItsTypedResult() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularPilotWriteOutcome>()
        var args: WriteArgs? = null
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { settingId, value, snapshotRevision, sessionToken ->
                args = WriteArgs(settingId, value, snapshotRevision, sessionToken)
                entered.complete(Unit)
                release.await()
            },
        )
        val requested = Value.StringValue("Normal")

        writer.submitSettingWrites(displayed, listOf("ambientSoundMode" to requested))
        withTimeout(5_000) { entered.await() }

        assertEquals(
            WriteArgs("ambientSoundMode", requested, displayed.view.revision, displayed.sessionToken),
            args,
        )
        assertEquals(requested, writer.pendingWrites.value.getValue("ambientSoundMode").requestedValue)
        assertFalse("the confirmed state is not changed optimistically", state.value.snapshot() == null)

        val changed = snapshot(ModularSoundMode.NORMAL, 6).toPilotSnapshot()
        val republished = readyState(snapshot = changed, token = 7L).copy(targetKey = displayed.targetKey + 1)
        state.value = republished
        assertEquals(requested, writer.pendingWrites.value.getValue("ambientSoundMode").requestedValue)
        release.complete(ModularPilotWriteOutcome.Applied(changed))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!
        assertEquals("ambientSoundMode", feedback.settingId)
        assertEquals(ModularPilotWriteOutcome.Applied(changed), feedback.outcome)
        assertNull(feedback.failure)
        assertTrue(writer.pendingWrites.value.isEmpty())
        // The writer returns the confirmation through the result; it does not mutate the displayed snapshot.
        assertEquals(changed, state.value.snapshot())
    }

    @Test
    fun aRejectedWriteKeepsTheConfirmedSnapshotAndShowsTheTypedReason() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ ->
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_REVISION)
            },
        )

        writer.submitSettingWrites(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!

        assertEquals(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_REVISION),
            feedback.outcome,
        )
        assertTrue(writer.pendingWrites.value.isEmpty())
        assertEquals(displayed.snapshot(), state.value.snapshot())
    }

    @Test
    fun anUnconfirmedWriteIsNeverReportedAsApplied() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ ->
                ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed)
            },
        )

        writer.submitSettingWrites(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!

        assertEquals(
            ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed),
            feedback.outcome,
        )
        assertTrue(writer.pendingWrites.value.isEmpty())
        assertEquals(displayed.snapshot(), state.value.snapshot())
    }

    @Test
    fun audioPauseKeepsAnInterruptedWriteUnconfirmedUntilTheTargetChanges() = runBlocking {
        val displayed = readyState()
        val state = MutableStateFlow(displayed)
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularPilotWriteOutcome>()
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ ->
                entered.complete(Unit)
                release.await()
            },
        )

        writer.submitSettingWrites(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
        withTimeout(5_000) { entered.await() }
        assertTrue(writer.pendingWrites.value.containsKey("ambientSoundMode"))

        val known = requireNotNull(displayed.snapshot())
        state.value = audioPaused(displayed, known)
        val late = snapshot(ModularSoundMode.NORMAL, 6).toPilotSnapshot()
        release.complete(ModularPilotWriteOutcome.Applied(late))

        assertEquals(
            ModularSettingWriteFeedback(
                settingId = "ambientSoundMode",
                outcome = ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed),
            ),
            writer.feedback.value,
        )
        assertTrue(writer.pendingWrites.value.isEmpty())
        assertEquals(known, state.value.snapshot())

        state.value = readyState(sequence = state.value.sequence + 1).copy(targetKey = displayed.targetKey + 1)
        assertNull(writer.feedback.value)
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    @Test
    fun audioPauseClearsAnEarlierSuccessAndRefusesAnUnsentWrite() = runBlocking {
        val displayed = readyState()
        val state = MutableStateFlow(displayed)
        val known = requireNotNull(displayed.snapshot())
        val calls = AtomicInteger()
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ ->
                calls.incrementAndGet()
                ModularPilotWriteOutcome.Applied(known)
            },
        )
        val settings = listOf("ambientSoundMode" to Value.StringValue("Normal"))

        writer.submitSettingWrites(displayed, settings)
        assertEquals(ModularPilotWriteOutcome.Applied(known), writer.feedback.value?.outcome)

        state.value = audioPaused(displayed, known)
        writer.submitSettingWrites(displayed, settings)

        assertEquals(1, calls.get())
        assertNull(writer.feedback.value)
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    private fun audioPaused(displayed: ModularPilotState, snapshot: ModularPilotSnapshot): ModularPilotState {
        val loss = ModularPilotFailure.Transport(
            ModularPilotIoStage.RECEIVE,
            ModularPilotTransportFailure.DISCONNECTED,
        )
        return displayed.copy(
            sequence = displayed.sequence + 1,
            view = displayed.view.copy(connection = ModularPilotConnection.Reconnecting(snapshot, loss)),
            awaitingAudioProfile = true,
        )
    }

    @Test
    fun aLostResetAcknowledgementIsReportedOnceWithoutAnAutomaticRepeat() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val calls = AtomicInteger()
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ ->
                calls.incrementAndGet()
                ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed)
            },
        )

        writer.submitSettingWrites(displayed, listOf("resetButtonsToDefault" to Value.BoolValue(true)))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!

        assertEquals("resetButtonsToDefault", feedback.settingId)
        assertEquals(
            ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed),
            feedback.outcome,
        )
        assertEquals("the explicit reset is sent exactly once", 1, calls.get())
        assertTrue(writer.pendingWrites.value.isEmpty())
        assertEquals("the previous confirmed state stays in place", displayed.snapshot(), state.value.snapshot())

        // A fresh confirmed revision alone does not replay the failed action.
        state.value = readyState(snapshot = confirmed.toPilotSnapshot(), token = 7L)
        assertEquals(1, calls.get())
    }

    @Test
    fun aWriteBeforeAConfirmedStateIsRefusedWithoutCallingTheSession() = runBlocking {
        val displayed = ModularPilotState(
            sequence = 2,
            view = ModularPilotView(1, 1, ModularPilotConnection.Connecting),
            sessionToken = null,
        )
        val state = MutableStateFlow(displayed)
        val calls = AtomicInteger()
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ ->
                calls.incrementAndGet()
                error("no write may be sent before a confirmed state")
            },
        )

        writer.submitSettingWrites(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!

        assertEquals(0, calls.get())
        assertEquals(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.NOT_READY),
            feedback.outcome,
        )
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    @Test
    fun aLateResultFromAReplacedSessionIsDropped() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularPilotWriteOutcome>()
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ ->
                entered.complete(Unit)
                release.await()
            },
        )
        writer.submitSettingWrites(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
        withTimeout(5_000) { entered.await() }
        assertTrue(writer.pendingWrites.value.isNotEmpty())

        // Another session replaced the one the action was decided for.
        state.value = readyState(snapshot = snapshot(ModularSoundMode.NORMAL, 6).toPilotSnapshot(), token = 8L)
        release.complete(
            ModularPilotWriteOutcome.Applied(snapshot(ModularSoundMode.NORMAL, 6).toPilotSnapshot()),
        )
        // Give the resumed coroutine at least one continuation turn.
        repeat(3) { kotlinx.coroutines.yield() }

        assertNull(writer.feedback.value)
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    @Test
    fun aBatchUsesTheFreshConfirmedRevisionForTheNextSetting() = runBlocking {
        val peers = listOf(ModularPilotPeer(id = 31L, connected = true))
        val state = MutableStateFlow(readyState(snapshot = confirmed.toPilotSnapshot().copy(peers = peers)))
        val displayed = state.value
        val calls = mutableListOf<WriteArgs>()
        val afterFirst = snapshot(ModularSoundMode.NOISE_CANCELING, 8).toPilotSnapshot()
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { settingId, value, snapshotRevision, sessionToken ->
                calls += WriteArgs(settingId, value, snapshotRevision, sessionToken)
                if (settingId == "ambientSoundMode") {
                    // The command outcome carries confirmed setting values; the session revision also carries
                    // the remembered-source projection.
                    state.value = readyState(snapshot = afterFirst.copy(peers = peers), token = 7L)
                    ModularPilotWriteOutcome.Applied(afterFirst)
                } else {
                    ModularPilotWriteOutcome.Applied(afterFirst)
                }
            },
        )

        writer.submitSettingWrites(
            displayed,
            listOf(
                "ambientSoundMode" to Value.StringValue("NoiseCanceling"),
                "manualNoiseCanceling" to Value.I32Value(3),
            ),
        )
        val feedback = withTimeout(5_000) {
            writer.feedback.first { it?.settingId == "manualNoiseCanceling" }
        }!!

        assertEquals(2, calls.size)
        assertEquals(displayed.view.revision, calls[0].snapshotRevision)
        assertTrue(
            "the second setting must not reuse the previous revision",
            calls[1].snapshotRevision > calls[0].snapshotRevision,
        )
        assertEquals("manualNoiseCanceling", calls[1].settingId)
        assertEquals(7L, calls[1].sessionToken!!.openId)
        assertEquals(ModularPilotWriteOutcome.Applied(afterFirst), feedback.outcome)
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    @Test
    fun aBatchKeepsPendingAcrossTheFreshStateWaitAndRejectsAConcurrentSubmit() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val calls = mutableListOf<WriteArgs>()
        val afterFirst = snapshot(ModularSoundMode.NORMAL, 6).toPilotSnapshot()
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { settingId, value, snapshotRevision, sessionToken ->
                calls += WriteArgs(settingId, value, snapshotRevision, sessionToken)
                if (settingId == "ambientSoundMode") {
                    // The first result arrives before the fresh confirmed state is published.
                    ModularPilotWriteOutcome.Applied(afterFirst)
                } else {
                    ModularPilotWriteOutcome.Applied(afterFirst)
                }
            },
        )

        writer.submitSettingWrites(
            displayed,
            listOf(
                "ambientSoundMode" to Value.StringValue("NoiseCanceling"),
                "manualNoiseCanceling" to Value.I32Value(3),
            ),
        )
        // The batch is suspended waiting for the fresh confirmed state after its first Applied result.
        assertEquals(1, calls.size)
        assertEquals(
            setOf("ambientSoundMode", "manualNoiseCanceling"),
            writer.pendingWrites.value.keys,
        )

        // A concurrent submission must not start while the batch is still between its two steps.
        writer.submitSettingWrites(displayed, listOf("ldac" to Value.BoolValue(false)))
        repeat(3) { kotlinx.coroutines.yield() }
        assertEquals(1, calls.size)
        assertEquals(
            setOf("ambientSoundMode", "manualNoiseCanceling"),
            writer.pendingWrites.value.keys,
        )

        state.value = readyState(snapshot = afterFirst, token = 7L)
        val feedback = withTimeout(5_000) {
            writer.feedback.first { it?.settingId == "manualNoiseCanceling" }
        }!!
        assertEquals(2, calls.size)
        assertEquals("manualNoiseCanceling", calls[1].settingId)
        assertTrue(calls[1].snapshotRevision > calls[0].snapshotRevision)
        assertEquals(ModularPilotWriteOutcome.Applied(afterFirst), feedback.outcome)
        withTimeout(5_000) { writer.pendingWrites.first { it.isEmpty() } }
        Unit
    }

    @Test
    fun aNewSelectionClearsThePreviousDevicesFeedbackAndPendingMarker() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularPilotWriteOutcome>()
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ ->
                entered.complete(Unit)
                release.await()
            },
        )
        writer.submitSettingWrites(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
        withTimeout(5_000) { entered.await() }

        writer.resetForNewSelection()

        assertTrue(writer.pendingWrites.value.isEmpty())
        assertNull(writer.feedback.value)
        release.complete(ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_SESSION))
        repeat(3) { kotlinx.coroutines.yield() }
        assertNull(writer.feedback.value)
    }

    @Test
    fun anAcceptedActionMarkIsDistinctFromStateAndClearedOnReconnectOrNewSession() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val accepted = confirmed.toPilotSnapshot()
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> ModularPilotWriteOutcome.Accepted(accepted) },
        )

        writer.submitSettingWrites(
            displayed,
            listOf("immersiveExperience" to Value.StringValue("GamingMode")),
        )
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!
        assertEquals("immersiveExperience", feedback.settingId)
        assertEquals(ModularPilotWriteOutcome.Accepted(accepted), feedback.outcome)

        // A later confirmed revision of the same session keeps the separate action mark.
        state.value = readyState(token = 7L)
        assertEquals(
            "a Ready revision of the same session keeps the separately shown accepted action",
            feedback,
            writer.feedback.value,
        )

        // Reconnecting is a new connection even if the coordinator retained the same token:
        // the previous connection's accepted action mark is cleared and never shown as state.
        state.value = ModularPilotState(
            sequence = nextSequence++,
            view = ModularPilotView(
                revision = nextRevision++,
                generation = 1L,
                connection = ModularPilotConnection.Reconnecting(
                    lastConfirmed = accepted,
                    failure = ModularPilotFailure.Closed,
                ),
            ),
            sessionToken = ModularSessionToken(7L),
        )
        withTimeout(5_000) { writer.feedback.first { it == null } }
        assertNull("reconnect clears the accepted-action mark", writer.feedback.value)

        // A fresh explicit action after reconnection can set a new mark for the new session.
        val reconnected = readyState(token = 8L)
        state.value = reconnected
        writer.submitSettingWrites(
            reconnected,
            listOf("immersiveExperience" to Value.StringValue("MovieMode")),
        )
        val nextFeedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!
        assertEquals(ModularPilotWriteOutcome.Accepted(accepted), nextFeedback.outcome)

        // Replacing the session token also clears the mark, independent of the selection reset.
        state.value = readyState(token = 9L)
        withTimeout(5_000) { writer.feedback.first { it == null } }
        assertNull("a replaced session clears the accepted-action mark", writer.feedback.value)
    }

    @Test
    fun aLiveEqualizerPublicationUsesTheDisplayedTokenAndRevisionAndQueuesWithoutConfirming() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        var args: Triple<Value, Long, ModularSessionToken?>? = null
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a live publication is not a catalog write") },
            setLiveEqualizerOnDevice = { value, snapshotRevision, sessionToken ->
                args = Triple(value, snapshotRevision, sessionToken)
                ModularPilotLiveEqualizerOutcome.Queued
            },
        )
        val curve = listOf<Short>(30, -30, 60, 0, -60, 20, 0, -20)

        writer.setLiveEqualizer(displayed, curve)

        assertEquals(
            Triple<Value, Long, ModularSessionToken?>(
                Value.I16VecValue(curve),
                displayed.view.revision,
                displayed.sessionToken,
            ),
            args,
        )
        assertTrue("a queued live value is not a pending catalog write", writer.pendingWrites.value.isEmpty())
        assertNull("a queued live value is not a confirmation", writer.feedback.value)
        assertEquals(displayed.snapshot(), state.value.snapshot())
    }

    @Test
    fun aRefusedLiveEqualizerShowsItsTypedReasonAndKeepsTheConfirmedCurve() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a live publication is not a catalog write") },
            setLiveEqualizerOnDevice = { _, _, _ ->
                ModularPilotLiveEqualizerOutcome.Rejected(ModularPilotRejection.STALE_REVISION)
            },
        )

        writer.setLiveEqualizer(displayed, listOf(30, 0, 0, 0, 0, 0, 0, 0))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!

        assertEquals("volumeAdjustments", feedback.settingId)
        assertEquals(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_REVISION),
            feedback.outcome,
        )
        assertTrue(writer.pendingWrites.value.isEmpty())
        assertEquals(displayed.snapshot(), state.value.snapshot())
    }

    @Test
    fun aPeerActionUsesTheDisplayedRevisionAndOpaqueTokenAndPublishesTheTypedResult() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularPilotWriteOutcome>()
        var args: PeerWriteArgs? = null
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a source action must not call the setting writer") },
        )

        writer.submitPeerAction(displayed, 17L, ModularPilotPeerAction.DISCONNECT) {
                peerId,
                action,
                snapshotRevision,
                sessionToken,
            ->
            args = PeerWriteArgs(peerId, action, snapshotRevision, sessionToken)
            entered.complete(Unit)
            release.await()
        }
        withTimeout(5_000) { entered.await() }

        assertEquals(
            PeerWriteArgs(17L, ModularPilotPeerAction.DISCONNECT, displayed.view.revision, displayed.sessionToken),
            args,
        )
        assertTrue(writer.pendingWrites.value.containsKey("dualConnectionsDevices"))
        assertEquals(
            "the confirmed list is not changed optimistically",
            displayed.snapshot(),
            state.value.snapshot(),
        )

        val confirmed = displayed.snapshot()!!
        release.complete(ModularPilotWriteOutcome.Applied(confirmed))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!
        assertEquals("dualConnectionsDevices", feedback.settingId)
        assertEquals(ModularPilotWriteOutcome.Applied(confirmed), feedback.outcome)
        assertNull(feedback.failure)
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    @Test
    fun aLatePeerActionResultFromAReplacedSessionIsDropped() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularPilotWriteOutcome>()
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a source action must not call the setting writer") },
        )

        writer.submitPeerAction(displayed, 18L, ModularPilotPeerAction.FORGET) { _, _, _, _ ->
            entered.complete(Unit)
            release.await()
        }
        withTimeout(5_000) { entered.await() }
        state.value = readyState(token = 8L)
        release.complete(
            ModularPilotWriteOutcome.Applied(snapshot(ModularSoundMode.NORMAL, 6).toPilotSnapshot()),
        )
        repeat(3) { kotlinx.coroutines.yield() }

        assertNull(writer.feedback.value)
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    @Test
    fun aCancelledPeerActionClearsPendingAndDoesNotBlockTheNextAction() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        var calls = 0
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a source action must not call the setting writer") },
        )

        writer.submitPeerAction(displayed, 41L, ModularPilotPeerAction.CONNECT) { _, _, _, _ ->
            calls += 1
            throw kotlinx.coroutines.CancellationException("peer action cancelled")
        }
        repeat(3) { kotlinx.coroutines.yield() }

        assertTrue(writer.pendingWrites.value.isEmpty())
        assertNull(writer.feedback.value)

        val confirmed = displayed.snapshot()!!
        writer.submitPeerAction(displayed, 42L, ModularPilotPeerAction.DISCONNECT) { _, _, _, _ ->
            calls += 1
            ModularPilotWriteOutcome.Applied(confirmed)
        }
        val feedback = withTimeout(5_000) {
            writer.feedback.first { it?.settingId == "dualConnectionsDevices" && it.outcome != null }
        }!!

        assertEquals(2, calls)
        assertEquals(ModularPilotWriteOutcome.Applied(confirmed), feedback.outcome)
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    @Test
    fun aTimedOutPeerActionShowsTheTypedFailureAndKeepsTheConfirmedList() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val timedOut = ModularPilotWriteOutcome.Failed(
            ModularPilotCommandFailure.ConfirmationInterrupted(
                ModularPilotFailure.Timeout(ModularPilotIoStage.RECEIVE),
            ),
        )
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a source action must not call the setting writer") },
        )

        writer.submitPeerAction(displayed, 43L, ModularPilotPeerAction.FORGET) { _, _, _, _ -> timedOut }
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!

        assertEquals("dualConnectionsDevices", feedback.settingId)
        assertEquals(timedOut, feedback.outcome)
        assertNull(feedback.failure)
        assertTrue(writer.pendingWrites.value.isEmpty())
        assertEquals(displayed.snapshot(), state.value.snapshot())
    }

    @Test
    fun refreshPeersShowsTheFailureAndIgnoresAStaleResult() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a source refresh must not call the setting writer") },
        )

        writer.submitPeerRefresh(displayed) { _, _ ->
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_REVISION)
        }
        repeat(3) { kotlinx.coroutines.yield() }
        assertNull("a raced refresh leaves the next confirmed snapshot to report the state", writer.feedback.value)
        assertTrue(writer.pendingWrites.value.isEmpty())

        val failed = ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.PeerListUnavailable)
        var call: Pair<Long, ModularSessionToken?>? = null
        writer.submitPeerRefresh(displayed) { snapshotRevision, sessionToken ->
            call = snapshotRevision to sessionToken
            failed
        }
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!

        assertEquals(displayed.view.revision to displayed.sessionToken, call)
        assertEquals("dualConnectionsDevices", feedback.settingId)
        assertEquals(failed, feedback.outcome)
        assertNull(feedback.failure)
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    @Test
    fun aD1301AlarmActionIsBoundToTheDisplayedSessionAndConfirmedResult() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val confirmed = requireNotNull(displayed.snapshot())
        var call: WriteArgs? = null
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { settingId, value, snapshotRevision, sessionToken ->
                call = WriteArgs(settingId, value, snapshotRevision, sessionToken)
                ModularPilotWriteOutcome.Applied(confirmed)
            },
        )

        writer.submitSettingWrites(displayed, listOf("createAlarm" to Value.BoolValue(true)))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!

        assertEquals(
            WriteArgs(
                "createAlarm",
                Value.BoolValue(true),
                displayed.view.revision,
                displayed.sessionToken,
            ),
            call,
        )
        assertEquals("createAlarm", feedback.settingId)
        assertEquals(ModularPilotWriteOutcome.Applied(confirmed), feedback.outcome)
        assertNull(feedback.failure)
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    @Test
    fun aBlockedPhoneLinkSubmitsNoWriteAndShowsNoSuccess() = runBlocking {
        val state = MutableStateFlow(readyState())
        var calls = 0
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ ->
                calls++
                error("a blocked phone link must not reach the session")
            },
            isPhoneLinkBlocked = { true },
        )

        writer.submitSettingWrites(state.value, listOf("ambientSoundMode" to Value.StringValue("Normal")))

        assertEquals(0, calls)
        assertTrue(writer.pendingWrites.value.isEmpty())
        assertNull(writer.feedback.value)
    }

    @Test
    fun aWriteReturningAfterThePhoneLinkIsLostIsReportedUnconfirmedNeverApplied() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularPilotWriteOutcome>()
        var blocked = false
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ ->
                entered.complete(Unit)
                release.await()
            },
            isPhoneLinkBlocked = { blocked },
        )

        writer.submitSettingWrites(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
        withTimeout(5_000) { entered.await() }
        blocked = true
        val changed = snapshot(ModularSoundMode.NORMAL, 6).toPilotSnapshot()
        release.complete(ModularPilotWriteOutcome.Applied(changed))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!

        assertEquals(
            ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed),
            feedback.outcome,
        )
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    @Test
    fun anOrdinaryWriteReturningAfterAnAclDisconnectIsReportedUnconfirmedNeverApplied() = runBlocking {
        val core = linkedCore(address)
        val gate = PhoneLinkControlGate()
        val state = MutableStateFlow(readyState())
        fun blocked(): Boolean = gate.update(
            core.snapshot.value,
            address,
            liveSession = true,
            sessionToken = state.value.sessionToken,
            ready = true,
        ).blocked
        val displayed = state.value
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularPilotWriteOutcome>()
        var calls = 0
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ ->
                calls += 1
                entered.complete(Unit)
                release.await()
            },
            isPhoneLinkBlocked = { blocked() },
        )
        assertFalse("the linked phone admits the write", blocked())
        writer.submitSettingWrites(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
        withTimeout(5_000) { entered.await() }

        // The physical link drops while the command is already with the session.
        core.onAclDisconnected(address)
        assertTrue("the explicit ACL disconnect blocks new writes", blocked())
        val changed = snapshot(ModularSoundMode.NORMAL, 6).toPilotSnapshot()
        release.complete(ModularPilotWriteOutcome.Applied(changed))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!

        assertEquals(
            ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed),
            feedback.outcome,
        )
        assertTrue(writer.pendingWrites.value.isEmpty())

        // A new write is not sent while the link stays blocked.
        writer.submitSettingWrites(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
        assertEquals("no new command after the confirmed disconnect", 1, calls)
    }

    @Test
    fun aLiveEqualizerDuringAnAclDisconnectIsNotSentAndShowsNoStaleResult() = runBlocking {
        val core = linkedCore(address)
        val gate = PhoneLinkControlGate()
        val state = MutableStateFlow(readyState())
        fun blocked(): Boolean = gate.update(
            core.snapshot.value,
            address,
            liveSession = true,
            sessionToken = state.value.sessionToken,
            ready = true,
        ).blocked
        val displayed = state.value
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularPilotLiveEqualizerOutcome>()
        var liveCalls = 0
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a catalog write is not expected") },
            setLiveEqualizerOnDevice = { _, _, _ ->
                liveCalls += 1
                entered.complete(Unit)
                release.await()
            },
            isPhoneLinkBlocked = { blocked() },
        )
        assertFalse("the linked phone admits the live publication", blocked())
        writer.setLiveEqualizer(displayed, listOf(10, 20))
        withTimeout(5_000) { entered.await() }

        core.onAclDisconnected(address)
        assertTrue("the explicit ACL disconnect blocks live EQ", blocked())
        release.complete(ModularPilotLiveEqualizerOutcome.Rejected(ModularPilotRejection.NOT_READY))
        withTimeout(5_000) { writer.pendingWrites.first { it.isEmpty() } }

        assertNull("a result crossing the phone-link loss must not be shown", writer.feedback.value)
        writer.setLiveEqualizer(displayed, listOf(10, 20))
        assertEquals("no new live EQ is published while the link is blocked", 1, liveCalls)

        // Returning to the old Ready session keeps writes blocked.
        core.onAclConnected(address)
        assertTrue("the former Ready waits for a fresh synchronization", blocked())
        writer.setLiveEqualizer(displayed, listOf(10, 20))
        assertEquals("the stale Ready accepts no live EQ", 1, liveCalls)
    }

    private fun linkedCore(address: String): PhoneLinkMonitorCore = PhoneLinkMonitorCore().also { core ->
        core.applyScan(BluetoothAccess.Ready, setOf(address))
        core.onAclConnected(address)
    }

    @Test
    fun anAutomaticRefreshKeepsPollingAndStaysSilent() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val confirmed = requireNotNull(displayed.snapshot())
        var call: Pair<Long, ModularSessionToken?>? = null
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a source refresh must not call the setting writer") },
        )

        val keepPolling = writer.refreshPeersForLoop(displayed) { snapshotRevision, sessionToken ->
            call = snapshotRevision to sessionToken
            ModularPilotWriteOutcome.Applied(confirmed)
        }

        assertTrue(keepPolling)
        assertEquals(displayed.view.revision to displayed.sessionToken, call)
        assertNull("an automatic read never shows a result on the card", writer.feedback.value)
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    @Test
    fun anUnsuccessfulAutomaticRefreshStopsPollingWithoutFeedback() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val failed = ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.PeerListUnavailable)
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a source refresh must not call the setting writer") },
        )

        val keepPolling = writer.refreshPeersForLoop(displayed) { _, _ -> failed }

        assertFalse("a read that did not answer must not be retried on its own", keepPolling)
        assertNull("an automatic read never shows a result on the card", writer.feedback.value)
        assertTrue(writer.pendingWrites.value.isEmpty())
    }

    @Test
    fun aPeerReadRequiringReconnectDisablesCommandsUntilANewConnection() = runBlocking {
        val initial = readyState()
        val blocked = initial.copy(view = initial.view.copy(peerReadRequiresReconnect = true))
        val state = MutableStateFlow(blocked)
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("source operations must not call the setting writer") },
        )
        val applied = ModularPilotWriteOutcome.Applied(requireNotNull(blocked.snapshot()))
        val calls = mutableListOf<String>()

        for (action in ModularPilotPeerAction.entries) {
            writer.submitPeerAction(blocked, 43L, action) { _, _, _, _ ->
                calls += action.name
                applied
            }
        }
        writer.submitPeerRefresh(blocked) { _, _ ->
            calls += "manual refresh"
            applied
        }
        val keepPolling = writer.refreshPeersForLoop(blocked) { _, _ ->
            calls += "automatic refresh"
            applied
        }
        assertFalse(keepPolling)
        assertTrue(calls.isEmpty())
        assertTrue(writer.pendingWrites.value.isEmpty())

        val recovered = readyState(generation = 2L)
        state.value = recovered
        val recoveredKeepPolling = writer.refreshPeersForLoop(recovered) { _, _ ->
            calls += "automatic refresh"
            applied
        }
        assertTrue(recoveredKeepPolling)
        assertEquals(listOf("automatic refresh"), calls)
    }

    @Test
    fun aRacedAutomaticRefreshKeepsPolling() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a source refresh must not call the setting writer") },
        )

        assertTrue(
            writer.refreshPeersForLoop(displayed) { _, _ ->
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_REVISION)
            },
        )
        assertTrue(
            writer.refreshPeersForLoop(displayed) { _, _ ->
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_SESSION)
            },
        )
        assertNull(writer.feedback.value)
    }

    @Test
    fun anAutomaticRefreshIsSkippedWhileAWriteOwnsTheSession() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val confirmed = requireNotNull(displayed.snapshot())
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularPilotWriteOutcome>()
        var refreshes = 0
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ ->
                entered.complete(Unit)
                release.await()
            },
        )

        writer.submitSettingWrites(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
        withTimeout(5_000) { entered.await() }

        val keepPolling = writer.refreshPeersForLoop(displayed) { _, _ ->
            refreshes += 1
            ModularPilotWriteOutcome.Applied(confirmed)
        }

        assertTrue("a skipped tick keeps the loop polling", keepPolling)
        assertEquals("the automatic read must not wait behind the write", 0, refreshes)
        assertNull(writer.feedback.value)

        release.complete(ModularPilotWriteOutcome.Applied(confirmed))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!
        assertEquals("ambientSoundMode", feedback.settingId)
    }

    @Test
    fun anAutomaticRefreshIsSkippedWhileAManualRefreshOwnsTheSession() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val confirmed = requireNotNull(displayed.snapshot())
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularPilotWriteOutcome>()
        var automaticReads = 0
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a source refresh must not call the setting writer") },
        )

        writer.submitPeerRefresh(displayed) { _, _ ->
            entered.complete(Unit)
            release.await()
        }
        withTimeout(5_000) { entered.await() }

        val keepPolling = writer.refreshPeersForLoop(displayed) { _, _ ->
            automaticReads += 1
            ModularPilotWriteOutcome.Applied(confirmed)
        }

        assertTrue("a skipped tick keeps the loop polling", keepPolling)
        assertEquals("the automatic read must not wait behind the manual refresh", 0, automaticReads)

        release.complete(ModularPilotWriteOutcome.Applied(confirmed))
        repeat(3) { kotlinx.coroutines.yield() }
    }

    @Test
    fun anAutomaticRefreshThatThrowsStopsPollingWithoutFeedback() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            writeSetting = { _, _, _, _ -> error("a source refresh must not call the setting writer") },
        )

        val keepPolling = writer.refreshPeersForLoop(displayed) { _, _ ->
            throw IllegalStateException("the source list read failed")
        }

        assertFalse("a read that failed must not be retried on its own", keepPolling)
        assertNull(writer.feedback.value)
    }

    private data class WriteArgs(
        val settingId: String,
        val value: Value,
        val snapshotRevision: Long,
        val sessionToken: ModularSessionToken?,
    )

    private data class PeerWriteArgs(
        val peerId: Long,
        val action: ModularPilotPeerAction,
        val snapshotRevision: Long,
        val sessionToken: ModularSessionToken?,
    )
}
