package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscoverySource
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnector
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommException
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommLink
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularRfcommService
import com.oppzippy.openscq30.lib.bindings.ModularRfcommTarget
import com.oppzippy.openscq30.lib.bindings.ModularSessionService
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import java.util.Base64
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Real link loss and recovery of the modular session, on the device.
 *
 * Substitutions: the Android RFCOMM connector, which serves the recorded D1202 family state and peers
 * frames and reports end of stream on the live link; the service discovery source that stands in for
 * `AndroidRfcommServiceDiscovery`; the saved-device list; the closed-mode and autoconnect flags.
 * Everything else is real: the generated `ModularSessionService.openReal` binding, the Rust session, the
 * listener callback, [ModularDeviceService], [ModularTargetResolver] and the [AutoConnectCoordinator]
 * recovery. No view state is injected into a surface.
 */
class ModularLinkLossRecoveryTest {
    @Test(timeout = 180_000)
    fun aLostLinkRecoversThroughTheGeneratedBridgeAndRefusesTheReplacedSession() = runBlocking {
        val connector = D1202ScriptedConnector()
        val discovery = RecordingDiscovery()
        val service = ModularDeviceService(
            dispatcher = Dispatchers.IO,
            createSession = { UniFfiModularSessionBridge(ModularSessionService()) },
            createConnector = { connector },
        )
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = scope,
            targetResolver = ModularTargetResolver(
                { listOf(PairedDevice(ADDRESS, "SoundcoreD1202", false)) },
                discovery,
            ),
            closedMode = { true },
        )
        try {
            coordinator.requestSavedDeviceOpen(ADDRESS)
            val first = withTimeout(30_000) {
                service.publishedSession.first { it.view.connection is ModularConnection.Ready }
            }
            val oldToken = requireNotNull(first.token)
            val firstSnapshot = (first.view.connection as ModularConnection.Ready).snapshot
            assertEquals("the device reports the D1202C service first", "D1202C", firstSnapshot.model)
            assertEquals("the first session used one socket: " + connector.trace, 1, connector.targets.size)
            connector.armRecoveryGate()

            // The platform link reports end of stream to the live Rust session; nothing is injected into a view.
            connector.disconnectActive()

            val reconnecting = withTimeout(30_000) {
                coordinator.sessionView.first { it.connection is ModularConnection.Reconnecting }
            }
            val recovering = reconnecting.connection as ModularConnection.Reconnecting
            assertEquals("the recovery keeps the last confirmed snapshot", "D1202C", recovering.lastConfirmed.model)

            // The recovery attempt released the replaced session and opened the next socket. The gate holds that
            // open, so the recovery phase below is observed deterministically instead of racing the attempt.
            connector.awaitSecondOpen()
            val opening = withTimeout(30_000) {
                service.publishedSession.first { it.token != null && it.token != oldToken }
            }
            val openingToken = requireNotNull(opening.token)
            val openingConnection = opening.view.connection
            assertTrue(
                "the recovery session has not synchronized while its socket is held: $openingConnection",
                openingConnection !is ModularConnection.Ready,
            )
            val viewDuringRecovery = coordinator.sessionView.value.connection
            assertTrue(
                "the coordinator still shows the recovery: $viewDuringRecovery",
                viewDuringRecovery is ModularConnection.Reconnecting,
            )
            val writesDuringRecovery = connector.writes.size
            val duringRecovery = runCatching { service.setLdac(true, oldToken) }.exceptionOrNull()
            assertTrue(
                "a write decided for the lost session is refused during the recovery: $duringRecovery",
                duringRecovery is ModularSessionReplacedException,
            )
            val cycleDuringRecovery = runCatching { service.cycleSoundMode(oldToken) }.exceptionOrNull()
            assertTrue(
                "a cycle decided for the lost session is refused during the recovery: $cycleDuringRecovery",
                cycleDuringRecovery is ModularSessionReplacedException,
            )
            assertEquals(
                "no frame of a refused command reaches the device",
                writesDuringRecovery,
                connector.writes.size,
            )

            connector.releaseSecondOpen()

            val recovered = withTimeout(30_000) {
                service.publishedSession.first { published ->
                    published.token == openingToken && published.view.connection is ModularConnection.Ready
                }
            }
            val recoveredSnapshot = (recovered.view.connection as ModularConnection.Ready).snapshot
            assertEquals("the recovery used the service the device reports now", "D1202", recoveredSnapshot.model)

            val readyState = withTimeout(30_000) {
                coordinator.pilotState.first { state ->
                    state.sessionToken == openingToken && state.view.connection is ModularPilotConnection.Ready
                }
            }
            val surfaceSnapshot = (readyState.view.connection as ModularPilotConnection.Ready).snapshot
            assertEquals("the surface state shows the recovered session", "D1202", surfaceSnapshot.model)

            val writesAfterRecovery = connector.writes.size
            val staleLdac = runCatching { service.setLdac(true, oldToken) }.exceptionOrNull()
            assertTrue(
                "a write decided for the replaced session is refused: $staleLdac",
                staleLdac is ModularSessionReplacedException,
            )
            val staleCycle = runCatching { service.cycleSoundMode(oldToken) }.exceptionOrNull()
            assertTrue(
                "a cycle decided for the replaced session is refused: $staleCycle",
                staleCycle is ModularSessionReplacedException,
            )
            assertEquals(
                "no frame of a refused command reaches the device",
                writesAfterRecovery,
                connector.writes.size,
            )

            assertEquals("the recovery opened a second socket", 2, connector.targets.size)
            assertEquals(
                "the recovery opened the service the device reports now, not the previous one",
                listOf(D1202C_UUID, D1202_UUID),
                connector.targets.map { it.serviceUuid },
            )
            assertEquals("the recovery re-read the current discovery", 2, discovery.requested.size)
            assertTrue(discovery.requested.all { it.equals(ADDRESS, ignoreCase = true) })
            assertEquals("one registration per opened session", 2L, service.subscriptionCount)
        } finally {
            connector.releaseSecondOpen()
            runCatching { withTimeout(30_000) { coordinator.disconnectSession() } }
            scope.cancel()
            runCatching { service.closeSession() }
        }
    }

    /** Reports the D1202C service first and the D1202 service on the read a recovery attempt makes. */
    private class RecordingDiscovery : RfcommServiceDiscoverySource {
        val requested = CopyOnWriteArrayList<String>()
        private val reads = AtomicInteger()

        override suspend fun serviceUuids(macAddress: String): RfcommServiceDiscovery {
            requested += macAddress
            val reported = if (reads.incrementAndGet() == 1) D1202C_UUID else D1202_UUID
            return RfcommServiceDiscovery.Discovered(listOf(reported))
        }
    }

    private class D1202ScriptedConnector : AndroidRfcommConnector {
        val targets = CopyOnWriteArrayList<ModularRfcommTarget>()
        val writes = CopyOnWriteArrayList<ByteArray>()
        val trace = CopyOnWriteArrayList<String>()

        @Volatile
        private var gateArmed = false

        private val secondOpenEntered = CompletableDeferred<Unit>()
        private val secondOpenRelease = CompletableDeferred<Unit>()

        @Volatile
        private var activeLink: AndroidRfcommLink? = null

        @Volatile
        private var activeStateBody: ByteArray = ByteArray(0)

        override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService {
            val attempt = targets.size + 1
            targets += target
            trace += "open#$attempt"
            if (attempt == 2 && gateArmed) {
                trace += "gate#$attempt"
                secondOpenEntered.complete(Unit)
                secondOpenRelease.await()
                trace += "released#$attempt"
            }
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
            writes += data
            val link = activeLink ?: return
            when {
                data.hasCommand(0x01, 0x01) -> link.pushChunk(inboundFrame(byteArrayOf(1, 1), activeStateBody))

                data.hasCommand(0x0B, 0x01) -> {
                    link.pushChunk(D1202_PEERS_PAGE_1)
                    link.pushChunk(D1202_PEERS_PAGE_2)
                }
            }
        }

        override fun closeSocket() {
            trace += "closeSocket"
        }

        fun disconnectActive() {
            trace += "readEnded"
            activeLink?.readEnded(AndroidRfcommException.EndOfStream())
        }

        fun armRecoveryGate() {
            gateArmed = true
        }

        suspend fun awaitSecondOpen() = withTimeout(30_000) { secondOpenEntered.await() }

        fun releaseSecondOpen() {
            secondOpenRelease.complete(Unit)
        }
    }

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:29"
        val D1202_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
        val D1202C_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e71202c")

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
