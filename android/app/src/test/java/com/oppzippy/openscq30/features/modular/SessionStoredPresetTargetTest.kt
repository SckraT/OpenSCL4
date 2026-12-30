package com.oppzippy.openscq30.features.modular

import androidx.lifecycle.SavedStateHandle
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.phonelink.FakePhoneLinkMonitor
import com.oppzippy.openscq30.test.MainDispatcherRule
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CompletableDeferred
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
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * The identity of a displayed card of the migrated presets.
 *
 * A card is composed for one model, one session and one record version. A store written before record
 * versions existed gives records of different models the same revision, so a callback of an older card
 * must not act on the session that replaced it. The list itself is cleared with the session, and only
 * the newest read of a session may publish.
 */
class SessionStoredPresetTargetTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    private lateinit var rig: StoredPresetRig

    @After
    fun close() = runBlocking {
        rig.close()
    }

    @Test
    fun applyingFromTheVirtualDeviceSurvivesReentryUntilTheRecordChanges() = runBlocking {
        rig = StoredPresetRig(models = listOf("A3954"))
        val record = StoredQuickPresetIdentity("В дороге", 7L)
        val library = FakeStoredQuickPresetLibrary(
            identitiesResult = StoredQuickPresetIdentities.Available(listOf(record)),
            result = SessionStoredPresetResult(
                SessionWriteOutcome.Applied(snapshot().toSessionSnapshot()),
                omittedFields = 0,
                presetRevision = record.revision,
            ),
        )
        val first = rig.viewModel(library)
        rig.awaitReady(first)
        val displayed = awaitState(first) { it.storedPresetTargets.isNotEmpty() }
        first.applyStoredQuickPreset(displayed.storedPresetTargets.single())
        awaitState(first) { it.storedPresetResult != null }
        val published = rig.coordinator.sessionState.value
        assertEquals(record, published.lastAppliedPreset)
        assertTrue(published.sequence > displayed.sequence)

        first.onScreenLeft()
        val second = rig.viewModel(library)
        val restored = awaitState(second) { it.storedPresetTargets.isNotEmpty() }
        assertEquals(displayed.sessionToken, restored.sessionToken)
        assertEquals(published.sequence, restored.sequence)
        assertEquals(record, rig.coordinator.sessionState.value.lastAppliedPreset)
        assertEquals(1, rig.sessions.created.size)
        assertEquals(1, rig.sessions.last().subscribeCount)

        library.identitiesResult = StoredQuickPresetIdentities.Available(listOf(record.copy(revision = 8L)))
        library.emitStoreUpdate()
        awaitState(second) { it.storedPresetRevisions[record.name] == 8L }
        assertNull(rig.coordinator.sessionState.value.lastAppliedPreset)
        assertEquals(listOf(7L), library.appliedPresetRevisions)
    }

    @Test
    fun aCardOfAnotherModelIsNotApplied() = runBlocking {
        rig = StoredPresetRig(models = listOf("A3954", "A3062"))
        val storedPresets = FakeStoredQuickPresetLibrary(
            identitiesResult = StoredQuickPresetIdentities.Available(
                listOf(StoredQuickPresetIdentity("Ночной", 0L)),
            ),
        )
        val viewModel = rig.viewModel(storedPresets)
        rig.awaitReady(viewModel)
        val card = awaitState(viewModel) { it.storedPresetTargets.isNotEmpty() }.storedPresetTargets.single()

        // Another device of another model takes over. Both records carry the revision a store written
        // before record versions existed assigns, so only the model in the identity tells them apart.
        rig.replaceSession(expectedBridges = 2)
        awaitState(viewModel) { it.snapshot?.model == "A3062" && it.storedPresetTargets.isNotEmpty() }

        viewModel.applyStoredQuickPreset(card)

        assertTrue("a card of another model is not applied", storedPresets.applied.isEmpty())
        assertNull(viewModel.uiState.value.storedPresetResult)
    }

    @Test
    fun aCardOfAReplacedSessionOfTheSameModelIsNotApplied() = runBlocking {
        rig = StoredPresetRig(models = listOf("A3954", "A3954"))
        val storedPresets = FakeStoredQuickPresetLibrary(
            identitiesResult = StoredQuickPresetIdentities.Available(
                listOf(StoredQuickPresetIdentity("Ночной", 0L)),
            ),
        )
        val viewModel = rig.viewModel(storedPresets)
        rig.awaitReady(viewModel)
        val card = awaitState(viewModel) { it.storedPresetTargets.isNotEmpty() }.storedPresetTargets.single()

        // Another device of the same model takes over: the model and the record version still match, so
        // only the session identity of the card keeps it from reaching the new device.
        rig.replaceSession(expectedBridges = 2)
        awaitState(viewModel) {
            it.sessionToken != card.sessionToken && it.storedPresetTargets.isNotEmpty()
        }

        viewModel.applyStoredQuickPreset(card)

        assertTrue("a card of a replaced session is not applied", storedPresets.applied.isEmpty())
        assertNull(viewModel.uiState.value.storedPresetResult)
    }

    @Test
    fun theListOfThePreviousSessionIsClearedBeforeTheNewReadPublishes() = runBlocking {
        rig = StoredPresetRig(models = listOf("A3954", "A3062"))
        val secondRead = CompletableDeferred<StoredQuickPresetIdentities>()
        val storedPresets = FakeStoredQuickPresetLibrary(
            identitiesResult = StoredQuickPresetIdentities.Available(
                listOf(StoredQuickPresetIdentity("Ночной", 0L)),
            ),
        )
        val viewModel = rig.viewModel(storedPresets)
        rig.awaitReady(viewModel)
        awaitState(viewModel) { it.storedPresetTargets.isNotEmpty() }

        storedPresets.identitiesHandler = { model ->
            if (model == "A3062") {
                secondRead.await()
            } else {
                StoredQuickPresetIdentities.Available(listOf(StoredQuickPresetIdentity("Ночной", 0L)))
            }
        }
        rig.replaceSession(expectedBridges = 2)
        val cleared = awaitState(viewModel) { it.snapshot?.model == "A3062" }

        assertEquals(emptyList<String>(), cleared.storedPresets)
        assertTrue("no card of the previous session is offered", cleared.storedPresetTargets.isEmpty())
        assertFalse(cleared.canApplyStoredPreset)

        secondRead.complete(
            StoredQuickPresetIdentities.Available(listOf(StoredQuickPresetIdentity("Другой", 4L))),
        )
        val reloaded = awaitState(viewModel) { it.storedPresetTargets.isNotEmpty() }
        assertEquals(listOf("Другой"), reloaded.storedPresets)
    }

    @Test
    fun anOlderReadCannotPublishAListTheStoreNoLongerHolds() = runBlocking {
        rig = StoredPresetRig(models = listOf("A3954"))
        val firstReadStarted = CompletableDeferred<Unit>()
        val firstRead = CompletableDeferred<StoredQuickPresetIdentities>()
        var call = 0
        val storedPresets = FakeStoredQuickPresetLibrary()
        storedPresets.identitiesHandler = {
            when (call++) {
                0 -> {
                    firstReadStarted.complete(Unit)
                    firstRead.await()
                }

                else -> StoredQuickPresetIdentities.Available(listOf(StoredQuickPresetIdentity("Ночной", 7L)))
            }
        }
        val viewModel = rig.viewModel(storedPresets)
        rig.awaitReady(viewModel)
        firstReadStarted.await()

        // The store is published again while the first read is still running.
        storedPresets.emitStoreUpdate()
        awaitState(viewModel) { it.storedPresetRevisions["Ночной"] == 7L }

        // The older read finishes last; it must not replace the list the newest read published.
        firstRead.complete(StoredQuickPresetIdentities.Available(emptyList()))

        assertEquals(listOf("Ночной"), viewModel.uiState.value.storedPresets)
        assertEquals(7L, viewModel.uiState.value.storedPresetRevisions["Ночной"])
    }

    @Test
    fun aLateRefusalOfAReplacedConnectionDoesNotInvalidateTheLoadOfTheCurrentOne() = runBlocking {
        rig = StoredPresetRig(models = listOf("A3954"))
        val applyStarted = CompletableDeferred<Unit>()
        val applyResult = CompletableDeferred<SessionStoredPresetResult>()
        val reconnectedRead = CompletableDeferred<StoredQuickPresetIdentities>()
        var reads = 0
        val storedPresets = FakeStoredQuickPresetLibrary()
        storedPresets.identitiesHandler = {
            reads += 1
            if (reads == 1) {
                StoredQuickPresetIdentities.Available(listOf(StoredQuickPresetIdentity("Ночной", 3L)))
            } else {
                reconnectedRead.await()
            }
        }
        storedPresets.applyHandler = { _, _, _ ->
            applyStarted.complete(Unit)
            applyResult.await()
        }
        val viewModel = rig.viewModel(storedPresets)
        rig.awaitReady(viewModel)
        val card = awaitState(viewModel) { it.storedPresetTargets.isNotEmpty() }.storedPresetTargets.single()
        viewModel.applyStoredQuickPreset(card)
        applyStarted.await()

        // The connection is replaced by a new generation of the same session while the attempt is in
        // flight: the screen clears the list and starts the read of the new connection.
        rig.reconnect(model = "A3954", generation = 2L)
        val cleared = awaitState(viewModel) { it.view.generation == 2L }
        awaitReads(2) { reads }
        assertEquals(
            "the list of the replaced connection is cleared with its identity",
            emptyList<String>(),
            cleared.storedPresets,
        )

        // The late refusal of the replaced connection must neither start another read nor invalidate the
        // read the current connection is loading, and it must not show its result on the current screen.
        applyResult.complete(
            SessionStoredPresetResult(
                SessionWriteOutcome.Rejected(SessionRejection.STALE_STORED_PRESET),
                omittedFields = 0,
                presetRevision = 0L,
            ),
        )
        assertEquals("the late refusal starts no read", 2, reads)
        assertNull(viewModel.uiState.value.storedPresetResult)

        reconnectedRead.complete(
            StoredQuickPresetIdentities.Available(listOf(StoredQuickPresetIdentity("Другой", 4L))),
        )
        val reloaded = awaitState(viewModel) { it.storedPresetTargets.isNotEmpty() }
        assertEquals(listOf("Другой"), reloaded.storedPresets)
    }

    @Test
    fun aLateRefusalOfAReplacedSessionOfTheSameModelDoesNotTouchTheNewSession() = runBlocking {
        rig = StoredPresetRig(models = listOf("A3954", "A3954"))
        val applyStarted = CompletableDeferred<Unit>()
        val applyResult = CompletableDeferred<SessionStoredPresetResult>()
        var reads = 0
        val storedPresets = FakeStoredQuickPresetLibrary()
        storedPresets.identitiesHandler = {
            reads += 1
            StoredQuickPresetIdentities.Available(listOf(StoredQuickPresetIdentity("Ночной", 3L)))
        }
        storedPresets.applyHandler = { _, _, _ ->
            applyStarted.complete(Unit)
            applyResult.await()
        }
        val viewModel = rig.viewModel(storedPresets)
        rig.awaitReady(viewModel)
        val card = awaitState(viewModel) { it.storedPresetTargets.isNotEmpty() }.storedPresetTargets.single()
        viewModel.applyStoredQuickPreset(card)
        applyStarted.await()

        // Another device of the same model replaces the session while the attempt is in flight.
        rig.replaceSession(expectedBridges = 2)
        awaitState(viewModel) { it.sessionToken != card.sessionToken && it.storedPresetTargets.isNotEmpty() }
        val readsAfterSwitch = reads

        applyResult.complete(
            SessionStoredPresetResult(
                SessionWriteOutcome.Rejected(SessionRejection.STALE_STORED_PRESET),
                omittedFields = 0,
                presetRevision = 0L,
            ),
        )

        assertEquals("the late refusal of the previous session starts no read", readsAfterSwitch, reads)
        assertNull(viewModel.uiState.value.storedPresetResult)
    }

    @Test
    fun aReadStartedBeforeADisconnectDoesNotPublishAfterIt() = runBlocking {
        rig = StoredPresetRig(models = listOf("A3954"))
        val readStarted = CompletableDeferred<Unit>()
        val read = CompletableDeferred<StoredQuickPresetIdentities>()
        val storedPresets = FakeStoredQuickPresetLibrary()
        storedPresets.identitiesHandler = {
            readStarted.complete(Unit)
            read.await()
        }
        val viewModel = rig.viewModel(storedPresets)
        rig.awaitReady(viewModel)
        readStarted.await()

        // The connection closes while the read is still running.
        rig.disconnect()
        awaitState(viewModel) { it.view.connection !is SessionConnection.Ready }

        read.complete(StoredQuickPresetIdentities.Available(listOf(StoredQuickPresetIdentity("Ночной", 3L))))

        assertEquals(emptyList<String>(), viewModel.uiState.value.storedPresets)
        assertTrue("no card is offered without a connection", viewModel.uiState.value.storedPresetTargets.isEmpty())
    }

    @Test
    fun aLatePresetExceptionCannotSetAnErrorOnTheNextConnection() = runBlocking {
        rig = StoredPresetRig(models = listOf("A3954", "A3954"))
        val delayed = CompletableDeferred<Unit>()
        val started = CompletableDeferred<Unit>()
        val presets = FakeStoredQuickPresetLibrary()
        presets.identitiesHandler = {
            StoredQuickPresetIdentities.Available(listOf(StoredQuickPresetIdentity("X", 1L)))
        }
        val library = object : StoredQuickPresetLibrary by presets {
            override suspend fun applyStoredQuickPreset(
                service: ModularDeviceService,
                model: String,
                name: String,
                presetRevision: Long,
                sessionToken: ModularSessionToken?,
                snapshotRevision: Long,
            ): SessionStoredPresetResult {
                started.complete(Unit)
                delayed.await()
                return service.applyStoredQuickPreset(
                    "unused.json",
                    model,
                    name,
                    presetRevision,
                    snapshotRevision,
                    sessionToken,
                ).toSessionStoredPresetResult()
            }
        }
        val vm = rig.viewModel(library)
        rig.awaitReady(vm)
        val card = awaitState(vm) { it.storedPresetTargets.isNotEmpty() }.storedPresetTargets.single()
        vm.applyStoredQuickPreset(card)
        started.await()
        rig.replaceSession(expectedBridges = 2)
        awaitState(vm) { it.sessionToken != card.sessionToken && it.storedPresetTargets.isNotEmpty() }
        assertNull(vm.uiState.value.operationError)
        delayed.complete(Unit)
        val state = awaitState(vm) { !it.busy }
        assertNull(state.operationError)
    }

    private suspend fun awaitState(
        viewModel: DemoSessionViewModel,
        predicate: (DemoSessionUiState) -> Boolean,
    ): DemoSessionUiState = withTimeout(30.seconds) {
        viewModel.uiState.first(predicate)
    }

    /** Waits until the store was read the expected number of times. */
    private suspend fun awaitReads(expected: Int, reads: () -> Int) {
        withTimeout(30.seconds) {
            while (reads() < expected) {
                delay(5)
            }
        }
    }
}

/** One service, coordinator and session factory of a stored-preset identity test. */
private class StoredPresetRig(models: List<String>) {
    val sessions = FakeModularSessions(models = models)
    private val service = ModularDeviceService(Dispatchers.IO) { sessions() }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    val coordinator = AutoConnectCoordinator(
        session = service,
        isAutoConnectEnabled = { true },
        scope = scope,
    )

    fun viewModel(storedPresets: StoredQuickPresetLibrary): DemoSessionViewModel = DemoSessionViewModel(
        service,
        coordinator,
        storedPresets,
        FakePhoneLinkMonitor(),
        SavedStateHandle(),
    )

    suspend fun awaitReady(viewModel: DemoSessionViewModel) {
        awaitNewSubscription(expectedBridges = 1).emitReady()
        withTimeout(30.seconds) {
            viewModel.uiState.first { it.canChangeMode }
        }
    }

    /** Publishes a new connection generation of the current session, as a reconnect does. */
    fun reconnect(model: String, generation: Long) {
        val bridge = sessions.last()
        bridge.emit(
            readyView(
                revision = bridge.current.revision + 1uL,
                model = model,
                generation = generation.toULong(),
                sessionToken = bridge.current.sessionToken,
            ),
        )
    }

    /** Closes the current connection without opening another session. */
    suspend fun disconnect() {
        coordinator.disconnectSession()
    }

    /** Releases the current session and opens the next one the factory provides. */
    suspend fun replaceSession(expectedBridges: Int) {
        coordinator.disconnectSession()
        coordinator.requestSessionOpen()
        awaitNewSubscription(expectedBridges).emitReady()
    }

    suspend fun close() {
        coordinator.disconnectSession()
        service.closeSession()
        scope.cancel()
    }

    private suspend fun awaitNewSubscription(expectedBridges: Int): FakeModularSessionBridge {
        val bridge = withTimeout(30.seconds) {
            while (true) {
                val latest = sessions.created.lastOrNull()
                if (sessions.created.size >= expectedBridges && latest != null && latest.subscribeCount > 0) {
                    return@withTimeout latest
                }
                delay(5)
            }
            error("unreachable")
        }
        return bridge
    }
}
