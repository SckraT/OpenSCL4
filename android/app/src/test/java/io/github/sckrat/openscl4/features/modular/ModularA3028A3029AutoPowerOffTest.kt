package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommConnector
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommLink
import io.github.sckrat.openscl4.lib.bindings.ClientSettingAvailability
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
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A6.1.1 (#466): A3028/A3029 autoPowerOff through the generated UniFFI binding and the
 * standard Compose-screen content, widget and notification projections.
 *
 * The scripted Android RFCOMM connector supplies the masked 67-byte A3028 issue 141 body
 * and the reconstructed A3029 body. Everything after the platform socket is production:
 * generated bindings, the Rust session/protocol/catalog, the write path and the surface
 * projections. Expected frames and bodies are independent literals, not computed by the
 * code under test.
 */
class ModularA3028A3029AutoPowerOffTest {
    private data class WriteStep(
        val value: String,
        val body: List<Int>,
        val frameHex: String,
        val expectedValue: String,
    )

    @Test(timeout = 120_000)
    fun a3028AndA3029AutoPowerOffRoundTripThroughGeneratedBindings() = runBlocking {
        for ((code, initialBody) in listOf(
            "A3028" to hex(A3028_ISSUE_141_MASKED_BODY),
            "A3029" to hex(A3029_RECONSTRUCTED_BODY),
        )) {
            val service = ModularSessionService()
            val connector = ScriptedAutoPowerOffConnector(initialBody)
            try {
                service.openReal(ModularRfcommTarget(ADDRESS, TEST_SERVICE_UUID, false), connector)
                var view = awaitDirectView(service) { it.connection is ModularConnection.Ready }
                var snapshot = (view.connection as ModularConnection.Ready).snapshot
                assertEquals(code, snapshot.model)

                val initialEntry = snapshot.catalog.single { it.settingId == "autoPowerOff" }
                assertEquals(ModularSettingKind.CONTROL, initialEntry.kind)
                assertEquals(ClientSettingAvailability.Available, initialEntry.availability)
                val initialSetting = initialEntry.setting as Setting.SelectSetting
                assertEquals("60m", initialSetting.value)
                assertEquals(
                    listOf("disabled", "30m", "60m", "90m", "120m"),
                    initialSetting.setting.options,
                )
                val neighbours = snapshot.catalog.filter { it.settingId != "autoPowerOff" }

                val steps = listOf(
                    WriteStep("120m", listOf(1, 3), WRITE_120M_FRAME_HEX, "120m"),
                    WriteStep("disabled", listOf(0, 3), WRITE_DISABLED_AT_3_FRAME_HEX, "disabled"),
                    WriteStep("60m", listOf(1, 1), WRITE_60M_FRAME_HEX, "60m"),
                )
                for ((index, step) in steps.withIndex()) {
                    val readsBefore = connector.stateReadCount
                    val result = service.writeSetting(
                        view.sessionToken,
                        view.revision,
                        "autoPowerOff",
                        """{"type":"string","value":"${step.value}"}""",
                    )
                    assertTrue(
                        "$code/${step.value}: confirmed by fresh state: $result",
                        result is ModularWriteResult.Applied,
                    )
                    snapshot = (result as ModularWriteResult.Applied).snapshot
                    val entry = snapshot.catalog.single { it.settingId == "autoPowerOff" }
                    assertEquals(step.expectedValue, (entry.setting as Setting.SelectSetting).value)

                    assertEquals(
                        "$code/${step.value}: one independent 01 86 frame body per write",
                        steps.take(index + 1).map { it.body },
                        connector.autoPowerOffBodies.toList(),
                    )
                    assertEquals(
                        "$code/${step.value}: the complete outbound frame is an independent literal",
                        steps.take(index + 1).map { it.frameHex },
                        connector.autoPowerOffFrames.toList(),
                    )
                    assertTrue(
                        "$code/${step.value}: a fresh 01 01 state read confirms the write",
                        connector.stateReadCount > readsBefore,
                    )
                    val state = connector.stateBodyCopy()
                    assertEquals("$code/${step.value}: flag byte", step.body[0], state[63].toInt() and 0xff)
                    assertEquals("$code/${step.value}: duration byte", step.body[1], state[64].toInt() and 0xff)
                    for (offset in state.indices) {
                        if (offset == 63 || offset == 64) continue
                        assertEquals(
                            "$code/${step.value}: neighbouring state byte $offset is unchanged",
                            initialBody[offset].toInt() and 0xff,
                            state[offset].toInt() and 0xff,
                        )
                    }
                    if (index == steps.lastIndex) {
                        assertEquals(
                            "$code: restoring 60m returns the exact initial body",
                            initialBody.toList(),
                            state.toList(),
                        )
                    }
                    assertEquals(
                        "$code/${step.value}: neighbouring catalog rows are unchanged",
                        neighbours,
                        snapshot.catalog.filter { it.settingId != "autoPowerOff" },
                    )
                    view = awaitDirectView(service) { candidate ->
                        candidate.revision > view.revision && candidate.connection is ModularConnection.Ready
                    }
                }

                val sessionSnapshot = snapshot.toSessionSnapshot()
                val content = sessionSnapshot.toDeviceSettingsContent()
                assertTrue(
                    "$code: the standard screen carries autoPowerOff",
                    content.settings.any {
                        it.first ==
                            "autoPowerOff"
                    },
                )
                assertTrue(
                    "$code: autoPowerOff is grouped for the standard screen",
                    content.byCategory.values.any { rows ->
                        rows.any {
                            it.first ==
                                "autoPowerOff"
                        }
                    },
                )
                assertEquals(ClientSettingAvailability.Available, content.availability["autoPowerOff"])
                assertNull("$code: autoPowerOff is not disabled by presentation", content.controls["autoPowerOff"])
                val contentSelect = content.settings.single {
                    it.first == "autoPowerOff"
                }.second as Setting.SelectSetting
                assertEquals("60m", contentSelect.value)

                val surface = snapshot.toTestSurface()
                val rows = modularWidgetRows(listOf("autoPowerOff", "ambientSoundMode"), surface)
                val widgetRow = rows.single { it.widgetId() == "autoPowerOff" }
                assertTrue(
                    "$code: the widget exposes autoPowerOff as editable: $widgetRow",
                    widgetRow is WidgetSetting.Editable,
                )
                assertEquals(
                    "60m",
                    ((widgetRow as WidgetSetting.Editable).setting as Setting.SelectSetting).value,
                )
                val notification = modularNotificationContent(
                    surface = surface,
                    featuredSettingIds = listOf("autoPowerOff"),
                    slotNames = emptyList(),
                    existingPresets = emptyMap(),
                )
                assertEquals(listOf("autoPowerOff"), notification.featuredSettingIds)
            } finally {
                runCatching { service.closeSession() }
                runCatching { service.destroy() }
            }
        }
    }

    @Test(timeout = 120_000)
    fun unavailableAutoPowerOffIsAbsentFromTheStandardScreenAndWidget() = runBlocking {
        val variants = listOf(
            Triple("A3028", "60-byte-without-extra-fields", hex(A3028_60_BYTE_BODY)),
            Triple("A3029", "60-byte-without-extra-fields", hex(A3029_60_BYTE_BODY)),
            Triple("A3028", "70-byte-flathub-issue-34-ten-byte-tail", hex(A3028_FLATHUB_34_MASKED_BODY)),
        )
        for ((code, variant, body) in variants) {
            val service = ModularSessionService()
            val connector = ScriptedAutoPowerOffConnector(body)
            try {
                service.openReal(ModularRfcommTarget(ADDRESS, TEST_SERVICE_UUID, false), connector)
                val ready = awaitDirectView(service) { it.connection is ModularConnection.Ready }
                val snapshot = (ready.connection as ModularConnection.Ready).snapshot
                assertEquals(code, snapshot.model)
                assertNull(
                    "$code/$variant: autoPowerOff is absent, not presented as disabled",
                    snapshot.catalog.firstOrNull { it.settingId == "autoPowerOff" },
                )

                val content = snapshot.toSessionSnapshot().toDeviceSettingsContent()
                assertNull(
                    "$code/$variant: no availability entry for an absent row",
                    content.availability["autoPowerOff"],
                )
                assertTrue(
                    "$code/$variant: the standard screen has no autoPowerOff row",
                    content.settings.none {
                        it.first ==
                            "autoPowerOff"
                    },
                )
                assertTrue(
                    "$code/$variant: the standard screen does not invent a disabled row",
                    content.byCategory.values.flatten().none { it.first == "autoPowerOff" },
                )

                val surface = snapshot.toTestSurface()
                val rows = modularWidgetRows(listOf("autoPowerOff", "ambientSoundMode"), surface)
                assertTrue(
                    "$code/$variant: the widget has no autoPowerOff row",
                    rows.none {
                        it.widgetId() ==
                            "autoPowerOff"
                    },
                )
                assertTrue(
                    "$code/$variant: the configured neighbour row remains",
                    rows.any {
                        it.widgetId() ==
                            "ambientSoundMode"
                    },
                )
                val notification = modularNotificationContent(
                    surface = surface,
                    featuredSettingIds = listOf("autoPowerOff"),
                    slotNames = emptyList(),
                    existingPresets = emptyMap(),
                )
                assertEquals(
                    "$code/$variant: the configured featured id is kept for the renderer to filter",
                    listOf("autoPowerOff"),
                    notification.featuredSettingIds,
                )

                val readsBefore = connector.stateReadCount
                val rejected = service.writeSetting(
                    ready.sessionToken,
                    ready.revision,
                    "autoPowerOff",
                    """{"type":"string","value":"disabled"}""",
                )
                assertEquals(ModularWriteResult.Rejected(ModularRejection.UNSUPPORTED_SETTING), rejected)
                assertTrue(
                    "$code/$variant: no 01 86 frame is sent for an unavailable setting",
                    connector.autoPowerOffBodies.isEmpty(),
                )
                assertEquals(
                    "$code/$variant: the refused write sends no state request either",
                    readsBefore,
                    connector.stateReadCount,
                )
            } finally {
                runCatching { service.closeSession() }
                runCatching { service.destroy() }
            }
        }
    }

    private fun awaitDirectView(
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

    private fun WidgetSetting.widgetId(): String = when (this) {
        is WidgetSetting.Information -> settingId
        is WidgetSetting.Editable -> settingId
        is WidgetSetting.ReadOnly -> settingId
        is WidgetSetting.Blocked -> settingId
    }

    private fun io.github.sckrat.openscl4.lib.bindings.ModularSnapshot.toTestSurface(): DeviceSurface.Ready =
        DeviceSurface.Ready(
            deviceLabel = model,
            firmware = firmware,
            mode = null,
            equalizerGains = null,
            ldac = null,
            ldacAvailability = null,
            writable = true,
            revision = 7L,
            catalog = catalog.map { it.toSessionCatalogEntry() },
        )

    /**
     * Scripted platform socket: serves the supplied state body for `01 01`, applies and
     * acknowledges `01 86`, and records the complete outbound frames independently.
     */
    private class ScriptedAutoPowerOffConnector(initialBody: ByteArray) : AndroidRfcommConnector {
        private val lock = Any()
        private var link: AndroidRfcommLink? = null
        private val stateBody = initialBody.copyOf()
        val autoPowerOffBodies = CopyOnWriteArrayList<List<Int>>()
        val autoPowerOffFrames = CopyOnWriteArrayList<String>()

        @Volatile
        var stateReadCount = 0
            private set

        override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService {
            this.link = link
            return ModularRfcommService(target.macAddress, target.serviceUuid)
        }

        override suspend fun write(data: ByteArray) {
            val active = link ?: return
            synchronized(lock) {
                when {
                    data.hasCommand(0x01, 0x01) -> {
                        stateReadCount += 1
                        active.pushChunk(inboundFrame(byteArrayOf(1, 1), stateBody.copyOf()))
                    }

                    data.hasCommand(0x01, 0x86) -> {
                        val body = bodyOf(data)
                        autoPowerOffFrames += data.toHex()
                        autoPowerOffBodies += body.map { it.toInt() and 0xff }
                        if (body.size == 2 && stateBody.size >= 67) {
                            stateBody[63] = body[0]
                            stateBody[64] = body[1]
                        }
                        active.pushChunk(inboundFrame(byteArrayOf(1, 0x86.toByte()), ByteArray(0)))
                    }
                }
            }
        }

        override fun closeSocket() = Unit

        fun stateBodyCopy(): ByteArray = synchronized(lock) { stateBody.copyOf() }
    }

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:66"
        val TEST_SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e703954")

        const val A3028_ISSUE_141_MASKED_BODY =
            "05000e007896968ca0aa96a000000000000000000000000000000000000000000000000000000030342e33333330323854455354303030303030303000000101010101"
        const val A3029_RECONSTRUCTED_BODY =
            "0500fefe3cb48fa08eb4748800000000000000000000000000000000000000000000000200010030322e33303330323954455354303030303030303000000101010101"
        const val A3028_60_BYTE_BODY =
            "0500fefe3cb48fa08eb4748800000000000000000000000000000000000000000000000200010030322e333033303238544553543030303030303030"
        const val A3029_60_BYTE_BODY =
            "0500fefe3cb48fa08eb4748800000000000000000000000000000000000000000000000200010030322e333033303239544553543030303030303030"
        const val A3028_FLATHUB_34_MASKED_BODY =
            "05000000787878787878787800000000000000000000000000000000000000000000010101000030352e31393330323854455354303030303030303000010101000101030403"

        const val WRITE_120M_FRAME_HEX = "08ee00000001860c0001038d"
        const val WRITE_DISABLED_AT_3_FRAME_HEX = "08ee00000001860c0000038c"
        const val WRITE_60M_FRAME_HEX = "08ee00000001860c0001018b"

        fun hex(text: String): ByteArray = text.chunked(2).map { it.toInt(16).toByte() }.toByteArray()

        fun ByteArray.toHex(): String = joinToString("") { "%02x".format(it.toInt() and 0xff) }

        fun bodyOf(frame: ByteArray): ByteArray = frame.copyOfRange(9, frame.size - 1)

        fun ByteArray.hasCommand(group: Int, opcode: Int): Boolean =
            size >= 7 && this[5] == group.toByte() && this[6] == opcode.toByte()

        fun inboundFrame(command: ByteArray, body: ByteArray): ByteArray {
            val length = 9 + body.size + 1
            val frame = ByteArray(length)
            byteArrayOf(0x09, 0xFF.toByte(), 0x00, 0x00, 0x01).copyInto(frame, 0)
            command.copyInto(frame, 5)
            frame[7] = (length and 0xff).toByte()
            frame[8] = ((length shr 8) and 0xff).toByte()
            body.copyInto(frame, 9)
            var checksum = 0
            for (index in 0 until length - 1) {
                checksum = (checksum + (frame[index].toInt() and 0xff)) and 0xff
            }
            frame[length - 1] = checksum.toByte()
            return frame
        }
    }
}
