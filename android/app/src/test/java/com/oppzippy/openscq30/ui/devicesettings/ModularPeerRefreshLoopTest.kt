package com.oppzippy.openscq30.ui.devicesettings

import com.oppzippy.openscq30.features.modular.ModularPilotBattery
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotFailure
import com.oppzippy.openscq30.features.modular.ModularPilotMode
import com.oppzippy.openscq30.features.modular.ModularPilotPeer
import com.oppzippy.openscq30.features.modular.ModularPilotSnapshot
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotView
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.features.modular.snapshot
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Launch rule and body of the automatic peer-list refresh loop of the Sources screen.
 *
 * The loop runs only on the Sources route, while the connection is writable, a confirmed source list
 * exists and a session owns the displayed state. Its key carries the session token and the fixed read
 * interval, never the confirmed revision, so a refresh that publishes a new revision cannot retrigger
 * itself without waiting the interval. The body awaits every read, skips a tick while a write owns
 * the session and stops after an unsuccessful read until the user asks for a refresh.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ModularPeerRefreshLoopTest {
    private val token = ModularSessionToken(7L)
    private val peer = ModularPilotPeer(id = 11L, connected = true)

    private fun pilotSnapshot(peers: List<ModularPilotPeer>?) = ModularPilotSnapshot(
        model = "SoundcoreA3062",
        firmware = null,
        battery = ModularPilotBattery(device = null, left = null, right = null, case = null),
        charging = null,
        mode = ModularPilotMode.NORMAL,
        modePosition = null,
        peers = peers,
    )

    private fun readyState(
        revision: Long = 10L,
        sequence: Long = 1L,
        sessionToken: ModularSessionToken? = token,
        peers: List<ModularPilotPeer>? = listOf(peer),
    ) = ModularPilotState(
        sequence = sequence,
        view = ModularPilotView(
            revision = revision,
            generation = 1L,
            connection = ModularPilotConnection.Ready(pilotSnapshot(peers)),
        ),
        sessionToken = sessionToken,
    )

    private fun loopFor(state: ModularPilotState) = modularPeerRefreshLoop(
        onSourcesRoute = true,
        readOnly = state.view.connection !is ModularPilotConnection.Ready,
        peersAvailable = state.snapshot()?.peers != null,
        sessionToken = state.sessionToken,
    )

    @Test
    fun theSourcesRoutePollsOnlyWhenWritableWithAListAndASession() {
        assertEquals(
            MODULAR_PEER_REFRESH_INTERVAL_MS,
            modularPeerRefreshLoop(
                onSourcesRoute = true,
                readOnly = false,
                peersAvailable = true,
                sessionToken = token,
            )?.intervalMillis,
        )
        assertNull(
            "leaving the Sources route stops the loop",
            modularPeerRefreshLoop(
                onSourcesRoute = false,
                readOnly = false,
                peersAvailable = true,
                sessionToken = token,
            ),
        )
        assertNull(
            "a connection that is not writable never refreshes",
            modularPeerRefreshLoop(
                onSourcesRoute = true,
                readOnly = true,
                peersAvailable = true,
                sessionToken = token,
            ),
        )
        assertNull(
            "an unavailable list never refreshes",
            modularPeerRefreshLoop(
                onSourcesRoute = true,
                readOnly = false,
                peersAvailable = false,
                sessionToken = token,
            ),
        )
        assertNull(
            "a state without a session never refreshes",
            modularPeerRefreshLoop(
                onSourcesRoute = true,
                readOnly = false,
                peersAvailable = true,
                sessionToken = null,
            ),
        )
    }

    @Test
    fun theReadOnlyAndListConditionsFollowTheDisplayedConnectionState() {
        assertEquals(
            MODULAR_PEER_REFRESH_INTERVAL_MS,
            loopFor(readyState())?.intervalMillis,
        )
        val reconnecting = readyState().let { ready ->
            ModularPilotState(
                sequence = 2L,
                view = ready.view.copy(
                    revision = 11L,
                    connection = ModularPilotConnection.Reconnecting(
                        pilotSnapshot(listOf(peer)),
                        ModularPilotFailure.Closed,
                    ),
                ),
                sessionToken = token,
            )
        }
        assertNull(
            "a connection that is not ready is read-only and never refreshes",
            loopFor(reconnecting),
        )
        assertNull(
            "a snapshot without a source list never refreshes",
            loopFor(readyState(peers = null)),
        )
        assertNull(
            "a displayed state without a session token never refreshes",
            loopFor(readyState(sessionToken = null)),
        )
    }

    @Test
    fun aRefreshThatPublishesANewRevisionDoesNotRestartTheLoop() {
        val beforeState = readyState(revision = 10L, sequence = 1L)
        val afterState = readyState(revision = 11L, sequence = 2L)

        val before = loopFor(beforeState)
        val after = loopFor(afterState)

        assertEquals(
            "a refreshed revision must not retrigger the loop before the interval",
            before,
            after,
        )
    }

    @Test
    fun aReplacedSessionRestartsTheLoopWithItsOwnToken() {
        val before = modularPeerRefreshLoop(
            onSourcesRoute = true,
            readOnly = false,
            peersAvailable = true,
            sessionToken = token,
        )
        val after = modularPeerRefreshLoop(
            onSourcesRoute = true,
            readOnly = false,
            peersAvailable = true,
            sessionToken = ModularSessionToken(8L),
        )

        assertNotEquals(before, after)
    }

    @Test
    fun aPeerReadRequiringReconnectDisablesPollingEvenWhenTheListIsStillVisible() {
        assertNull(
            modularPeerRefreshLoop(
                onSourcesRoute = true,
                readOnly = false,
                peersAvailable = true,
                sessionToken = token,
                peerReadRequiresReconnect = true,
            ),
        )
    }

    @Test
    fun theIntervalLeavesRoomForOneFullSessionRead() {
        assertTrue(
            "one peer-list read has a five-second session deadline, so the interval stays above it",
            MODULAR_PEER_REFRESH_INTERVAL_MS > 5_000L,
        )
        assertTrue(
            "the interval stays short enough for a new source to appear without a manual refresh",
            MODULAR_PEER_REFRESH_INTERVAL_MS <= 10_000L,
        )
    }

    @Test
    fun anUnsuccessfulReadStopsTheLoopUntilTheUserAsksForARefresh() = runTest {
        val resumes = Channel<Unit>(Channel.UNLIMITED)
        var refreshes = 0
        var waits = 0
        val job = launch {
            modularPeerRefreshLoopBody(
                intervalMillis = MODULAR_PEER_REFRESH_INTERVAL_MS,
                isBusy = { false },
                refresh = {
                    refreshes += 1
                    false
                },
                waitInterval = {
                    waits += 1
                    delay(it)
                },
                awaitResume = { resumes.receive() },
            )
        }
        advanceTimeBy(MODULAR_PEER_REFRESH_INTERVAL_MS * 3)

        assertEquals("a read that did not answer is never retried on its own", 1, refreshes)
        assertEquals("the loop waits for the user's refresh instead of an interval", 0, waits)

        resumes.trySend(Unit)
        advanceTimeBy(MODULAR_PEER_REFRESH_INTERVAL_MS * 3)

        assertEquals("the user's refresh resumes the loop after one interval", 2, refreshes)
        assertEquals(1, waits)
        job.cancel()
    }

    @Test
    fun aPendingWriteOwnsTheSessionSoNoReadIsSubmitted() = runTest {
        val resumes = Channel<Unit>(Channel.UNLIMITED)
        var busy = true
        var refreshes = 0
        val job = launch {
            modularPeerRefreshLoopBody(
                intervalMillis = MODULAR_PEER_REFRESH_INTERVAL_MS,
                isBusy = { busy },
                refresh = {
                    refreshes += 1
                    refreshes < 2
                },
                waitInterval = { delay(it) },
                awaitResume = { resumes.receive() },
            )
        }
        advanceTimeBy(MODULAR_PEER_REFRESH_INTERVAL_MS * 3)

        assertEquals("a tick that finds a pending write submits no read", 0, refreshes)

        busy = false
        advanceTimeBy(MODULAR_PEER_REFRESH_INTERVAL_MS * 3)

        assertEquals("the loop reads again once the session is free", 2, refreshes)
        job.cancel()
    }

    @Test
    fun aSuccessfulReadKeepsPollingOncePerInterval() = runTest {
        val scheduler = testScheduler
        val resumes = Channel<Unit>(Channel.UNLIMITED)
        val tickTimes = mutableListOf<Long>()
        var refreshes = 0
        val job = launch {
            modularPeerRefreshLoopBody(
                intervalMillis = MODULAR_PEER_REFRESH_INTERVAL_MS,
                isBusy = { false },
                refresh = {
                    refreshes += 1
                    tickTimes += scheduler.currentTime
                    refreshes < 3
                },
                waitInterval = { delay(it) },
                awaitResume = { resumes.receive() },
            )
        }
        advanceTimeBy(MODULAR_PEER_REFRESH_INTERVAL_MS * 5)

        assertEquals(3, refreshes)
        assertEquals(
            "the first read is immediate and every later read waits one interval",
            listOf(0L, MODULAR_PEER_REFRESH_INTERVAL_MS, MODULAR_PEER_REFRESH_INTERVAL_MS * 2),
            tickTimes,
        )
        job.cancel()
    }

    @Test
    fun aRefreshPressedWhileTheReadWasInFlightResumesTheParkedLoopAtOnce() = runTest {
        val manualRefreshes = MutableStateFlow(0L)
        val readStartedAt = manualRefreshes.value

        // The user presses refresh while the automatic read is still in flight.
        manualRefreshes.update { it + 1 }
        val job = launch { awaitManualRefresh(manualRefreshes, readStartedAt) }
        advanceUntilIdle()

        assertTrue("a press during the read resumes the parked loop at once", job.isCompleted)
        job.cancel()
    }

    @Test
    fun theLoopStaysParkedUntilTheUserAsksForARefresh() = runTest {
        val manualRefreshes = MutableStateFlow(0L)
        val readStartedAt = manualRefreshes.value

        val job = launch { awaitManualRefresh(manualRefreshes, readStartedAt) }
        advanceUntilIdle()
        assertFalse("no press, no resume", job.isCompleted)

        manualRefreshes.update { it + 1 }
        advanceUntilIdle()
        assertTrue("the press resumes the loop", job.isCompleted)
        job.cancel()
    }
}
