package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.lib.wrapper.Value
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
class DeviceActionTest {
    @Test
    fun anActionForTheCurrentRevisionRunsOnce() = runBlocking {
        var disconnects = 0
        val handler = handler(currentSequence = 5L, disconnect = { disconnects += 1 })

        assertEquals(
            DeviceActionHandler.Result.Accepted,
            handler.handle(request(DeviceAction.DISCONNECT, sequence = 5L)),
        )
        assertEquals(1, disconnects)
    }

    @Test
    fun anActionOfAReplacedSessionIsIgnored() = runBlocking {
        var disconnects = 0
        val handler = handler(currentSequence = 6L, disconnect = { disconnects += 1 })

        assertEquals(
            DeviceActionHandler.Result.Ignored(DeviceActionHandler.Reason.STALE_REVISION),
            handler.handle(request(DeviceAction.DISCONNECT, sequence = 5L)),
        )
        assertEquals("a stale notification must not close the new session", 0, disconnects)
    }

    @Test
    fun anActionOfAPreviousProcessIsIgnored() = runBlocking {
        var disconnects = 0
        val handler = handler(currentSequence = 5L, disconnect = { disconnects += 1 })

        assertEquals(
            DeviceActionHandler.Result.Ignored(DeviceActionHandler.Reason.PROCESS),
            handler.handle(request(DeviceAction.DISCONNECT, sequence = 5L, processId = "previous")),
        )
        assertEquals(0, disconnects)
    }

    @Test
    fun theRetryActionRunsTheCoordinatorRetry() = runBlocking {
        var retries = 0
        val handler = handler(currentSequence = 9L, retry = { retries += 1 })

        assertEquals(
            DeviceActionHandler.Result.Accepted,
            handler.handle(request(DeviceAction.RETRY, sequence = 9L)),
        )
        assertEquals(1, retries)
    }

    @OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
    @Test
    fun aSlowPhoneLinkGateCheckEndsAtTheBroadcastBudget() = runTest {
        var writes = 0
        val handler = DeviceActionHandler(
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
            DeviceActionHandler.Result.TimedOut,
            handler.handle(request(DeviceAction.SET_SETTING, sequence = 5L)),
        )
        assertEquals("a timed-out gate check never runs the action", 0, writes)
    }

    @Test
    fun aSlowActionEndsAtTheBroadcastBudget() = runBlocking {
        val handler = DeviceActionHandler(
            currentSequence = { 5L },
            processId = "process",
            disconnect = { _: DeviceActionRequest -> delay(10_000) },
            retry = {},
            timeoutMillis = 20L,
        )

        assertEquals(
            DeviceActionHandler.Result.TimedOut,
            handler.handle(request(DeviceAction.DISCONNECT, sequence = 5L)),
        )
    }

    @Test
    fun theIntentContractRejectsUnknownOrIncompleteRequests() {
        assertNull(DeviceActionRequest.fromExtras(action = null, sequence = 1L, processId = "p"))
        assertNull(DeviceActionRequest.fromExtras(action = "UNKNOWN", sequence = 1L, processId = "p"))
        assertNull(DeviceActionRequest.fromExtras(action = "DISCONNECT", sequence = null, processId = "p"))
        assertNull(DeviceActionRequest.fromExtras(action = "DISCONNECT", sequence = 1L, processId = null))

        val request = DeviceActionRequest.fromExtras(
            action = DeviceActionRequest.ACTION_DISCONNECT_NAME,
            sequence = 1L,
            processId = "p",
        )
        assertTrue(request != null)
        assertEquals(DeviceAction.DISCONNECT, request?.action)
        assertEquals(1L, request?.sequence)
        assertEquals("p", request?.processId)
    }

    @Test
    fun aQuickPresetRequestRequiresItsStoredRevision() {
        assertNull(
            DeviceActionRequest.fromExtras(
                action = DeviceActionRequest.ACTION_QUICK_PRESET_NAME,
                sequence = 1L,
                processId = "p",
                openId = 3L,
                snapshotRevision = 2L,
                presetModel = "A3954",
                presetName = "travel",
            ),
        )
        assertNull(
            DeviceActionRequest.fromExtras(
                action = DeviceActionRequest.ACTION_QUICK_PRESET_NAME,
                sequence = 1L,
                processId = "p",
                openId = 3L,
                snapshotRevision = 2L,
                presetModel = "A3954",
                presetName = "travel",
                presetRevision = DeviceActionRequest.MISSING_LONG_EXTRA,
            ),
        )
        val request = DeviceActionRequest.fromExtras(
            action = DeviceActionRequest.ACTION_QUICK_PRESET_NAME,
            sequence = 1L,
            processId = "p",
            openId = 3L,
            snapshotRevision = 2L,
            presetModel = "A3954",
            presetName = "travel",
            presetRevision = 7L,
        )
        assertTrue(request?.isComplete() == true)
        assertEquals(7L, request?.presetRevision)
    }

    @Test
    fun aStoredPresetRevisionGetsADistinctIntentIdentity() {
        val base = DeviceActionRequest(
            action = DeviceAction.QUICK_PRESET,
            sequence = 5L,
            processId = "process",
            openId = 3L,
            snapshotRevision = 8L,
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
        var received: DeviceActionRequest? = null
        val handler = DeviceActionHandler(
            currentSequence = { 9L },
            processId = "process",
            disconnect = { request -> received = request },
            retry = {},
            timeoutMillis = 1_000L,
        )
        val request = request(
            DeviceAction.DISCONNECT,
            sequence = 9L,
            openId = 42L,
        )

        assertEquals(DeviceActionHandler.Result.Accepted, handler.handle(request))
        assertEquals(request, received)
        assertEquals(42L, received?.openId)
    }

    @Test
    fun writesAreIgnoredWhileThePhoneLinkBlocksControlButDisconnectAndRetryStayAvailable() = runBlocking {
        var writes = 0
        var disconnects = 0
        var retries = 0
        val handler = DeviceActionHandler(
            currentSequence = { 9L },
            processId = "process",
            disconnect = { disconnects += 1 },
            retry = { retries += 1 },
            applyStoredQuickPreset = { writes += 1 },
            setSetting = { writes += 1 },
            writesBlocked = { true },
            timeoutMillis = 1_000L,
        )

        assertEquals(
            DeviceActionHandler.Result.Ignored(DeviceActionHandler.Reason.PHONE_LINK),
            handler.handle(request(DeviceAction.SET_SETTING, sequence = 9L)),
        )
        assertEquals(
            DeviceActionHandler.Result.Ignored(DeviceActionHandler.Reason.PHONE_LINK),
            handler.handle(request(DeviceAction.QUICK_PRESET, sequence = 9L)),
        )
        assertEquals(
            DeviceActionHandler.Result.Accepted,
            handler.handle(request(DeviceAction.DISCONNECT, sequence = 9L)),
        )
        assertEquals(
            DeviceActionHandler.Result.Accepted,
            handler.handle(request(DeviceAction.RETRY, sequence = 9L)),
        )
        assertEquals("a blocked phone link sends no write or preset action", 0, writes)
        assertEquals(1, disconnects)
        assertEquals(1, retries)
    }

    @Test
    fun distinctSettingValuesWithTheSameJavaHashGetDifferentIntents() {
        val first = request(DeviceAction.SET_SETTING, sequence = 5L, openId = 2L).copy(
            snapshotRevision = 3L,
            settingId = "mode",
            value = Value.StringValue("Aa"),
        )
        val second = first.copy(value = Value.StringValue("BB"))

        assertEquals(first.value.hashCode(), second.value.hashCode())
        assertTrue(first.identityKey() != second.identityKey())
    }

    @Test
    fun everyRevisionAndSessionGetsADistinctIntentIdentity() {
        val base = request(DeviceAction.DISCONNECT, sequence = 5L)
        val otherRevision = base.copy(sequence = 6L)
        val otherSession = base.copy(openId = 42L)
        val otherAction = base.copy(action = DeviceAction.RETRY)
        val otherProcess = base.copy(processId = "previous")
        val identities = listOf(base, otherRevision, otherSession, otherAction, otherProcess).map {
            it.identityKey()
        }
        assertEquals(identities.size, identities.toSet().size)
        assertTrue(identities.first().startsWith("openscl4://device-action/v1/"))
    }

    @Test
    fun theDeviceActionContractUsesTheOpenIdAndSnapshotRevision() {
        val request = DeviceActionRequest.fromExtras(
            action = DeviceActionRequest.ACTION_DISCONNECT_NAME,
            sequence = 7L,
            processId = "p",
            openId = 11L,
            snapshotRevision = 23L,
        )
        assertEquals(11L, request?.openId)
        assertEquals(23L, request?.snapshotRevision)
        assertEquals("openscl4://device-action/v1/DISCONNECT/7/p/11/23", request?.identityKey())
        assertEquals("io.github.sckrat.openscl4.device_action.extra.OPEN_ID", DeviceActionRequest.EXTRA_OPEN_ID)
        assertEquals(
            "io.github.sckrat.openscl4.device_action.extra.SNAPSHOT_REVISION",
            DeviceActionRequest.EXTRA_SNAPSHOT_REVISION,
        )
        assertNull(
            DeviceActionRequest.fromExtras(
                action = DeviceActionRequest.ACTION_DISCONNECT_NAME,
                sequence = 7L,
                processId = "p",
                openId = DeviceActionRequest.MISSING_LONG_EXTRA,
            )?.openId,
        )
    }
    private fun handler(
        currentSequence: Long,
        disconnect: suspend (DeviceActionRequest) -> Unit = {},
        retry: suspend (DeviceActionRequest) -> Unit = {},
        processId: String = "process",
    ) = DeviceActionHandler(
        currentSequence = { currentSequence },
        processId = processId,
        disconnect = disconnect,
        retry = retry,
        timeoutMillis = 1_000L,
    )

    private fun request(action: DeviceAction, sequence: Long, processId: String = "process", openId: Long? = null) =
        DeviceActionRequest(
            action = action,
            sequence = sequence,
            processId = processId,
            openId = openId,
        )
}
