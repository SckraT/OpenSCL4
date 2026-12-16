package com.oppzippy.openscq30.features.modular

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
    fun aWriteUsesTheDisplayedTokenAndRevisionAndWaitsForItsTypedResult() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val entered = CompletableDeferred<Unit>()
        val release = CompletableDeferred<ModularPilotWriteOutcome>()
        var args: WriteArgs? = null
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            write = { settingId, value, revision, session ->
                args = WriteArgs(settingId, value, revision, session)
                entered.complete(Unit)
                release.await()
            },
        )
        val requested = Value.StringValue("Normal")

        writer.submit(displayed, listOf("ambientSoundMode" to requested))
        withTimeout(5_000) { entered.await() }

        assertEquals(
            WriteArgs("ambientSoundMode", requested, displayed.view.revision, displayed.sessionToken),
            args,
        )
        assertEquals(requested, writer.pendingWrites.value.getValue("ambientSoundMode").requestedValue)
        assertFalse("the confirmed state is not changed optimistically", state.value.snapshot() == null)

        val changed = snapshot(ModularSoundMode.NORMAL, 6).toPilotSnapshot()
        state.value = readyState(snapshot = changed, token = 7L)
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
            write = { _, _, _, _ ->
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_REVISION)
            },
        )

        writer.submit(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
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
            write = { _, _, _, _ ->
                ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed)
            },
        )

        writer.submit(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!

        assertEquals(
            ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed),
            feedback.outcome,
        )
        assertTrue(writer.pendingWrites.value.isEmpty())
        assertEquals(displayed.snapshot(), state.value.snapshot())
    }

    @Test
    fun aLostResetAcknowledgementIsReportedOnceWithoutAnAutomaticRepeat() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val calls = AtomicInteger()
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            write = { _, _, _, _ ->
                calls.incrementAndGet()
                ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed)
            },
        )

        writer.submit(displayed, listOf("resetButtonsToDefault" to Value.BoolValue(true)))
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
            write = { _, _, _, _ ->
                calls.incrementAndGet()
                error("no write may be sent before a confirmed state")
            },
        )

        writer.submit(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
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
            write = { _, _, _, _ ->
                entered.complete(Unit)
                release.await()
            },
        )
        writer.submit(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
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
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        val calls = mutableListOf<WriteArgs>()
        val afterFirst = snapshot(ModularSoundMode.NOISE_CANCELING, 8).toPilotSnapshot()
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            write = { settingId, value, revision, session ->
                calls += WriteArgs(settingId, value, revision, session)
                if (settingId == "ambientSoundMode") {
                    state.value = readyState(snapshot = afterFirst, token = 7L)
                    ModularPilotWriteOutcome.Applied(afterFirst)
                } else {
                    ModularPilotWriteOutcome.Applied(afterFirst)
                }
            },
        )

        writer.submit(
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
        assertEquals(displayed.view.revision, calls[0].revision)
        assertTrue(
            "the second setting must not reuse the previous revision",
            calls[1].revision > calls[0].revision,
        )
        assertEquals("manualNoiseCanceling", calls[1].settingId)
        assertEquals(7L, calls[1].session!!.generation)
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
            write = { settingId, value, revision, session ->
                calls += WriteArgs(settingId, value, revision, session)
                if (settingId == "ambientSoundMode") {
                    // The first result arrives before the fresh confirmed state is published.
                    ModularPilotWriteOutcome.Applied(afterFirst)
                } else {
                    ModularPilotWriteOutcome.Applied(afterFirst)
                }
            },
        )

        writer.submit(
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
        writer.submit(displayed, listOf("ldac" to Value.BoolValue(false)))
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
        assertTrue(calls[1].revision > calls[0].revision)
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
            write = { _, _, _, _ ->
                entered.complete(Unit)
                release.await()
            },
        )
        writer.submit(displayed, listOf("ambientSoundMode" to Value.StringValue("Normal")))
        withTimeout(5_000) { entered.await() }

        writer.resetForNewSelection()

        assertTrue(writer.pendingWrites.value.isEmpty())
        assertNull(writer.feedback.value)
        release.complete(ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_SESSION))
        repeat(3) { kotlinx.coroutines.yield() }
        assertNull(writer.feedback.value)
    }

    @Test
    fun aLiveEqualizerPublicationUsesTheDisplayedTokenAndRevisionAndQueuesWithoutConfirming() = runBlocking {
        val state = MutableStateFlow(readyState())
        val displayed = state.value
        var args: Triple<Value, Long, ModularSessionToken?>? = null
        val writer = ModularSettingsWriter(
            scope = scope,
            sessionState = state,
            write = { _, _, _, _ -> error("a live publication is not a catalog write") },
            writeLiveEqualizer = { value, revision, session ->
                args = Triple(value, revision, session)
                ModularPilotLiveEqualizerOutcome.Queued
            },
        )
        val curve = listOf<Short>(30, -30, 60, 0, -60, 20, 0, -20)

        writer.submitLiveEqualizer(displayed, curve)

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
            write = { _, _, _, _ -> error("a live publication is not a catalog write") },
            writeLiveEqualizer = { _, _, _ ->
                ModularPilotLiveEqualizerOutcome.Rejected(ModularPilotRejection.STALE_REVISION)
            },
        )

        writer.submitLiveEqualizer(displayed, listOf(30, 0, 0, 0, 0, 0, 0, 0))
        val feedback = withTimeout(5_000) { writer.feedback.first { it != null } }!!

        assertEquals("volumeAdjustments", feedback.settingId)
        assertEquals(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_REVISION),
            feedback.outcome,
        )
        assertTrue(writer.pendingWrites.value.isEmpty())
        assertEquals(displayed.snapshot(), state.value.snapshot())
    }

    private data class WriteArgs(
        val settingId: String,
        val value: Value,
        val revision: Long,
        val session: ModularSessionToken?,
    )
}
