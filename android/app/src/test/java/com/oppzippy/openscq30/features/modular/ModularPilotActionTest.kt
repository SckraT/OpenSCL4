package com.oppzippy.openscq30.features.modular

import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * JVM contract of the explicit surface actions.
 *
 * A request carries the published revision and the process identity it was built for; an action of a
 * replaced session or of a previous process is ignored, a current one runs exactly once, and a slow action
 * ends at the broadcast budget instead of keeping the receiver alive.
 */
class ModularPilotActionTest {
    @Test
    fun anActionForTheCurrentRevisionRunsOnce() = runBlocking {
        var disconnects = 0
        val handler = handler(currentSequence = 5L, disconnect = { disconnects += 1 })

        assertEquals(
            ModularPilotActionHandler.Result.Accepted,
            handler.handle(request(ModularPilotAction.DISCONNECT, sequence = 5L)),
        )
        assertEquals(1, disconnects)
    }

    @Test
    fun anActionOfAReplacedSessionIsIgnored() = runBlocking {
        var disconnects = 0
        val handler = handler(currentSequence = 6L, disconnect = { disconnects += 1 })

        assertEquals(
            ModularPilotActionHandler.Result.Ignored(ModularPilotActionHandler.Reason.STALE_REVISION),
            handler.handle(request(ModularPilotAction.DISCONNECT, sequence = 5L)),
        )
        assertEquals("a stale notification must not close the new session", 0, disconnects)
    }

    @Test
    fun anActionOfAPreviousProcessIsIgnored() = runBlocking {
        var disconnects = 0
        val handler = handler(currentSequence = 5L, disconnect = { disconnects += 1 })

        assertEquals(
            ModularPilotActionHandler.Result.Ignored(ModularPilotActionHandler.Reason.PROCESS),
            handler.handle(request(ModularPilotAction.DISCONNECT, sequence = 5L, processId = "previous")),
        )
        assertEquals(0, disconnects)
    }

    @Test
    fun theRetryActionRunsTheCoordinatorRetry() = runBlocking {
        var retries = 0
        val handler = handler(currentSequence = 9L, retry = { retries += 1 })

        assertEquals(
            ModularPilotActionHandler.Result.Accepted,
            handler.handle(request(ModularPilotAction.RETRY, sequence = 9L)),
        )
        assertEquals(1, retries)
    }

    @OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
    @Test
    fun aSlowPhoneLinkGateCheckEndsAtTheBroadcastBudget() = runTest {
        var writes = 0
        val handler = ModularPilotActionHandler(
            currentSequence = { 5L },
            processId = "process",
            disconnect = {},
            retry = {},
            setSetting = { writes += 1 },
            writesBlocked = {
                delay(10_000)
                true
            },
            timeoutMillis = 20L,
        )

        assertEquals(
            ModularPilotActionHandler.Result.TimedOut,
            handler.handle(request(ModularPilotAction.SET_SETTING, sequence = 5L)),
        )
        assertEquals("a timed-out gate check never runs the action", 0, writes)
    }

    @Test
    fun aSlowActionEndsAtTheBroadcastBudget() = runBlocking {
        val handler = ModularPilotActionHandler(
            currentSequence = { 5L },
            processId = "process",
            disconnect = { _: ModularPilotActionRequest -> delay(10_000) },
            retry = {},
            timeoutMillis = 20L,
        )

        assertEquals(
            ModularPilotActionHandler.Result.TimedOut,
            handler.handle(request(ModularPilotAction.DISCONNECT, sequence = 5L)),
        )
    }

    @Test
    fun theIntentContractRejectsUnknownOrIncompleteRequests() {
        assertNull(ModularPilotActionRequest.fromExtras(action = null, sequence = 1L, processId = "p"))
        assertNull(ModularPilotActionRequest.fromExtras(action = "UNKNOWN", sequence = 1L, processId = "p"))
        assertNull(ModularPilotActionRequest.fromExtras(action = "DISCONNECT", sequence = null, processId = "p"))
        assertNull(ModularPilotActionRequest.fromExtras(action = "DISCONNECT", sequence = 1L, processId = null))

        val request = ModularPilotActionRequest.fromExtras(
            action = ModularPilotActionRequest.ACTION_DISCONNECT_NAME,
            sequence = 1L,
            processId = "p",
        )
        assertTrue(request != null)
        assertEquals(ModularPilotAction.DISCONNECT, request?.action)
        assertEquals(1L, request?.sequence)
        assertEquals("p", request?.processId)
    }

    @Test
    fun aQuickPresetRequestRequiresItsStoredRevision() {
        assertNull(
            ModularPilotActionRequest.fromExtras(
                action = ModularPilotActionRequest.ACTION_QUICK_PRESET_NAME,
                sequence = 1L,
                processId = "p",
                sessionGeneration = 3L,
                viewRevision = 2L,
                presetModel = "A3954",
                presetName = "travel",
            ),
        )
        assertNull(
            ModularPilotActionRequest.fromExtras(
                action = ModularPilotActionRequest.ACTION_QUICK_PRESET_NAME,
                sequence = 1L,
                processId = "p",
                sessionGeneration = 3L,
                viewRevision = 2L,
                presetModel = "A3954",
                presetName = "travel",
                presetRevision = ModularPilotActionRequest.NO_SESSION_GENERATION,
            ),
        )
        val request = ModularPilotActionRequest.fromExtras(
            action = ModularPilotActionRequest.ACTION_QUICK_PRESET_NAME,
            sequence = 1L,
            processId = "p",
            sessionGeneration = 3L,
            viewRevision = 2L,
            presetModel = "A3954",
            presetName = "travel",
            presetRevision = 7L,
        )
        assertTrue(request?.isComplete() == true)
        assertEquals(7L, request?.presetRevision)
    }

    @Test
    fun aStoredPresetRevisionGetsADistinctIntentIdentity() {
        val base = ModularPilotActionRequest(
            action = ModularPilotAction.QUICK_PRESET,
            sequence = 5L,
            processId = "process",
            sessionGeneration = 3L,
            viewRevision = 8L,
            presetModel = "A3954",
            presetName = "travel",
            presetRevision = 1L,
        )
        assertTrue(
            "the stored revision is part of the intent identity",
            base.identityKey().endsWith("/preset/A3954/travel/1"),
        )
        assertTrue(
            "a newer stored revision needs its own PendingIntent identity",
            base.identityKey() != base.copy(presetRevision = 2L).identityKey(),
        )
        assertFalse(
            "a quick preset request without its stored revision is incomplete",
            base.copy(presetRevision = null).isComplete(),
        )
    }

    @Test
    fun theHandlerPassesTheRequestToTheCoordinator() = runBlocking {
        var received: ModularPilotActionRequest? = null
        val handler = ModularPilotActionHandler(
            currentSequence = { 9L },
            processId = "process",
            disconnect = { request -> received = request },
            retry = {},
            timeoutMillis = 1_000L,
        )
        val request = request(
            ModularPilotAction.DISCONNECT,
            sequence = 9L,
            sessionGeneration = 42L,
        )

        assertEquals(ModularPilotActionHandler.Result.Accepted, handler.handle(request))
        assertEquals(request, received)
        assertEquals(42L, received?.sessionGeneration)
    }

    @Test
    fun writesAreIgnoredWhileThePhoneLinkBlocksControlButDisconnectAndRetryStayAvailable() = runBlocking {
        var writes = 0
        var disconnects = 0
        var retries = 0
        val handler = ModularPilotActionHandler(
            currentSequence = { 9L },
            processId = "process",
            disconnect = { disconnects += 1 },
            retry = { retries += 1 },
            quickPreset = { writes += 1 },
            setSetting = { writes += 1 },
            writesBlocked = { true },
            timeoutMillis = 1_000L,
        )

        assertEquals(
            ModularPilotActionHandler.Result.Ignored(ModularPilotActionHandler.Reason.PHONE_LINK),
            handler.handle(request(ModularPilotAction.SET_SETTING, sequence = 9L)),
        )
        assertEquals(
            ModularPilotActionHandler.Result.Ignored(ModularPilotActionHandler.Reason.PHONE_LINK),
            handler.handle(request(ModularPilotAction.QUICK_PRESET, sequence = 9L)),
        )
        assertEquals(
            ModularPilotActionHandler.Result.Accepted,
            handler.handle(request(ModularPilotAction.DISCONNECT, sequence = 9L)),
        )
        assertEquals(
            ModularPilotActionHandler.Result.Accepted,
            handler.handle(request(ModularPilotAction.RETRY, sequence = 9L)),
        )
        assertEquals("a blocked phone link sends no write or preset action", 0, writes)
        assertEquals(1, disconnects)
        assertEquals(1, retries)
    }

    @Test
    fun everyRevisionAndSessionGetsADistinctIntentIdentity() {
        val base = request(ModularPilotAction.DISCONNECT, sequence = 5L)
        val otherRevision = base.copy(sequence = 6L)
        val otherSession = base.copy(sessionGeneration = 42L)
        val otherAction = base.copy(action = ModularPilotAction.RETRY)
        val otherProcess = base.copy(processId = "previous")
        val identities = listOf(base, otherRevision, otherSession, otherAction, otherProcess).map {
            it.identityKey()
        }
        assertEquals(identities.size, identities.toSet().size)
        assertTrue(identities.first().startsWith("openscl4://modular-pilot/action/"))
    }

    @Test
    fun theIntentContractKeepsTheSessionGeneration() {
        val request = ModularPilotActionRequest.fromExtras(
            action = ModularPilotActionRequest.ACTION_DISCONNECT_NAME,
            sequence = 7L,
            processId = "p",
            sessionGeneration = 11L,
        )
        assertEquals(11L, request?.sessionGeneration)
        assertNull(
            ModularPilotActionRequest.fromExtras(
                action = ModularPilotActionRequest.ACTION_DISCONNECT_NAME,
                sequence = 7L,
                processId = "p",
                sessionGeneration = ModularPilotActionRequest.NO_SESSION_GENERATION,
            )?.sessionGeneration,
        )
    }
    private fun handler(
        currentSequence: Long,
        disconnect: suspend (ModularPilotActionRequest) -> Unit = {},
        retry: suspend (ModularPilotActionRequest) -> Unit = {},
        processId: String = "process",
    ) = ModularPilotActionHandler(
        currentSequence = { currentSequence },
        processId = processId,
        disconnect = disconnect,
        retry = retry,
        timeoutMillis = 1_000L,
    )

    private fun request(
        action: ModularPilotAction,
        sequence: Long,
        processId: String = "process",
        sessionGeneration: Long? = null,
    ) = ModularPilotActionRequest(
        action = action,
        sequence = sequence,
        processId = processId,
        sessionGeneration = sessionGeneration,
    )
}
