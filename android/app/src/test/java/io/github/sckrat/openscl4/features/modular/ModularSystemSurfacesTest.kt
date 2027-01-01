package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.autoconnect.DisconnectOutcome
import io.github.sckrat.openscl4.features.soundcoredevice.ModularTargetResolver
import io.github.sckrat.openscl4.features.soundcoredevice.RfcommServiceDiscovery
import io.github.sckrat.openscl4.features.soundcoredevice.RfcommServiceDiscoverySource
import io.github.sckrat.openscl4.features.soundcoredevice.service.VersionedQuickPresetNotificationSlot
import io.github.sckrat.openscl4.lib.bindings.AvailabilityReason
import io.github.sckrat.openscl4.lib.bindings.ClientSettingAvailability
import io.github.sckrat.openscl4.lib.bindings.ModularCatalogEntry
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularSessionView
import io.github.sckrat.openscl4.lib.bindings.ModularSettingKind
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
import io.github.sckrat.openscl4.lib.wrapper.Select
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.widget.MODULAR_CONNECTION_READY
import io.github.sckrat.openscl4.widget.MODULAR_CONNECTION_RECONNECTING
import io.github.sckrat.openscl4.widget.SettingWidgetState
import io.github.sckrat.openscl4.widget.WidgetSetting
import io.github.sckrat.openscl4.widget.modularWidgetRows
import io.github.sckrat.openscl4.widget.toWidgetState
import io.github.sckrat.openscl4.widget.widgetConfigurationSource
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
 * consuming the one `AutoConnectCoordinator.sessionState` flow and the catalog of the same confirmed
 * revision, while actions stay bound to the surface sequence, session token and session revision.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ModularSystemSurfacesTest {
    private val toggle = Setting.ToggleSetting(true)
    private val select = Setting.SelectSetting(
        Select(listOf("Music", "Podcast"), listOf("Music", "Podcast")),
        "Podcast",
    )

    /** The catalog as the shared session projection carries it: a hidden row, a read-only and an unavailable one. */
    private fun catalog(): List<SessionCatalogEntry> = listOf(
        SessionCatalogEntry(
            "spatialAudio",
            "general",
            SessionSettingKind.CONTROL,
            toggle,
            SessionAvailability.Available,
        ),
        SessionCatalogEntry(
            "spatialAudioMusicMode",
            "general",
            SessionSettingKind.CONTROL,
            toggle,
            SessionAvailability.Available,
        ),
        SessionCatalogEntry(
            "spatialAudioMode",
            "general",
            SessionSettingKind.CONTROL,
            select,
            SessionAvailability.Available,
        ),
        SessionCatalogEntry(
            "ldac",
            "general",
            SessionSettingKind.CONTROL,
            toggle,
            SessionAvailability.ReadOnly(SessionAvailabilityReason.NO_DEVICE_STATE),
        ),
        SessionCatalogEntry(
            "volumeAdjustments",
            "general",
            SessionSettingKind.CONTROL,
            toggle,
            SessionAvailability.Unavailable(SessionAvailabilityReason.MODEL_WITHOUT_WRITE),
        ),
        SessionCatalogEntry(
            "batteryLevel",
            "information",
            SessionSettingKind.INFORMATION,
            Setting.InformationSetting("96/100", "96%"),
            SessionAvailability.Available,
        ),
    )

    /** The same catalog as the UniFFI snapshot publishes it, before `toSessionSnapshot` maps it. */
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

    private fun readySurface(writable: Boolean = true) = DeviceSurface.Ready(
        deviceLabel = "A3954",
        firmware = "04.29",
        mode = SessionMode.NOISE_CANCELING,
        equalizerGains = List(10) { 0 },
        ldac = true,
        ldacAvailability = SessionAvailability.Available,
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
        ).toSessionView()

        val surface = view.toSurface() as DeviceSurface.Ready

        assertEquals(9L, surface.revision)
        assertEquals(catalog().map { it.settingId }, surface.catalog.map { it.settingId })
        assertEquals(SessionAvailability.Available, surface.catalog.first().availability)
        assertEquals(
            "configured widget rows come from the same catalog",
            SessionMode.NOISE_CANCELING,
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
        val revision = DeviceSurfaceRevision(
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
        val handler = DeviceActionHandler(
            currentSequence = { 5L },
            processId = "process",
            disconnect = {},
            retry = {},
            applyStoredQuickPreset = { presets += 1 },
            setSetting = { writes += 1 },
            currentSnapshotRevision = { 9L },
            timeoutMillis = 1_000L,
        )
        val preset = DeviceActionRequest(
            action = DeviceAction.QUICK_PRESET,
            sequence = 5L,
            processId = "process",
            openId = 3L,
            snapshotRevision = 8L,
            presetModel = "A3954",
            presetName = "travel",
            presetRevision = 3L,
        )
        val write = DeviceActionRequest(
            action = DeviceAction.SET_SETTING,
            sequence = 5L,
            processId = "process",
            openId = 3L,
            snapshotRevision = 8L,
            settingId = "ldac",
            value = io.github.sckrat.openscl4.lib.wrapper.Value.BoolValue(false),
        )

        assertEquals(
            DeviceActionHandler.Result.Ignored(DeviceActionHandler.Reason.STALE_REVISION),
            handler.handle(preset),
        )
        assertEquals(
            DeviceActionHandler.Result.Ignored(DeviceActionHandler.Reason.STALE_REVISION),
            handler.handle(write),
        )
        assertEquals(0, presets)
        assertEquals(0, writes)

        assertEquals(DeviceActionHandler.Result.Accepted, handler.handle(preset.copy(snapshotRevision = 9L)))
        assertEquals(DeviceActionHandler.Result.Accepted, handler.handle(write.copy(snapshotRevision = 9L)))
        assertEquals(1, presets)
        assertEquals(1, writes)
    }

    @Test
    fun anActionFromAnotherOpenNeverRuns() = runTest {
        var disconnects = 0
        val handler = DeviceActionHandler(
            currentSequence = { 5L },
            processId = "process",
            disconnect = { disconnects += 1 },
            retry = {},
            currentOpenId = { 3L },
            timeoutMillis = 1_000L,
        )
        val wrong = DeviceActionRequest(
            action = DeviceAction.DISCONNECT,
            sequence = 5L,
            processId = "process",
            openId = 2L,
        )

        assertEquals(
            DeviceActionHandler.Result.Ignored(DeviceActionHandler.Reason.STALE_SESSION),
            handler.handle(wrong),
        )
        assertEquals("a token of another session must not close this one", 0, disconnects)
        assertEquals(
            DeviceActionHandler.Result.Accepted,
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
        val shown = coordinator.sessionState.value
        val token = requireNotNull(shown.sessionToken)
        var stops = 0

        val staleRevision = DeviceActionRequest(
            action = DeviceAction.DISCONNECT,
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
        assertTrue(coordinator.sessionState.value.view.connection is SessionConnection.Ready)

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
        assertTrue(coordinator.sessionState.value.view.connection is SessionConnection.Ready)

        val current = coordinator.sessionState.value
        val fresh = DeviceActionRequest(
            action = DeviceAction.DISCONNECT,
            sequence = current.sequence,
            processId = "process",
            openId = requireNotNull(current.sessionToken).openId,
            snapshotRevision = current.view.revision,
        )
        assertEquals(DisconnectOutcome.DISCONNECTED, disconnectSurfaceSession(coordinator, fresh) { stops += 1 })
        assertEquals("a confirmed disconnect stops the service once", 1, stops)
        assertFalse(service.isOpen)
        assertTrue(coordinator.sessionState.value.view.connection is SessionConnection.Closed)
    }

    @Test
    fun aSettingWriteCompletedAfterThePhoneLinkLossIsDowngradedToUnconfirmed() = runTest {
        val service = mockk<ModularDeviceService>(relaxed = true)
        var blocked = false
        val request = DeviceActionRequest(
            action = DeviceAction.SET_SETTING,
            sequence = 5L,
            processId = "process",
            openId = 3L,
            snapshotRevision = 2L,
            settingId = "ldac",
            value = io.github.sckrat.openscl4.lib.wrapper.Value.BoolValue(true),
        )

        // The gate is still open when the write starts and closes before the write returns.
        coEvery { service.writeSetting(any(), any(), any(), any()) } answers {
            blocked = true
            ModularWriteResult.Applied(snapshot())
        }
        assertEquals(
            SessionWriteOutcome.Failed(SessionCommandFailure.Unconfirmed),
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
                SessionStoredPresetResult(
                    outcome = SessionWriteOutcome.AlreadyInState(snapshot().toSessionSnapshot()),
                    omittedFields = 0,
                    presetRevision = revision,
                )
            }
        }
        val request = DeviceActionRequest(
            action = DeviceAction.QUICK_PRESET,
            sequence = 5L,
            processId = "process",
            openId = 3L,
            snapshotRevision = 2L,
            presetModel = "A3954",
            presetName = "travel",
            presetRevision = 7L,
        )

        val shown = DeviceSessionState(
            sequence = 5L,
            view = view(2L, SessionConnection.Ready(snapshot().toSessionSnapshot())),
            sessionToken = ModularSessionToken(3L),
        )
        val applications = StoredPresetApplications(service, MutableStateFlow(shown))
        val result = requireNotNull(applyStoredQuickPreset(request, library, applications) { blocked })
        assertNull(applications.current.lastAppliedPreset)

        assertEquals(SessionWriteOutcome.Failed(SessionCommandFailure.Unconfirmed), result.outcome)
        assertEquals("a downgraded result names no record version", 0L, result.presetRevision)
    }

    @Test
    fun theNewActionIntentsAreIncompleteWithoutTheirTargetAndRevision() {
        assertNull(
            DeviceActionRequest.fromExtras(
                action = DeviceActionRequest.ACTION_QUICK_PRESET_NAME,
                sequence = 1L,
                processId = "p",
                openId = 3L,
                snapshotRevision = 2L,
                presetModel = "A3954",
            ),
        )
        assertNull(
            DeviceActionRequest.fromExtras(
                action = DeviceActionRequest.ACTION_SET_SETTING_NAME,
                sequence = 1L,
                processId = "p",
                openId = 3L,
                snapshotRevision = 2L,
                settingId = "ldac",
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
            ),
        )
        val preset = DeviceActionRequest.fromExtras(
            action = DeviceActionRequest.ACTION_QUICK_PRESET_NAME,
            sequence = 1L,
            processId = "p",
            openId = 3L,
            snapshotRevision = 2L,
            presetModel = "A3954",
            presetName = "travel",
            presetRevision = 4L,
        )
        assertNotNull(preset)
        assertEquals(DeviceAction.QUICK_PRESET, preset?.action)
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
        val write = DeviceActionRequest(
            action = DeviceAction.SET_SETTING,
            sequence = 1L,
            processId = "p",
            openId = 3L,
            snapshotRevision = 2L,
            settingId = "ldac",
            value = io.github.sckrat.openscl4.lib.wrapper.Value.BoolValue(true),
        )
        assertTrue(
            "a different setting or value needs its own PendingIntent identity",
            write.identityKey() != write.copy(settingId = "ambientSoundMode").identityKey() &&
                write.identityKey() != write.copy(
                    value = io.github.sckrat.openscl4.lib.wrapper.Value.BoolValue(false),
                ).identityKey(),
        )
    }

    @Test
    fun refreshRedeliversTheCurrentRevisionWithoutANewSubscription() = runTest {
        val ready = state(sequence = 4L)
        val states = MutableStateFlow(ready)
        val coordinator = mockk<AutoConnectCoordinator> {
            every { sessionState } returns states
        }
        val sink = RecordingSurfaceSink()
        val presenter = DeviceSurfacePresenter(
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
        val closed = view(revision = 2L, connection = SessionConnection.Closed)
        val states = MutableStateFlow(DeviceSessionState(sequence = 3L, view = closed, sessionToken = null))
        val coordinator = mockk<AutoConnectCoordinator> {
            every { sessionState } returns states
        }
        val sink = RecordingSurfaceSink()
        val presenter = DeviceSurfacePresenter(
            coordinator = coordinator,
            sink = sink,
            scope = backgroundScope,
            logger = { _, _ -> },
            retryDelayMillis = 10L,
        )
        presenter.ensureStarted()
        runCurrent()
        assertEquals(listOf(DeviceSurface.Inactive), sink.surfaces)

        presenter.refresh()
        advanceTimeBy(20L)
        runCurrent()

        assertEquals(listOf(DeviceSurface.Inactive), sink.surfaces)
    }

    @Test
    fun anOsEventOpensTheSessionAndEverySurfaceWithoutAScreen() = runTest {
        val bridges = FakeModularSessions()
        val service =
            ModularDeviceService(StandardTestDispatcher(testScheduler), bridges, {
                mockk<io.github.sckrat.openscl4.lib.bindings.AndroidRfcommConnector>()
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
        val observed = mutableListOf<DeviceSessionState>()
        val screenConsumer = backgroundScope.launch {
            coordinator.sessionState.collect { observed += it }
        }
        coordinator.requestSavedDeviceOpen(ADDRESS, fromSystemEvent = true)
        runCurrent()
        assertEquals(1, bridges.created.size)
        assertEquals(1, bridges.last().openRealCount)
        assertEquals(0, bridges.last().openDemoCount)
        bridges.last().emitReady()
        runCurrent()

        val ready = sink.surfaces.last() as DeviceSurface.Ready
        val current = coordinator.sessionState.value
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
        val closed = view(revision = 2L, connection = SessionConnection.Closed)
        assertNull(
            widgetConfigurationSource(
                DeviceSessionState(sequence = 5L, view = closed, sessionToken = null),
            ),
        )
    }

    @Test
    fun theTileKeepsTheLastConfirmedValueButNotTheWriteDuringRecovery() {
        val reconnecting = DeviceSurface.Reconnecting(
            deviceLabel = "A3954",
            firmware = "04.29",
            mode = SessionMode.NOISE_CANCELING,
            equalizerGains = List(10) { 0 },
            ldac = true,
            failure = SessionFailure.Transport(
                stage = SessionIoStage.RECEIVE,
                failure = SessionTransportFailure.DISCONNECTED,
            ),
            revision = 9L,
            catalog = catalog(),
        )
        DeviceTile.update(reconnecting, sessionToken = ModularSessionToken(3L))

        val tile = DeviceTile.state.value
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
                surface = DeviceSurface.Connecting("A3954"),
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
        val reconnecting = DeviceSurface.Reconnecting(
            deviceLabel = "A3954",
            firmware = "04.29",
            mode = SessionMode.NOISE_CANCELING,
            equalizerGains = List(10) { 0 },
            ldac = true,
            failure = SessionFailure.Transport(
                stage = SessionIoStage.RECEIVE,
                failure = SessionTransportFailure.DISCONNECTED,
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
            DeviceSurfaceRevision(4L, ModularSessionToken(1L), 9L),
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
        val shown = coordinator.sessionState.value
        val shownRevision = shown.view.revision
        val token = requireNotNull(shown.sessionToken)

        // The handler accepted the action for shownRevision; before the service runs it, a new revision is published.
        bridge.emitReady(revision = bridge.current.revision + 1uL)
        runCurrent()
        assertTrue(coordinator.sessionState.value.sequence > shown.sequence)

        val stale = service.applyStoredQuickPreset(
            store = "store",
            model = "A3954",
            name = "travel",
            presetRevision = 42L,
            snapshotRevision = shownRevision,
            sessionToken = token,
        ).toSessionStoredPresetResult()
        assertEquals(
            SessionWriteOutcome.Rejected(SessionRejection.STALE_REVISION),
            stale.outcome,
        )
        assertEquals(0, stale.omittedFields)
        assertEquals(0L, stale.presetRevision)
        assertTrue("a stale stored preset sends no frame", bridge.storedPresetApplies.isEmpty())
        assertEquals(1, bridge.storedPresetApplyCalls.size)
        assertEquals(shownRevision.toULong(), bridge.storedPresetApplyCalls.single().snapshotRevision)

        val fresh = coordinator.sessionState.value
        val applied = service.applyStoredQuickPreset(
            store = "store",
            model = "A3954",
            name = "travel",
            presetRevision = 42L,
            snapshotRevision = fresh.view.revision,
            sessionToken = requireNotNull(fresh.sessionToken),
        ).toSessionStoredPresetResult()
        assertTrue(applied.outcome is SessionWriteOutcome.Applied)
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
        val shown = coordinator.sessionState.value
        val stale = service.applyStoredQuickPreset(
            store = "store",
            model = "A3954",
            name = "travel",
            presetRevision = 1L,
            snapshotRevision = shown.view.revision,
            sessionToken = requireNotNull(shown.sessionToken),
        ).toSessionStoredPresetResult()

        assertEquals(
            SessionWriteOutcome.Rejected(SessionRejection.STALE_STORED_PRESET),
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
        ).toSessionStoredPresetResult()
        assertTrue(applied.outcome is SessionWriteOutcome.Applied)
        assertEquals(2L, applied.presetRevision)
        assertEquals(listOf("A3954" to "travel"), bridge.storedPresetApplies)
        coordinator.disconnectSession()
        runCurrent()
    }

    @Test
    fun privacyProjectionDoesNotCarryUnselectedSensitiveCatalogValues() {
        val sensitive = listOf(
            SessionCatalogEntry(
                "serialNumber",
                "information",
                SessionSettingKind.INFORMATION,
                Setting.InformationSetting("DEMO0000000", "DEMO0000000"),
                SessionAvailability.Available,
            ),
            SessionCatalogEntry(
                "hostDevice",
                "information",
                SessionSettingKind.INFORMATION,
                Setting.InformationSetting("Kitchen Speaker", "Kitchen Speaker"),
                SessionAvailability.Available,
            ),
            SessionCatalogEntry(
                "dualConnectionsDevices",
                "information",
                SessionSettingKind.INFORMATION,
                Setting.InformationSetting("AA:BB:CC:DD:EE:FF Kitchen Speaker", "AA:BB:CC:DD:EE:FF Kitchen Speaker"),
                SessionAvailability.Available,
            ),
        )
        val surface = readySurface().copy(catalog = catalog() + sensitive)
        val rows = modularWidgetRows(listOf("spatialAudio"), surface)
        val state = surface.toWidgetState(
            DeviceSurfaceRevision(7L, ModularSessionToken(1L), 9L),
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

    private fun state(sequence: Long): DeviceSessionState = DeviceSessionState(
        sequence = sequence,
        view = SessionView(
            revision = 9L,
            generation = 3L,
            connection = SessionConnection.Ready(snapshot(catalog = snapshotCatalog()).toSessionSnapshot()),
        ),
        sessionToken = ModularSessionToken(3L),
    )

    private fun view(revision: Long, connection: SessionConnection): SessionView = ModularSessionView(
        sessionToken = 0uL,
        revision = revision.toULong(),
        generation = 0uL,
        connection = ModularConnection.Closed,
    ).toSessionView().copy(connection = connection)

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:FF"
    }
}
