package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.FakePhoneLinkMonitor
import com.oppzippy.openscq30.features.phonelink.PhoneLinkMonitorCore
import com.oppzippy.openscq30.features.phonelink.PhoneLinkSignals
import com.oppzippy.openscq30.features.soundcoredevice.service.LegacySurfaceOwnership
import com.oppzippy.openscq30.lib.bindings.ModularAvailability
import com.oppzippy.openscq30.lib.bindings.ModularAvailabilityReason
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSoundMode
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_CONNECTING
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_LOST
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_READY
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_RECONNECTING
import com.oppzippy.openscq30.widget.SettingWidgetState
import com.oppzippy.openscq30.widget.toWidgetState
import io.mockk.every
import io.mockk.mockk
import java.io.IOException
import java.util.concurrent.atomic.AtomicInteger
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Tests of the one shared surface projection: the notification, the widget and the LDAC tile render the
 * same revision, a delayed revision of a replaced session never reaches a surface, a failing sink is
 * retried without freezing the surfaces, a Ready widget state cannot survive a process start, and no surface
 * representation can reveal a masked identifier.
 */
class ModularPilotSurfaceTest {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val service = ModularDeviceService(Dispatchers.IO) { FakeModularSessionBridge() }
    private val coordinator = AutoConnectCoordinator(
        session = service,
        isAutoConnectEnabled = { true },
        scope = scope,
    )

    @After
    fun close() {
        scope.cancel()
    }

    @Test
    fun aReadyRevisionMapsTheSameValuesForEverySurface() {
        val surface = view(revision = 4L, mode = ModularSoundMode.NORMAL, ldac = true).toSurface()
        val ready = surface as ModularPilotSurface.Ready
        assertEquals("A3954", ready.deviceLabel)
        assertEquals("04.29", ready.firmware)
        assertEquals(ModularPilotMode.NORMAL, ready.mode)
        assertEquals(10, ready.equalizerGains?.size)
        assertEquals(true, ready.ldac)
        assertTrue(ready.writable)

        val widgetState = surface.toWidgetState(revision = ModularPilotSurfaceRevision(7L, null))
        assertEquals(
            SettingWidgetState.Modular(
                deviceName = "A3954",
                firmware = "04.29",
                mode = ModularPilotMode.NORMAL.name,
                equalizerGains = List(10) { 0 },
                ldac = true,
                connection = MODULAR_CONNECTION_READY,
                sequence = 7L,
            ),
            widgetState,
        )

        ModularPilotTile.update(surface, sessionToken = null)
        assertEquals(
            ModularLdacTileState(enabled = true, writable = true, reason = null, viewRevision = 4L),
            ModularPilotTile.state.value,
        )
    }

    @Test
    fun reconnectingKeepsTheLastConfirmedValuesAndTheTypedCauseForTheWidget() {
        val failed = ModularSessionView(
            sessionToken = 2uL,
            revision = 5uL,
            generation = 2uL,
            connection = ModularConnection.Reconnecting(
                lastConfirmed = snapshot(mode = ModularSoundMode.NORMAL, ldac = true),
                failure = DISCONNECTED_FAILURE,
            ),
        ).toPilotView()
        val surface = ModularPilotState(sequence = 2L, view = failed).view.toSurface()
        val reconnecting = surface as ModularPilotSurface.Reconnecting
        assertEquals("A3954", reconnecting.deviceLabel)
        assertEquals(ModularPilotMode.NORMAL, reconnecting.mode)
        assertEquals(true, reconnecting.ldac)

        val widgetState = surface.toWidgetState(
            revision = ModularPilotSurfaceRevision(2L, null),
        ) as SettingWidgetState.Modular
        assertEquals(MODULAR_CONNECTION_RECONNECTING, widgetState.connection)
        assertEquals("A3954", widgetState.deviceName)
        assertEquals(ModularPilotMode.NORMAL.name, widgetState.mode)
        assertEquals(true, widgetState.ldac)
        assertEquals("TRANSPORT_DISCONNECTED", widgetState.failureCode)
        assertEquals(2L, widgetState.sequence)
    }

    @Test
    fun aLostRevisionCarriesTheRetryRevisionAndTheTypedCause() {
        val failed = ModularSessionView(
            sessionToken = 2uL,
            revision = 6uL,
            generation = 2uL,
            connection = ModularConnection.Failed(
                failure = DISCONNECTED_FAILURE,
                lastConfirmed = snapshot(),
            ),
        ).toPilotView()
        val surface = ModularPilotState(sequence = 3L, view = failed).view.toSurface()
        val lost = surface as ModularPilotSurface.Lost
        assertEquals("A3954", lost.deviceLabel)
        assertEquals(
            ModularPilotFailure.Transport(
                stage = ModularPilotIoStage.RECEIVE,
                failure = ModularPilotTransportFailure.DISCONNECTED,
            ),
            lost.failure,
        )

        val widgetState = surface.toWidgetState(
            revision = ModularPilotSurfaceRevision(3L, null),
        ) as SettingWidgetState.Modular
        assertEquals(MODULAR_CONNECTION_LOST, widgetState.connection)
        assertEquals("TRANSPORT_DISCONNECTED", widgetState.failureCode)
        val json = Json.encodeToString<SettingWidgetState>(widgetState)
        assertFalse(
            "a lost widget state must not carry an identifier: $json",
            MAC_ADDRESS.containsMatchIn(json) || json.contains("DEMO"),
        )
    }

    @Test
    fun theInactiveWidgetStateCarriesNoDeviceIdentifier() {
        val inactive = ModularPilotSurface.Inactive.toWidgetState(revision = ModularPilotSurfaceRevision(1L, null))
        assertEquals(SettingWidgetState.Disconnected(pairedDevices = emptyList()), inactive)
        val json = Json.encodeToString<SettingWidgetState>(inactive)
        assertFalse(
            "the inactive widget state must not carry a Bluetooth address: $json",
            MAC_ADDRESS.containsMatchIn(json),
        )
        assertFalse("the inactive widget state must not carry a serial number", json.contains("DEMO"))
    }

    @Test
    fun aConnectingRevisionWithoutAModelKeepsTheNullFallbackNameForTheWidget() {
        val widgetState = ModularPilotSurface.Connecting(deviceLabel = null).toWidgetState(
            revision = ModularPilotSurfaceRevision(4L, null),
        )
        assertEquals(
            SettingWidgetState.Modular(
                deviceName = null,
                connection = MODULAR_CONNECTION_CONNECTING,
                sequence = 4L,
            ),
            widgetState,
        )
    }

    @Test
    fun aReadOnlyLdacFlagKeepsTheTileValueAndItsReason() {
        val surface = view(
            revision = 2L,
            ldacAvailability = ModularAvailability.ReadOnly(ModularAvailabilityReason.WRITE_NOT_ADMITTED),
        ).toSurface()
        ModularPilotTile.update(surface, sessionToken = null)
        assertEquals(
            ModularLdacTileState(
                enabled = false,
                writable = false,
                reason = ModularPilotAvailabilityReason.WRITE_NOT_ADMITTED,
                viewRevision = 2L,
            ),
            ModularPilotTile.state.value,
        )
        ModularPilotTile.update(ModularPilotSurface.Inactive, sessionToken = null)
        assertNull(ModularPilotTile.state.value)
    }

    @Test
    fun theProjectionNeverCarriesADeviceIdentifier() {
        val surface = view(revision = 1L).toSurface()
        val widgetState = surface.toWidgetState(revision = ModularPilotSurfaceRevision(1L, null))
        val representation = listOf(
            surface.toString(),
            widgetState.toString(),
            Json.encodeToString<SettingWidgetState>(widgetState),
        ).joinToString("\n")
        assertFalse(
            "a surface representation must not contain a Bluetooth address: $representation",
            MAC_ADDRESS.containsMatchIn(representation),
        )
        assertFalse(
            "a surface representation must not contain a serial number: $representation",
            representation.contains("DEMO0000000"),
        )
        assertEquals("A3954", (surface as ModularPilotSurface.Ready).deviceLabel)
    }

    @Test
    fun theTypedFailureJournalCarriesNoDeviceIdentifier() {
        val failure = ModularPilotFailure.Transport(
            stage = ModularPilotIoStage.RECEIVE,
            failure = ModularPilotTransportFailure.DISCONNECTED,
        )
        val representation = listOf(
            failure.toString(),
            view(revision = 1L).toString(),
            ModularPilotState(sequence = 1L, view = view(revision = 1L)).toString(),
        ).joinToString("\n")
        assertFalse(
            "the copyable typed failure must not contain a Bluetooth address: $representation",
            MAC_ADDRESS.containsMatchIn(representation),
        )
        assertFalse(
            "the copyable typed failure must not contain a serial number: $representation",
            representation.contains("DEMO0000000"),
        )
    }

    @Test
    fun anUnknownModelFallsBackWithoutAnIdentifier() {
        val surface = ModularPilotSurface.Ready(
            deviceLabel = null,
            firmware = null,
            mode = null,
            equalizerGains = null,
            ldac = null,
            ldacAvailability = null,
            writable = false,
        )
        val state = surface.toWidgetState(
            revision = ModularPilotSurfaceRevision(5L, null),
        ) as SettingWidgetState.Modular
        assertNull("the widget fallback name is localized, the state carries no identifier", state.deviceName)
        val json = Json.encodeToString<SettingWidgetState>(state)
        assertFalse(
            "a fallback surface state must not carry an identifier: $json",
            MAC_ADDRESS.containsMatchIn(json) || json.contains("DEMO"),
        )
    }

    @Test
    fun aDelayedRevisionWithAnOlderSequenceNeverReachesASurface() = runBlocking {
        val sink = RecordingSurfaceSink()
        val presenter = testPresenter(coordinator, scope, sink)

        presenter.present(state(sequence = 5L, mode = ModularSoundMode.NORMAL))
        presenter.present(state(sequence = 4L, mode = ModularSoundMode.TRANSPARENCY))

        assertEquals(1, sink.surfaces.size)
        assertEquals(ModularPilotMode.NORMAL, (sink.surfaces.single() as ModularPilotSurface.Ready).mode)
        assertEquals(5L, sink.sequences.single())
    }

    @Test
    fun aReplacedSessionThatRestartsItsGenerationIsStillAccepted() = runBlocking {
        val sink = RecordingSurfaceSink()
        val presenter = testPresenter(coordinator, scope, sink)

        presenter.present(state(sequence = 8L, view = view(revision = 1L, generation = 2L)))
        presenter.present(state(sequence = 9L, view = view(revision = 1L, generation = 1L, model = "A3062")))

        assertEquals(2, sink.surfaces.size)
        assertEquals("A3062", (sink.surfaces.last() as ModularPilotSurface.Ready).deviceLabel)
        assertEquals(listOf(8L, 9L), sink.sequences)
    }

    @Test
    fun aFailedSinkIsRetriedWithoutANewRevision() = runBlocking {
        val delivered = mutableListOf<Pair<ModularPilotSurface, Long>>()
        val attempts = AtomicInteger()
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                if (attempts.getAndIncrement() == 0) {
                    error("the system surface is temporarily unavailable")
                }
                delivered += surface to revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = testPresenterWithSink(sink)
        presenter.present(state(sequence = 1L, mode = ModularSoundMode.NORMAL))
        awaitSink { delivered.isNotEmpty() }
        assertEquals(1L, delivered.single().second)
        assertEquals(ModularPilotMode.NORMAL, (delivered.single().first as ModularPilotSurface.Ready).mode)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun aSkippedPublicationIsRetriedWithoutAnotherRevision() = runTest {
        val delivered = mutableListOf<Long>()
        var attempts = 0
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                if (attempts++ == 0) return false
                delivered += revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = ModularPilotSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = backgroundScope,
            retryDelayMillis = 10L,
        )

        presenter.present(state(sequence = 4L))
        advanceTimeBy(11L)

        assertEquals(listOf(4L), delivered)
    }

    @Test
    fun consecutiveFailuresKeepOnlyTheLatestPendingRevision() = runBlocking {
        val delivered = mutableListOf<Pair<ModularPilotSurface, Long>>()
        val attempts = AtomicInteger()
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                if (attempts.getAndIncrement() < 2) {
                    error("the system surface is temporarily unavailable")
                }
                delivered += surface to revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = testPresenterWithSink(sink)
        presenter.present(state(sequence = 1L, mode = ModularSoundMode.NORMAL))
        presenter.present(state(sequence = 2L, mode = ModularSoundMode.NOISE_CANCELING))

        awaitSink { delivered.isNotEmpty() }
        assertEquals("the newer revision replaces the pending one", 2L, delivered.single().second)
        assertFalse("the superseded revision must not be delivered", delivered.any { it.second == 1L })
    }

    @Test
    fun aFailedRetrySchedulesAnotherAttempt() = runBlocking {
        val attempts = AtomicInteger()
        val delivered = mutableListOf<Long>()
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                if (attempts.getAndIncrement() < 3) {
                    error("the system surface is temporarily unavailable")
                }
                delivered += revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = testPresenterWithSink(sink)
        presenter.present(state(sequence = 4L, mode = ModularSoundMode.NORMAL))

        awaitSink { delivered.isNotEmpty() }
        assertTrue("a failed retry must schedule the next attempt: ${attempts.get()}", attempts.get() >= 4)
    }

    @Test
    fun anOwnerChangeOnTheSameRevisionIsRepublished() = runBlocking {
        val delivered = mutableListOf<Pair<ModularPilotSurface, Long>>()
        var failNext = true
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                if (failNext) {
                    failNext = false
                    error("the system surface is temporarily unavailable")
                }
                delivered += surface to revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = testPresenterWithSink(sink)
        val current = state(sequence = 6L, mode = ModularSoundMode.NORMAL)
        presenter.present(current, legacyActive = true)
        presenter.present(current, legacyActive = false)

        awaitSink { delivered.isNotEmpty() }
        val (surface, sequence) = delivered.single()
        assertEquals(6L, sequence)
        assertTrue("the latest legacy-owner state is retried: $surface", surface is ModularPilotSurface.Ready)
    }

    @Test
    fun aFailedDeliveryDoesNotAdvanceTheDeliveredSequence() = runBlocking {
        var failNext = true
        val delivered = mutableListOf<Long>()
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                if (failNext) {
                    failNext = false
                    error("the system surface is temporarily unavailable")
                }
                delivered += revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = ModularPilotSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = scope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
        )
        presenter.present(state(sequence = 1L))
        // The failed revision is not marked delivered, so a newer revision is accepted immediately.
        presenter.present(state(sequence = 2L))
        awaitSink { delivered.contains(2L) }
        assertFalse("the rejected revision must not be delivered after a newer one", delivered.contains(1L))
    }

    @Test
    fun aFailedOwnerReleaseOnTheDeliveredRevisionIsRetried() = runBlocking {
        val delivered = mutableListOf<Pair<ModularPilotSurface, Long>>()
        var failNext = false
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                if (failNext) {
                    failNext = false
                    error("the system surface is temporarily unavailable")
                }
                delivered += surface to revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = testPresenterWithSink(sink)
        val current = state(sequence = 6L, mode = ModularSoundMode.NORMAL)
        presenter.present(current, legacyActive = true)
        assertEquals(ModularPilotSurface.Suppressed, delivered.single().first)

        // The revision is already delivered as Suppressed; the first modular publication after the legacy
        // service stopped fails and must not be dropped by the delivered sequence.
        failNext = true
        presenter.present(current, legacyActive = false)

        awaitSink { delivered.size == 2 }
        assertEquals(listOf(6L, 6L), delivered.map { it.second })
        assertTrue(
            "the retry must use the released legacy owner: $delivered",
            delivered.last().first is ModularPilotSurface.Ready,
        )
    }

    @Test
    fun theRetryUsesTheLatestOwnerOfTheSameRevision() = runBlocking {
        val delivered = mutableListOf<Pair<ModularPilotSurface, Long>>()
        var failures = 2
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                if (failures > 0) {
                    failures -= 1
                    error("the system surface is temporarily unavailable")
                }
                delivered += surface to revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = testPresenterWithSink(sink)
        val current = state(sequence = 6L, mode = ModularSoundMode.NORMAL)
        presenter.present(current, legacyActive = true)
        presenter.present(current, legacyActive = false)

        awaitSink { delivered.isNotEmpty() }
        assertEquals(6L, delivered.single().second)
        assertTrue(
            "the pending pair must use the latest owner: $delivered",
            delivered.single().first is ModularPilotSurface.Ready,
        )
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun aLegacyRestartInvalidatesThePendingModularPublication() = runTest {
        val delivered = mutableListOf<ModularPilotSurface>()
        var failNext = false
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                if (failNext) {
                    failNext = false
                    error("the system surface is temporarily unavailable")
                }
                delivered += surface
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = ModularPilotSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = backgroundScope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
        )
        val current = state(sequence = 6L)
        presenter.present(current, legacyActive = true)

        failNext = true
        presenter.present(current, legacyActive = false)
        presenter.present(current, legacyActive = true)
        advanceTimeBy(11L)

        assertEquals(listOf(ModularPilotSurface.Suppressed, ModularPilotSurface.Suppressed), delivered)
    }

    @Test
    fun aFailureQueuedDuringTheLastRetryStartsItsOwnRetry() = runBlocking {
        val retryStarted = CompletableDeferred<Unit>()
        val releaseRetry = CompletableDeferred<Unit>()
        val newerDelivered = CompletableDeferred<Unit>()
        var firstAttempts = 0
        var newerAttempts = 0
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                if (revision.sequence == 1L) {
                    if (firstAttempts++ == 0) error("the first publication failed")
                    retryStarted.complete(Unit)
                    releaseRetry.await()
                } else {
                    if (newerAttempts++ == 0) error("the newer publication failed")
                    newerDelivered.complete(Unit)
                }
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = testPresenterWithSink(sink)
        presenter.present(state(sequence = 1L))
        withTimeout(5.seconds) {
            retryStarted.await()
            // The waiting publication resumes inline when the successful retry releases the delivery lock.
            val newer = async(Dispatchers.Unconfined) { presenter.present(state(sequence = 2L)) }
            releaseRetry.complete(Unit)
            newer.await()
            newerDelivered.await()
        }
    }

    @Test
    fun aLateRetryNeverOverwritesANewerRevision() = runBlocking {
        val delivered = mutableListOf<Long>()
        val newerEntered = CompletableDeferred<Unit>()
        val releaseNewer = CompletableDeferred<Unit>()
        var failedFirstRevision = false
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                if (revision.sequence == 1L && !failedFirstRevision) {
                    failedFirstRevision = true
                    error("the system surface is temporarily unavailable")
                }
                if (revision.sequence == 2L) {
                    newerEntered.complete(Unit)
                    releaseNewer.await()
                }
                delivered += revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = ModularPilotSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = scope,
            logger = { _, _ -> },
            retryDelayMillis = 300L,
        )
        // Revision 1 is pending; the retry is scheduled after a delay.
        presenter.present(state(sequence = 1L, mode = ModularSoundMode.NORMAL))
        val newer = async { presenter.present(state(sequence = 2L, mode = ModularSoundMode.NOISE_CANCELING)) }
        withTimeout(5.seconds) { newerEntered.await() }
        // The pending retry of revision 1 now selects its pair while revision 2 holds the delivery lock.
        delay(500)
        releaseNewer.complete(Unit)
        newer.await()
        // A late retry of the superseded revision must not be delivered after the newer one.
        delay(400)

        assertEquals(listOf(2L), delivered)
    }

    @Test
    fun theLegacyServiceSuppressesTheModularSurfacesAndReleasesThemAgain() = runBlocking {
        val sink = RecordingSurfaceSink()
        val presenter = testPresenter(coordinator, scope, sink)
        val current = state(sequence = 3L, mode = ModularSoundMode.NORMAL)

        presenter.present(current, legacyActive = true)
        assertEquals(ModularPilotSurface.Suppressed, sink.surfaces.single())

        // The same revision is presented again once the legacy service stops; the sequence alone does not
        // hide the transition.
        presenter.present(current, legacyActive = false)
        assertEquals(2, sink.surfaces.size)
        assertTrue(sink.surfaces.last() is ModularPilotSurface.Ready)
    }

    @Test
    fun thePresenterClearsStaleModularSurfacesBeforeTheFirstRevision() = runBlocking {
        val sink = RecordingSurfaceSink()
        val presenter = testPresenter(coordinator, scope, sink)
        presenter.ensureStarted()
        awaitSink { sink.resetCount == 1 }
        // The reset clears only the persisted modular state, and never waits for a session revision to run.
        assertEquals("reset", sink.events.first())
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun widgetConfigurationUsesTheCurrentRevisionWithoutAnotherSessionUpdate() = runTest {
        val ownership = LegacySurfaceOwnership()
        val ready = state(sequence = 4L)
        val readyCoordinator = mockk<AutoConnectCoordinator> {
            every { pilotState } returns MutableStateFlow(ready)
        }
        val sink = RecordingSurfaceSink()
        val presenter = ModularPilotSurfacePresenter(
            coordinator = readyCoordinator,
            sink = sink,
            scope = backgroundScope,
            legacyOwnership = ownership.state,
        )
        presenter.ensureStarted()
        runCurrent()

        val widgetStates = mutableListOf<SettingWidgetState>()
        val publish: suspend (ModularPilotSurface, ModularPilotSurfaceRevision) -> Boolean = { surface, revision ->
            widgetStates += surface.toWidgetState(revision)
            true
        }
        var legacyPublications = 0
        presenter.initializeWidget(publish) { legacyPublications++ }
        assertEquals(4L, (widgetStates.single() as SettingWidgetState.Modular).sequence)
        assertEquals(listOf(4L), sink.sequences)
        assertEquals(0, legacyPublications)

        ownership.acquire()
        presenter.initializeWidget(publish) { legacyPublications++ }
        assertEquals(1, widgetStates.size)
        assertEquals(1, legacyPublications)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun aCollectorWaitingForWidgetConfigurationPublishesTheLatestRevision() = runTest {
        val states = MutableStateFlow(state(sequence = 1L))
        val readyCoordinator = mockk<AutoConnectCoordinator> {
            every { pilotState } returns states
        }
        val releaseRetry = CompletableDeferred<Unit>()
        val delivered = mutableListOf<Long>()
        var attempts = 0
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                if (attempts++ == 0) return false
                if (revision.sequence == 1L) releaseRetry.await()
                delivered += revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = ModularPilotSurfacePresenter(
            coordinator = readyCoordinator,
            sink = sink,
            scope = backgroundScope,
            retryDelayMillis = 10L,
        )
        presenter.ensureStarted()
        runCurrent()
        advanceTimeBy(10L)
        runCurrent()
        assertEquals(2, attempts)

        val configuration = launch {
            presenter.initializeWidget(
                publish = { _, revision ->
                    delivered += revision.sequence
                    true
                },
                publishLegacy = { error("the pilot owns the widget") },
            )
        }
        runCurrent()
        assertFalse(configuration.isCompleted)

        states.value = state(sequence = 2L)
        runCurrent()
        states.value = state(sequence = 3L)
        runCurrent()
        releaseRetry.complete(Unit)
        runCurrent()
        configuration.join()

        assertEquals(listOf(1L, 3L, 3L), delivered)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun aRuntimeRetryReadsTheNewRevisionBeforeTheCollectorRuns() = runTest {
        val states = MutableStateFlow(state(sequence = 1L))
        val readyCoordinator = mockk<AutoConnectCoordinator> {
            every { pilotState } returns states
        }
        val attempted = mutableListOf<Long>()
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
                attempted += revision.sequence
                return attempted.size > 1
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = ModularPilotSurfacePresenter(
            coordinator = readyCoordinator,
            sink = sink,
            scope = backgroundScope,
            retryDelayMillis = 10L,
        )
        presenter.ensureStarted()
        runCurrent()
        assertEquals(listOf(1L), attempted)

        advanceTimeBy(10L)
        states.value = state(sequence = 2L)
        runCurrent()

        assertEquals(listOf(1L, 2L), attempted)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun aFailedFirstWidgetWriteNeedsAnAddressedRetryAfterDisconnect() = runTest {
        val states = MutableStateFlow(state(sequence = 1L))
        val readyCoordinator = mockk<AutoConnectCoordinator> {
            every { pilotState } returns states
        }
        val sink = RecordingSurfaceSink()
        val presenter = testPresenter(readyCoordinator, backgroundScope, sink)
        val rendered = mutableListOf<String>()
        val publishLegacy: suspend () -> Unit = { rendered += "Disconnected" }

        // DataStore rejected the transaction before the widget had any persisted state.
        assertEquals(
            false,
            presenter.initializeWidget(
                publish = { _, _ -> throw IOException("the widget state could not be saved") },
                publishLegacy = publishLegacy,
            ),
        )
        states.value = state(sequence = 2L, closedView(revision = 2uL).toPilotView())
        advanceTimeBy(11L)
        assertTrue(sink.sequences.isEmpty())
        assertTrue(rendered.isEmpty())

        assertEquals(
            true,
            presenter.initializeWidget(
                publish = { _, _ -> error("the pilot is inactive") },
                publishLegacy = publishLegacy,
            ),
        )
        assertEquals(listOf("Disconnected"), rendered)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun aWholeLegacyHandoverBetweenCollectorTurnsRepublishesTheSameRevision() = runTest {
        val ownership = LegacySurfaceOwnership()
        val sink = RecordingSurfaceSink()
        val ready = state(sequence = 4L)
        val readyCoordinator = mockk<AutoConnectCoordinator> {
            every { pilotState } returns MutableStateFlow(ready)
        }
        val presenter = ModularPilotSurfacePresenter(
            coordinator = readyCoordinator,
            sink = sink,
            scope = backgroundScope,
            legacyOwnership = ownership.state,
        )
        presenter.ensureStarted()
        runCurrent()
        assertEquals(listOf(4L), sink.sequences)

        ownership.acquire()
        ownership.releaseAfter { }
        runCurrent()

        assertEquals(listOf(4L, 4L), sink.sequences)
        assertTrue(sink.surfaces.all { it is ModularPilotSurface.Ready })
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun theSurfacesStaySuppressedUntilTheLastLegacyWidgetCleanupFinishes() = runTest {
        val ownership = LegacySurfaceOwnership()
        val sink = RecordingSurfaceSink()
        val presenter = ModularPilotSurfacePresenter(
            coordinator = AutoConnectCoordinator(
                session = service,
                isAutoConnectEnabled = { true },
                scope = backgroundScope,
            ),
            sink = sink,
            scope = backgroundScope,
            legacyOwnership = ownership.state,
        )
        ownership.acquire()
        presenter.ensureStarted()
        runCurrent()

        val finishFirstCleanup = CompletableDeferred<Unit>()
        val firstStop = backgroundScope.async {
            ownership.releaseAfter { finishFirstCleanup.await() }
        }
        advanceTimeBy(1_000L)
        assertEquals(listOf(ModularPilotSurface.Suppressed), sink.surfaces)

        ownership.acquire()
        finishFirstCleanup.complete(Unit)
        firstStop.await()
        runCurrent()
        assertEquals(listOf(ModularPilotSurface.Suppressed), sink.surfaces)

        ownership.releaseAfter { }
        runCurrent()
        assertEquals(listOf(ModularPilotSurface.Suppressed, ModularPilotSurface.Inactive), sink.surfaces)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun aPhoneLinkLossMakesReadySurfacesReadOnlyUntilANewReadySession() = runTest {
        val sink = RecordingSurfaceSink()
        val monitor = FakePhoneLinkMonitor(
            PhoneLinkSignals(BluetoothAccess.Ready, profileAddresses = setOf("AA:BB:CC:DD:EE:FF")),
        )
        val ready = MutableStateFlow(phoneLinkReady(sequence = 4L, token = 1L))
        val coordinator = mockk<AutoConnectCoordinator> {
            every { pilotState } returns ready
            every { activeTargetAddress() } returns "AA:BB:CC:DD:EE:FF"
        }
        val presenter = ModularPilotSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = backgroundScope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
            phoneLinkMonitor = monitor,
        )
        presenter.ensureStarted()
        runCurrent()
        assertTrue((sink.surfaces.last() as ModularPilotSurface.Ready).writable)

        monitor.signals.value = PhoneLinkSignals(BluetoothAccess.Off)
        runCurrent()
        assertFalse((sink.surfaces.last() as ModularPilotSurface.Ready).writable)

        monitor.signals.value = PhoneLinkSignals(
            BluetoothAccess.Ready,
            profileAddresses = setOf("AA:BB:CC:DD:EE:FF"),
        )
        runCurrent()
        assertFalse(
            "the pre-loss Ready revision stays read-only",
            (sink.surfaces.last() as ModularPilotSurface.Ready).writable,
        )

        ready.value = phoneLinkReady(sequence = 5L, token = 2L)
        runCurrent()
        assertTrue(
            "a new Ready session clears the block",
            (sink.surfaces.last() as ModularPilotSurface.Ready).writable,
        )
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun anAclDisconnectMakesEveryReadySurfaceReadOnlyUntilANewReadySession() = runTest {
        val sink = RecordingSurfaceSink()
        val core = PhoneLinkMonitorCore().apply {
            applyScan(BluetoothAccess.Ready, setOf("AA:BB:CC:DD:EE:FF"))
            onAclConnected("AA:BB:CC:DD:EE:FF")
        }
        val monitor = FakePhoneLinkMonitor(core.snapshot.value)
        val ready = MutableStateFlow(phoneLinkReady(sequence = 4L, token = 1L))
        val coordinator = mockk<AutoConnectCoordinator> {
            every { pilotState } returns ready
            every { activeTargetAddress() } returns "AA:BB:CC:DD:EE:FF"
        }
        val presenter = ModularPilotSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = backgroundScope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
            phoneLinkMonitor = monitor,
        )
        presenter.ensureStarted()
        runCurrent()
        assertTrue((sink.surfaces.last() as ModularPilotSurface.Ready).writable)

        // The RFCOMM socket has not reported EOF yet: only the physical event says the link is gone.
        core.onAclDisconnected("AA:BB:CC:DD:EE:FF")
        monitor.signals.value = core.snapshot.value
        runCurrent()
        assertFalse(
            "the explicit ACL disconnect makes the ready surface read-only",
            (sink.surfaces.last() as ModularPilotSurface.Ready).writable,
        )

        // The link returns, but the former Ready revision is not a fresh synchronization.
        core.applyScan(BluetoothAccess.Ready, setOf("AA:BB:CC:DD:EE:FF"))
        monitor.signals.value = core.snapshot.value
        runCurrent()
        assertFalse(
            "the pre-loss Ready revision stays read-only",
            (sink.surfaces.last() as ModularPilotSurface.Ready).writable,
        )

        ready.value = phoneLinkReady(sequence = 5L, token = 1L)
        runCurrent()
        assertFalse(
            "a local revision from the former session stays read-only",
            (sink.surfaces.last() as ModularPilotSurface.Ready).writable,
        )

        ready.value = phoneLinkReady(sequence = 6L, token = 2L)
        runCurrent()
        assertTrue(
            "a new Ready session clears the block",
            (sink.surfaces.last() as ModularPilotSurface.Ready).writable,
        )
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun anUnpublishedAclDisconnectBlocksTheSurfaceGateAndStillAllowsDisconnectAndRetry() = runTest {
        val address = "synthetic-surface-target"
        val sink = RecordingSurfaceSink()
        val core = PhoneLinkMonitorCore().apply {
            applyScan(BluetoothAccess.Ready, setOf(address))
            onAclConnected(address)
        }
        val monitor = FakePhoneLinkMonitor(core.snapshot.value)
        val ready = MutableStateFlow(phoneLinkReady(sequence = 4L, token = 1L))
        val coordinator = mockk<AutoConnectCoordinator> {
            every { pilotState } returns ready
            every { activeTargetAddress() } returns address
        }
        val presenter = ModularPilotSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = backgroundScope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
            phoneLinkMonitor = monitor,
        )
        presenter.ensureStarted()
        runCurrent()
        assertFalse(presenter.isControlBlocked())
        assertTrue((sink.surfaces.last() as ModularPilotSurface.Ready).writable)

        // The monitor publishes the physical disconnect; the presenter has not republished the surface.
        core.onAclDisconnected(address)
        monitor.signals.value = core.snapshot.value
        assertTrue("the live gate sees the loss before the surface is republished", presenter.isControlBlocked())
        assertTrue(
            "the previously published surface is still writable",
            (sink.surfaces.last() as ModularPilotSurface.Ready).writable,
        )

        var writes = 0
        var disconnects = 0
        var retries = 0
        val handler = ModularPilotActionHandler(
            currentSequence = { ready.value.sequence },
            currentViewRevision = { ready.value.view.revision },
            currentSessionGeneration = { ready.value.sessionToken?.generation },
            processId = ModularPilotProcess.id,
            disconnect = { disconnects += 1 },
            retry = { retries += 1 },
            quickPreset = { writes += 1 },
            setSetting = { writes += 1 },
            writesBlocked = { presenter.isControlBlocked() },
            timeoutMillis = 1_000L,
        )
        fun request(action: ModularPilotAction) = ModularPilotActionRequest(
            action = action,
            sequence = ready.value.sequence,
            processId = ModularPilotProcess.id,
        )
        assertEquals(
            ModularPilotActionHandler.Result.Ignored(ModularPilotActionHandler.Reason.PHONE_LINK),
            handler.handle(request(ModularPilotAction.SET_SETTING)),
        )
        assertEquals(
            ModularPilotActionHandler.Result.Ignored(ModularPilotActionHandler.Reason.PHONE_LINK),
            handler.handle(request(ModularPilotAction.QUICK_PRESET)),
        )
        assertEquals("a blocked phone link sends no write or preset action", 0, writes)
        assertEquals(
            ModularPilotActionHandler.Result.Accepted,
            handler.handle(request(ModularPilotAction.DISCONNECT)),
        )
        assertEquals(
            ModularPilotActionHandler.Result.Accepted,
            handler.handle(request(ModularPilotAction.RETRY)),
        )
        assertEquals(1, disconnects)
        assertEquals(1, retries)

        // The link returns and a new Ready session admits a write again.
        core.onAclConnected(address)
        monitor.signals.value = core.snapshot.value
        ready.value = phoneLinkReady(sequence = 5L, token = 2L)
        runCurrent()
        assertFalse(presenter.isControlBlocked())
        assertEquals(
            ModularPilotActionHandler.Result.Accepted,
            handler.handle(request(ModularPilotAction.SET_SETTING)),
        )
        assertEquals(1, writes)
    }

    private suspend fun awaitSink(predicate: () -> Boolean) = withTimeout(5.seconds) {
        while (!predicate()) {
            delay(5)
        }
    }

    private fun testPresenterWithSink(sink: ModularPilotSurfaceSink): ModularPilotSurfacePresenter =
        ModularPilotSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = scope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
        )

    private fun state(sequence: Long, view: ModularPilotView): ModularPilotState = ModularPilotState(sequence, view)

    private fun state(sequence: Long, mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING): ModularPilotState =
        ModularPilotState(sequence, view(revision = sequence, mode = mode))

    private fun phoneLinkReady(sequence: Long, token: Long) = ModularPilotState(
        sequence = sequence,
        view = view(revision = sequence, generation = token),
        sessionToken = ModularSessionToken(token),
    )

    private fun view(
        revision: Long,
        generation: Long = 1L,
        mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING,
        ldac: Boolean = false,
        ldacAvailability: ModularAvailability = ModularAvailability.Available,
        model: String = "A3954",
    ): ModularPilotView = ModularSessionView(
        sessionToken = generation.toULong(),
        revision = revision.toULong(),
        generation = generation.toULong(),
        connection = ModularConnection.Ready(
            snapshot(
                mode = mode,
                position = if (mode == ModularSoundMode.NORMAL) 6 else 11,
                ldac = ldac,
                ldacAvailability = ldacAvailability,
                model = model,
            ),
        ),
    ).toPilotView()

    private companion object {
        val MAC_ADDRESS = Regex("([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}")
    }
}
