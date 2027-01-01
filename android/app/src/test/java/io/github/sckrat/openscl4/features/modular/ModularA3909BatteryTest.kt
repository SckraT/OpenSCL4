package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommConnector
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommLink
import io.github.sckrat.openscl4.lib.bindings.AvailabilityReason
import io.github.sckrat.openscl4.lib.bindings.ClientSettingAvailability
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommService
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommTarget
import io.github.sckrat.openscl4.lib.bindings.ModularSessionService
import io.github.sckrat.openscl4.lib.bindings.ModularSessionView
import io.github.sckrat.openscl4.lib.bindings.ModularSettingKind
import io.github.sckrat.openscl4.lib.bindings.ModularSnapshot
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.widget.WidgetSetting
import io.github.sckrat.openscl4.widget.modularWidgetRows
import java.nio.file.Files
import java.util.Base64
import java.util.Locale
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A6.1.2 (#467): A3909 `batteryLevelLeft` through the generated UniFFI binding and the
 * standard Compose-content, widget and notification projections.
 *
 * The scripted Android RFCOMM connector serves the masked A3909 identity and state frames from
 * `core/data` and the reconstructed battery variants. Everything after the platform socket is
 * production: generated bindings, the Rust session/protocol/catalog, the typed write path and the
 * Kotlin surface projections. Expected percentages are literal values from the legacy
 * `dual_battery(5)` table (raw 0..=5 -> 0/20/40/60/80/100%, `0xFF` -> absent); they are not
 * computed by the code under test. The variants are marked reconstructions, not hardware captures:
 * only the documented TWS-connected and DualBattery level bytes of the captured body change.
 */
class ModularA3909BatteryTest {
    @Test(timeout = 60_000)
    fun a3909CapturedDisconnectedCapturePublishesOnlyTheReportedRightLevel() = runBlocking {
        val service = ModularSessionService()
        val connector = A3909ScriptedConnector(StateVariant(twsConnected = false, left = 0xFF, right = 5))
        val storeDirectory = configureProfileStore(service)
        try {
            service.openReal(ModularRfcommTarget(ADDRESS, TEST_SERVICE_UUID, false), connector)
            val ready = awaitReady(service)
            val snapshot = ready.snapshot()
            assertVariant(snapshot, "captured disconnected capture", StateVariant(false, 0xFF, 5))
            assertNull(
                "the 0xFF left marker never becomes a battery row",
                snapshot.catalog.singleOrNull { it.settingId == "batteryLevelLeft" },
            )
            assertInformation(snapshot, "batteryLevelRight", "100%")
            applySurfaces(ready, snapshot, "captured disconnected capture", StateVariant(false, 0xFF, 5))
            assertEquals(
                "reading the capture sends only the identity and state requests",
                listOf("01 05", "01 01"),
                connector.commands.toList(),
            )
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
            storeDirectory.toFile().deleteRecursively()
        }
    }

    @Test(timeout = 180_000)
    fun a3909ReconstructedBatteryVariantsPublishReportedSidesAndNeverInventZero() = runBlocking {
        val variants = listOf(
            "both different levels" to StateVariant(true, 1, 4),
            "swapped sides" to StateVariant(true, 4, 1),
            "right only" to StateVariant(true, 0xFF, 3),
            "left only" to StateVariant(true, 2, 0xFF),
            "both absent" to StateVariant(false, 0xFF, 0xFF),
            "both absent despite connected flag" to StateVariant(true, 0xFF, 0xFF),
            "actual zero left" to StateVariant(true, 0, 2),
            "real zeros on both sides" to StateVariant(true, 0, 0),
            "disconnected flag with both levels" to StateVariant(false, 4, 1),
            "disconnected flag right only" to StateVariant(false, 0xFF, 2),
        )
        for ((context, variant) in variants) {
            runVariant(context, variant, expectNoWrites = true)
        }
        for (raw in 0..5) {
            runVariant("left raw $raw right raw ${5 - raw}", StateVariant(true, raw, 5 - raw), expectNoWrites = true)
            runVariant(
                "swapped left raw ${5 - raw} right raw $raw",
                StateVariant(true, 5 - raw, raw),
                expectNoWrites = true,
            )
        }
    }

    @Test(timeout = 120_000)
    fun a3909BatteryTransitionsBothOneBothStayInOneSessionWithoutStaleOrSwappedValues() = runBlocking {
        val initial = StateVariant(twsConnected = true, left = 1, right = 4)
        val middle = StateVariant(twsConnected = true, left = 0xFF, right = 2)
        val restored = StateVariant(twsConnected = true, left = 5, right = 2)
        val service = ModularSessionService()
        val connector = A3909ScriptedConnector(initial, listOf(middle, restored))
        val storeDirectory = configureProfileStore(service)
        try {
            service.openReal(ModularRfcommTarget(ADDRESS, TEST_SERVICE_UUID, false), connector)
            val ready = awaitReady(service)
            assertEquals("A3909", ready.snapshot().model)
            assertVariant(ready.snapshot(), "initial both", initial)
            applySurfaces(ready, ready.snapshot(), "initial both", initial)

            val firstWrite = service.writeSetting(
                ready.sessionToken,
                ready.revision,
                "presetEqualizerProfile",
                """{"type":"string","value":"SoundcoreSignature"}""",
            )
            assertTrue(
                "a factory preset write is confirmed by fresh state: $firstWrite",
                firstWrite is ModularWriteResult.Applied,
            )
            val middleSnapshot = (firstWrite as ModularWriteResult.Applied).snapshot
            assertVariant(middleSnapshot, "middle one side absent", middle)
            assertNull(
                "the absent side has no stale left row",
                middleSnapshot.catalog.singleOrNull { it.settingId == "batteryLevelLeft" },
            )
            assertInformation(middleSnapshot, "batteryLevelRight", "40%")
            val middleView = awaitDirectView(service) {
                it.revision > ready.revision &&
                    it.connection is ModularConnection.Ready
            }
            assertVariant(middleView.snapshot(), "published middle view", middle)
            applySurfaces(middleView, middleView.snapshot(), "published middle view", middle)
            assertTrue(
                "the middle state carries no stale 20% or invented 0% battery value",
                middleSnapshot.catalog.none {
                    val value = (it.setting as? Setting.InformationSetting)?.value
                    it.settingId.startsWith("batteryLevel") && (value == "1/5" || value == "0/5")
                },
            )
            assertEquals(
                "one explicit preset write reaches the device so far",
                1,
                connector.presetWriteBodies.size,
            )
            assertEquals(
                "the preset write uses the legacy A3909 equalizer command body format",
                listOf(0, 0),
                connector.presetWriteBodies.single().take(2).map { it.toInt() and 0xFF },
            )
            assertTrue(
                "the first preset write body repeats the curve for both eight-band channels",
                connector.presetWriteBodies.single().size == 18,
            )

            val secondWrite = service.writeSetting(
                middleView.sessionToken,
                middleView.revision,
                "presetEqualizerProfile",
                """{"type":"string","value":"Acoustic"}""",
            )
            assertTrue(
                "the second factory preset write is confirmed by fresh state: $secondWrite",
                secondWrite is ModularWriteResult.Applied,
            )
            val restoredSnapshot = (secondWrite as ModularWriteResult.Applied).snapshot
            assertVariant(restoredSnapshot, "restored both with new values", restored)
            assertInformation(restoredSnapshot, "batteryLevelLeft", "100%")
            assertInformation(restoredSnapshot, "batteryLevelRight", "40%")
            val restoredView = awaitDirectView(service) {
                it.revision > middleView.revision && it.connection is ModularConnection.Ready
            }
            assertVariant(restoredView.snapshot(), "published restored view", restored)
            applySurfaces(restoredView, restoredView.snapshot(), "published restored view", restored)
            assertEquals("two explicit preset writes in the whole session", 2, connector.presetWriteBodies.size)
            assertEquals(
                "second preset write carries Acoustic preset id 1",
                listOf(1, 0),
                connector.presetWriteBodies[1].take(2).map { it.toInt() and 0xFF },
            )
            assertTrue(
                "every outbound command is a protocol read or one of the two explicit preset writes: ${connector.commands}",
                connector.commands.all {
                    it == "01 05" || it == "01 01" || it == "02 81"
                },
            )
            assertEquals("one identity request in the session", 1, connector.commands.count { it == "01 05" })
            assertEquals("exactly two preset writes in the session", 2, connector.commands.count { it == "02 81" })
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
            storeDirectory.toFile().deleteRecursively()
        }
    }

    @Test(timeout = 60_000)
    fun writeSettingConfirmsAnA3909FactoryPresetButOnlyAcknowledgesCustomGains() = runBlocking {
        val service = ModularSessionService()
        val connector = A3909ScriptedConnector(StateVariant(twsConnected = true, left = 5, right = 5))
        val storeDirectory = configureProfileStore(service)
        try {
            service.openReal(ModularRfcommTarget(ADDRESS, TEST_SERVICE_UUID, false), connector)
            val ready = awaitReady(service)
            val factory = service.writeSetting(
                sessionToken = ready.sessionToken,
                snapshotRevision = ready.revision,
                settingId = "presetEqualizerProfile",
                valueJson = """{"type":"string","value":"Acoustic"}""",
            ) as ModularWriteResult.Applied
            assertEquals(1, requireNotNull(factory.snapshot.equalizer).presetId.toInt())
            val current = awaitDirectView(service) {
                it.revision > ready.revision &&
                    it.connection is ModularConnection.Ready
            }
            assertEquals("01 01", connector.commands.last())
            val custom = service.writeSetting(
                sessionToken = current.sessionToken,
                snapshotRevision = current.revision,
                settingId = "volumeAdjustments",
                valueJson = """{"type":"i16Vec","value":[-6,-3,0,3,6,-1,1,2]}""",
            ) as ModularWriteResult.Accepted
            assertTrue(
                "an ACK cannot supply the requested gains as a fresh reading",
                custom.snapshot.equalizer?.gainsTenths != listOf(-60, -30, 0, 30, 60, -10, 10, 20),
            )

            // Each 02 81 body contains the preset id and two eight-band channels in whole dB + 12.
            val acoustic = listOf(16, 13, 14, 14, 16, 16, 16, 14)
            val gains = listOf(6, 9, 12, 15, 18, 11, 13, 14)
            assertEquals(
                listOf(listOf(1, 0) + acoustic + acoustic, listOf(0xfe, 0xfe) + gains + gains),
                connector.presetWriteBodies.map { body -> body.map { it.toInt() and 0xff } },
            )
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
            storeDirectory.toFile().deleteRecursively()
        }
    }

    private suspend fun runVariant(context: String, variant: StateVariant, expectNoWrites: Boolean) {
        val service = ModularSessionService()
        val connector = A3909ScriptedConnector(variant)
        val storeDirectory = configureProfileStore(service)
        try {
            service.openReal(ModularRfcommTarget(ADDRESS, TEST_SERVICE_UUID, false), connector)
            val ready = awaitReady(service)
            val snapshot = ready.snapshot()
            assertVariant(snapshot, context, variant)
            applySurfaces(ready, snapshot, context, variant)
            if (expectNoWrites) {
                assertEquals(
                    "$context: reading and projecting battery rows sends only the identity and state reads",
                    listOf("01 05", "01 01"),
                    connector.commands.toList(),
                )
            }
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
            storeDirectory.toFile().deleteRecursively()
        }
    }

    private fun configureProfileStore(service: ModularSessionService): java.nio.file.Path {
        val directory = Files.createTempDirectory("a3909-parity-store")
        service.setProfileStore(directory.resolve("profiles.json").toString())
        return directory
    }

    private fun assertVariant(snapshot: ModularSnapshot, context: String, variant: StateVariant) {
        assertEquals("$context: model", "A3909", snapshot.model)
        assertEquals("$context: left battery field", expectedPercent(variant.left), snapshot.battery.left)
        assertEquals("$context: right battery field", expectedPercent(variant.right), snapshot.battery.right)
        assertNull("$context: no single device battery", snapshot.battery.device)
        assertNull("$context: no case battery", snapshot.battery.case)
        assertInformation(snapshot, "twsStatus", if (variant.twsConnected) "Connected" else "Disconnected")
        assertBatteryRow(snapshot, "batteryLevelLeft", variant.left, context)
        assertBatteryRow(snapshot, "batteryLevelRight", variant.right, context)
        for (id in EQUALIZER_IDS) {
            val entry = snapshot.catalog.firstOrNull { it.settingId == id }
                ?: error(
                    "$context/$id: equalizer row missing; ids=${snapshot.catalog.map {
                        it.settingId
                    }} model=${snapshot.model}",
                )
            assertEquals(
                "$context/$id: equalizer availability follows the TWS flag, not the battery rows",
                expectedEqualizerAvailability(variant.twsConnected),
                entry.availability,
            )
        }
    }

    private fun assertBatteryRow(snapshot: ModularSnapshot, id: String, raw: Int, context: String) {
        val expected = expectedText(raw)
        val fraction = "$raw/5"
        val entry = snapshot.catalog.singleOrNull { it.settingId == id }
        if (expected == null) {
            assertNull("$context/$id: the 0xFF marker omits the row, never 0%", entry)
            return
        }
        assertTrue("$context/$id: the reported row exists", entry != null)
        val actual = entry ?: return
        assertEquals("$context/$id: kind", ModularSettingKind.INFORMATION, actual.kind)
        assertEquals("$context/$id: availability", ClientSettingAvailability.Available, actual.availability)
        assertEquals("$context/$id: value", Setting.InformationSetting(fraction, expected), actual.setting)
    }

    private fun assertInformation(snapshot: ModularSnapshot, id: String, expected: String) {
        val entry = snapshot.catalog.singleOrNull { it.settingId == id }
            ?: error("the A3909 catalog has no $id row")
        assertEquals("$id: kind", ModularSettingKind.INFORMATION, entry.kind)
        val raw = if (id.startsWith("batteryLevel")) {
            expectedFraction(expected)
        } else {
            expected
        }
        assertEquals("$id: value", Setting.InformationSetting(raw, expected), entry.setting)
    }

    private fun applySurfaces(
        view: ModularSessionView,
        snapshot: ModularSnapshot,
        context: String,
        variant: StateVariant,
    ) {
        // The standard Compose screen consumes this content model, not a Kotlin copy of the state.
        val current = snapshot.toSessionSnapshot()
        val content = current.toDeviceSettingsContent()
        assertNull(
            "$context: Compose content does not invent controls for battery rows",
            content.controls.entries.firstOrNull {
                it.key.startsWith("batteryLevel")
            },
        )
        val informationIds = content.byCategory["deviceInformation"].orEmpty().map { it.first }
        assertTrue("$context: deviceInformation category exists", "deviceInformation" in content.byCategory)
        assertEquals(
            "$context: Compose battery left availability",
            expectedText(variant.left) != null,
            "batteryLevelLeft" in informationIds,
        )
        assertEquals(
            "$context: Compose battery right availability",
            expectedText(variant.right) != null,
            "batteryLevelRight" in informationIds,
        )
        expectedText(variant.left)?.let {
            assertEquals(
                "$context: Compose left value",
                Setting.InformationSetting("${variant.left}/5", it),
                content.settings.single { row -> row.first == "batteryLevelLeft" }.second,
            )
        }
        expectedText(variant.right)?.let {
            assertEquals(
                "$context: Compose right value",
                Setting.InformationSetting("${variant.right}/5", it),
                content.settings.single { row -> row.first == "batteryLevelRight" }.second,
            )
        }
        assertEquals(
            "$context: Compose full settings list keeps only reported battery rows",
            content.settings.count { it.first.startsWith("batteryLevel") },
            listOf(variant.left, variant.right).count { expectedText(it) != null },
        )

        // The widget projection filters the shared catalog through the same presentation rule.
        val surface = view.toSessionView().toSurface()
        assertTrue("$context: the Ready view projects to a Ready surface", surface is DeviceSurface.Ready)
        val readySurface = surface as DeviceSurface.Ready
        val selected = listOf("batteryLevelLeft", "batteryLevelRight", "batteryLevel", "twsStatus")
        val widgetRows = modularWidgetRows(selected, readySurface)
        val expectedWidgetIds = buildList {
            if (expectedText(variant.left) != null) add("batteryLevelLeft")
            if (expectedText(variant.right) != null) add("batteryLevelRight")
            add("twsStatus")
        }
        assertEquals(
            "$context: widget rows contain only reported battery rows",
            expectedWidgetIds,
            widgetRows.map { row ->
                when (row) {
                    is WidgetSetting.Information -> row.settingId
                    is WidgetSetting.Editable -> row.settingId
                    is WidgetSetting.ReadOnly -> row.settingId
                    is WidgetSetting.Blocked -> row.settingId
                }
            },
        )
        expectedText(variant.left)?.let {
            assertEquals(
                "$context: widget left value",
                WidgetSetting.Information(
                    "batteryLevelLeft",
                    Setting.InformationSetting("${variant.left}/5", it),
                ),
                widgetRows.first { row -> row is WidgetSetting.Information && row.settingId == "batteryLevelLeft" },
            )
        }
        expectedText(variant.right)?.let {
            assertEquals(
                "$context: widget right value",
                WidgetSetting.Information(
                    "batteryLevelRight",
                    Setting.InformationSetting("${variant.right}/5", it),
                ),
                widgetRows.first { row -> row is WidgetSetting.Information && row.settingId == "batteryLevelRight" },
            )
        }
        // The notification content carries the configured featured ids unchanged; the Android
        // notification builder resolves each id against this same confirmed catalog.
        val contentModel = modularNotificationContent(
            surface = readySurface,
            featuredSettingIds = listOf("batteryLevelLeft", "batteryLevelRight", "batteryLevel"),
            slotNames = listOf(null, null),
            existingPresets = emptyMap(),
        )
        assertEquals(
            "$context: notification keeps the configured featured ids",
            listOf("batteryLevelLeft", "batteryLevelRight", "batteryLevel"),
            contentModel.featuredSettingIds,
        )
        assertTrue(
            "$context: an absent batteryLevel id is not in the ready catalog",
            readySurface.catalog.none {
                it.settingId ==
                    "batteryLevel"
            },
        )
    }

    private suspend fun awaitReady(service: ModularSessionService): ModularSessionView =
        awaitDirectView(service) { it.connection is ModularConnection.Ready }

    private suspend fun awaitDirectView(
        service: ModularSessionService,
        predicate: (ModularSessionView) -> Boolean,
    ): ModularSessionView {
        val deadline = System.nanoTime() + 30_000_000_000L
        while (true) {
            val view = service.currentView()
            if (predicate(view)) return view
            assertTrue("the A3909 session did not publish the expected view", System.nanoTime() < deadline)
            Thread.sleep(5)
        }
    }

    private fun ModularSessionView.snapshot(): ModularSnapshot = (connection as ModularConnection.Ready).snapshot

    private data class StateVariant(val twsConnected: Boolean, val left: Int, val right: Int)

    /**
     * Replays the masked A3909 frames and applies the reconstructed battery variants from the
     * documented offsets. It is a scripted platform socket, not a parser: bytes are written into
     * the fixed captured body and frames are re-checksummed.
     */
    private class A3909ScriptedConnector(
        private val initial: StateVariant,
        private val afterWrites: List<StateVariant> = emptyList(),
    ) : AndroidRfcommConnector {
        private val lock = Any()
        private var link: AndroidRfcommLink? = null
        private val baseBody = decodeBody(A3909_STATE_FRAME)
        private var currentBody = baseBody.copyOf()
        private var presetWrites = 0
        val commands = CopyOnWriteArrayList<String>()
        val presetWriteBodies = CopyOnWriteArrayList<ByteArray>()

        override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService {
            synchronized(lock) {
                this.link = link
                currentBody = baseBody.copyOf()
                presetWrites = 0
                commands.clear()
                presetWriteBodies.clear()
            }
            return ModularRfcommService(target.macAddress, target.serviceUuid)
        }

        override suspend fun write(data: ByteArray) {
            val active = link ?: return
            synchronized(lock) {
                commands += commandKey(data)
                when {
                    data.hasCommand(0x01, 0x05) -> active.pushChunk(A3909_IDENTITY_FRAME)

                    data.hasCommand(0x01, 0x01) -> {
                        val variant = afterWrites.getOrNull(presetWrites - 1) ?: initial
                        val body = currentBody.copyOf()
                        body[TWS_CONNECTED_OFFSET] = if (variant.twsConnected) 1.toByte() else 0.toByte()
                        body[LEFT_LEVEL_OFFSET] = variant.left.toByte()
                        body[RIGHT_LEVEL_OFFSET] = variant.right.toByte()
                        active.pushChunk(inboundFrame(byteArrayOf(0x01, 0x01), body))
                    }

                    data.hasCommand(0x02, 0x81) -> {
                        val body = bodyOf(data)
                        presetWriteBodies += body
                        check(body.size >= 2) { "the A3909 preset write carries a two-byte preset id" }
                        currentBody[EQUALIZER_PRESET_OFFSET] = body[0]
                        currentBody[EQUALIZER_PRESET_OFFSET + 1] = body[1]
                        presetWrites++
                        active.pushChunk(inboundFrame(byteArrayOf(0x02, 0x81.toByte()), ByteArray(0)))
                    }

                    else -> error("unexpected A3909 outbound command ${commandKey(data)}")
                }
            }
        }

        override fun closeSocket() = Unit
    }

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:47"
        val TEST_SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e703954")
        const val TWS_CONNECTED_OFFSET = 1
        const val LEFT_LEVEL_OFFSET = 2
        const val RIGHT_LEVEL_OFFSET = 3
        const val EQUALIZER_PRESET_OFFSET = 6
        val EQUALIZER_IDS = listOf("presetEqualizerProfile", "customEqualizerProfile", "volumeAdjustments")

        // Masked frames from core/data: the identity serial is the synthetic 3909TEST00000000
        // value and the state body is the captured 36-byte masked body (46-byte frame).
        val A3909_IDENTITY_FRAME: ByteArray = Base64.getDecoder().decode(
            "Cf8AAAEBBSQAMDEuMjgwMS4yODM5MDlURVNUMDAwMDAwMDC6",
        )
        val A3909_STATE_FRAME: ByteArray = Base64.getDecoder().decode(
            "Cf8AAAEBAS4AAQD/BQAA/v4BAQEMDAwPDAwMDAwMDAwMDAwMaY6oZwIBAwAADA==",
        )

        fun expectedText(raw: Int): String? = when (raw) {
            0 -> "0%"
            1 -> "20%"
            2 -> "40%"
            3 -> "60%"
            4 -> "80%"
            5 -> "100%"
            0xFF -> null
            else -> error("unknown raw battery step $raw")
        }

        /**
         * The literal legacy dual_battery(5) fraction for each expected percentage. Keeping the
         * table independent means a wrong production conversion formula cannot agree with the
         * expectation by construction.
         */
        fun expectedFraction(percent: String): String = when (percent) {
            "0%" -> "0/5"
            "20%" -> "1/5"
            "40%" -> "2/5"
            "60%" -> "3/5"
            "80%" -> "4/5"
            "100%" -> "5/5"
            else -> error("unknown expected battery percentage $percent")
        }

        fun expectedPercent(raw: Int): Int? = expectedText(raw)?.removeSuffix("%")?.toInt()

        fun expectedEqualizerAvailability(twsConnected: Boolean): ClientSettingAvailability = if (twsConnected) {
            ClientSettingAvailability.Available
        } else {
            ClientSettingAvailability.Unavailable(AvailabilityReason.REQUIRES_BOTH_EARBUDS)
        }

        fun ByteArray.hasCommand(group: Int, opcode: Int): Boolean =
            size >= 7 && this[5] == group.toByte() && this[6] == opcode.toByte()

        fun commandKey(frame: ByteArray): String =
            String.format(Locale.ROOT, "%02X %02X", frame[5].toInt() and 0xFF, frame[6].toInt() and 0xFF)

        fun decodeBody(frame: ByteArray): ByteArray = frame.copyOfRange(9, frame.size - 1)

        fun bodyOf(frame: ByteArray): ByteArray = frame.copyOfRange(9, frame.size - 1)

        fun inboundFrame(command: ByteArray, body: ByteArray): ByteArray {
            val length = 9 + body.size + 1
            val frame = ByteArray(length)
            byteArrayOf(0x09, 0xFF.toByte(), 0x00, 0x00, 0x01).copyInto(frame, 0)
            command.copyInto(frame, 5)
            frame[7] = (length and 0xFF).toByte()
            frame[8] = ((length shr 8) and 0xFF).toByte()
            body.copyInto(frame, 9)
            var checksum = 0
            for (index in 0 until length - 1) {
                checksum = (checksum + (frame[index].toInt() and 0xFF)) and 0xFF
            }
            frame[length - 1] = checksum.toByte()
            return frame
        }
    }
}
