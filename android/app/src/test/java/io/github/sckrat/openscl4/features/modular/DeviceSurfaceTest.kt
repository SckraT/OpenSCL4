package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.features.phonelink.FakePhoneLinkMonitor
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkMonitorCore
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkSignals
import io.github.sckrat.openscl4.lib.bindings.ModularAvailability
import io.github.sckrat.openscl4.lib.bindings.ModularAvailabilityReason
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularSessionView
import io.github.sckrat.openscl4.lib.bindings.ModularSoundMode
import io.github.sckrat.openscl4.widget.MODULAR_CONNECTION_CONNECTING
import io.github.sckrat.openscl4.widget.MODULAR_CONNECTION_LOST
import io.github.sckrat.openscl4.widget.MODULAR_CONNECTION_READY
import io.github.sckrat.openscl4.widget.MODULAR_CONNECTION_RECONNECTING
import io.github.sckrat.openscl4.widget.SettingWidgetState
import io.github.sckrat.openscl4.widget.toWidgetState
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
class DeviceSurfaceTest {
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
        val ready = surface as DeviceSurface.Ready
        assertEquals("A3954", ready.deviceLabel)
        assertEquals("04.29", ready.firmware)
        assertEquals(SessionMode.NORMAL, ready.mode)
        assertEquals(10, ready.equalizerGains?.size)
        assertEquals(true, ready.ldac)
        assertTrue(ready.writable)

        val widgetState = surface.toWidgetState(revision = DeviceSurfaceRevision(7L, null))
        assertEquals(
            SettingWidgetState.Modular(
                publicationProcess = DeviceActionProcess.id,
                deviceName = "A3954",
                firmware = "04.29",
                mode = SessionMode.NORMAL.name,
                equalizerGains = List(10) { 0 },
                ldac = true,
                connection = MODULAR_CONNECTION_READY,
                sequence = 7L,
            ),
            widgetState,
        )

        DeviceTile.update(surface, sessionToken = null)
        assertEquals(
            ModularLdacTileState(enabled = true, writable = true, reason = null, snapshotRevision = 4L),
            DeviceTile.state.value,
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
        ).toSessionView()
        val surface = DeviceSessionState(sequence = 2L, view = failed).view.toSurface()
        val reconnecting = surface as DeviceSurface.Reconnecting
        assertEquals("A3954", reconnecting.deviceLabel)
        assertEquals(SessionMode.NORMAL, reconnecting.mode)
        assertEquals(true, reconnecting.ldac)

        val widgetState = surface.toWidgetState(
            revision = DeviceSurfaceRevision(2L, null),
        ) as SettingWidgetState.Modular
        assertEquals(MODULAR_CONNECTION_RECONNECTING, widgetState.connection)
        assertEquals("A3954", widgetState.deviceName)
        assertEquals(SessionMode.NORMAL.name, widgetState.mode)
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
        ).toSessionView()
        val surface = DeviceSessionState(sequence = 3L, view = failed).view.toSurface()
        val lost = surface as DeviceSurface.Lost
        assertEquals("A3954", lost.deviceLabel)
        assertEquals(
            SessionFailure.Transport(
                stage = SessionIoStage.RECEIVE,
                failure = SessionTransportFailure.DISCONNECTED,
            ),
            lost.failure,
        )

        val widgetState = surface.toWidgetState(
            revision = DeviceSurfaceRevision(3L, null),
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
        val inactive = DeviceSurface.Inactive.toWidgetState(revision = DeviceSurfaceRevision(1L, null))
        assertEquals(SettingWidgetState.Disconnected(1L, DeviceActionProcess.id), inactive)
        val json = Json.encodeToString<SettingWidgetState>(inactive)
        assertFalse(
            "the inactive widget state must not carry a Bluetooth address: $json",
            MAC_ADDRESS.containsMatchIn(json),
        )
        assertFalse("the inactive widget state must not carry a serial number", json.contains("DEMO"))
    }

    @Test
    fun aConnectingRevisionWithoutAModelKeepsTheNullFallbackNameForTheWidget() {
        val widgetState = DeviceSurface.Connecting(deviceLabel = null).toWidgetState(
            revision = DeviceSurfaceRevision(4L, null),
        )
        assertEquals(
            SettingWidgetState.Modular(
                publicationProcess = DeviceActionProcess.id,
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
        DeviceTile.update(surface, sessionToken = null)
        assertEquals(
            ModularLdacTileState(
                enabled = false,
                writable = false,
                reason = SessionAvailabilityReason.WRITE_NOT_ADMITTED,
                snapshotRevision = 2L,
            ),
            DeviceTile.state.value,
        )
        DeviceTile.update(DeviceSurface.Inactive, sessionToken = null)
        assertNull(DeviceTile.state.value)
    }

    @Test
    fun theProjectionNeverCarriesADeviceIdentifier() {
        val surface = view(revision = 1L).toSurface()
        val widgetState = surface.toWidgetState(revision = DeviceSurfaceRevision(1L, null))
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
        assertEquals("A3954", (surface as DeviceSurface.Ready).deviceLabel)
    }

    @Test
    fun theTypedFailureJournalCarriesNoDeviceIdentifier() {
        val failure = SessionFailure.Transport(
            stage = SessionIoStage.RECEIVE,
            failure = SessionTransportFailure.DISCONNECTED,
        )
        val representation = listOf(
            failure.toString(),
            view(revision = 1L).toString(),
            DeviceSessionState(sequence = 1L, view = view(revision = 1L)).toString(),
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
        val surface = DeviceSurface.Ready(
            deviceLabel = null,
            firmware = null,
            mode = null,
            equalizerGains = null,
            ldac = null,
            ldacAvailability = null,
            writable = false,
        )
        val state = surface.toWidgetState(
            revision = DeviceSurfaceRevision(5L, null),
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
        assertEquals(SessionMode.NORMAL, (sink.surfaces.single() as DeviceSurface.Ready).mode)
        assertEquals(5L, sink.sequences.single())
    }

    @Test
    fun aReplacedSessionThatRestartsItsGenerationIsStillAccepted() = runBlocking {
        val sink = RecordingSurfaceSink()
        val presenter = testPresenter(coordinator, scope, sink)

        presenter.present(state(sequence = 8L, view = view(revision = 1L, generation = 2L)))
        presenter.present(state(sequence = 9L, view = view(revision = 1L, generation = 1L, model = "A3062")))

        assertEquals(2, sink.surfaces.size)
        assertEquals("A3062", (sink.surfaces.last() as DeviceSurface.Ready).deviceLabel)
        assertEquals(listOf(8L, 9L), sink.sequences)
    }

    @Test
    fun aFailedSinkIsRetriedWithoutANewRevision() = runBlocking {
        val delivered = mutableListOf<Pair<DeviceSurface, Long>>()
        val attempts = AtomicInteger()
        val sink = object : DeviceSurfaceSink {
            override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean {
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
        assertEquals(SessionMode.NORMAL, (delivered.single().first as DeviceSurface.Ready).mode)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun coldStartResetRetriesWithoutAConnectionRevision() = runTest {
        val states = MutableStateFlow(state(sequence = 0L))
        val owner = mockk<AutoConnectCoordinator> { every { sessionState } returns states }
        var resetAttempts = 0
        val sink = object : DeviceSurfaceSink {
            override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean =
                error("baseline is not a connection event")

            override suspend fun resetStaleSurfaces() {
                if (++resetAttempts == 1) throw IOException("launcher temporarily unavailable")
            }
        }
        val presenter = DeviceSurfacePresenter(
            coordinator = owner,
            sink = sink,
            scope = backgroundScope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
        )
        presenter.ensureStarted()
        runCurrent()
        assertEquals(1, resetAttempts)
        advanceTimeBy(10L)
        runCurrent()
        assertEquals(2, resetAttempts)
        advanceTimeBy(100L)
        runCurrent()
        assertEquals(2, resetAttempts)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun freshPublicationSupersedesFailedColdStartReset() = runTest {
        val states = MutableStateFlow(state(sequence = 0L))
        val owner = mockk<AutoConnectCoordinator> { every { sessionState } returns states }
        var resetAttempts = 0
        val published = mutableListOf<Long>()
        val sink = object : DeviceSurfaceSink {
            override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean {
                published += revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() {
                resetAttempts++
                throw IOException("launcher temporarily unavailable")
            }
        }
        val presenter = DeviceSurfacePresenter(
            coordinator = owner,
            sink = sink,
            scope = backgroundScope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
        )
        presenter.ensureStarted()
        runCurrent()
        assertEquals(1, resetAttempts)
        states.value = state(sequence = 1L)
        runCurrent()
        assertEquals(listOf(1L), published)
        advanceTimeBy(100L)
        runCurrent()
        assertEquals(1, resetAttempts)
        assertEquals(listOf(1L), published)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun aSkippedPublicationIsRetriedWithoutAnotherRevision() = runTest {
        val delivered = mutableListOf<Long>()
        var attempts = 0
        val sink = object : DeviceSurfaceSink {
            override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean {
                if (attempts++ == 0) return false
                delivered += revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = DeviceSurfacePresenter(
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
        val delivered = mutableListOf<Pair<DeviceSurface, Long>>()
        val attempts = AtomicInteger()
        val sink = object : DeviceSurfaceSink {
            override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean {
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
        val sink = object : DeviceSurfaceSink {
            override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean {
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
    fun aFailedDeliveryDoesNotAdvanceTheDeliveredSequence() = runBlocking {
        var failNext = true
        val delivered = mutableListOf<Long>()
        val sink = object : DeviceSurfaceSink {
            override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean {
                if (failNext) {
                    failNext = false
                    error("the system surface is temporarily unavailable")
                }
                delivered += revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = DeviceSurfacePresenter(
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
    fun aFailureQueuedDuringTheLastRetryStartsItsOwnRetry() = runBlocking {
        val retryStarted = CompletableDeferred<Unit>()
        val releaseRetry = CompletableDeferred<Unit>()
        val newerDelivered = CompletableDeferred<Unit>()
        var firstAttempts = 0
        var newerAttempts = 0
        val sink = object : DeviceSurfaceSink {
            override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean {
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
        val sink = object : DeviceSurfaceSink {
            override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean {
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
        val presenter = DeviceSurfacePresenter(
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
        val ready = state(sequence = 4L)
        val readyCoordinator = mockk<AutoConnectCoordinator> {
            every { sessionState } returns MutableStateFlow(ready)
        }
        val sink = RecordingSurfaceSink()
        val presenter = DeviceSurfacePresenter(
            coordinator = readyCoordinator,
            sink = sink,
            scope = backgroundScope,
        )
        presenter.ensureStarted()
        runCurrent()

        val widgetStates = mutableListOf<SettingWidgetState>()
        val publish: suspend (DeviceSurface, DeviceSurfaceRevision) -> Boolean = { surface, revision ->
            widgetStates += surface.toWidgetState(revision)
            true
        }
        var disconnectedPublications = 0
        presenter.initializeWidget(publish) { disconnectedPublications++ }
        assertEquals(4L, (widgetStates.single() as SettingWidgetState.Modular).sequence)
        assertEquals(listOf(4L), sink.sequences)
        assertEquals(0, disconnectedPublications)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun aCollectorWaitingForWidgetConfigurationPublishesTheLatestRevision() = runTest {
        val states = MutableStateFlow(state(sequence = 1L))
        val readyCoordinator = mockk<AutoConnectCoordinator> {
            every { sessionState } returns states
        }
        val releaseRetry = CompletableDeferred<Unit>()
        val delivered = mutableListOf<Long>()
        var attempts = 0
        val sink = object : DeviceSurfaceSink {
            override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean {
                if (attempts++ == 0) return false
                if (revision.sequence == 1L) releaseRetry.await()
                delivered += revision.sequence
                return true
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = DeviceSurfacePresenter(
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
                publishDisconnected = { error("the session owns the widget") },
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
            every { sessionState } returns states
        }
        val attempted = mutableListOf<Long>()
        val sink = object : DeviceSurfaceSink {
            override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean {
                attempted += revision.sequence
                return attempted.size > 1
            }

            override suspend fun resetStaleSurfaces() = Unit
        }
        val presenter = DeviceSurfacePresenter(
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
            every { sessionState } returns states
        }
        val sink = RecordingSurfaceSink()
        val presenter = testPresenter(readyCoordinator, backgroundScope, sink)
        val rendered = mutableListOf<String>()
        val publishDisconnected: suspend (Long) -> Unit = { sequence -> rendered += "Disconnected at $sequence" }

        // DataStore rejected the transaction before the widget had any persisted state.
        assertEquals(
            false,
            presenter.initializeWidget(
                publish = { _, _ -> throw IOException("the widget state could not be saved") },
                publishDisconnected = publishDisconnected,
            ),
        )
        states.value = state(sequence = 2L, closedView(revision = 2uL).toSessionView())
        advanceTimeBy(11L)
        assertTrue(sink.sequences.isEmpty())
        assertTrue(rendered.isEmpty())

        assertEquals(
            true,
            presenter.initializeWidget(
                publish = { _, _ -> error("the session is inactive") },
                publishDisconnected = publishDisconnected,
            ),
        )
        assertEquals(listOf("Disconnected at 2"), rendered)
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
            every { sessionState } returns ready
            every { activeTargetAddress() } returns "AA:BB:CC:DD:EE:FF"
        }
        val presenter = DeviceSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = backgroundScope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
            phoneLinkMonitor = monitor,
        )
        presenter.ensureStarted()
        runCurrent()
        assertTrue((sink.surfaces.last() as DeviceSurface.Ready).writable)

        monitor.signals.value = PhoneLinkSignals(BluetoothAccess.Off)
        runCurrent()
        assertFalse((sink.surfaces.last() as DeviceSurface.Ready).writable)

        monitor.signals.value = PhoneLinkSignals(
            BluetoothAccess.Ready,
            profileAddresses = setOf("AA:BB:CC:DD:EE:FF"),
        )
        runCurrent()
        assertFalse(
            "the pre-loss Ready revision stays read-only",
            (sink.surfaces.last() as DeviceSurface.Ready).writable,
        )

        ready.value = phoneLinkReady(sequence = 5L, token = 2L)
        runCurrent()
        assertTrue(
            "a new Ready session clears the block",
            (sink.surfaces.last() as DeviceSurface.Ready).writable,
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
            every { sessionState } returns ready
            every { activeTargetAddress() } returns "AA:BB:CC:DD:EE:FF"
        }
        val presenter = DeviceSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = backgroundScope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
            phoneLinkMonitor = monitor,
        )
        presenter.ensureStarted()
        runCurrent()
        assertTrue((sink.surfaces.last() as DeviceSurface.Ready).writable)

        // The RFCOMM socket has not reported EOF yet: only the physical event says the link is gone.
        core.onAclDisconnected("AA:BB:CC:DD:EE:FF")
        monitor.signals.value = core.snapshot.value
        runCurrent()
        assertFalse(
            "the explicit ACL disconnect makes the ready surface read-only",
            (sink.surfaces.last() as DeviceSurface.Ready).writable,
        )

        // The link returns, but the former Ready revision is not a fresh synchronization.
        core.applyScan(BluetoothAccess.Ready, setOf("AA:BB:CC:DD:EE:FF"))
        monitor.signals.value = core.snapshot.value
        runCurrent()
        assertFalse(
            "the pre-loss Ready revision stays read-only",
            (sink.surfaces.last() as DeviceSurface.Ready).writable,
        )

        ready.value = phoneLinkReady(sequence = 5L, token = 1L)
        runCurrent()
        assertFalse(
            "a local revision from the former session stays read-only",
            (sink.surfaces.last() as DeviceSurface.Ready).writable,
        )

        ready.value = phoneLinkReady(sequence = 6L, token = 2L)
        runCurrent()
        assertTrue(
            "a new Ready session clears the block",
            (sink.surfaces.last() as DeviceSurface.Ready).writable,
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
            every { sessionState } returns ready
            every { activeTargetAddress() } returns address
        }
        val presenter = DeviceSurfacePresenter(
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
        assertTrue((sink.surfaces.last() as DeviceSurface.Ready).writable)

        // The monitor publishes the physical disconnect; the presenter has not republished the surface.
        core.onAclDisconnected(address)
        monitor.signals.value = core.snapshot.value
        assertTrue("the live gate sees the loss before the surface is republished", presenter.isControlBlocked())
        assertTrue(
            "the previously published surface is still writable",
            (sink.surfaces.last() as DeviceSurface.Ready).writable,
        )

        var writes = 0
        var disconnects = 0
        var retries = 0
        val handler = DeviceActionHandler(
            currentSequence = { ready.value.sequence },
            currentSnapshotRevision = { ready.value.view.revision },
            currentOpenId = { ready.value.sessionToken?.openId },
            processId = DeviceActionProcess.id,
            disconnect = { disconnects += 1 },
            retry = { retries += 1 },
            applyStoredQuickPreset = { writes += 1 },
            setSetting = { writes += 1 },
            writesBlocked = { presenter.isControlBlocked() },
            timeoutMillis = 1_000L,
        )
        fun request(action: DeviceAction) = DeviceActionRequest(
            action = action,
            sequence = ready.value.sequence,
            processId = DeviceActionProcess.id,
        )
        assertEquals(
            DeviceActionHandler.Result.Ignored(DeviceActionHandler.Reason.PHONE_LINK),
            handler.handle(request(DeviceAction.SET_SETTING)),
        )
        assertEquals(
            DeviceActionHandler.Result.Ignored(DeviceActionHandler.Reason.PHONE_LINK),
            handler.handle(request(DeviceAction.QUICK_PRESET)),
        )
        assertEquals("a blocked phone link sends no write or preset action", 0, writes)
        assertEquals(
            DeviceActionHandler.Result.Accepted,
            handler.handle(request(DeviceAction.DISCONNECT)),
        )
        assertEquals(
            DeviceActionHandler.Result.Accepted,
            handler.handle(request(DeviceAction.RETRY)),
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
            DeviceActionHandler.Result.Accepted,
            handler.handle(request(DeviceAction.SET_SETTING)),
        )
        assertEquals(1, writes)
    }

    private suspend fun awaitSink(predicate: () -> Boolean) = withTimeout(5.seconds) {
        while (!predicate()) {
            delay(5)
        }
    }

    private fun testPresenterWithSink(sink: DeviceSurfaceSink): DeviceSurfacePresenter = DeviceSurfacePresenter(
        coordinator = coordinator,
        sink = sink,
        scope = scope,
        logger = { _, _ -> },
        retryDelayMillis = 10L,
    )

    private fun state(sequence: Long, view: SessionView): DeviceSessionState = DeviceSessionState(sequence, view)

    private fun state(sequence: Long, mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING): DeviceSessionState =
        DeviceSessionState(sequence, view(revision = sequence, mode = mode))

    private fun phoneLinkReady(sequence: Long, token: Long) = DeviceSessionState(
        sequence = sequence,
        view = view(revision = sequence, generation = 1L),
        sessionToken = ModularSessionToken(token),
    )

    private fun view(
        revision: Long,
        generation: Long = 1L,
        mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING,
        ldac: Boolean = false,
        ldacAvailability: ModularAvailability = ModularAvailability.Available,
        model: String = "A3954",
    ): SessionView = ModularSessionView(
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
    ).toSessionView()

    private companion object {
        val MAC_ADDRESS = Regex("([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}")
    }
}
