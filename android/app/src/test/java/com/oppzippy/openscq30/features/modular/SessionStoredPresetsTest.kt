package com.oppzippy.openscq30.features.modular

import androidx.lifecycle.SavedStateHandle
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.phonelink.FakePhoneLinkMonitor
import com.oppzippy.openscq30.test.MainDispatcherRule
import java.io.IOException
import kotlin.time.Duration.Companion.seconds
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
 * Screen-level behavior of the quick presets migrated from the 1.x client.
 *
 * A migrated preset is resolved by the confirmed model and the stored name, so
 * the same name on another model cannot be applied. The screen shows the
 * session's typed result and how many stored 1.x fields stay outside the session.
 */
class SessionStoredPresetsTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    private val bridge = FakeModularSessionBridge()
    private val service = ModularDeviceService(Dispatchers.IO) { bridge }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val coordinator = AutoConnectCoordinator(
        session = service,
        isAutoConnectEnabled = { true },
        scope = scope,
    )

    @After
    fun close() {
        runBlocking {
            coordinator.disconnectSession()
            service.closeSession()
        }
        scope.cancel()
    }

    @Test
    fun theMigratedPresetsOfTheConfirmedModelAreListed() = runBlocking {
        val storedPresets = FakeStoredQuickPresetLibrary(
            namesResult = StoredQuickPresetNames.Available(listOf("В дороге", "Тихий")),
        )
        val viewModel = viewModel(storedPresets)
        awaitReady(viewModel)

        val state = awaitState(viewModel) { it.storedPresets.isNotEmpty() }
        assertEquals(listOf("В дороге", "Тихий"), state.storedPresets)
    }

    @Test
    fun applyingAMigratedPresetUsesTheConfirmedModelAndName() = runBlocking {
        val storedPresets = FakeStoredQuickPresetLibrary(
            namesResult = StoredQuickPresetNames.Available(listOf("В дороге")),
            identitiesResult = StoredQuickPresetIdentities.Available(
                listOf(StoredQuickPresetIdentity("В дороге", 12L)),
            ),
            result = SessionStoredPresetResult(
                outcome = SessionWriteOutcome.Applied(
                    snapshot(
                        mode = com.oppzippy.openscq30.lib.bindings.ModularSoundMode.NORMAL,
                        position = 6,
                    ).toSessionSnapshot(),
                ),
                omittedFields = 2,
                presetRevision = 12L,
            ),
        )
        val viewModel = viewModel(storedPresets)
        awaitReady(viewModel)
        awaitState(viewModel) { it.storedPresets.isNotEmpty() }

        viewModel.applyStoredQuickPreset(viewModel.listedTarget("В дороге"))
        val state = awaitState(viewModel) { it.storedPresetResult != null }

        assertEquals(listOf("A3954" to "В дороге"), storedPresets.applied)
        assertEquals(
            "the application carries the revision of the listed record",
            listOf(12L),
            storedPresets.appliedPresetRevisions,
        )
        assertEquals(2, state.storedPresetResult?.omittedFields)
        assertTrue(state.storedPresetResult?.outcome is SessionWriteOutcome.Applied)
        assertEquals(
            "the display model comes from the confirmed snapshot",
            "A3954",
            viewModel.uiState.value.snapshot?.model,
        )
    }

    @Test
    fun aRefusedStoredPresetKeepsItsTypedReason() = runBlocking {
        val storedPresets = FakeStoredQuickPresetLibrary(
            namesResult = StoredQuickPresetNames.Available(listOf("Только детекция")),
            result = SessionStoredPresetResult(
                outcome = SessionWriteOutcome.Rejected(SessionRejection.UNSUPPORTED_SETTING),
                omittedFields = 1,
                presetRevision = 0L,
            ),
        )
        val viewModel = viewModel(storedPresets)
        awaitReady(viewModel)
        awaitState(viewModel) { it.storedPresets.isNotEmpty() }

        viewModel.applyStoredQuickPreset(viewModel.listedTarget("Только детекция"))
        val state = awaitState(viewModel) { it.storedPresetResult != null }

        assertEquals(
            SessionWriteOutcome.Rejected(SessionRejection.UNSUPPORTED_SETTING),
            state.storedPresetResult?.outcome,
        )
        assertEquals(1, state.storedPresetResult?.omittedFields)
    }

    @Test
    fun aClosedSessionDoesNotOfferOrApplyStoredPresets() = runBlocking {
        val storedPresets = FakeStoredQuickPresetLibrary(
            namesResult = StoredQuickPresetNames.Available(listOf("В дороге")),
        )
        val viewModel = viewModel(storedPresets)
        awaitReady(viewModel)
        awaitState(viewModel) { it.storedPresets.isNotEmpty() }

        val card = viewModel.listedTarget("В дороге")
        viewModel.closeSession()
        val closed = awaitState(viewModel) { it.isClosed }
        assertFalse("a closed session cannot apply a stored preset", closed.canApplyStoredPreset)

        viewModel.applyStoredQuickPreset(card)
        assertTrue("no application may reach a closed session", storedPresets.applied.isEmpty())
        assertNull(viewModel.uiState.value.storedPresetResult)
    }

    @Test
    fun aStoreThatCannotBeReadKeepsItsTypedCause() = runBlocking {
        val storedPresets = FakeStoredQuickPresetLibrary(
            namesResult = StoredQuickPresetNames.Failed(StoredQuickPresetFailure.INVALID_DATA),
        )
        val viewModel = viewModel(storedPresets)
        awaitReady(viewModel)

        val state = awaitState(viewModel) { it.storedPresetsFailure != null }
        assertEquals(StoredQuickPresetFailure.INVALID_DATA, state.storedPresetsFailure)
        assertEquals(emptyList<String>(), state.storedPresets)
    }

    @Test
    fun anIncompleteMigrationIsNotPresentedAsTheActivePresetLibrary() = runBlocking {
        // The shared merge can publish the store before recording the completion
        // fails. The screen keeps the typed cause and cannot apply a preset from
        // the half-recorded library.
        val storedPresets = FakeStoredQuickPresetLibrary(
            namesResult = StoredQuickPresetNames.Failed(StoredQuickPresetFailure.MIGRATION_INCOMPLETE),
        )
        val viewModel = viewModel(storedPresets)
        awaitReady(viewModel)

        val state = awaitState(viewModel) { it.storedPresetsFailure != null }
        assertEquals(StoredQuickPresetFailure.MIGRATION_INCOMPLETE, state.storedPresetsFailure)
        assertEquals(emptyList<String>(), state.storedPresets)
        assertFalse(state.canApplyStoredPreset)
    }

    @Test
    fun aStoreThatCannotBeReadForAnUnexpectedReasonKeepsTheTypedUnexpectedCause() = runBlocking {
        val storedPresets = FakeStoredQuickPresetLibrary().apply {
            namesFailure = IOException("the bridge failed outside its vocabulary")
        }
        val viewModel = viewModel(storedPresets)
        awaitReady(viewModel)

        val state = awaitState(viewModel) { it.storedPresetsFailure != null }
        assertEquals(StoredQuickPresetFailure.UNEXPECTED, state.storedPresetsFailure)
    }

    @Test
    fun aMigrationThatFinishesAfterTheScreenOpenedReloadsThePresets() = runBlocking {
        // The first read happens before the application start published the store:
        // the screen is already open with an empty migrated library.
        val storedPresets = FakeStoredQuickPresetLibrary()
        val viewModel = viewModel(storedPresets)
        awaitReady(viewModel)
        assertEquals(emptyList<String>(), viewModel.uiState.value.storedPresets)

        // The migration publishes the store and the screen reloads it without a
        // restart or a model change.
        storedPresets.namesResult = StoredQuickPresetNames.Available(listOf("В дороге"))
        storedPresets.emitStoreUpdate()

        val state = awaitState(viewModel) { it.storedPresets.isNotEmpty() }
        assertEquals(listOf("В дороге"), state.storedPresets)
    }

    @Test
    fun aRetryAfterAFailedMigrationReloadsThePresets() = runBlocking {
        val storedPresets = FakeStoredQuickPresetLibrary(
            namesResult = StoredQuickPresetNames.Failed(StoredQuickPresetFailure.UNREADABLE),
        )
        val viewModel = viewModel(storedPresets)
        awaitReady(viewModel)
        awaitState(viewModel) { it.storedPresetsFailure != null }

        // The explicit Retry publishes the store after the failure; the screen
        // replaces the typed cause with the reloaded list.
        storedPresets.namesResult = StoredQuickPresetNames.Available(listOf("В дороге"))
        storedPresets.emitStoreUpdate()

        val state = awaitState(viewModel) { it.storedPresets.isNotEmpty() }
        assertNull(state.storedPresetsFailure)
        assertEquals(listOf("В дороге"), state.storedPresets)
    }

    @Test
    fun aCardOfAReplacedRecordVersionIsNotApplied() = runBlocking {
        val storedPresets = FakeStoredQuickPresetLibrary(
            namesResult = StoredQuickPresetNames.Available(listOf("В дороге")),
            identitiesResult = StoredQuickPresetIdentities.Available(
                listOf(StoredQuickPresetIdentity("В дороге", 12L)),
            ),
        )
        val viewModel = viewModel(storedPresets)
        awaitReady(viewModel)
        val listed = awaitState(viewModel) { it.storedPresets.isNotEmpty() }
        val card = requireNotNull(listed.storedPresetTargets.firstOrNull { it.name == "В дороге" })

        // The record is edited on another surface and the screen reloads the identities; the composed
        // card still carries the version it displayed.
        storedPresets.identitiesResult = StoredQuickPresetIdentities.Available(
            listOf(StoredQuickPresetIdentity("В дороге", 13L)),
        )
        storedPresets.emitStoreUpdate()
        awaitState(viewModel) { it.storedPresetRevisions["В дороге"] == 13L }

        viewModel.applyStoredQuickPreset(card)
        assertTrue("a card of a replaced record version is not applied", storedPresets.applied.isEmpty())
        assertNull(viewModel.uiState.value.storedPresetResult)
    }

    private fun DemoSessionViewModel.listedTarget(name: String): StoredQuickPresetTarget =
        requireNotNull(uiState.value.storedPresetTargets.firstOrNull { it.name == name }) {
            "the screen does not list $name"
        }

    private fun viewModel(storedPresets: StoredQuickPresetLibrary): DemoSessionViewModel = DemoSessionViewModel(
        service,
        coordinator,
        storedPresets,
        FakePhoneLinkMonitor(),
        SavedStateHandle(),
    )

    private suspend fun awaitReady(viewModel: DemoSessionViewModel) {
        withTimeout(30.seconds) {
            while (bridge.subscribeCount == 0) {
                delay(1)
            }
        }
        bridge.emitReady()
        awaitState(viewModel) { it.canChangeMode }
    }

    private suspend fun awaitState(
        viewModel: DemoSessionViewModel,
        predicate: (DemoSessionUiState) -> Boolean,
    ): DemoSessionUiState = withTimeout(30.seconds) {
        viewModel.uiState.first(predicate)
    }
}
