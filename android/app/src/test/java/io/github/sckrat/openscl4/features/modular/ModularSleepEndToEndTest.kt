package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.soundcoredevice.ModularTargetResolver
import io.github.sckrat.openscl4.features.soundcoredevice.RfcommServiceDiscovery
import io.github.sckrat.openscl4.features.soundcoredevice.RfcommServiceDiscoverySource
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommConnector
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommException
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommLink
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularReadOnlyReason
import io.github.sckrat.openscl4.lib.bindings.ModularRejection
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommService
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommTarget
import io.github.sckrat.openscl4.lib.bindings.ModularSessionService
import io.github.sckrat.openscl4.lib.bindings.ModularSessionView
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
import io.github.sckrat.openscl4.lib.wrapper.Range
import io.github.sckrat.openscl4.lib.wrapper.Setting
import java.util.Base64
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Real generated-UniFFI end-to-end tests for the D1301 sleep catalog and the D1202C -> D1202 recovery.
 *
 * Only the Android platform socket is scripted: the generated `ModularSessionService.openReal`
 * binding, the Rust session/protocol/catalog, the real `ModularDeviceService`/coordinator and the
 * same listener flow are used. No virtual Rust transport is opened by these tests.
 */
class ModularSleepEndToEndTest {
    @Test(timeout = 60_000)
    fun d1301CatalogIsReadAndWrittenThroughTheGeneratedUniffiBinding() = runBlocking {
        val service = ModularSessionService()
        val connector = D1301ScriptedConnector()
        try {
            service.openReal(
                ModularRfcommTarget(ADDRESS, TEST_SERVICE_UUID, false),
                connector,
            )
            val ready = awaitDirectView(service) { view ->
                view.connection is ModularConnection.Ready
            }
            val snapshot = (ready.connection as ModularConnection.Ready).snapshot
            assertEquals("D1301", snapshot.model)

            val timer = snapshot.catalog.single { it.settingId == "autoStopTimer" }.setting as Setting.ToggleSetting
            assertFalse(timer.value)
            val duration = snapshot.catalog.single { it.settingId == "autoStopTimerDuration" }.setting
                as Setting.I32RangeSetting
            assertEquals(Range(1, 240, 1), duration.setting)
            assertEquals(30, duration.value)
            assertTrue(snapshot.catalog.any { it.settingId == "createAlarm" })

            val timerWrite = service.writeSetting(
                ready.sessionToken,
                ready.revision,
                "autoStopTimer",
                """{"type":"bool","value":true}""",
            ) as ModularWriteResult.Applied
            val appliedTimer = timerWrite.snapshot.catalog
                .single { it.settingId == "autoStopTimer" }.setting as Setting.ToggleSetting
            assertTrue(appliedTimer.value)
            val timerView = awaitDirectView(service) { view ->
                view.revision > ready.revision && view.connection is ModularConnection.Ready
            }
            assertTrue(
                (
                    (timerView.connection as ModularConnection.Ready).snapshot.catalog
                        .single { it.settingId == "autoStopTimer" }.setting as Setting.ToggleSetting
                    ).value,
            )
            assertArrayEquals(
                byteArrayOf(1, 30, 0, 1),
                connector.bodiesOf(0x15, 0x85).last(),
            )

            val createWrite = service.writeSetting(
                timerView.sessionToken,
                timerView.revision,
                "createAlarm",
                """{"type":"bool","value":true}""",
            ) as ModularWriteResult.Applied
            assertTrue(createWrite.snapshot.catalog.any { it.settingId == "alarm3Time" })
            val createdView = awaitDirectView(service) { view ->
                view.revision > timerView.revision && view.connection is ModularConnection.Ready
            }
            assertArrayEquals(
                byteArrayOf(2, 0, 0, 0, 0, 0, 50, 10),
                connector.bodiesOf(0x14, 0x81).last(),
            )

            val editWrite = service.writeSetting(
                createdView.sessionToken,
                createdView.revision,
                "alarm3Time",
                """{"type":"i32","value":450}""",
            ) as ModularWriteResult.Applied
            val alarmTime = editWrite.snapshot.catalog
                .single { it.settingId == "alarm3Time" }.setting as Setting.TimeOfDay
            assertEquals(450, alarmTime.minutesAfterMidnight)
            val editedView = awaitDirectView(service) { view ->
                view.revision > createdView.revision && view.connection is ModularConnection.Ready
            }
            val deleted = service.writeSetting(
                editedView.sessionToken,
                editedView.revision,
                "deleteAlarm3",
                """{"type":"bool","value":true}""",
            ) as ModularWriteResult.Applied
            assertTrue(deleted.snapshot.catalog.none { it.settingId.startsWith("alarm3") })
            assertTrue(deleted.snapshot.catalog.any { it.settingId == "createAlarm" })
            assertArrayEquals(byteArrayOf(2), connector.bodiesOf(0x14, 0x82).last())
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
        }
    }

    @Test(timeout = 60_000)
    fun d1202cToD1202RecoveryUsesTheCurrentUuidThroughTheRealSessionBinding() = runBlocking {
        var reported = listOf(D1202C_UUID)
        val discovery = object : RfcommServiceDiscoverySource {
            val requested = CopyOnWriteArrayList<String>()

            override suspend fun serviceUuids(macAddress: String): RfcommServiceDiscovery {
                requested += macAddress
                return RfcommServiceDiscovery.Discovered(reported)
            }
        }
        val resolver = ModularTargetResolver({ listOf(PairedDevice(ADDRESS, "SoundcoreD1202", false)) }, discovery)
        val connector = D1202ScriptedConnector()
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val service = ModularDeviceService(
            Dispatchers.IO,
            { UniFfiModularSessionBridge(ModularSessionService()) },
            { connector },
        )
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = scope,
            targetResolver = resolver,
        )
        try {
            coordinator.requestSavedDeviceOpen(ADDRESS)
            val first = awaitCoordinatorModel(coordinator, "D1202C")
            assertEquals(D1202C_UUID, connector.targets.single().serviceUuid)
            assertFalse(connector.targets.single().ambiguousModel)
            assertTrue(first.connection is ModularConnection.Ready)

            reported = listOf(D1202_UUID)
            connector.disconnectActive()
            val recovered = awaitCoordinatorModel(coordinator, "D1202")
            assertTrue(recovered.connection is ModularConnection.Ready)
            assertEquals(
                "recovery opens the newly reported D1202 UUID instead of reusing D1202C",
                listOf(D1202C_UUID, D1202_UUID),
                connector.targets.map { it.serviceUuid },
            )
            assertEquals(
                "initial selection and recovery both read the current discovery",
                listOf(ADDRESS.lowercase(), ADDRESS.lowercase()),
                discovery.requested,
            )
        } finally {
            runCatching { withTimeout(10_000) { coordinator.disconnectSession() } }
            scope.cancel()
            runCatching { service.closeSession() }
        }
    }

    @Test(timeout = 60_000)
    fun contradictoryFamilyTargetStaysReadOnlyThroughTheRealBindingWithoutAnotherService() = runBlocking {
        val service = ModularSessionService()
        val connector = D1202ScriptedConnector()
        try {
            service.openReal(
                ModularRfcommTarget(ADDRESS, D1202_UUID, ambiguousModel = true),
                connector,
            )
            val view = awaitDirectView(service) { it.connection is ModularConnection.ReadOnly }
            val readOnly = view.connection as ModularConnection.ReadOnly
            assertEquals(ModularReadOnlyReason.AMBIGUOUS_MODEL, readOnly.reason)
            assertNull(readOnly.lastConfirmed)
            val target = connector.targets.single()
            assertEquals("the real discovered family service is still opened", D1202_UUID, target.serviceUuid)
            assertFalse(
                "the platform socket request itself carries the real service as a normal target",
                target.ambiguousModel,
            )
            assertEquals(
                ModularWriteResult.Rejected(ModularRejection.READ_ONLY),
                service.writeSetting(
                    view.sessionToken,
                    view.revision,
                    "dualConnections",
                    """{"type":"bool","value":true}""",
                ),
            )
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
        }
    }

    private suspend fun awaitCoordinatorModel(coordinator: AutoConnectCoordinator, model: String): ModularSessionView =
        withTimeout(30_000) {
            coordinator.sessionView.first { view ->
                val connection = view.connection as? ModularConnection.Ready
                connection?.snapshot?.model == model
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

    private class D1301ScriptedConnector : AndroidRfcommConnector {
        private val lock = Any()
        private var link: AndroidRfcommLink? = null
        private val writes = CopyOnWriteArrayList<ByteArray>()
        private val stateBody = decodeBody(D1301_STATE_FRAME)
        private val timerBody = decodeBody(D1301_TIMER_FRAME).copyOfRange(0, 8)
        private val alarms = mutableListOf<ByteArray>()

        init {
            val body = decodeBody(D1301_ALARMS_FRAME)
            for (start in body.indices step 8) {
                alarms += body.copyOfRange(start, start + 8)
            }
        }

        override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService {
            this.link = link
            return ModularRfcommService(target.macAddress, target.serviceUuid)
        }

        override suspend fun write(data: ByteArray) {
            writes += data
            val active = link ?: return
            val body = bodyOf(data)
            synchronized(lock) {
                when {
                    data.hasCommand(0x01, 0x01) -> active.pushChunk(inboundFrame(byteArrayOf(1, 1), stateBody))

                    data.hasCommand(0x15, 0x03) -> active.pushChunk(inboundFrame(byteArrayOf(0x15, 0x03), timerBody))

                    data.hasCommand(0x15, 0x85) -> {
                        if (body.size == 4 && body[0] != 0xFF.toByte()) {
                            body.copyInto(timerBody, 0, 0, 4)
                        } else if (body.size == 4) {
                            stateBody[144] = body[3]
                        }
                        active.pushChunk(inboundFrame(byteArrayOf(0x15, 0x85.toByte()), ByteArray(0)))
                    }

                    data.hasCommand(0x14, 0x01) -> {
                        val reply = ByteArray(alarms.size * 8)
                        alarms.forEachIndexed { index, record -> record.copyInto(reply, index * 8) }
                        active.pushChunk(inboundFrame(byteArrayOf(0x14, 0x01), reply))
                    }

                    data.hasCommand(0x14, 0x81) -> {
                        val id = body[0].toInt() and 0xff
                        if (id < alarms.size) {
                            alarms[id] = body.copyOf()
                        } else if (id == alarms.size && alarms.size < 5) {
                            alarms += body.copyOf()
                        }
                        active.pushChunk(inboundFrame(byteArrayOf(0x14, 0x81.toByte()), ByteArray(0)))
                    }

                    data.hasCommand(0x14, 0x82) -> {
                        val id = body[0].toInt() and 0xff
                        if (id in alarms.indices) {
                            alarms.removeAt(id)
                            alarms.forEachIndexed { index, record -> record[0] = index.toByte() }
                        }
                        active.pushChunk(inboundFrame(byteArrayOf(0x14, 0x82.toByte()), ByteArray(0)))
                    }
                }
            }
        }

        override fun closeSocket() = Unit

        fun bodiesOf(group: Int, opcode: Int): List<ByteArray> = synchronized(lock) {
            writes.filter { it.hasCommand(group, opcode) }.map(::bodyOf)
        }
    }

    private class D1202ScriptedConnector : AndroidRfcommConnector {
        val targets = CopyOnWriteArrayList<ModularRfcommTarget>()

        @Volatile
        private var activeLink: AndroidRfcommLink? = null

        @Volatile
        private var activeStateBody: ByteArray = ByteArray(0)

        override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService {
            targets += target
            activeLink = link
            activeStateBody = decodeBody(
                when (target.serviceUuid) {
                    D1202C_UUID -> D1202C_STATE_FRAME
                    D1202_UUID -> D1202_STATE_FRAME
                    else -> error("the scripted connector only serves the D1202 family")
                },
            )
            return ModularRfcommService(target.macAddress, target.serviceUuid)
        }

        override suspend fun write(data: ByteArray) {
            val link = activeLink ?: return
            when {
                data.hasCommand(0x01, 0x01) ->
                    link.pushChunk(inboundFrame(byteArrayOf(1, 1), activeStateBody))

                data.hasCommand(0x0B, 0x01) -> {
                    link.pushChunk(D1202_PEERS_PAGE_1)
                    link.pushChunk(D1202_PEERS_PAGE_2)
                }
            }
        }

        fun disconnectActive() {
            activeLink?.readEnded(AndroidRfcommException.EndOfStream())
        }

        override fun closeSocket() = Unit
    }

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:29"
        val TEST_SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e703954")
        val D1202_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
        val D1202C_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e71202c")

        val D1301_STATE_FRAME: ByteArray = decodeFrame(
            "Cf8AAAEBAaAAAQEJCTAxLjkxMDEuOTExMzAxVEVTVDAwMDAwMDAwAAAAAAAAMDEuNjgAAAAABt2IEQD/AAFoAXwAMgD//wD///8AAAEAADImAAAGAH/bOgAAAAAAAgEAAAAAAAAAAAACAYAAAAAAAAAEAwKAAAAAAAAABAQDgAAAAAAAAAQFBIAAAAAAAAAEAQAAAQkAAAEBAAAAAQEA7g==",
        )
        val D1301_TIMER_FRAME: ByteArray = decodeFrame("Cf8AAAEVAxIAAB4AATwAAACO")
        val D1301_ALARMS_FRAME: ByteArray = decodeFrame("Cf8AAAEUARoAAACVAQADMgoBAZUCgABLBXY=")
        val D1202C_STATE_FRAME: ByteArray = decodeFrame(
            "Cf8AAAEBAaIAAQEJCQAAMDQuODkwNC44OTEyMDJURVNUMDAwMDAwMDAwNC44OQn+/oOMiIB5e4iXeHj//////////////wD///////////8A////////////AAAAAAAA////////////AP///////////wAAAArx8GZm9PRCQzMAQQEAAQAAADIBAQABAQMAXwAAAAEAAAAAAAAA//////9t",
        )
        val D1202_STATE_FRAME: ByteArray = decodeFrame(
            "Cf8AAAEBAaIAAQEJCQAAMDEuODMwMS44MzEyMDJURVNUMDAwMDAwMDAwMS44MwMAAHh4eHh4eHh4eHj///////////////////////////////////////////8AAAD///////////////////////////8AAAr//2Nm//9ERDMAUAAAAAAAADIBAQABAQIAWgAAAAAAAAAAAAAA//////8Y",
        )
        val D1202_PEERS_PAGE_1: ByteArray =
            decodeFrame("Cf8AAAELATQAAgEoAQIRIjNEVVN5bnRoZXRpYyBQZWVyIE9uZQAAAAAAAAAAAAAAAAAAHw==")
        val D1202_PEERS_PAGE_2: ByteArray =
            decodeFrame("Cf8AAAELATQAAgIoAAIRIjNEZlN5bnRoZXRpYyBQZWVyIFR3bwAAAAAAAAAAAAAAAAAASA==")

        fun decodeFrame(base64: String): ByteArray = Base64.getDecoder().decode(base64)

        fun decodeBody(frame: ByteArray): ByteArray = frame.copyOfRange(9, frame.size - 1)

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
