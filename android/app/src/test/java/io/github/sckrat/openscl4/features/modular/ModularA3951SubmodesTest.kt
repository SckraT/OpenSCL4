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
import io.github.sckrat.openscl4.lib.bindings.clientSoundModeSettingIds
import io.github.sckrat.openscl4.lib.bindings.clientVisibleSoundModeSettings
import io.github.sckrat.openscl4.lib.wrapper.Range
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.ui.sound.SettingGroup
import io.github.sckrat.openscl4.ui.sound.groupSettings
import io.github.sckrat.openscl4.widget.WidgetSetting
import io.github.sckrat.openscl4.widget.modularWidgetRows
import java.util.Base64
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val A3951_ADDRESS = "02:00:00:00:00:01"
private val A3951_SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e703954")

private val A3951_IDENTITY = decodeFrame("Cf8AAAEBBSQAMDEuODAwMS44MDM5NTFURVNUMDAwMDAwMDCz")
private val A3951_STATE = decodeFrame(
    "Cf8AAAEBAV4AAAEFAgEA/v4URniq3GSMoBRGeKrcZIygAgMBPFBkeIygtMhueIKMlqCqtAECAwQBAh4yRlpugpaq" +
        "UFpkbniCjJYBAAEAAQABAAEAAQACAAEAAQEArA==",
)
private val A3951_LDAC = decodeFrame("Cf8AAAEBfwsAAZU=")

private fun decodeFrame(base64: String): ByteArray = Base64.getDecoder().decode(base64)

internal fun a3951Target(): ModularRfcommTarget = ModularRfcommTarget(A3951_ADDRESS, A3951_SERVICE_UUID, false)

private fun bodyOf(frame: ByteArray): ByteArray {
    val length = (frame[7].toInt() and 0xff) or ((frame[8].toInt() and 0xff) shl 8)
    return frame.copyOfRange(9, length - 1)
}

private fun ByteArray.hasCommand(group: Int, opcode: Int): Boolean =
    size >= 7 && this[5] == group.toByte() && this[6] == opcode.toByte()

private fun inboundFrame(command: ByteArray, body: ByteArray): ByteArray {
    val length = 9 + body.size + 1
    val frame = ByteArray(length)
    byteArrayOf(0x09, 0xff.toByte(), 0x00, 0x00, 0x01).copyInto(frame, 0)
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

/**
 * In-memory A3951 RFCOMM peer for the real generated bindings.
 *
 * It serves the derived identity/LDAC/state fixtures and applies the legacy
 * `SoundModesStateModifier` rules: a noise-canceling sub-mode change while the
 * ambient mode is Normal or Transparency is ACKed without applying, and only
 * the ordered temporary-NoiseCanceling sequence reaches the requested state.
 */
internal class A3951ScriptedConnector(initialState: ByteArray = A3951_STATE) : AndroidRfcommConnector {
    private val lock = Any()
    private var link: AndroidRfcommLink? = null
    private val writes = CopyOnWriteArrayList<ByteArray>()
    private val stateBody = bodyOf(initialState)
    private val identityBody = bodyOf(A3951_IDENTITY)
    private val ldacBody = bodyOf(A3951_LDAC)

    override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService {
        this.link = link
        return ModularRfcommService(target.macAddress, target.serviceUuid)
    }

    override suspend fun write(data: ByteArray) {
        writes += data.copyOf()
        val active = link ?: return
        synchronized(lock) {
            when {
                data.hasCommand(0x01, 0x05) ->
                    active.pushChunk(inboundFrame(byteArrayOf(0x01, 0x05), identityBody))

                data.hasCommand(0x01, 0x7F) ->
                    active.pushChunk(inboundFrame(byteArrayOf(0x01, 0x7F), ldacBody))

                data.hasCommand(0x01, 0x01) ->
                    active.pushChunk(inboundFrame(byteArrayOf(0x01, 0x01), stateBody.copyOf()))

                data.hasCommand(0x06, 0x81) -> {
                    val body = bodyOf(data)
                    if (body.size == 4) {
                        val mode = body[0].toInt() and 0xff
                        val noiseCanceling = body[1].toInt() and 0xff
                        val reportedNoiseCanceling = stateBody[78].toInt() and 0xff
                        if (mode == 0 || noiseCanceling == reportedNoiseCanceling) {
                            body.copyInto(stateBody, 77)
                        }
                    }
                    active.pushChunk(inboundFrame(byteArrayOf(0x06, 0x81.toByte()), ByteArray(0)))
                }
            }
        }
    }

    override fun closeSocket() = Unit

    fun bodiesOf(group: Int, opcode: Int): List<List<Int>> = synchronized(lock) {
        writes.filter { it.hasCommand(group, opcode) }.map { frame ->
            bodyOf(frame).map { it.toInt() and 0xff }
        }
    }

    fun stateReads(): Int = synchronized(lock) {
        writes.count { it.hasCommand(0x01, 0x01) }
    }
}

internal fun awaitReady(service: ModularSessionService): ModularSessionView {
    val deadline = System.nanoTime() + 30_000_000_000L
    while (true) {
        val view = service.currentView()
        if (view.connection is ModularConnection.Ready) return view
        assertTrue("the A3951 session did not become ready", System.nanoTime() < deadline)
        Thread.sleep(5)
    }
}

private fun awaitReadyAfter(service: ModularSessionService, revision: ULong): ModularSessionView {
    val deadline = System.nanoTime() + 30_000_000_000L
    while (true) {
        val view = service.currentView()
        if (view.revision > revision && view.connection is ModularConnection.Ready) return view
        assertTrue("the A3951 session did not publish a new ready revision", System.nanoTime() < deadline)
        Thread.sleep(5)
    }
}

private data class AppliedWrite(
    val view: ModularSessionView,
    val snapshot: io.github.sckrat.openscl4.lib.bindings.ModularSnapshot,
)

private fun writeApplied(
    service: ModularSessionService,
    view: ModularSessionView,
    settingId: String,
    valueJson: String,
): AppliedWrite {
    val result = service.writeSetting(view.sessionToken, view.revision, settingId, valueJson)
    assertTrue("$settingId expected Applied, got $result", result is ModularWriteResult.Applied)
    return AppliedWrite(
        view = awaitReadyAfter(service, view.revision),
        snapshot = (result as ModularWriteResult.Applied).snapshot,
    )
}

private fun selectValue(snapshot: io.github.sckrat.openscl4.lib.bindings.ModularSnapshot, id: String): String =
    (snapshot.catalog.single { it.settingId == id }.setting as Setting.SelectSetting).value

private fun rangeValue(snapshot: io.github.sckrat.openscl4.lib.bindings.ModularSnapshot, id: String): Int =
    (snapshot.catalog.single { it.settingId == id }.setting as Setting.I32RangeSetting).value

private fun stringJson(value: String): String = """{"type":"string","value":"$value"}"""

private fun i32Json(value: Int): String = """{"type":"i32","value":$value}"""

private fun widgetIds(rows: List<WidgetSetting>): List<String> = rows.map { row ->
    when (row) {
        is WidgetSetting.Editable -> row.settingId
        is WidgetSetting.Information -> row.settingId
        is WidgetSetting.ReadOnly -> row.settingId
        is WidgetSetting.Blocked -> row.settingId
    }
}

private fun shownComposeSoundModeIds(view: ModularSessionView): List<String> {
    val snapshot = (view.connection as ModularConnection.Ready).snapshot
    val content = snapshot.toSessionSnapshot().toDeviceSettingsContent()
    val settings = groupSettings(content.byCategory)[SettingGroup.SoundModes].orEmpty()
    val values = settings.toMap()
    val modeIds = clientSoundModeSettingIds()
    val visible = clientVisibleSoundModeSettings(values, modeIds, scale = false).toSet()
    return settings.map { it.first }.filter { id -> id !in modeIds || id in visible }
}

class ModularA3951SubmodesTest {
    @Test(timeout = 60_000)
    fun a3951SubmodesTraverseGeneratedBindingsAndProjectToComposeAndWidget() = runBlocking {
        val service = ModularSessionService()
        val connector = A3951ScriptedConnector()
        try {
            service.openReal(a3951Target(), connector)
            val initialView = awaitReady(service)
            val initial = (initialView.connection as ModularConnection.Ready).snapshot
            assertEquals("A3951", initial.model)
            val initialEqualizer = initial.equalizer

            val noise = initial.catalog.single { it.settingId == "noiseCancelingMode" }
            assertEquals(ModularSettingKind.CONTROL, noise.kind)
            assertEquals("soundModes", noise.category)
            assertEquals(ClientSettingAvailability.Available, noise.availability)
            val noiseSetting = noise.setting as Setting.SelectSetting
            assertEquals(listOf("Transport", "Indoor", "Outdoor", "Custom"), noiseSetting.setting.options)
            assertEquals("Transport", noiseSetting.value)

            val transparency = initial.catalog.single { it.settingId == "transparencyMode" }
            assertEquals(ModularSettingKind.CONTROL, transparency.kind)
            assertEquals("soundModes", transparency.category)
            assertEquals(ClientSettingAvailability.Available, transparency.availability)
            val transparencySetting = transparency.setting as Setting.SelectSetting
            assertEquals(listOf("FullyTransparent", "VocalMode"), transparencySetting.setting.options)
            assertEquals("VocalMode", transparencySetting.value)

            val custom = initial.catalog.single { it.settingId == "customNoiseCanceling" }
            assertEquals(ModularSettingKind.CONTROL, custom.kind)
            assertEquals("soundModes", custom.category)
            assertEquals(ClientSettingAvailability.Available, custom.availability)
            val customSetting = custom.setting as Setting.I32RangeSetting
            assertEquals(Range(0, 10, 1), customSetting.setting)
            assertEquals(0, customSetting.value)

            val stateReadsBefore = connector.stateReads()
            var write = writeApplied(service, initialView, "noiseCancelingMode", stringJson("Outdoor"))
            assertEquals(2, connector.stateReads() - stateReadsBefore)
            assertEquals("Outdoor", selectValue(write.snapshot, "noiseCancelingMode"))
            assertEquals("Normal", selectValue(write.snapshot, "ambientSoundMode"))
            assertEquals("VocalMode", selectValue(write.snapshot, "transparencyMode"))
            assertEquals(0, rangeValue(write.snapshot, "customNoiseCanceling"))
            assertEquals(initialEqualizer, write.snapshot.equalizer)

            write = writeApplied(service, write.view, "transparencyMode", stringJson("FullyTransparent"))
            assertEquals("FullyTransparent", selectValue(write.snapshot, "transparencyMode"))
            assertEquals("Outdoor", selectValue(write.snapshot, "noiseCancelingMode"))
            assertEquals(initialEqualizer, write.snapshot.equalizer)

            write = writeApplied(service, write.view, "noiseCancelingMode", stringJson("Custom"))
            assertEquals("Custom", selectValue(write.snapshot, "noiseCancelingMode"))
            assertEquals("Normal", selectValue(write.snapshot, "ambientSoundMode"))
            assertEquals(initialEqualizer, write.snapshot.equalizer)

            write = writeApplied(service, write.view, "customNoiseCanceling", i32Json(10))
            assertEquals(10, rangeValue(write.snapshot, "customNoiseCanceling"))
            assertEquals("Custom", selectValue(write.snapshot, "noiseCancelingMode"))
            assertEquals(initialEqualizer, write.snapshot.equalizer)

            write = writeApplied(service, write.view, "ambientSoundMode", stringJson("NoiseCanceling"))
            assertEquals(
                listOf(
                    listOf(0, 0, 1, 0),
                    listOf(0, 1, 1, 0),
                    listOf(2, 1, 1, 0),
                    listOf(2, 1, 0, 0),
                    listOf(0, 1, 0, 0),
                    listOf(0, 3, 0, 0),
                    listOf(2, 3, 0, 0),
                    listOf(2, 3, 0, 10),
                    listOf(0, 3, 0, 10),
                ),
                connector.bodiesOf(0x06, 0x81),
            )
            assertTrue(
                "a fresh 01 01 reply follows the acknowledgement",
                connector.stateReads() >= stateReadsBefore + 10,
            )

            val noiseCancelingShown = shownComposeSoundModeIds(write.view)
            assertTrue("noiseCancelingMode" in noiseCancelingShown)
            assertTrue("customNoiseCanceling" in noiseCancelingShown)
            assertFalse("transparencyMode" in noiseCancelingShown)
            val noiseCancelingSurface = write.view.toSessionView().toSurface() as DeviceSurface.Ready
            assertEquals(
                listOf("noiseCancelingMode", "customNoiseCanceling", "transparencyMode"),
                widgetIds(
                    modularWidgetRows(
                        listOf("noiseCancelingMode", "customNoiseCanceling", "transparencyMode"),
                        noiseCancelingSurface,
                    ),
                ),
            )
            val customWidget = modularWidgetRows(listOf("customNoiseCanceling"), noiseCancelingSurface)
                .single() as WidgetSetting.Editable
            assertEquals(10, (customWidget.setting as Setting.I32RangeSetting).value)
            val noiseWidget = modularWidgetRows(listOf("noiseCancelingMode"), noiseCancelingSurface)
                .single() as WidgetSetting.Editable
            assertEquals("Custom", (noiseWidget.setting as Setting.SelectSetting).value)
            assertEquals(
                listOf("noiseCancelingMode", "customNoiseCanceling"),
                modularNotificationContent(
                    surface = noiseCancelingSurface,
                    featuredSettingIds = listOf("noiseCancelingMode", "customNoiseCanceling"),
                    slotNames = emptyList(),
                    existingPresets = emptyMap(),
                ).featuredSettingIds,
            )

            write = writeApplied(service, write.view, "ambientSoundMode", stringJson("Transparency"))
            assertEquals(initialEqualizer, write.snapshot.equalizer)
            assertEquals(listOf(1, 3, 0, 10), connector.bodiesOf(0x06, 0x81).last())
            val transparencyShown = shownComposeSoundModeIds(write.view)
            assertTrue("transparencyMode" in transparencyShown)
            assertFalse("noiseCancelingMode" in transparencyShown)
            assertFalse("customNoiseCanceling" in transparencyShown)
            val transparencySurface = write.view.toSessionView().toSurface() as DeviceSurface.Ready
            assertEquals(
                listOf("noiseCancelingMode", "customNoiseCanceling", "transparencyMode"),
                widgetIds(
                    modularWidgetRows(
                        listOf("noiseCancelingMode", "customNoiseCanceling", "transparencyMode"),
                        transparencySurface,
                    ),
                ),
            )
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
        }
    }

    @Test(timeout = 60_000)
    fun a3951AbsentCustomMarkerIsNotZeroAndIsEchoedByGeneratedBindingWrites() = runBlocking {
        val absentState = A3951_STATE.copyOf().also { it[9 + 80] = 0xFF.toByte() }
        val service = ModularSessionService()
        val connector = A3951ScriptedConnector(initialState = absentState)
        try {
            service.openReal(a3951Target(), connector)
            val view = awaitReady(service)
            val snapshot = (view.connection as ModularConnection.Ready).snapshot
            assertNull(snapshot.catalog.firstOrNull { it.settingId == "customNoiseCanceling" })
            assertNotNull(snapshot.catalog.firstOrNull { it.settingId == "noiseCancelingMode" })
            assertNotNull(snapshot.catalog.firstOrNull { it.settingId == "transparencyMode" })
            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.UNSUPPORTED_SETTING),
                service.writeSetting(view.sessionToken, view.revision, "customNoiseCanceling", i32Json(0)),
            )
            assertTrue(connector.bodiesOf(0x06, 0x81).isEmpty())

            var write = writeApplied(service, view, "transparencyMode", stringJson("FullyTransparent"))
            assertEquals(listOf(listOf(2, 0, 0, 255)), connector.bodiesOf(0x06, 0x81))
            assertEquals("FullyTransparent", selectValue(write.snapshot, "transparencyMode"))
            assertNull(write.snapshot.catalog.firstOrNull { it.settingId == "customNoiseCanceling" })

            write = writeApplied(service, write.view, "noiseCancelingMode", stringJson("Indoor"))
            assertEquals(
                listOf(
                    listOf(2, 0, 0, 255),
                    listOf(0, 0, 0, 255),
                    listOf(0, 2, 0, 255),
                    listOf(2, 2, 0, 255),
                ),
                connector.bodiesOf(0x06, 0x81),
            )
            assertEquals("Indoor", selectValue(write.snapshot, "noiseCancelingMode"))
            assertNull(write.snapshot.catalog.firstOrNull { it.settingId == "customNoiseCanceling" })
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
        }
    }

    @Test(timeout = 60_000)
    fun a3951UnknownAndOutOfRangeValuesAreRejectedBeforeAnySoundModeFrame() = runBlocking {
        val service = ModularSessionService()
        val connector = A3951ScriptedConnector()
        try {
            service.openReal(a3951Target(), connector)
            val view = awaitReady(service)
            for ((id, value) in listOf(
                "noiseCancelingMode" to stringJson("Bogus"),
                "transparencyMode" to stringJson("Bogus"),
                "customNoiseCanceling" to i32Json(11),
            )) {
                assertEquals(
                    ModularWriteResult.Rejected(ModularRejection.INVALID_VALUE),
                    service.writeSetting(view.sessionToken, view.revision, id, value),
                )
            }
            assertTrue(connector.bodiesOf(0x06, 0x81).isEmpty())
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
        }
    }
}
