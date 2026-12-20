package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscoverySource
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnector
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommException
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommLink
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularRfcommService
import com.oppzippy.openscq30.lib.bindings.ModularRfcommTarget
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularSessionService
import com.oppzippy.openscq30.lib.bindings.ModularSnapshot
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.lib.wrapper.Setting
import java.io.File
import java.util.Base64
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Link loss reported as end of stream on the scripted connector, and recovery of the modular session,
 * on the device.
 *
 * Substitutions: the Android RFCOMM connector, the service discovery source that stands in for
 * `AndroidRfcommServiceDiscovery`, the saved-device list, the closed-mode and autoconnect flags. The
 * session is created without the production profile store, and the second revision below points that store
 * at a damaged temporary file through a direct `setProfileStore` call on the generated session service.
 * The application does call `setProfileStore` with its own store path; what it never does is hand a
 * damaged temporary file to a session it just generated.
 * Everything else is real: the generated `ModularSessionService.openReal` binding, the Rust session, the
 * listener callback, [ModularDeviceService], [ModularTargetResolver] and the [AutoConnectCoordinator]
 * recovery. No view state is injected into a surface.
 *
 * What the connector serves, and where each frame comes from. The provenance is recorded in
 * `core/data/README.md`, sections "D1202 and D1202C pilot states" and "D1202 and D1202C dual-connections
 * peers":
 *
 * - [D1202C_STATE_FRAME] and [D1202_STATE_FRAME] are anonymized hardware captures. The first is built from
 *   the R60i NC state capture of upstream OpenSCQ30 issue #311, the second from the P31i state capture of
 *   issue #237. Both replace the captured serial with a synthetic one and recalculate the frame checksum;
 *   they are byte-identical to `core/data/d1202c-pilot-state.bin` and `core/data/d1202-pilot-state.bin`.
 * - [D1202_PEERS_PAGE_1] and [D1202_PEERS_PAGE_2] are reconstructions, not captures: no physical peer-list
 *   capture exists, so the pages are built from the legacy `DualConnectionsDevicePacket` container with
 *   synthetic identifiers. They are byte-identical to `core/data/d1202-peers-page-1.bin` and
 *   `core/data/d1202-peers-page-2.bin`.
 * - The second published revision of the lost session is local: a damaged profile store makes the read-out
 *   fail with a typed cause, so the newest snapshot differs from the first one without a device frame.
 *   Only the first revision is confirmed by the device; the recovery has to carry the newest one.
 * - The end of stream is simulated: the connector reports `AndroidRfcommException.EndOfStream` on the live
 *   link, which is not a recorded device event.
 */
class ModularLinkLossRecoveryTest {
    @Test(timeout = 180_000)
    fun aLostLinkRecoversThroughTheGeneratedBridgeAndRefusesTheReplacedSession() = runBlocking {
        val connector = D1202ScriptedConnector()
        val discovery = RecordingDiscovery()
        // A damaged profile store makes the local read-out fail with a typed cause, which changes the
        // published snapshot without a device frame.
        val damagedStore = File.createTempFile("openscl4-link-loss-store", ".json")
        damagedStore.writeText("{")
        val sessionServices = CopyOnWriteArrayList<ModularSessionService>()
        val service = ModularDeviceService(
            dispatcher = Dispatchers.IO,
            createSession = {
                val session = ModularSessionService()
                sessionServices += session
                UniFfiModularSessionBridge(session)
            },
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
        // Every revision the service publishes is recorded, so the snapshot the loss has to carry is the
        // last one the session published. The second revision of the lost session is published below
        // through a local read-out change, which needs no device frame.
        val published = PublishedRevisions()
        val recorder = scope.launch(Dispatchers.Unconfined) {
            service.publishedSession.collect { published.recordPublished(it) }
        }
        try {
            coordinator.requestSavedDeviceOpen(ADDRESS)
            val first = withTimeout(30_000) {
                service.publishedSession.first { it.view.connection is ModularConnection.Ready }
            }
            val oldToken = requireNotNull(first.token)
            val firstSnapshot = (first.view.connection as ModularConnection.Ready).snapshot
            assertEquals("the device reports the D1202C service first", "D1202C", firstSnapshot.model)
            assertEquals("the first session used one socket: " + connector.trace, 1, connector.targets.size)

            // The loss has to hit an active session. While an attempt is still opening, the coordinator
            // ignores session revisions, so a loss would travel the failed-attempt branch instead of the
            // recovery of an active session. The coordinator's own Ready is therefore awaited first.
            val activeBeforeLoss = withTimeout(30_000) {
                coordinator.pilotState.first { it.view.connection is ModularPilotConnection.Ready }
            }
            assertEquals(
                "the coordinator activated the session that was opened first",
                oldToken,
                activeBeforeLoss.sessionToken,
            )
            val activeSnapshot = (activeBeforeLoss.view.connection as ModularPilotConnection.Ready).snapshot
            assertEquals(
                "the coordinator shows the service the device reported first",
                "D1202C",
                activeSnapshot.model,
            )

            // The lost session publishes a second revision before the loss. The revision is local: a damaged
            // profile store makes the read-out fail with a typed cause, so the newest snapshot differs from
            // the first one without any device frame. A recovery that kept the first one would show here.
            val firstPublished = requireNotNull(published.firstFor(oldToken)) {
                "the first session published a Ready snapshot before the loss"
            }
            assertEquals(
                "the recorder saw the revision the test read first",
                firstSnapshot.withCanonicalActions(),
                firstPublished.withCanonicalActions(),
            )
            assertEquals("only the lost session was opened before the loss", 1, sessionServices.size)
            sessionServices.first().setProfileStore(damagedStore.path)
            val newestBeforeLoss = try {
                withTimeout(30_000) {
                    service.publishedSession.first { revision ->
                        revision.token == oldToken &&
                            revision.view.connection is ModularConnection.Ready &&
                            (revision.view.connection as ModularConnection.Ready).snapshot.withCanonicalActions() !=
                            firstPublished.withCanonicalActions()
                    }
                }
            } catch (timeout: TimeoutCancellationException) {
                throw AssertionError(
                    "the local read-out revision was not published: " + published.log(),
                    timeout,
                )
            }
            assertTrue(
                "the newer revision carries the typed profile-store failure",
                (newestBeforeLoss.view.connection as ModularConnection.Ready).snapshot.profileStoreFailure != null,
            )

            // The loss has to hit the session the coordinator activated, and no recovery attempt may have
            // started before it. Otherwise the recovery below would not be the answer to the injected end of
            // stream, but the leftover of an earlier failure.
            assertTrue(
                "the coordinator still shows the active session when the loss is injected: " +
                    coordinator.sessionView.value.connection,
                coordinator.sessionView.value.connection is ModularConnection.Ready,
            )
            assertEquals("no socket was opened before the loss", 1, connector.targets.size)

            connector.armRecoveryGate()

            // The platform link reports end of stream to the live Rust session; nothing is injected into a view.
            connector.disconnectActive()

            val reconnecting = withTimeout(30_000) {
                coordinator.sessionView.first { it.connection is ModularConnection.Reconnecting }
            }
            val recovering = reconnecting.connection as ModularConnection.Reconnecting
            assertEquals(
                "the recovery started from the injected end of stream, not from another cause",
                ModularSessionFailure.Transport(
                    stage = ModularIoStage.RECEIVE,
                    failure = ModularTransportFailure.DISCONNECTED,
                ),
                recovering.failure,
            )
            val lastReadyBeforeLoss = requireNotNull(published.lastFor(oldToken)) {
                "the lost session published at least one Ready snapshot before the loss"
            }
            val readySnapshots = published.snapshotsFor(oldToken)
            assertTrue(
                "the lost session published more than one Ready revision: " + readySnapshots.size,
                readySnapshots.size >= 2,
            )
            assertNotEquals(
                "the last published revision is not the first one, so an earlier one would show",
                readySnapshots.first().withCanonicalActions(),
                lastReadyBeforeLoss.withCanonicalActions(),
            )
            assertEquals(
                "the recovery keeps the whole last confirmed snapshot, not only its model",
                lastReadyBeforeLoss.withCanonicalActions(),
                recovering.lastConfirmed.withCanonicalActions(),
            )

            // The recovery attempt released the replaced session and opened the next socket. The gate holds that
            // open, so the recovery phase below is observed deterministically instead of racing the attempt.
            connector.awaitSecondOpen()
            val readEndedAt = connector.trace.indexOf("readEnded")
            val closedAt = connector.trace.indexOf("closeSocket")
            val secondOpenAt = connector.trace.indexOf("open#2")
            assertTrue(
                "the socket of the lost session was closed after the injected end of stream and before the " +
                    "next one opened: " + connector.trace,
                readEndedAt in 0 until closedAt && closedAt in 0 until secondOpenAt,
            )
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
            assertStaleCommandsAreRefused(service, connector, oldToken, "during the recovery")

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

            assertStaleCommandsAreRefused(service, connector, oldToken, "after the recovery")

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
            recorder.cancel()
            damagedStore.delete()
            connector.releaseSecondOpen()
            runCatching { withTimeout(30_000) { coordinator.disconnectSession() } }
            scope.cancel()
            runCatching { service.closeSession() }
        }
    }

    /**
     * Asserts that a write and a cycle decided for [staleToken] are refused before a frame reaches the
     * device. [phase] names the state the refusal is checked in, so a failure says which one broke.
     */
    private suspend fun assertStaleCommandsAreRefused(
        service: ModularDeviceService,
        connector: D1202ScriptedConnector,
        staleToken: ModularSessionToken,
        phase: String,
    ) {
        val writesBeforeWrite = connector.writes.size
        val write = runCatching { service.setLdac(true, staleToken) }.exceptionOrNull()
        assertTrue(
            "a write decided for the lost session is refused $phase: $write",
            write is ModularSessionReplacedException,
        )
        assertEquals(
            "no frame of the refused write reaches the device $phase",
            writesBeforeWrite,
            connector.writes.size,
        )
        val writesBeforeCycle = connector.writes.size
        val cycle = runCatching { service.cycleSoundMode(staleToken) }.exceptionOrNull()
        assertTrue(
            "a cycle decided for the lost session is refused $phase: $cycle",
            cycle is ModularSessionReplacedException,
        )
        assertEquals(
            "no frame of the refused cycle reaches the device $phase",
            writesBeforeCycle,
            connector.writes.size,
        )
    }

    /**
     * Returns the snapshot with every stateless [Setting.Action] payload replaced by one canonical instance.
     *
     * [Setting.Action] carries no state and does not implement equals, so two snapshots that confirm the same
     * catalog would differ by identity alone. Every other type of the snapshot is a data class, an enum or an
     * object, so the rest of the comparison stays structural and loses no confirmed field.
     */
    private fun ModularSnapshot.withCanonicalActions(): ModularSnapshot = copy(
        catalog = catalog.map { entry ->
            if (entry.setting is Setting.Action) entry.copy(setting = CANONICAL_ACTION) else entry
        },
    )

    /** Revisions of the sessions the service publishes, in publication order. */
    private class PublishedRevisions {
        private val snapshots = CopyOnWriteArrayList<Pair<ModularSessionToken, ModularSnapshot>>()
        private val entries = CopyOnWriteArrayList<String>()

        fun recordPublished(published: ModularPublishedSession) {
            val token = published.token ?: return
            val connection = published.view.connection
            val snapshot = when (connection) {
                is ModularConnection.Ready -> connection.snapshot
                is ModularConnection.Reconnecting -> connection.lastConfirmed
                is ModularConnection.Failed -> connection.lastConfirmed
                else -> null
            }
            entries += "token=" + token + " rev=" + published.view.revision +
                " conn=" + connection::class.simpleName +
                " peersNull=" + (snapshot?.peers == null) +
                " peers=" + snapshot?.peers?.size +
                " catalog=" + snapshot?.catalog?.size
            if (connection is ModularConnection.Ready) {
                snapshots += token to connection.snapshot
            }
        }

        fun log(): String = entries.joinToString(" || ")

        /** Every Ready snapshot the session of [token] published, in publication order. */
        fun snapshotsFor(token: ModularSessionToken): List<ModularSnapshot> =
            snapshots.filter { it.first == token }.map { it.second }

        /** The first Ready snapshot the session of [token] published, or null when it published none. */
        fun firstFor(token: ModularSessionToken): ModularSnapshot? = snapshotsFor(token).firstOrNull()

        /** The last Ready snapshot the session of [token] published, or null when it published none. */
        fun lastFor(token: ModularSessionToken): ModularSnapshot? = snapshotsFor(token).lastOrNull()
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

        /** The one instance every stateless action payload is compared through. */
        val CANONICAL_ACTION = Setting.Action()

        /**
         * Anonymized R60i NC state capture of upstream OpenSCQ30 issue #311 with a synthetic serial and a
         * recalculated checksum; byte-identical to `core/data/d1202c-pilot-state.bin`.
         */
        val D1202C_STATE_FRAME: ByteArray = decodeFrame(
            "Cf8AAAEBAaIAAQEJCQAAMDQuODkwNC44OTEyMDJURVNUMDAwMDAwMDAwNC44OQn+/oOMiIB5e4iXeHj//////////////wD///////////8A////////////AAAAAAAA////////////AP///////////wAAAArx8GZm9PRCQzMAQQEAAQAAADIBAQABAQMAXwAAAAEAAAAAAAAA//////9t",
        )

        /**
         * Anonymized P31i state capture of upstream OpenSCQ30 issue #237 with the same synthetic serial and a
         * recalculated checksum; byte-identical to `core/data/d1202-pilot-state.bin`.
         */
        val D1202_STATE_FRAME: ByteArray = decodeFrame(
            "Cf8AAAEBAaIAAQEJCQAAMDEuODMwMS44MzEyMDJURVNUMDAwMDAwMDAwMS44MwMAAHh4eHh4eHh4eHj///////////////////////////////////////////8AAAD///////////////////////////8AAAr//2Nm//9ERDMAUAAAAAAAADIBAQABAQIAWgAAAAAAAAAAAAAA//////8Y",
        )

        /**
         * Reconstruction of the first peers page from the legacy `DualConnectionsDevicePacket` container with
         * synthetic identifiers; byte-identical to `core/data/d1202-peers-page-1.bin`.
         */
        val D1202_PEERS_PAGE_1: ByteArray =
            decodeFrame("Cf8AAAELATQAAgEoAQIRIjNEVVN5bnRoZXRpYyBQZWVyIE9uZQAAAAAAAAAAAAAAAAAAHw==")

        /**
         * Second page of the same reconstruction; byte-identical to `core/data/d1202-peers-page-2.bin`.
         */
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
