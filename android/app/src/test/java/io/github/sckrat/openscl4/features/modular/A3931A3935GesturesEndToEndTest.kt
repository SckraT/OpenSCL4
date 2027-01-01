package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommConnector
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommLink
import io.github.sckrat.openscl4.lib.bindings.ClientSettingAvailability
import io.github.sckrat.openscl4.lib.bindings.ClientSettingControl
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularRejection
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommService
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommTarget
import io.github.sckrat.openscl4.lib.bindings.ModularSessionService
import io.github.sckrat.openscl4.lib.bindings.ModularSessionView
import io.github.sckrat.openscl4.lib.bindings.ModularSettingKind
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.widget.WidgetSetting
import io.github.sckrat.openscl4.widget.modularWidgetRows
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Real generated-UniFFI end-to-end checks of the A3931/A3935 six-gesture rows (#468).
 *
 * Only the Android platform socket is scripted: the generated `ModularSessionService.openReal`
 * binding, the Rust session/protocol, the confirmed catalog and the typed write result all run
 * for real. The disabled reference and the enabled/mixed reconstructions come from the committed
 * legacy fixture `core/data/a3931-a3935-state-reference.json` with explicit flag/action literals;
 * the expected outbound bytes are literal `[side, button id, action]` bodies from the legacy test
 * contract, not produced by this responder.
 */
class A3931A3935GesturesEndToEndTest {
    @Test(timeout = 120_000)
    fun a3931AndA3935EnabledReconstructionIsReversibleThroughGeneratedBindings() = runBlocking {
        for ((code, identity) in listOf("A3931" to A3931_IDENTITY, "A3935" to A3935_IDENTITY)) {
            val connector = ScriptedConnector(
                identity = hex(identity),
                states = listOf(
                    ENABLED_STATE,
                    ENABLED_STATE,
                    ENABLED_LEFT_DOUBLE_PLAY_PAUSE,
                    ENABLED_LEFT_DOUBLE_PLAY_PAUSE,
                    ENABLED_STATE,
                ).map(::hex),
            )
            val service = ModularSessionService()
            try {
                service.openReal(
                    ModularRfcommTarget(ADDRESS, TEST_SERVICE_UUID, false),
                    connector,
                )
                val ready = awaitDirectView(service) { it.connection is ModularConnection.Ready }
                val snapshot = (ready.connection as ModularConnection.Ready).snapshot
                assertEquals(code, snapshot.model)
                assertEquals(
                    "Connected",
                    (
                        snapshot.catalog.single { it.settingId == "twsStatus" }.setting
                            as Setting.InformationSetting
                        ).value,
                )
                for ((id, initial) in INITIAL_VALUES) {
                    val entry = snapshot.catalog.single { it.settingId == id }
                    assertEquals("$code/$id kind", ModularSettingKind.CONTROL, entry.kind)
                    assertEquals("buttonConfiguration", entry.category)
                    assertEquals(
                        "$code/$id availability",
                        ClientSettingAvailability.Available,
                        entry.availability,
                    )
                    val setting = entry.setting as Setting.OptionalSelectSetting
                    assertEquals(
                        "$code/$id options",
                        listOf(
                            "VolumeUp",
                            "VolumeDown",
                            "PreviousSong",
                            "NextSong",
                            "AmbientSoundMode",
                            "VoiceAssistant",
                            "PlayPause",
                        ),
                        setting.setting.options,
                    )
                    assertEquals("$code/$id initial selection", initial, setting.value)
                }
                assertNull(
                    "$code publishes only its six registered gestures",
                    snapshot.catalog.firstOrNull { it.settingId == "leftTriplePress" },
                )

                val applied = service.writeSetting(
                    ready.sessionToken,
                    ready.revision,
                    "leftDoublePress",
                    """{"type":"optionalString","value":"PlayPause"}""",
                ) as ModularWriteResult.Applied
                val changed = applied.snapshot.catalog.single { it.settingId == "leftDoublePress" }
                    .setting as Setting.OptionalSelectSetting
                assertEquals("PlayPause", changed.value)
                for ((id, initial) in INITIAL_VALUES) {
                    if (id == "leftDoublePress") continue
                    val value = (
                        applied.snapshot.catalog.single { it.settingId == id }.setting
                            as Setting.OptionalSelectSetting
                        ).value
                    assertEquals("$code/$id neighbour after write", initial, value)
                }
                assertEquals(
                    "$code: the generated binding write sends the literal 04 81 body",
                    listOf(listOf(0, 0, 0x26)),
                    connector.bodiesOf(0x04, 0x81).map { body -> body.map { it.toInt() and 0xff } },
                )
                assertTrue(
                    "$code: an enabled button needs no 04 83 frame",
                    connector.bodiesOf(0x04, 0x83).isEmpty(),
                )
                val changedView = awaitDirectView(service) { view ->
                    view.revision > ready.revision && view.connection is ModularConnection.Ready
                }
                assertEquals(
                    "PlayPause",
                    (
                        (changedView.connection as ModularConnection.Ready).snapshot.catalog
                            .single { it.settingId == "leftDoublePress" }.setting
                            as Setting.OptionalSelectSetting
                        ).value,
                )

                val framesBeforeDisable = connector.bodiesOf(0x04, 0x81).size
                assertEquals(
                    "$code: disabling is refused by the legacy NotDisablable registration",
                    ModularWriteResult.Rejected(ModularRejection.UNAVAILABLE_SETTING),
                    service.writeSetting(
                        changedView.sessionToken,
                        changedView.revision,
                        "leftDoublePress",
                        """{"type":"optionalString","value":null}""",
                    ),
                )
                assertEquals(
                    "$code: a refused disable sends no frame",
                    framesBeforeDisable,
                    connector.bodiesOf(0x04, 0x81).size,
                )

                val restored = service.writeSetting(
                    changedView.sessionToken,
                    changedView.revision,
                    "leftDoublePress",
                    """{"type":"optionalString","value":"VolumeDown"}""",
                ) as ModularWriteResult.Applied
                assertEquals(
                    "VolumeDown",
                    (
                        restored.snapshot.catalog.single { it.settingId == "leftDoublePress" }.setting
                            as Setting.OptionalSelectSetting
                        ).value,
                )
                assertEquals(
                    "$code: write then restore uses the literal action bodies",
                    listOf(listOf(0, 0, 0x26), listOf(0, 0, 0x21)),
                    connector.bodiesOf(0x04, 0x81).map { body -> body.map { it.toInt() and 0xff } },
                )
                val restoredView = awaitDirectView(service) { view ->
                    view.revision > changedView.revision && view.connection is ModularConnection.Ready
                }

                // Compose content, notification selection and widget projection of the live catalog.
                val sessionView = restoredView.toSessionView()
                val surface = DeviceSessionState(sequence = 7L, view = sessionView).view.toSurface()
                    as DeviceSurface.Ready
                assertEquals("$code widget surface label", code, surface.deviceLabel)
                val sessionSnapshot = restored.snapshot.toSessionSnapshot()
                val content = sessionSnapshot.toDeviceSettingsContent()
                val buttonRows = content.byCategory["buttonConfiguration"]
                    .orEmpty().map { it.first }.toSet()
                assertEquals(
                    "$code Compose content publishes exactly the six gestures",
                    GESTURE_IDS.toSet(),
                    buttonRows,
                )
                for (id in GESTURE_IDS) {
                    val control = content.controls[id]
                    assertFalse(
                        "$code/$id is not hidden or disabled in the shared presentation",
                        control == ClientSettingControl.HIDDEN || control == ClientSettingControl.DISABLED,
                    )
                    assertTrue(
                        "$code/$id is a typed optional select in Compose content",
                        content.settings.single { it.first == id }.second is Setting.OptionalSelectSetting,
                    )
                }
                val widgetRows = modularWidgetRows(GESTURE_IDS.toList(), surface)
                assertEquals(GESTURE_IDS.toList(), widgetRows.map { widgetId(it) })
                assertTrue(
                    "$code widget rows are editable controls",
                    widgetRows.all { it is WidgetSetting.Editable && (it.setting is Setting.OptionalSelectSetting) },
                )
                val notification = modularNotificationContent(
                    surface = surface,
                    featuredSettingIds = listOf("leftDoublePress", "leftSinglePress"),
                    slotNames = listOf(null, null),
                    existingPresets = emptyMap(),
                )
                assertEquals(
                    listOf("leftDoublePress", "leftSinglePress"),
                    notification.featuredSettingIds,
                )
            } finally {
                runCatching { service.closeSession() }
                runCatching { service.destroy() }
            }
        }
    }

    @Test(timeout = 120_000)
    fun a3931AndA3935MixedReconstructionWritesOnlyEnabledGesturesThroughGeneratedBindings() = runBlocking {
        val enabledGestures = listOf("leftDoublePress", "rightDoublePress", "leftSinglePress")
        val hiddenGestures = listOf("leftLongPress", "rightLongPress", "rightSinglePress")
        val appliedFrames = mapOf(
            "leftDoublePress" to MIXED_APPLIED_LEFT_DOUBLE,
            "rightDoublePress" to MIXED_APPLIED_RIGHT_DOUBLE,
            "leftSinglePress" to MIXED_APPLIED_LEFT_SINGLE,
        )
        val appliedBodies = mapOf(
            "leftDoublePress" to listOf(0, 0, 0x26),
            "rightDoublePress" to listOf(1, 0, 0x46),
            "leftSinglePress" to listOf(0, 2, 0x06),
        )
        val compactInstruction = mapOf(
            "leftDoublePress" to """{"type":"optionalString","value":"PlayPause"}""",
            "rightDoublePress" to """{"type":"optionalString","value":"PlayPause"}""",
            "leftSinglePress" to """{"type":"optionalString","value":"PlayPause"}""",
        )
        for ((code, identity) in listOf("A3931" to A3931_IDENTITY, "A3935" to A3935_IDENTITY)) {
            // First the read/hidden-refusal projection of the mixed state.
            val mixedConnector = ScriptedConnector(
                identity = hex(identity),
                states = listOf(MIXED_STATE).map(::hex),
            )
            val mixedService = ModularSessionService()
            try {
                mixedService.openReal(
                    ModularRfcommTarget(ADDRESS, TEST_SERVICE_UUID, false),
                    mixedConnector,
                )
                val ready = awaitDirectView(mixedService) { it.connection is ModularConnection.Ready }
                val snapshot = (ready.connection as ModularConnection.Ready).snapshot
                assertEquals(code, snapshot.model)
                for (id in enabledGestures) {
                    assertTrue(
                        "$code/$id is published in the mixed catalog",
                        snapshot.catalog.any { it.settingId == id },
                    )
                }
                for (id in hiddenGestures) {
                    assertFalse(
                        "$code/$id is hidden in the mixed catalog",
                        snapshot.catalog.any { it.settingId == id },
                    )
                }
                val framesBefore = mixedConnector.bodiesOf(0x04, 0x81).size
                for (id in hiddenGestures) {
                    assertEquals(
                        ModularWriteResult.Rejected(ModularRejection.UNSUPPORTED_SETTING),
                        mixedService.writeSetting(
                            ready.sessionToken,
                            ready.revision,
                            id,
                            """{"type":"optionalString","value":"PlayPause"}""",
                        ),
                    )
                }
                assertEquals(
                    "$code: hidden mixed gestures send no frame",
                    framesBefore,
                    mixedConnector.bodiesOf(0x04, 0x81).size,
                )
                val surface = DeviceSessionState(
                    sequence = 9L,
                    view = ready.toSessionView(),
                ).view.toSurface() as DeviceSurface.Ready
                val sessionSnapshot = snapshot.toSessionSnapshot()
                val content = sessionSnapshot.toDeviceSettingsContent()
                val buttonRows = content.byCategory["buttonConfiguration"].orEmpty().map { it.first }.toSet()
                assertEquals(enabledGestures.toSet(), buttonRows)
                val widgetIds = (enabledGestures + hiddenGestures)
                val widgetRows = modularWidgetRows(widgetIds, surface)
                assertEquals(enabledGestures, widgetRows.map { widgetId(it) })
            } finally {
                runCatching { mixedService.closeSession() }
                runCatching { mixedService.destroy() }
            }

            for (target in enabledGestures) {
                val connector = ScriptedConnector(
                    identity = hex(identity),
                    states = listOf(
                        MIXED_STATE,
                        MIXED_STATE,
                        appliedFrames.getValue(target),
                    ).map(::hex),
                )
                val service = ModularSessionService()
                try {
                    service.openReal(
                        ModularRfcommTarget(ADDRESS, TEST_SERVICE_UUID, false),
                        connector,
                    )
                    val ready = awaitDirectView(service) { it.connection is ModularConnection.Ready }
                    val applied = service.writeSetting(
                        ready.sessionToken,
                        ready.revision,
                        target,
                        compactInstruction.getValue(target),
                    ) as ModularWriteResult.Applied
                    assertEquals(
                        "PlayPause",
                        (
                            applied.snapshot.catalog.single { it.settingId == target }.setting
                                as Setting.OptionalSelectSetting
                            ).value,
                    )
                    for (other in enabledGestures.filter { it != target }) {
                        val expected = INITIAL_VALUES.getValue(other)
                        assertEquals(
                            "$code/$target write keeps $other",
                            expected,
                            (
                                applied.snapshot.catalog.single { it.settingId == other }.setting
                                    as Setting.OptionalSelectSetting
                                ).value,
                        )
                    }
                    for (hidden in hiddenGestures) {
                        assertFalse(
                            "$code/$target write keeps $hidden hidden",
                            applied.snapshot.catalog.any { it.settingId == hidden },
                        )
                    }
                    assertEquals(
                        listOf(appliedBodies.getValue(target)),
                        connector.bodiesOf(0x04, 0x81).map { body -> body.map { it.toInt() and 0xff } },
                    )
                    assertTrue(connector.bodiesOf(0x04, 0x83).isEmpty())
                } finally {
                    runCatching { service.closeSession() }
                    runCatching { service.destroy() }
                }
            }
        }
    }

    @Test(timeout = 120_000)
    fun a3931AndA3935ReferenceDisabledStateHidesEveryGestureThroughGeneratedBindings() = runBlocking {
        for ((code, identity) in listOf("A3931" to A3931_IDENTITY, "A3935" to A3935_IDENTITY)) {
            val connector = ScriptedConnector(
                identity = hex(identity),
                states = listOf(DISABLED_STATE).map(::hex),
            )
            val service = ModularSessionService()
            try {
                service.openReal(
                    ModularRfcommTarget(ADDRESS, TEST_SERVICE_UUID, false),
                    connector,
                )
                val ready = awaitDirectView(service) { it.connection is ModularConnection.Ready }
                val snapshot = (ready.connection as ModularConnection.Ready).snapshot
                assertEquals(code, snapshot.model)
                for (id in GESTURE_IDS) {
                    assertFalse(
                        "$code/$id hidden for the disabled reference state",
                        snapshot.catalog.any { it.settingId == id },
                    )
                }
                assertTrue(
                    "$code keeps autoPowerOff beside disabled gestures",
                    snapshot.catalog.any { it.settingId == "autoPowerOff" },
                )
                assertTrue(
                    "$code keeps resetButtonsToDefault beside disabled gestures",
                    snapshot.catalog.any { it.settingId == "resetButtonsToDefault" },
                )
                for (id in GESTURE_IDS) {
                    assertEquals(
                        ModularWriteResult.Rejected(ModularRejection.UNSUPPORTED_SETTING),
                        service.writeSetting(
                            ready.sessionToken,
                            ready.revision,
                            id,
                            """{"type":"optionalString","value":"PlayPause"}""",
                        ),
                    )
                }
                assertTrue(
                    "$code: no gesture write reaches the transport",
                    connector.bodiesOf(0x04, 0x81).isEmpty() &&
                        connector.bodiesOf(0x04, 0x83).isEmpty(),
                )
                val surface = DeviceSessionState(
                    sequence = 11L,
                    view = ready.toSessionView(),
                ).view.toSurface() as DeviceSurface.Ready
                val content = snapshot.toSessionSnapshot().toDeviceSettingsContent()
                assertTrue(
                    "$code: no gesture row is offered to Compose",
                    content.byCategory["buttonConfiguration"].orEmpty().none { it.first in GESTURE_IDS },
                )
                val widgetRows = modularWidgetRows(GESTURE_IDS.toList(), surface)
                assertTrue("$code: no gesture row is offered to the widget", widgetRows.isEmpty())
            } finally {
                runCatching { service.closeSession() }
                runCatching { service.destroy() }
            }
        }
    }

    private suspend fun awaitDirectView(
        service: ModularSessionService,
        predicate: (ModularSessionView) -> Boolean,
    ): ModularSessionView {
        val deadline = System.nanoTime() + 30_000_000_000L
        while (true) {
            val view = service.currentView()
            if (predicate(view)) return view
            assertTrue("the session did not publish the expected view", System.nanoTime() < deadline)
            Thread.sleep(5)
        }
    }

    private fun widgetId(row: WidgetSetting): String = when (row) {
        is WidgetSetting.Information -> row.settingId
        is WidgetSetting.Editable -> row.settingId
        is WidgetSetting.ReadOnly -> row.settingId
        is WidgetSetting.Blocked -> row.settingId
    }

    private class ScriptedConnector(
        private val identity: ByteArray,
        states: List<ByteArray>,
        private val acknowledgeAction: Boolean = true,
        private val acknowledgeEnabled: Boolean = true,
    ) : AndroidRfcommConnector {
        private val lock = Any()
        private var link: AndroidRfcommLink? = null
        private val states = ArrayDeque(states)
        private val writes = CopyOnWriteArrayList<ByteArray>()

        override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService {
            this.link = link
            return ModularRfcommService(target.macAddress, target.serviceUuid)
        }

        override suspend fun write(data: ByteArray) {
            writes += data.copyOf()
            val active = link ?: return
            synchronized(lock) {
                when {
                    data.hasCommand(0x01, 0x05) -> active.pushChunk(identity)

                    data.hasCommand(0x01, 0x01) -> {
                        val next = if (states.size > 1) states.removeFirst() else states.first()
                        active.pushChunk(next)
                    }

                    data.hasCommand(0x04, 0x81) && acknowledgeAction ->
                        active.pushChunk(hex(ACK_ACTION))

                    data.hasCommand(0x04, 0x83) && acknowledgeEnabled ->
                        active.pushChunk(hex(ACK_ENABLED))
                }
            }
        }

        override fun closeSocket() = Unit

        fun bodiesOf(group: Int, opcode: Int): List<List<Byte>> = writes
            .filter { it.hasCommand(group, opcode) }
            .map { it.copyOfRange(9, it.size - 1).toList() }
    }

    private companion object {
        // Synthetic test target; no real device identifier is used in this file.
        const val ADDRESS = "AA:BB:CC:DD:EE:29"
        val TEST_SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e703954")
        const val ACK_ACTION = "09 FF 00 00 01 04 81 0A 00 98"
        const val ACK_ENABLED = "09 FF 00 00 01 04 83 0A 00 9A"
        val GESTURE_IDS = listOf(
            "leftDoublePress",
            "leftLongPress",
            "rightDoublePress",
            "rightLongPress",
            "leftSinglePress",
            "rightSinglePress",
        )
        val INITIAL_VALUES = linkedMapOf(
            "leftDoublePress" to "VolumeDown",
            "leftLongPress" to "PreviousSong",
            "rightDoublePress" to "NextSong",
            "rightLongPress" to "AmbientSoundMode",
            "leftSinglePress" to "VoiceAssistant",
            "rightSinglePress" to "PreviousSong",
        )
        const val A3931_IDENTITY =
            "09 FF 00 00 01 01 05 24 00 30 30 2E 30 30 30 30 2E 30 30 33 39 33 31 54 45 53 54 30 30 30 30 30 30 30 30 9F"
        const val A3935_IDENTITY =
            "09 FF 00 00 01 01 05 24 00 30 30 2E 30 30 30 30 2E 30 30 33 39 33 35 54 45 53 54 30 30 30 30 30 30 30 30 A3"
        const val DISABLED_STATE =
            "09 FF 00 00 01 01 01 36 00 00 01 00 00 00 00 00 00 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 00 00 00 00 00 00 00 00 00 00 00 00 00 00 01 00 00 00 00 00 C3"
        const val ENABLED_STATE =
            "09 FF 00 00 01 01 01 36 00 00 01 00 00 00 00 00 00 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 01 21 01 32 01 43 01 54 01 05 01 02 00 00 01 00 00 00 00 00 BA"
        const val ENABLED_LEFT_DOUBLE_PLAY_PAUSE =
            "09 FF 00 00 01 01 01 36 00 00 01 00 00 00 00 00 00 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 01 26 01 32 01 43 01 54 01 05 01 02 00 00 01 00 00 00 00 00 BF"
        const val MIXED_STATE =
            "09 FF 00 00 01 01 01 36 00 00 01 00 00 00 00 00 00 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 01 21 00 32 01 43 00 54 01 05 00 02 00 00 01 00 00 00 00 00 B7"
        const val MIXED_APPLIED_LEFT_DOUBLE =
            "09 FF 00 00 01 01 01 36 00 00 01 00 00 00 00 00 00 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 01 26 00 32 01 43 00 54 01 05 00 02 00 00 01 00 00 00 00 00 BC"
        const val MIXED_APPLIED_RIGHT_DOUBLE =
            "09 FF 00 00 01 01 01 36 00 00 01 00 00 00 00 00 00 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 01 21 00 32 01 46 00 54 01 05 00 02 00 00 01 00 00 00 00 00 BA"
        const val MIXED_APPLIED_LEFT_SINGLE =
            "09 FF 00 00 01 01 01 36 00 00 01 00 00 00 00 00 00 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 78 01 21 00 32 01 43 00 54 01 06 00 02 00 00 01 00 00 00 00 00 B8"

        fun hex(text: String): ByteArray = text.split(' ').map { it.toInt(16).toByte() }.toByteArray()

        fun ByteArray.hasCommand(group: Int, opcode: Int): Boolean =
            size >= 7 && this[5] == group.toByte() && this[6] == opcode.toByte()
    }
}
