package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.AvailabilityReason
import com.oppzippy.openscq30.lib.bindings.ClientSettingAvailability
import com.oppzippy.openscq30.lib.bindings.ModularCommandFailure
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularLiveEqualizerOutcome
import com.oppzippy.openscq30.lib.bindings.ModularPeerAction
import com.oppzippy.openscq30.lib.bindings.ModularPostSleepAudio
import com.oppzippy.openscq30.lib.bindings.ModularRejection
import com.oppzippy.openscq30.lib.bindings.ModularSessionService
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSettingKind
import com.oppzippy.openscq30.lib.bindings.ModularSleepAudio
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.lib.wrapper.Value
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * JVM tests of the shared settings catalog and the typed setting write through the real UniFFI bridge.
 *
 * The production device service opens the virtual A3954, so the whole path runs: generated bindings ->
 * modular session -> virtual device -> confirmed catalog and typed write result back through the listener.
 */
class ModularCatalogTest {
    private val service = ModularDeviceService()

    @After
    fun closeService() {
        runBlocking { service.closeSession() }
    }

    @Test
    fun theReadyCatalogCarriesControlsInformationActionsAndAvailability() = runBlocking {
        service.openSession()
        val ready = awaitReady()
        val snapshot = (ready.connection as ModularConnection.Ready).snapshot
        val catalog = snapshot.catalog
        assertTrue("the confirmed state publishes its catalog", catalog.isNotEmpty())
        assertEquals("catalog ids are unique", catalog.size, catalog.map { it.settingId }.distinct().size)

        val ldac = catalog.single { it.settingId == "ldac" }
        assertEquals(ModularSettingKind.CONTROL, ldac.kind)
        assertEquals("miscellaneous", ldac.category)
        assertEquals(ClientSettingAvailability.Available, ldac.availability)
        val ldacSetting = ldac.setting as Setting.ToggleSetting
        assertEquals(snapshot.ldac?.enabled, ldacSetting.value)
        assertEquals("ldac", ldac.settingId)

        val firmware = catalog.single { it.settingId == "firmwareVersionLeft" }
        assertEquals(ModularSettingKind.INFORMATION, firmware.kind)
        assertEquals("deviceInformation", firmware.category)
        assertEquals(ClientSettingAvailability.Available, firmware.availability)
        val firmwareSetting = firmware.setting as Setting.InformationSetting
        assertEquals("04.29", firmwareSetting.value)
        assertEquals(snapshot.firmware, firmwareSetting.value)

        val reset = catalog.single { it.settingId == "resetButtonsToDefault" }
        assertEquals(ModularSettingKind.ACTION, reset.kind)
        assertEquals("general", reset.category)
        assertTrue(reset.setting is Setting.Action)

        // false, an absent selection and a missing row stay three distinct shapes.
        val cycle = catalog.single { it.settingId == "normalModeInCycle" }.setting as Setting.ToggleSetting
        assertEquals(false, cycle.value)
        val triple = catalog.single { it.settingId == "leftTriplePress" }.setting as Setting.OptionalSelectSetting
        assertNull(triple.value)
        val profile = catalog.single { it.settingId == "presetEqualizerProfile" }.setting
        val preset = profile as Setting.PresetEqualizerProfileSelect
        assertNull(preset.value)
        assertEquals(22, preset.presets.size)
        assertNull(catalog.firstOrNull { it.settingId == "noiseCancelingMode" })
        assertNull(catalog.firstOrNull { it.settingId == "sideTone" })
        assertNull(catalog.firstOrNull { it.settingId == "autoStopTimer" })

        // The pilot mapping keeps the catalog of the same snapshot and its typed vocabulary.
        val pilot = snapshot.toPilotSnapshot()
        assertEquals(catalog.size, pilot.catalog.size)
        assertEquals(ModularPilotSettingKind.CONTROL, pilot.catalog.single { it.settingId == "ldac" }.kind)
        assertEquals(
            ModularPilotSettingKind.INFORMATION,
            pilot.catalog.single { it.settingId == "firmwareVersionLeft" }.kind,
        )
        assertEquals(
            ModularPilotSettingKind.ACTION,
            pilot.catalog.single { it.settingId == "resetButtonsToDefault" }.kind,
        )
        assertEquals(ModularPilotAvailability.Available, pilot.catalog.single { it.settingId == "ldac" }.availability)
    }

    @Test
    fun theSharedAvailabilityReasonsMapToThePilotVocabulary() {
        assertEquals(
            ModularPilotAvailability.Unavailable(ModularPilotAvailabilityReason.REQUIRES_BOTH_EARBUDS),
            ClientSettingAvailability.Unavailable(AvailabilityReason.REQUIRES_BOTH_EARBUDS).toPilotAvailability(),
        )
        assertEquals(
            ModularPilotAvailability.ReadOnly(ModularPilotAvailabilityReason.REQUIRES_BOTH_EARBUDS),
            ClientSettingAvailability.ReadOnly(AvailabilityReason.REQUIRES_BOTH_EARBUDS).toPilotAvailability(),
        )
        assertEquals(
            ModularPilotAvailability.Unavailable(ModularPilotAvailabilityReason.NO_READ_BACK),
            ClientSettingAvailability.Unavailable(AvailabilityReason.NO_READ_BACK).toPilotAvailability(),
        )
        assertEquals(
            ModularPilotAvailability.Unavailable(ModularPilotAvailabilityReason.NO_DEVICE_STATE),
            ClientSettingAvailability.Unavailable(AvailabilityReason.NO_DEVICE_STATE).toPilotAvailability(),
        )
        assertEquals(
            ModularPilotRejection.STALE_SESSION,
            ModularRejection.STALE_SESSION.toPilotRejection(),
        )
        assertEquals(
            ModularPilotRejection.STALE_REVISION,
            ModularRejection.STALE_REVISION.toPilotRejection(),
        )
        assertEquals(
            ModularPilotRejection.STALE_STORED_PRESET,
            ModularRejection.STALE_STORED_PRESET.toPilotRejection(),
        )
    }

    @Test
    fun theSleepAudioPartialAndMismatchOutcomesMapToThePilotVocabulary() {
        val partial = ModularWriteResult.SleepAudioPartial(
            observed = ModularSleepAudio(enabled = true, action = ModularPostSleepAudio.PAUSE),
            failure = ModularCommandFailure.Disconnected,
        ).toPilotWriteOutcome()
        assertEquals(
            ModularPilotWriteOutcome.SleepAudioPartial(
                observed = ModularPilotSleepAudio(enabled = true, action = ModularPilotPostSleepAudio.PAUSE),
                failure = ModularPilotCommandFailure.Disconnected,
            ),
            partial,
        )
        val mismatch = ModularWriteResult.SleepAudioMismatch(
            requested = ModularPostSleepAudio.PLAY_LOCAL,
            observed = null,
        ).toPilotWriteOutcome()
        assertEquals(
            ModularPilotWriteOutcome.SleepAudioMismatch(ModularPilotPostSleepAudio.PLAY_LOCAL, null),
            mismatch,
        )
    }

    @Test
    fun anA3954CatalogToggleIsReversibleThroughTheService() = runBlocking {
        service.openSession()
        val ready = awaitReady()
        val snapshot = (ready.connection as ModularConnection.Ready).snapshot
        val ldac = snapshot.catalog.single { it.settingId == "ldac" }.setting as Setting.ToggleSetting
        val initiallyEnabled = ldac.value
        val token = requireNotNull(service.activeSessionToken)

        val changed = service.writeSetting(
            settingId = "ldac",
            value = Value.BoolValue(!initiallyEnabled),
            snapshotRevision = ready.revision.toLong(),
            sessionToken = token,
        ) as ModularWriteResult.Applied
        assertEquals(
            !initiallyEnabled,
            (changed.snapshot.catalog.single { it.settingId == "ldac" }.setting as Setting.ToggleSetting).value,
        )
        val fresh = awaitView { view ->
            view.revision > ready.revision &&
                (view.connection as? ModularConnection.Ready)?.snapshot?.ldac?.enabled == !initiallyEnabled
        }
        val restored = service.writeSetting(
            settingId = "ldac",
            value = Value.BoolValue(initiallyEnabled),
            snapshotRevision = fresh.revision.toLong(),
            sessionToken = token,
        ) as ModularWriteResult.Applied
        assertEquals(
            initiallyEnabled,
            (restored.snapshot.catalog.single { it.settingId == "ldac" }.setting as Setting.ToggleSetting).value,
        )
        awaitView { view -> view.revision > fresh.revision }

        // The action was decided from the old revision: it is refused as stale and the
        // confirmed state keeps the restored value.
        val stale = service.writeSetting(
            settingId = "ldac",
            value = Value.BoolValue(!initiallyEnabled),
            snapshotRevision = ready.revision.toLong(),
            sessionToken = token,
        )
        assertEquals(ModularWriteResult.Rejected(ModularRejection.STALE_REVISION), stale)
        assertEquals(initiallyEnabled, service.sessionView.value.currentLdac())
    }

    @Test
    fun refreshPeersAdvancesTheA3954SnapshotAndRejectsThePreviousRevision() = runBlocking {
        service.openSession()
        val ready = awaitReady()
        val token = requireNotNull(service.activeSessionToken)
        val peers = requireNotNull((ready.connection as ModularConnection.Ready).snapshot.peers)
        val refreshed = service.refreshPeers(snapshotRevision = ready.revision.toLong(), sessionToken = token)
        assertTrue(refreshed is ModularWriteResult.Applied)
        // The published view carries the peer projection separately from command completion.
        val current = awaitView { it.revision > ready.revision && it.connection is ModularConnection.Ready }
        assertEquals(peers, (current.connection as ModularConnection.Ready).snapshot.peers)
        assertEquals(ready.sessionToken, current.sessionToken)
        assertEquals(ready.generation, current.generation)
        assertEquals(
            ModularWriteResult.Rejected(ModularRejection.STALE_REVISION),
            service.refreshPeers(snapshotRevision = ready.revision.toLong(), sessionToken = token),
        )
    }

    @Test
    fun rememberedSourcesTravelThroughTheGeneratedBindingWithOpaqueTokens() = runBlocking {
        service.openSession()
        val ready = awaitReady()
        val readySnapshot = (ready.connection as ModularConnection.Ready).snapshot
        val peers = requireNotNull(readySnapshot.peers) { "the A3954 reports its remembered sources" }
        assertEquals(listOf(true, true, false, false), peers.map { it.connected })
        assertEquals("each remembered source has its own opaque token", peers.size, peers.map { it.id }.distinct().size)
        val rendered = readySnapshot.toString()
        val labels = peers.mapNotNull { it.sourceName }
        assertTrue("sanitized display labels cross the binding for the source list", labels.isNotEmpty())
        assertFalse(
            "a display label never carries a Bluetooth address",
            labels.any { Regex("([0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}").containsMatchIn(it) },
        )
        assertFalse(
            "a source address never crosses the binding",
            Regex("([0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}").containsMatchIn(rendered),
        )

        val token = requireNotNull(service.activeSessionToken)
        val selected = peers[1]
        val disconnected = service.writePeer(
            peerId = selected.id.toLong(),
            action = ModularPeerAction.DISCONNECT,
            snapshotRevision = ready.revision.toLong(),
            sessionToken = token,
        )
        assertTrue(
            "disconnect is confirmed by a fresh source list: $disconnected",
            disconnected is ModularWriteResult.Applied || disconnected is ModularWriteResult.AlreadyInState,
        )
        val changed = awaitView { view ->
            view.revision > ready.revision &&
                (view.connection as? ModularConnection.Ready)?.snapshot?.peers
                    ?.any { it.id == selected.id && !it.connected } == true
        }
        val changedPeer = (changed.connection as ModularConnection.Ready).snapshot.peers!!.single {
            it.id == selected.id
        }
        assertEquals("the opaque token survives the updated active flag", selected.id, changedPeer.id)

        val stale = service.writePeer(
            peerId = selected.id.toLong(),
            action = ModularPeerAction.CONNECT,
            snapshotRevision = ready.revision.toLong(),
            sessionToken = token,
        )
        assertEquals(ModularWriteResult.Rejected(ModularRejection.STALE_REVISION), stale)
        val unknown = service.writePeer(
            peerId = Long.MAX_VALUE,
            action = ModularPeerAction.FORGET,
            snapshotRevision = changed.revision.toLong(),
            sessionToken = token,
        )
        assertEquals(ModularWriteResult.Rejected(ModularRejection.PEER_NOT_FOUND), unknown)
        val renderedResults = listOf(stale, unknown).joinToString(separator = "\n")
        assertFalse(
            "a source name never appears in a typed result either",
            renderedResults.contains("Synthetic"),
        )
        assertFalse(
            "a source address never appears in a typed result either",
            Regex("([0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}").containsMatchIn(renderedResults),
        )

        val restored = service.writePeer(
            peerId = selected.id.toLong(),
            action = ModularPeerAction.CONNECT,
            snapshotRevision = changed.revision.toLong(),
            sessionToken = token,
        )
        assertTrue(
            "connect is confirmed by the source list: $restored",
            restored is ModularWriteResult.Applied || restored is ModularWriteResult.AlreadyInState,
        )
        awaitView { view ->
            view.revision > changed.revision &&
                (view.connection as? ModularConnection.Ready)?.snapshot?.peers
                    ?.any { it.id == selected.id && it.connected } == true
        }
        Unit
    }

    @Test
    fun writeSettingBindsTypedJsonToTheSessionTokenAndSnapshotRevision() = runBlocking {
        val bridge = FakeModularSessionBridge()
        val fakeService = ModularDeviceService(Dispatchers.IO) { bridge }
        try {
            fakeService.openSession()
            bridge.emitReady()
            val ready = fakeService.sessionView.value
            val oldToken = requireNotNull(fakeService.activeSessionToken)
            fakeService.closeSession()
            fakeService.openSession()
            bridge.emitReady()
            val current = fakeService.sessionView.value
            val currentToken = requireNotNull(fakeService.activeSessionToken)

            val replaced = try {
                fakeService.writeSetting(
                    settingId = "ldac",
                    value = Value.BoolValue(true),
                    snapshotRevision = current.revision.toLong(),
                    sessionToken = oldToken,
                )
                null
            } catch (failure: ModularSessionReplacedException) {
                failure
            }
            assertNotNull("a write of a replaced session is refused before the bridge", replaced)
            assertTrue(bridge.settingWrites.isEmpty())

            bridge.nextWriteResult = ModularWriteResult.Rejected(ModularRejection.STALE_REVISION)
            val result = fakeService.writeSetting(
                settingId = "ldac",
                value = Value.BoolValue(true),
                snapshotRevision = current.revision.toLong(),
                sessionToken = currentToken,
            )
            assertEquals(ModularWriteResult.Rejected(ModularRejection.STALE_REVISION), result)
            val call = bridge.settingWrites.single()
            assertEquals(current.sessionToken, call.sessionToken)
            assertEquals(current.revision, call.snapshotRevision)
            assertEquals("ldac", call.settingId)
            assertEquals("""{"type":"bool","value":true}""", call.valueJson)
        } finally {
            runCatching { runBlocking { fakeService.closeSession() } }
        }
    }

    @Test
    fun writeSettingAndRefreshPeersRejectStaleSelectionsBeforeDispatch() {
        val direct = ModularSessionService()
        try {
            direct.openDemo()
            val ready = awaitDirectReady(direct)
            val snapshot = (ready.connection as ModularConnection.Ready).snapshot
            val ldac = snapshot.catalog.single { it.settingId == "ldac" }.setting as Setting.ToggleSetting
            val initiallyEnabled = ldac.value
            val changedJson = boolJson(!initiallyEnabled)

            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.INVALID_VALUE),
                direct.writeSetting(ready.sessionToken, ready.revision, "ldac", "{not json"),
            )
            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.INVALID_VALUE),
                direct.writeSetting(ready.sessionToken, ready.revision, "ldac", """{"type":"string","value":"true"}"""),
            )
            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.UNSUPPORTED_SETTING),
                direct.writeSetting(ready.sessionToken, ready.revision, "somethingNew", changedJson),
            )
            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.UNSUPPORTED_SETTING),
                direct.writeSetting(
                    ready.sessionToken,
                    ready.revision,
                    "firmwareVersionLeft",
                    """{"type":"string","value":"04.29"}""",
                ),
            )
            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.STALE_REVISION),
                direct.writeSetting(
                    sessionToken = ready.sessionToken,
                    snapshotRevision = ready.revision + 1uL,
                    settingId = "ldac",
                    valueJson = changedJson,
                ),
            )
            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.STALE_REVISION),
                direct.refreshPeers(sessionToken = ready.sessionToken, snapshotRevision = ready.revision + 1uL),
            )
            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.STALE_SESSION),
                direct.writeSetting(ready.sessionToken + 1uL, ready.revision, "ldac", changedJson),
            )
            assertEquals(
                "a refused write leaves the confirmed state untouched",
                initiallyEnabled,
                direct.currentView().currentLdac(),
            )

            val applied = direct.writeSetting(ready.sessionToken, ready.revision, "ldac", changedJson)
            assertTrue("the write is confirmed by fresh state: $applied", applied is ModularWriteResult.Applied)
            val changedView = awaitDirectView(direct) { it.revision > ready.revision }

            val accepted = direct.writeSetting(
                changedView.sessionToken,
                changedView.revision,
                "resetButtonsToDefault",
                boolJson(true),
            )
            assertTrue("the reset is acknowledged by the device: $accepted", accepted is ModularWriteResult.Accepted)
            val afterAction = awaitDirectView(direct) { it.revision > changedView.revision }

            direct.closeSession()
            direct.openDemo()
            val reopened = awaitDirectReady(direct)
            assertTrue("a new session never reuses its token", reopened.sessionToken > ready.sessionToken)
            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.STALE_SESSION),
                direct.writeSetting(ready.sessionToken, reopened.revision, "ldac", boolJson(initiallyEnabled)),
            )
            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.STALE_SESSION),
                direct.refreshPeers(sessionToken = ready.sessionToken, snapshotRevision = reopened.revision),
            )
            val restored = direct.writeSetting(
                reopened.sessionToken,
                reopened.revision,
                "ldac",
                boolJson(initiallyEnabled),
            )
            assertTrue(
                "the fresh session restores the confirmed value: $restored",
                restored is ModularWriteResult.Applied,
            )
            assertNotNull(afterAction)
        } finally {
            runCatching { direct.closeSession() }
            runCatching { direct.destroy() }
        }
    }

    @Test
    fun anActionFromThePublicCatalogWrapperIsAcceptedNotRefusedAsInvalid() = runBlocking {
        service.openSession()
        val ready = awaitReady()
        val snapshot = (ready.connection as ModularConnection.Ready).snapshot
        val entry = snapshot.toPilotSnapshot().catalog.single { it.settingId == "resetButtonsToDefault" }
        assertEquals(ModularPilotSettingKind.ACTION, entry.kind)
        // `Setting.Action.toValue()` is the wrapper's legacy read placeholder `false`;
        // the catalog write path must accept it as the action trigger.
        val value = entry.setting.toValue()
        assertEquals(Value.BoolValue(false), value)
        val result = service.writeSetting(
            settingId = entry.settingId,
            value = value,
            snapshotRevision = ready.revision.toLong(),
            sessionToken = requireNotNull(service.activeSessionToken),
        )
        assertTrue("the public wrapper's action value is accepted: $result", result is ModularWriteResult.Accepted)
    }

    @Test
    fun theLiveEqualizerOutcomeMapsQueuedAndRejected() {
        assertEquals(
            ModularPilotLiveEqualizerOutcome.Queued,
            ModularLiveEqualizerOutcome.Queued.toPilotLiveEqualizerOutcome(),
        )
        assertEquals(
            ModularPilotLiveEqualizerOutcome.Rejected(ModularPilotRejection.INVALID_VALUE),
            ModularLiveEqualizerOutcome.Rejected(ModularRejection.INVALID_VALUE).toPilotLiveEqualizerOutcome(),
        )
    }

    @Test
    fun aLiveEqualizerValueOverTheGeneratedBridgeIsConfirmedByAFreshSnapshot() = runBlocking {
        service.openSession()
        val ready = awaitReady()
        val snapshot = (ready.connection as ModularConnection.Ready).snapshot
        val entry = snapshot.catalog.single { it.settingId == "volumeAdjustments" }
        val confirmed = (entry.setting as Setting.EqualizerSetting).value
        val changed = confirmed.toMutableList().also { it[0] = if (it[0] == 30.toShort()) 60 else 30 }
        val token = requireNotNull(service.activeSessionToken)

        assertEquals(
            ModularLiveEqualizerOutcome.Queued,
            service.setEqualizerLive(Value.I16VecValue(changed), ready.revision.toLong(), token),
        )
        val fresh = awaitView { view ->
            view.revision > ready.revision &&
                (
                    (view.connection as? ModularConnection.Ready)?.snapshot?.catalog
                        ?.singleOrNull { it.settingId == "volumeAdjustments" }
                        ?.setting as? Setting.EqualizerSetting
                    )?.value == changed
        }
        assertTrue(fresh.revision > ready.revision)

        val restored = service.writeSetting(
            "volumeAdjustments",
            Value.I16VecValue(confirmed),
            fresh.revision.toLong(),
            token,
        )
        assertTrue(
            "restoring the confirmed curve is applied by read-back: $restored",
            restored is ModularWriteResult.Applied,
        )
    }

    @Test
    fun aLiveEqualizerPublicationUsesTheShownTokenRevisionAndJsonAndRefusesAReplacedSession() = runBlocking {
        val bridge = FakeModularSessionBridge()
        val fakeService = ModularDeviceService(Dispatchers.IO) { bridge }
        try {
            fakeService.openSession()
            bridge.emitReady()
            val ready = fakeService.sessionView.value
            val oldToken = requireNotNull(fakeService.activeSessionToken)
            fakeService.closeSession()
            fakeService.openSession()
            bridge.emitReady()
            val current = fakeService.sessionView.value
            val currentToken = requireNotNull(fakeService.activeSessionToken)

            val replaced = try {
                fakeService.setEqualizerLive(
                    Value.I16VecValue(listOf(30, 0, 0, 0, 0, 0, 0, 0)),
                    current.revision.toLong(),
                    oldToken,
                )
                null
            } catch (failure: ModularSessionReplacedException) {
                failure
            }
            assertNotNull("a live value of a replaced session is refused before the bridge", replaced)
            assertTrue(bridge.liveEqualizerWrites.isEmpty())

            bridge.nextLiveEqualizerResult = ModularLiveEqualizerOutcome.Rejected(ModularRejection.STALE_REVISION)
            val result = fakeService.setEqualizerLive(
                Value.I16VecValue(listOf(30, 0, 0, 0, 0, 0, 0, 0)),
                current.revision.toLong(),
                currentToken,
            )
            assertEquals(ModularLiveEqualizerOutcome.Rejected(ModularRejection.STALE_REVISION), result)
            val call = bridge.liveEqualizerWrites.single()
            assertEquals(current.sessionToken, call.sessionToken)
            assertEquals(current.revision, call.snapshotRevision)
            assertEquals("volumeAdjustments", call.settingId)
            assertEquals("""{"type":"i16Vec","value":[30,0,0,0,0,0,0,0]}""", call.valueJson)
        } finally {
            runCatching { runBlocking { fakeService.closeSession() } }
        }
    }

    @Test
    fun anA3954ButtonActionIsReversibleThroughTheRealBindingsAndResetStaysAccepted() = runBlocking {
        service.openSession()
        val ready = awaitReady()
        val token = requireNotNull(service.activeSessionToken)
        val readySnapshot = (ready.connection as ModularConnection.Ready).snapshot
        val button = readySnapshot.catalog.single { it.settingId == "leftSinglePress" }.setting
            as Setting.OptionalSelectSetting
        val original = button.value
        val requested = button.setting.options.first { it != original }

        val applied = service.writeSetting(
            settingId = "leftSinglePress",
            value = Value.OptionalStringValue(requested),
            snapshotRevision = ready.revision.toLong(),
            sessionToken = token,
        )
        assertTrue("the button assignment is confirmed by fresh state: $applied", applied is ModularWriteResult.Applied)
        val changed = awaitView { view ->
            view.revision > ready.revision &&
                (view.connection as? ModularConnection.Ready)?.snapshot?.catalog
                    ?.singleOrNull { it.settingId == "leftSinglePress" }
                    ?.setting
                    ?.let { it as? Setting.OptionalSelectSetting }
                    ?.value == requested
        }

        val restored = service.writeSetting(
            settingId = "leftSinglePress",
            value = Value.OptionalStringValue(original),
            snapshotRevision = changed.revision.toLong(),
            sessionToken = token,
        )
        assertTrue(
            "restoring the original assignment is confirmed by fresh state: $restored",
            restored is ModularWriteResult.Applied,
        )
        val restoredView = awaitView { view ->
            view.revision > changed.revision &&
                (view.connection as? ModularConnection.Ready)?.snapshot?.catalog
                    ?.singleOrNull { it.settingId == "leftSinglePress" }
                    ?.setting
                    ?.let { it as? Setting.OptionalSelectSetting }
                    ?.value == original
        }

        val reset = service.writeSetting(
            settingId = "resetButtonsToDefault",
            value = Value.BoolValue(true),
            snapshotRevision = restoredView.revision.toLong(),
            sessionToken = token,
        )
        assertTrue(
            "the device acknowledgement accepts reset without an applied state: $reset",
            reset is ModularWriteResult.Accepted,
        )
        // The acknowledgement is not presented as a confirmed new value. A later
        // fresh revision may report whatever the device actually reset to.
        val afterReset = awaitView { view -> view.revision > restoredView.revision }
        assertEquals(
            "the reset stays on the same confirmed A3954 session",
            "A3954",
            (afterReset.connection as ModularConnection.Ready).snapshot.model,
        )
    }

    private fun ModularSessionView.currentLdac(): Boolean? =
        (connection as? ModularConnection.Ready)?.snapshot?.ldac?.enabled

    private fun boolJson(value: Boolean): String = """{"type":"bool","value":$value}"""

    private suspend fun awaitReady(): ModularSessionView = awaitView { view ->
        view.connection is ModularConnection.Ready
    }

    private suspend fun awaitView(predicate: (ModularSessionView) -> Boolean): ModularSessionView =
        withTimeout(30.seconds) {
            service.sessionView.first(predicate)
        }

    private fun awaitDirectReady(service: ModularSessionService): ModularSessionView =
        awaitDirectView(service) { it.connection is ModularConnection.Ready }

    private fun awaitDirectView(
        service: ModularSessionService,
        predicate: (ModularSessionView) -> Boolean,
    ): ModularSessionView {
        val deadline = System.nanoTime() + 20_000_000_000L
        while (true) {
            val view = service.currentView()
            if (predicate(view)) return view
            assertTrue("the session did not publish the expected view", System.nanoTime() < deadline)
            Thread.sleep(5)
        }
    }
}
