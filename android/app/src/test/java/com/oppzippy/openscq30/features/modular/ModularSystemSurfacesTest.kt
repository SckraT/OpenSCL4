package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.autoconnect.DisconnectOutcome
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscoverySource
import com.oppzippy.openscq30.features.soundcoredevice.service.VersionedQuickPresetNotificationSlot
import com.oppzippy.openscq30.lib.bindings.AvailabilityReason
import com.oppzippy.openscq30.lib.bindings.ClientSettingAvailability
import com.oppzippy.openscq30.lib.bindings.ModularCatalogEntry
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSettingKind
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.lib.wrapper.Select
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_READY
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_RECONNECTING
import com.oppzippy.openscq30.widget.SettingWidgetState
import com.oppzippy.openscq30.widget.WidgetSetting
import com.oppzippy.openscq30.widget.modularWidgetRows
import com.oppzippy.openscq30.widget.toWidgetState
import com.oppzippy.openscq30.widget.widgetConfigurationSource
import io.mockk.coEvery
import io.mockk.every
import io.mockk.mockk
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Contract of the shared system surfaces after #424: the notification, widget and LDAC tile keep
 * consuming the one `AutoConnectCoordinator.pilotState` flow and the catalog of the same confirmed
 * revision, while actions stay bound to the surface sequence, session token and session revision.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ModularSystemSurfacesTest {
    private val toggle = Setting.ToggleSetting(true)
    private val select = Setting.SelectSetting(
        Select(listOf("Music", "Podcast"), listOf("Music", "Podcast")),
        "Podcast",
    )

    /** The catalog as the shared pilot projection carries it: a hidden row, a read-only and an unavailable one. */
    private fun catalog(): List<ModularPilotCatalogEntry> = listOf(
        ModularPilotCatalogEntry(
            "spatialAudio",
            "general",
            ModularPilotSettingKind.CONTROL,
            toggle,
            ModularPilotAvailability.Available,
        ),
        ModularPilotCatalogEntry(
            "spatialAudioMusicMode",
            "general",
            ModularPilotSettingKind.CONTROL,
            toggle,
            ModularPilotAvailability.Available,
        ),
        ModularPilotCatalogEntry(
            "spatialAudioMode",
            "general",
            ModularPilotSettingKind.CONTROL,
            select,
            ModularPilotAvailability.Available,
        ),
        ModularPilotCatalogEntry(
            "ldac",
            "general",
            ModularPilotSettingKind.CONTROL,
            toggle,
            ModularPilotAvailability.ReadOnly(ModularPilotAvailabilityReason.NO_DEVICE_STATE),
        ),
        ModularPilotCatalogEntry(
            "volumeAdjustments",
            "general",
            ModularPilotSettingKind.CONTROL,
            toggle,
            ModularPilotAvailability.Unavailable(ModularPilotAvailabilityReason.MODEL_WITHOUT_WRITE),
        ),
        ModularPilotCatalogEntry(
            "batteryLevel",
            "information",
            ModularPilotSettingKind.INFORMATION,
            Setting.InformationSetting("96/100", "96%"),
            ModularPilotAvailability.Available,
        ),
    )

    /** The same catalog as the UniFFI snapshot publishes it, before `toPilotSnapshot` maps it. */
    private fun snapshotCatalog(): List<ModularCatalogEntry> = listOf(
        ModularCatalogEntry(
            "spatialAudio",
            "general",
            ModularSettingKind.CONTROL,
            toggle,
            ClientSettingAvailability.Available,
        ),
        ModularCatalogEntry(
            "spatialAudioMusicMode",
            "general",
            ModularSettingKind.CONTROL,
            toggle,
            ClientSettingAvailability.Available,
        ),
        ModularCatalogEntry(
            "spatialAudioMode",
            "general",
            ModularSettingKind.CONTROL,
            select,
            ClientSettingAvailability.Available,
        ),
        ModularCatalogEntry(
            "ldac",
            "general",
            ModularSettingKind.CONTROL,
            toggle,
            ClientSettingAvailability.ReadOnly(AvailabilityReason.NO_DEVICE_STATE),
        ),
        ModularCatalogEntry(
            "volumeAdjustments",
            "general",
            ModularSettingKind.CONTROL,
            toggle,
            ClientSettingAvailability.Unavailable(AvailabilityReason.MODEL_WITHOUT_WRITE),
        ),
        ModularCatalogEntry(
            "batteryLevel",
            "information",
            ModularSettingKind.INFORMATION,
            Setting.InformationSetting("96/100", "96%"),
            ClientSettingAvailability.Available,
        ),
    )

    private fun readySurface(writable: Boolean = true) = ModularPilotSurface.Ready(
        deviceLabel = "A3954",
        firmware = "04.29",
        mode = ModularPilotMode.NOISE_CANCELING,
        equalizerGains = List(10) { 0 },
        ldac = true,
        ldacAvailability = ModularPilotAvailability.Available,
        writable = writable,
        revision = 9L,
        catalog = catalog(),
    )

    @Test
    fun theSurfaceCarriesTheCatalogAndRevisionOfTheConfirmedSnapshot() {
        val view = ModularSessionView(
            sessionToken = 5uL,
            revision = 9uL,
            generation = 2uL,
            connection = ModularConnection.Ready(snapshot(catalog = snapshotCatalog())),
        ).toPilotView()

        val surface = view.toSurface() as ModularPilotSurface.Ready

        assertEquals(9L, surface.revision)
        assertEquals(catalog().map { it.settingId }, surface.catalog.map { it.settingId })
        assertEquals(ModularPilotAvailability.Available, surface.catalog.first().availability)
        assertEquals(
            "configured widget rows come from the same catalog",
            ModularPilotMode.NOISE_CANCELING,
            surface.mode,
        )
    }

    @Test
    fun configuredWidgetRowsUseTheSharedCatalogAvailabilityAndPresentation() {
        val rows = modularWidgetRows(
            listOf("spatialAudio", "spatialAudioMusicMode", "ldac", "volumeAdjustments", "batteryLevel", "absent"),
            readySurface(),
        )

        assertEquals(
            "the hidden dependent row and the absent id are omitted",
            listOf("spatialAudio", "ldac", "volumeAdjustments", "batteryLevel"),
            rows.map { row ->
                when (row) {
                    is WidgetSetting.Editable -> row.settingId
                    is WidgetSetting.Information -> row.settingId
                    is WidgetSetting.ReadOnly -> row.settingId
                    is WidgetSetting.Blocked -> row.settingId
                }
            },
        )
        assertTrue(rows[0] is WidgetSetting.Editable)
        assertEquals(
            WidgetSetting.ReadOnly("ldac", toggle, AvailabilityReason.NO_DEVICE_STATE),
            rows[1],
        )
        assertEquals(
            WidgetSetting.Blocked(
                "volumeAdjustments",
                AvailabilityReason.MODEL_WITHOUT_WRITE,
            ),
            rows[2],
        )
        assertEquals(WidgetSetting.Information("batteryLevel", Setting.InformationSetting("96/100", "96%")), rows[3])
    }

    @Test
    fun aReadOnlySurfaceKeepsConfiguredValuesWithoutAControl() {
        val rows = modularWidgetRows(listOf("spatialAudio"), readySurface(writable = false))

        assertEquals(
            listOf(
                WidgetSetting.ReadOnly(
                    "spatialAudio",
                    toggle,
                    AvailabilityReason.NO_DEVICE_STATE,
                ),
            ),
            rows,
        )
    }

    @Test
    fun theWidgetStateKeepsTheSessionRevisionAndRowsWithoutAnIdentifier() {
        val rows = modularWidgetRows(listOf("spatialAudio", "ldac"), readySurface())
        val revision = ModularPilotSurfaceRevision(
            sequence = 12L,
            sessionToken = ModularSessionToken(3L),
            snapshotRevision = 9L,
        )

        val state = readySurface().toWidgetState(revision, rows) as SettingWidgetState.Modular

        assertEquals(MODULAR_CONNECTION_READY, state.connection)
        assertEquals(12L, state.sequence)
        assertEquals(3L, state.openId)
        assertEquals(9L, state.snapshotRevision)
        assertEquals(rows, state.rows)

        val json = Json.encodeToString<SettingWidgetState>(state)
        assertEquals(state, Json.decodeFromString<SettingWidgetState>(json))

        val persisted = """{"sessionTokenGeneration":3,"viewRevision":9}"""
        val restored = Json.decodeFromString<SettingWidgetState.Modular>(persisted)
        assertEquals(SettingWidgetState.Modular(openId = 3L, snapshotRevision = 9L), restored)
        assertEquals(Json.parseToJsonElement(persisted), Json.parseToJsonElement(Json.encodeToString(restored)))
        assertFalse(json.contains("AA:BB:CC:DD:EE:FF"))
        assertFalse(json.contains("DEMO0000000"))
    }

    @Test
    fun anOlderViewRevisionActionNeverReachesTheNewerRevision() = runTest {
        var presets = 0
        var writes = 0
        val handler = ModularPilotActionHandler(
            currentSequence = { 5L },
            processId = "process",
            disconnect = {},
            retry = {},
            applyStoredQuickPreset = { presets += 1 },
            setSetting = { writes += 1 },
            currentSnapshotRevision = { 9L },
            timeoutMillis = 1_000L,
        )
        val preset = ModularPilotActionRequest(
            action = ModularPilotAction.QUICK_PRESET,
            sequence = 5L,
            processId = "process",
            openId = 3L,
            snapshotRevision = 8L,
            presetModel = "A3954",
            presetName = "travel",
            presetRevision = 3L,
        )
        val write = ModularPilotActionRequest(
            action = ModularPilotAction.SET_SETTING,
            sequence = 5L,
            processId = "process",
            openId = 3L,
            snapshotRevision = 8L,
            settingId = "ldac",
            value = com.oppzippy.openscq30.lib.wrapper.Value.BoolValue(false),
        )

        assertEquals(
            ModularPilotActionHandler.Result.Ignored(ModularPilotActionHandler.Reason.STALE_REVISION),
            handler.handle(preset),
        )
        assertEquals(
            ModularPilotActionHandler.Result.Ignored(ModularPilotActionHandler.Reason.STALE_REVISION),
            handler.handle(write),
        )
        assertEquals(0, presets)
        assertEquals(0, writes)

        assertEquals(ModularPilotActionHandler.Result.Accepted, handler.handle(preset.copy(snapshotRevision = 9L)))
        assertEquals(ModularPilotActionHandler.Result.Accepted, handler.handle(write.copy(snapshotRevision = 9L)))
        assertEquals(1, presets)
        assertEquals(1, writes)
    }

    @Test
    fun anActionFromAnotherOpenNeverRuns() = runTest {
        var disconnects = 0
        val handler = ModularPilotActionHandler(
            currentSequence = { 5L },
            processId = "process",
            disconnect = { disconnects += 1 },
            retry = {},
            currentOpenId = { 3L },
            timeoutMillis = 1_000L,
        )
        val wrong = ModularPilotActionRequest(
            action = ModularPilotAction.DISCONNECT,
            sequence = 5L,
            processId = "process",
            openId = 2L,
        )

        assertEquals(
            ModularPilotActionHandler.Result.Ignored(ModularPilotActionHandler.Reason.STALE_SESSION),
            handler.handle(wrong),
        )
        assertEquals("a token of another session must not close this one", 0, disconnects)
        assertEquals(
            ModularPilotActionHandler.Result.Accepted,
            handler.handle(wrong.copy(openId = 3L)),
        )
        assertEquals(1, disconnects)
    }

    @Test
    fun aStaleDisconnectNeverStopsTheServiceAndAFreshOneStopsTheSession() = runTest {
        val bridge = FakeModularSessionBridge()
        val service = ModularDeviceService(StandardTestDispatcher(testScheduler)) { bridge }
        val coordinator = AutoConnectCoordinator(
            session = service,
            isAutoConnectEnabled = { true },
            scope = backgroundScope,
        )
        coordinator.requestSessionOpen()
        runCurrent()
        bridge.emitReady()
        runCurrent()
        val shown = coordinator.pilotState.value
        val token = requireNotNull(shown.sessionToken)
        var stops = 0

        val staleRevision = ModularPilotActionRequest(
            action = ModularPilotAction.DISCONNECT,
            sequence = shown.sequence - 1,
            processId = "process",
            openId = token.openId,
            snapshotRevision = shown.view.revision,
        )
        assertEquals(
            DisconnectOutcome.STALE_REVISION,
            disconnectSurfaceSession(coordinator, staleRevision) { stops += 1 },
        )
        assertEquals("a stale revision must not stop the service", 0, stops)
        assertTrue("a stale revision must not close the session", service.isOpen)
        assertTrue(coordinator.pilotState.value.view.connection is ModularPilotConnection.Ready)

        val otherSession = staleRevision.copy(sequence = shown.sequence, openId = token.openId + 1)
        assertEquals(
            DisconnectOutcome.STALE_SESSION,
            disconnectSurfaceSession(coordinator, otherSession) { stops += 1 },
        )
        assertEquals("another session must not stop the service", 0, stops)
        assertTrue(service.isOpen)

        // The revision changes after the handler accepted the action, before the coordinator processes it.
        bridge.emitReady()
        runCurrent()
        val queuedFromOldRevision = staleRevision.copy(sequence = shown.sequence)
        assertEquals(
            DisconnectOutcome.STALE_REVISION,
            disconnectSurfaceSession(coordinator, queuedFromOldRevision) { stops += 1 },
        )
        assertEquals("a queued stale revision must not stop the service", 0, stops)
        assertTrue(service.isOpen)
        assertTrue(coordinator.pilotState.value.view.connection is ModularPilotConnection.Ready)

        val current = coordinator.pilotState.value
        val fresh = ModularPilotActionRequest(
            action = ModularPilotAction.DISCONNECT,
            sequence = current.sequence,
            processId = "process",
            openId = requireNotNull(current.sessionToken).openId,
            snapshotRevision = current.view.revision,
        )
        assertEquals(DisconnectOutcome.DISCONNECTED, disconnectSurfaceSession(coordinator, fresh) { stops += 1 })
        assertEquals("a confirmed disconnect stops the service once", 1, stops)
        assertFalse(service.isOpen)
        assertTrue(coordinator.pilotState.value.view.connection is ModularPilotConnection.Closed)
    }

    @Test
    fun aSettingWriteCompletedAfterThePhoneLinkLossIsDowngradedToUnconfirmed() = runTest {
        val service = mockk<ModularDeviceService>(relaxed = true)
        var blocked = false
        val request = ModularPilotActionRequest(
            action = ModularPilotAction.SET_SETTING,
            sequence = 5L,
            processId = "process",
            openId = 3L,
            snapshotRevision = 2L,
            settingId = "ldac",
            value = com.oppzippy.openscq30.lib.wrapper.Value.BoolValue(true),
        )

        // The gate is still open when the write starts and closes before the write returns.
        coEvery { service.writeSetting(any(), any(), any(), any()) } answers {
            blocked = true
            ModularWriteResult.Applied(snapshot())
        }
        assertEquals(
            ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed),
            applySurfaceSetting(request, service) { blocked },
        )
    }

    @Test
    fun aPresetAppliedAfterThePhoneLinkLossIsDowngradedToUnconfirmed() = runTest {
        val service = mockk<ModularDeviceService>(relaxed = true)
        var blocked = false
        val library = FakeStoredQuickPresetLibrary().apply {
            applyHandler = { _, _, revision ->
                blocked = true
                ModularPilotStoredPresetResult(
                    outcome = ModularPilotWriteOutcome.AlreadyInState(snapshot().toPilotSnapshot()),
                    omittedFields = 0,
                    presetRevision = revision,
                )
            }
        }
        val request = ModularPilotActionRequest(
            action = ModularPilotAction.QUICK_PRESET,
            sequence = 5L,
            processId = "process",
            openId = 3L,
            snapshotRevision = 2L,
            presetModel = "A3954",
            presetName = "travel",
            presetRevision = 7L,
        )

        val shown = ModularPilotState(
            sequence = 5L,
            view = view(2L, ModularPilotConnection.Ready(snapshot().toPilotSnapshot())),
            sessionToken = ModularSessionToken(3L),
        )
        val applications = StoredPresetApplications(service, MutableStateFlow(shown))
        val result = requireNotNull(applyStoredQuickPreset(request, library, applications) { blocked })
        assertNull(applications.current.lastAppliedPreset)

        assertEquals(ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed), result.outcome)
        assertEquals("a downgraded result names no record version", 0L, result.presetRevision)
    }

    @Test
    fun theNewActionIntentsAreIncompleteWithoutTheirTargetAndRevision() {
        assertNull(
            ModularPilotActionRequest.fromExtras(
                action = ModularPilotActionRequest.ACTION_QUICK_PRESET_NAME,
                sequence = 1L,
                processId = "p",
                openId = 3L,
                snapshotRevision = 2L,
                presetModel = "A3954",
            ),
        )
        assertNull(
            ModularPilotActionRequest.fromExtras(
                action = ModularPilotActionRequest.ACTION_SET_SETTING_NAME,
                sequence = 1L,
                processId = "p",
                openId = 3L,
                snapshotRevision = 2L,
                settingId = "ldac",
            ),
        )
        assertNull(
            ModularPilotActionRequest.fromExtras(
                action = ModularPilotActionRequest.ACTION_QUICK_PRESET_NAME,
                sequence = 1L,
                processId = "p",
                openId = 3L,
                snapshotRevision = 2L,
                presetModel = "A3954",
                presetName = "travel",
            ),
        )
        val preset = ModularPilotActionRequest.fromExtras(
            action = ModularPilotActionRequest.ACTION_QUICK_PRESET_NAME,
            sequence = 1L,
            processId = "p",
            openId = 3L,
            snapshotRevision = 2L,
            presetModel = "A3954",
            presetName = "travel",
            presetRevision = 4L,
        )
        assertNotNull(preset)
        assertEquals(ModularPilotAction.QUICK_PRESET, preset?.action)
        assertEquals(2L, preset?.snapshotRevision)
        assertEquals(4L, preset?.presetRevision)

        val base = preset!!
        assertTrue(
            "a different preset name needs its own PendingIntent identity",
            base.identityKey() != base.copy(presetName = "night").identityKey(),
        )
        assertTrue(
            "a different stored preset revision needs its own PendingIntent identity",
            base.identityKey() != base.copy(presetRevision = 5L).identityKey(),
        )
        val write = ModularPilotActionRequest(
            action = ModularPilotAction.SET_SETTING,
            sequence = 1L,
            processId = "p",
            openId = 3L,
            snapshotRevision = 2L,
            settingId = "ldac",
            value = com.oppzippy.openscq30.lib.wrapper.Value.BoolValue(true),
        )
        assertTrue(
            "a different setting or value needs its own PendingIntent identity",
            write.identityKey() != write.copy(settingId = "ambientSoundMode").identityKey() &&
                write.identityKey() != write.copy(
                    value = com.oppzippy.openscq30.lib.wrapper.Value.BoolValue(false),
                ).identityKey(),
        )
    }

    @Test
    fun refreshRedeliversTheCurrentRevisionWithoutANewSubscription() = runTest {
        val ready = state(sequence = 4L)
        val states = MutableStateFlow(ready)
        val coordinator = mockk<AutoConnectCoordinator> {
            every { pilotState } returns states
        }
        val sink = RecordingSurfaceSink()
        val presenter = ModularPilotSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = backgroundScope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
        )
        presenter.ensureStarted()
        runCurrent()
        assertEquals(listOf(4L), sink.sequences)

        // The closed-mode DeviceService rebuilt its foreground notification from the same state.
        presenter.refresh()
        runCurrent()

        assertEquals(listOf(4L, 4L), sink.sequences)
        assertEquals(sink.revisions.last().snapshotRevision, sink.revisions.first().snapshotRevision)
        assertEquals(9L, sink.revisions.last().snapshotRevision)

        states.value = state(sequence = 5L)
        runCurrent()
        presenter.refresh()
        runCurrent()
        assertEquals(listOf(4L, 4L, 5L, 5L), sink.sequences)
    }

    @Test
    fun refreshLeavesAnInactiveSurfaceAlone() = runTest {
        val closed = view(revision = 2L, connection = ModularPilotConnection.Closed)
        val states = MutableStateFlow(ModularPilotState(sequence = 3L, view = closed, sessionToken = null))
        val coordinator = mockk<AutoConnectCoordinator> {
            every { pilotState } returns states
        }
        val sink = RecordingSurfaceSink()
        val presenter = ModularPilotSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = backgroundScope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
        )
        presenter.ensureStarted()
        runCurrent()
        assertEquals(listOf(ModularPilotSurface.Inactive), sink.surfaces)

        presenter.refresh()
        advanceTimeBy(20L)
        runCurrent()

        assertEquals(listOf(ModularPilotSurface.Inactive), sink.surfaces)
    }

    @Test
    fun anOsEventOpensTheSessionAndEverySurfaceWithoutAScreen() = runTest {
        val bridges = FakeModularSessions()
        val service =
            ModularDeviceService(StandardTestDispatcher(testScheduler), bridges, {
                mockk<com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnector>()
            })
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = backgroundScope,
            targetResolver = ModularTargetResolver(
                savedDevices = { listOf(PairedDevice(ADDRESS, "SoundcoreA3954", false)) },
                discovery = RfcommServiceDiscoverySource {
                    RfcommServiceDiscovery.Discovered(
                        listOf(java.util.UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e703954")),
                    )
                },
            ),
        )
        val sink = RecordingSurfaceSink()
        val presenter = testPresenter(coordinator, backgroundScope, sink)
        presenter.ensureStarted()
        runCurrent()

        // The screen never existed: only the application-scoped presenter and coordinator run.
        val observed = mutableListOf<ModularPilotState>()
        val screenConsumer = backgroundScope.launch {
            coordinator.pilotState.collect { observed += it }
        }
        coordinator.requestSavedDeviceOpen(ADDRESS, fromSystemEvent = true)
        runCurrent()
        assertEquals(1, bridges.created.size)
        assertEquals(1, bridges.last().openRealCount)
        assertEquals(0, bridges.last().openDemoCount)
        bridges.last().emitReady()
        runCurrent()

        val ready = sink.surfaces.last() as ModularPilotSurface.Ready
        val current = coordinator.pilotState.value
        assertEquals(1, bridges.last().subscribeCount)
        assertEquals(1, service.subscriptionCount)
        assertEquals(current.sequence, sink.revisions.last().sequence)
        assertEquals(current.view.revision, sink.revisions.last().snapshotRevision)
        assertEquals(current.sequence, observed.last().sequence)
        assertEquals(current.view.revision, ready.revision)
        assertEquals("A3954", ready.deviceLabel)
        screenConsumer.cancel()
    }

    @Test
    fun theWidgetConfigurationSourceIsTheModularSnapshotNotALegacyConnection() {
        val state = state(sequence = 4L)

        val source = widgetConfigurationSource(state)

        assertNotNull(source)
        assertEquals("SoundcoreA3954", source?.modelKey)
        assertEquals(
            catalog().groupBy { it.category }.mapValues { (_, entries) -> entries.map { it.settingId } },
            source?.categories?.toMap(),
        )
    }

    @Test
    fun aConnectingOrClosedStateHasNoWidgetConfigurationSource() {
        val closed = view(revision = 2L, connection = ModularPilotConnection.Closed)
        assertNull(
            widgetConfigurationSource(
                ModularPilotState(sequence = 5L, view = closed, sessionToken = null),
            ),
        )
    }

    @Test
    fun theTileKeepsTheLastConfirmedValueButNotTheWriteDuringRecovery() {
        val reconnecting = ModularPilotSurface.Reconnecting(
            deviceLabel = "A3954",
            firmware = "04.29",
            mode = ModularPilotMode.NOISE_CANCELING,
            equalizerGains = List(10) { 0 },
            ldac = true,
            failure = ModularPilotFailure.Transport(
                stage = ModularPilotIoStage.RECEIVE,
                failure = ModularPilotTransportFailure.DISCONNECTED,
            ),
            revision = 9L,
            catalog = catalog(),
        )
        ModularPilotTile.update(reconnecting, sessionToken = ModularSessionToken(3L))

        val tile = ModularPilotTile.state.value
        assertEquals(true, tile?.enabled)
        assertEquals(false, tile?.writable)
        assertEquals(3L, tile?.sessionToken?.openId)
        assertEquals(9L, tile?.snapshotRevision)
    }

    @Test
    fun aNewConfirmedRevisionUpdatesTheConfiguredBatteryRow() {
        val updated = catalog().map { entry ->
            if (entry.settingId == "batteryLevel") {
                entry.copy(setting = Setting.InformationSetting("91/100", "91%"))
            } else {
                entry
            }
        }
        val rows = modularWidgetRows(
            listOf("batteryLevel"),
            readySurface().copy(catalog = updated),
        )

        assertEquals(
            listOf(WidgetSetting.Information("batteryLevel", Setting.InformationSetting("91/100", "91%"))),
            rows,
        )
    }

    @Test
    fun quickPresetButtonsNeedAFreshWritableRevisionAndAnExistingPreset() {
        val ready = readySurface()

        val content = modularNotificationContent(
            surface = ready,
            featuredSettingIds = listOf("batteryLevel"),
            slotNames = listOf("travel", null, "gone"),
            existingPresets = mapOf("travel" to 7L, "gone" to 8L),
        )

        assertEquals(listOf("batteryLevel"), content.featuredSettingIds)
        assertEquals(
            listOf(VersionedQuickPresetNotificationSlot(0, "travel", 7L)),
            content.quickPresets,
        )
        assertEquals(
            "the slot carries the stored revision read while building the notification",
            7L,
            content.quickPresets.single().revision,
        )
        assertEquals(
            "a slot naming a removed preset is dropped while the later slot keeps its index",
            listOf(VersionedQuickPresetNotificationSlot(1, "travel", 9L)),
            modularNotificationContent(
                surface = ready,
                featuredSettingIds = emptyList(),
                slotNames = listOf("gone", "travel"),
                existingPresets = mapOf("travel" to 9L),
            ).quickPresets,
        )
        assertTrue(
            "a recovering or read-only revision offers no preset write",
            modularNotificationContent(
                surface = ready.copy(writable = false),
                featuredSettingIds = listOf("batteryLevel"),
                slotNames = listOf("travel"),
                existingPresets = mapOf("travel" to 7L),
            ).quickPresets.isEmpty(),
        )
        assertTrue(
            "a connecting surface offers no preset write",
            modularNotificationContent(
                surface = ModularPilotSurface.Connecting("A3954"),
                featuredSettingIds = emptyList(),
                slotNames = listOf("travel"),
                existingPresets = mapOf("travel" to 7L),
            ).quickPresets.isEmpty(),
        )
        assertTrue(
            "a preset library that cannot be read hides every preset button",
            modularNotificationContent(
                surface = ready,
                featuredSettingIds = listOf("batteryLevel"),
                slotNames = listOf("travel"),
                existingPresets = null,
            ).quickPresets.isEmpty(),
        )
    }

    @Test
    fun aRecoveringWidgetShowsReadOnlyRowsFromTheLastConfirmedCatalog() {
        val reconnecting = ModularPilotSurface.Reconnecting(
            deviceLabel = "A3954",
            firmware = "04.29",
            mode = ModularPilotMode.NOISE_CANCELING,
            equalizerGains = List(10) { 0 },
            ldac = true,
            failure = ModularPilotFailure.Transport(
                stage = ModularPilotIoStage.RECEIVE,
                failure = ModularPilotTransportFailure.DISCONNECTED,
            ),
            revision = 9L,
            catalog = catalog(),
        )

        val rows = modularWidgetRows(
            listOf("spatialAudio", "ldac", "batteryLevel", "volumeAdjustments"),
            reconnecting,
        )

        assertTrue("a recovering widget offers no control", rows.none { it is WidgetSetting.Editable })
        assertEquals(
            listOf("spatialAudio", "ldac", "batteryLevel", "volumeAdjustments"),
            rows.map { row ->
                when (row) {
                    is WidgetSetting.Editable -> row.settingId
                    is WidgetSetting.Information -> row.settingId
                    is WidgetSetting.ReadOnly -> row.settingId
                    is WidgetSetting.Blocked -> row.settingId
                }
            },
        )
        assertTrue(rows[0] is WidgetSetting.ReadOnly)
        assertEquals(WidgetSetting.Information("batteryLevel", Setting.InformationSetting("96/100", "96%")), rows[2])

        val state = reconnecting.toWidgetState(
            ModularPilotSurfaceRevision(4L, ModularSessionToken(1L), 9L),
            rows,
        ) as SettingWidgetState.Modular
        assertEquals(MODULAR_CONNECTION_RECONNECTING, state.connection)
        assertEquals(rows, state.rows)
        assertEquals(9L, state.snapshotRevision)
    }

    @Test
    fun aStoredPresetWhoseRevisionMovedOnSendsNoFrame() = runTest {
        val bridge = FakeModularSessionBridge()
        val service = ModularDeviceService(StandardTestDispatcher(testScheduler)) { bridge }
        val coordinator = AutoConnectCoordinator(
            session = service,
            isAutoConnectEnabled = { true },
            scope = backgroundScope,
        )
        coordinator.requestSessionOpen()
        runCurrent()
        bridge.emitReady()
        runCurrent()
        val shown = coordinator.pilotState.value
        val shownRevision = shown.view.revision
        val token = requireNotNull(shown.sessionToken)

        // The handler accepted the action for shownRevision; before the service runs it, a new revision is published.
        bridge.emitReady(revision = bridge.current.revision + 1uL)
        runCurrent()
        assertTrue(coordinator.pilotState.value.sequence > shown.sequence)

        val stale = service.applyStoredQuickPreset(
            store = "store",
            model = "A3954",
            name = "travel",
            presetRevision = 42L,
            snapshotRevision = shownRevision,
            sessionToken = token,
        ).toPilotStoredPresetResult()
        assertEquals(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_REVISION),
            stale.outcome,
        )
        assertEquals(0, stale.omittedFields)
        assertEquals(0L, stale.presetRevision)
        assertTrue("a stale stored preset sends no frame", bridge.storedPresetApplies.isEmpty())
        assertEquals(1, bridge.storedPresetApplyCalls.size)
        assertEquals(shownRevision.toULong(), bridge.storedPresetApplyCalls.single().snapshotRevision)

        val fresh = coordinator.pilotState.value
        val applied = service.applyStoredQuickPreset(
            store = "store",
            model = "A3954",
            name = "travel",
            presetRevision = 42L,
            snapshotRevision = fresh.view.revision,
            sessionToken = requireNotNull(fresh.sessionToken),
        ).toPilotStoredPresetResult()
        assertTrue(applied.outcome is ModularPilotWriteOutcome.Applied)
        assertEquals(42L, applied.presetRevision)
        assertEquals(listOf("A3954" to "travel"), bridge.storedPresetApplies)
        coordinator.disconnectSession()
        runCurrent()
    }

    @Test
    fun aStoredPresetWhoseRecordRevisionChangedIsRejectedWithoutAFrame() = runTest {
        val bridge = FakeModularSessionBridge()
        bridge.storedPresetRevisions["A3954" to "travel"] = 2uL
        val service = ModularDeviceService(StandardTestDispatcher(testScheduler)) { bridge }
        val coordinator = AutoConnectCoordinator(
            session = service,
            isAutoConnectEnabled = { true },
            scope = backgroundScope,
        )
        coordinator.requestSessionOpen()
        runCurrent()
        bridge.emitReady()
        runCurrent()
        val shown = coordinator.pilotState.value
        val stale = service.applyStoredQuickPreset(
            store = "store",
            model = "A3954",
            name = "travel",
            presetRevision = 1L,
            snapshotRevision = shown.view.revision,
            sessionToken = requireNotNull(shown.sessionToken),
        ).toPilotStoredPresetResult()

        assertEquals(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_STORED_PRESET),
            stale.outcome,
        )
        assertEquals(0L, stale.presetRevision)
        assertEquals(1uL, bridge.storedPresetApplyCalls.single().presetRevision)
        assertTrue("a stale stored version sends no frame", bridge.storedPresetApplies.isEmpty())

        val applied = service.applyStoredQuickPreset(
            store = "store",
            model = "A3954",
            name = "travel",
            presetRevision = 2L,
            snapshotRevision = shown.view.revision,
            sessionToken = requireNotNull(shown.sessionToken),
        ).toPilotStoredPresetResult()
        assertTrue(applied.outcome is ModularPilotWriteOutcome.Applied)
        assertEquals(2L, applied.presetRevision)
        assertEquals(listOf("A3954" to "travel"), bridge.storedPresetApplies)
        coordinator.disconnectSession()
        runCurrent()
    }

    @Test
    fun privacyProjectionDoesNotCarryUnselectedSensitiveCatalogValues() {
        val sensitive = listOf(
            ModularPilotCatalogEntry(
                "serialNumber",
                "information",
                ModularPilotSettingKind.INFORMATION,
                Setting.InformationSetting("DEMO0000000", "DEMO0000000"),
                ModularPilotAvailability.Available,
            ),
            ModularPilotCatalogEntry(
                "hostDevice",
                "information",
                ModularPilotSettingKind.INFORMATION,
                Setting.InformationSetting("Kitchen Speaker", "Kitchen Speaker"),
                ModularPilotAvailability.Available,
            ),
            ModularPilotCatalogEntry(
                "dualConnectionsDevices",
                "information",
                ModularPilotSettingKind.INFORMATION,
                Setting.InformationSetting("AA:BB:CC:DD:EE:FF Kitchen Speaker", "AA:BB:CC:DD:EE:FF Kitchen Speaker"),
                ModularPilotAvailability.Available,
            ),
        )
        val surface = readySurface().copy(catalog = catalog() + sensitive)
        val rows = modularWidgetRows(listOf("spatialAudio"), surface)
        val state = surface.toWidgetState(
            ModularPilotSurfaceRevision(7L, ModularSessionToken(1L), 9L),
            rows,
        ) as SettingWidgetState.Modular
        val representations = listOf(
            Json.encodeToString<SettingWidgetState>(state),
            surface.toString(),
            state.toString(),
        )
        for (text in representations) {
            assertFalse("MAC leaked: $text", text.contains("AA:BB:CC:DD:EE:FF"))
            assertFalse("serial leaked: $text", text.contains("DEMO0000000"))
            assertFalse("source name leaked: $text", text.contains("Kitchen Speaker"))
        }
        val content = modularNotificationContent(
            surface = surface,
            featuredSettingIds = listOf("spatialAudio"),
            slotNames = listOf("travel"),
            existingPresets = mapOf("travel" to 5L),
        )
        assertFalse(content.toString().contains("AA:BB:CC:DD:EE:FF"))
        assertFalse(content.toString().contains("DEMO0000000"))
        assertFalse(content.toString().contains("Kitchen Speaker"))
    }

    private fun state(sequence: Long): ModularPilotState = ModularPilotState(
        sequence = sequence,
        view = ModularPilotView(
            revision = 9L,
            generation = 3L,
            connection = ModularPilotConnection.Ready(snapshot(catalog = snapshotCatalog()).toPilotSnapshot()),
        ),
        sessionToken = ModularSessionToken(3L),
    )

    private fun view(revision: Long, connection: ModularPilotConnection): ModularPilotView = ModularSessionView(
        sessionToken = 0uL,
        revision = revision.toULong(),
        generation = 0uL,
        connection = ModularConnection.Closed,
    ).toPilotView().copy(connection = connection)

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:FF"
    }
}
