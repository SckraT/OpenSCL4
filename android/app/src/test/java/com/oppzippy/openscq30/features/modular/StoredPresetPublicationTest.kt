package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.migration.LegacyProfileFixture
import com.oppzippy.openscq30.lib.bindings.ModularSessionListener
import com.oppzippy.openscq30.lib.bindings.ModularSessionService
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.bindings.mergeLegacyProfileStore
import java.io.File
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Only delivery of the generated listener's views is controlled. The virtual A3954 uses the migrated store. */
class StoredPresetPublicationTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    @Test
    fun aConfirmationCanPrecedeTheNextPublishedView() = runBlocking {
        exercise(resultFirst = true)
    }

    @Test
    fun aNewerViewCanSkipAnIntermediateRevisionAndPrecedeTheConfirmation() = runBlocking {
        exercise(resultFirst = false)
    }

    private suspend fun exercise(resultFirst: Boolean) {
        val root = temporaryFolder.root
        val source = File(root, "legacy.sqlite").path
        val fixture = LegacyProfileFixture.create(source)
        val store = File(root, "profiles.json").path
        mergeLegacyProfileStore(source, File(root, "backup.sqlite").path, store)
        val library = MigratedStoredQuickPresets(store, Dispatchers.IO, emptyFlow())
        val record = (library.identities("A3954") as StoredQuickPresetIdentities.Available).identities.single()
        val bridge = HeldViews(UniFfiModularSessionBridge(ModularSessionService()))
        val service = ModularDeviceService(Dispatchers.IO) { bridge }
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val coordinator = AutoConnectCoordinator({ false }, service, scope)
        val states = coordinator.pilotState
        try {
            coordinator.requestSessionOpen()
            val ready = withTimeout(30.seconds) {
                states.first { it.view.connection is ModularPilotConnection.Ready && it.sessionToken != null }
            }
            val request = ModularPilotActionRequest(
                action = ModularPilotAction.QUICK_PRESET,
                sequence = ready.sequence,
                processId = "test",
                sessionGeneration = requireNotNull(ready.sessionToken).generation,
                viewRevision = ready.view.revision,
                presetModel = "A3954",
                presetName = fixture.preset,
                presetRevision = record.revision,
            )
            bridge.hold = true
            val initialLdac = requireNotNull((ready.view.connection as ModularPilotConnection.Ready).snapshot.ldac)
            suspend fun deliverLatest(): ModularPilotState = withTimeout(30.seconds) {
                val presetView = bridge.held.filterNotNull().first {
                    val snapshot = (it.toPilotView().connection as? ModularPilotConnection.Ready)?.snapshot
                    snapshot?.equalizer?.gainsTenths == fixture.expectedModularGains()
                }
                // A separate real write guarantees a later view even if Rust coalesced the preset fields.
                // Only this newer view reaches the coordinator. A late result must preserve its LDAC state.
                val latest = if (resultFirst) {
                    presetView
                } else {
                    val changed = service.setLdac(!initialLdac.enabled, ready.sessionToken)
                    assertTrue(changed is ModularWriteResult.Applied)
                    bridge.held.filterNotNull().first {
                        val snapshot = (it.toPilotView().connection as? ModularPilotConnection.Ready)?.snapshot
                        it.revision > presetView.revision && snapshot?.ldac?.enabled == !initialLdac.enabled
                    }
                }
                bridge.listener.onView(latest)
                states.first { it.view.revision == latest.revision.toLong() }
            }
            val result = applySurfaceQuickPreset(request, library, coordinator.presetApplications) {
                // The live phone-link check runs after the generated method returns, before the mark is committed.
                if (!resultFirst) {
                    val published = deliverLatest()
                    assertTrue(published.view.revision > ready.view.revision + 1)
                    assertNull(published.lastAppliedPreset)
                }
                false
            }
            assertTrue(result?.outcome is ModularPilotWriteOutcome.Applied)
            assertEquals(record, states.value.lastAppliedPreset)
            if (resultFirst) {
                assertEquals(ready.view, states.value.view)
                deliverLatest()
            }
            val final = states.value
            assertEquals(record, final.lastAppliedPreset)
            assertEquals(ready.sessionToken, final.sessionToken)
            assertEquals(ready.sequence + 2, final.sequence)
            val snapshot = (final.view.connection as ModularPilotConnection.Ready).snapshot
            assertEquals(fixture.expectedModularGains(), snapshot.equalizer?.gainsTenths)
            if (!resultFirst) assertEquals(!initialLdac.enabled, snapshot.ldac?.enabled)
            assertEquals(1, bridge.opens)
            assertEquals(1, bridge.subscriptions)
        } finally {
            coordinator.disconnectSession()
            scope.cancel()
            service.closeSession()
        }
    }

    private class HeldViews(private val native: ModularSessionBridge) : ModularSessionBridge by native {
        var opens = 0
        var subscriptions = 0
        lateinit var listener: ModularSessionListener
        val held = MutableStateFlow<ModularSessionView?>(null)

        @Volatile
        var hold = false

        override fun openDemo() {
            opens++
            native.openDemo()
        }

        override fun subscribe(listener: ModularSessionListener): ModularSessionRegistration {
            subscriptions++
            this.listener = listener
            return native.subscribe(
                object : ModularSessionListener {
                    override fun onView(view: ModularSessionView) {
                        if (hold) held.value = view else listener.onView(view)
                    }
                },
            )
        }
    }
}
