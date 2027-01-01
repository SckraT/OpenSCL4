package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommConnector
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommException
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommLink
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularIoStage
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommService
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommTarget
import io.github.sckrat.openscl4.lib.bindings.ModularServiceException
import io.github.sckrat.openscl4.lib.bindings.ModularSessionFailure
import io.github.sckrat.openscl4.lib.bindings.ModularSessionService
import io.github.sckrat.openscl4.lib.bindings.ModularTransportFailure
import java.util.UUID
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The RFCOMM connector is a test double. Both opens use the generated UniFFI bridge and the Rust session. */
class ModularTargetReplacementTest {
    @Test
    fun replacingACancelledOpenPreservesAccessDeniedAndRejectsTheOldToken() = runBlocking {
        val firstEntered = CompletableDeferred<Unit>()
        val firstClosed = CompletableDeferred<Unit>()
        val firstExited = CompletableDeferred<Unit>()
        val opens = AtomicInteger()
        val writes = AtomicInteger()
        val owner = ModularDeviceService(
            dispatcher = Dispatchers.IO,
            createSession = { UniFfiModularSessionBridge(ModularSessionService()) },
            createConnector = {
                object : AndroidRfcommConnector {
                    override suspend fun open(
                        target: ModularRfcommTarget,
                        link: AndroidRfcommLink,
                    ): ModularRfcommService {
                        val attempt = opens.incrementAndGet()
                        if (attempt == 1 && target.macAddress == address(1)) {
                            firstEntered.complete(Unit)
                            try {
                                withTimeout(12_000) { firstClosed.await() }
                            } finally {
                                firstExited.complete(Unit)
                            }
                            throw AndroidRfcommException.Closed()
                        }
                        if (attempt == 2 && target.macAddress == address(2) && firstExited.isCompleted) {
                            throw AndroidRfcommException.PermissionDenied()
                        }
                        throw AndroidRfcommException.Closed()
                    }

                    override suspend fun write(data: ByteArray) {
                        writes.incrementAndGet()
                    }

                    override fun closeSocket() {
                        firstClosed.complete(Unit)
                    }
                }
            },
        )

        val denied = ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.ACCESS_DENIED)
        try {
            withTimeout(30_000) {
                owner.openSession(target(1))
                firstEntered.await()
                val oldToken = requireNotNull(owner.activeSessionToken)
                owner.closeSession()
                firstExited.await()
                assertTrue("cancelling the first open must close its socket", firstClosed.isCompleted)
                assertTrue(owner.sessionView.value.connection is ModularConnection.Closed)

                owner.openSession(target(2))
                val failed = owner.sessionView.first { it.connection is ModularConnection.Failed }
                assertEquals(denied, (failed.connection as ModularConnection.Failed).failure)
                assertNotEquals(oldToken, requireNotNull(owner.activeSessionToken))
                val stale = runCatching { owner.setLdac(true, oldToken) }.exceptionOrNull()
                assertTrue(stale is ModularSessionReplacedException)
                assertEquals(2, opens.get())
                assertEquals(0, writes.get())
                assertEquals(2L, owner.subscriptionCount)
            }
            // Closing a failed session releases its subscription while retaining the transport cause.
            val closing = runCatching { owner.closeSession() }.exceptionOrNull()
            assertTrue(closing is ModularServiceException.CloseFailed)
            assertEquals(denied, (closing as ModularServiceException.CloseFailed).failure)
            assertEquals(denied, (owner.sessionView.value.connection as ModularConnection.Failed).failure)
            assertFalse(owner.isOpen)
            assertNull(owner.activeSessionToken)
        } finally {
            if (owner.isOpen) owner.closeSession()
        }
    }

    private fun target(slot: Int) = ModularSessionTarget.Rfcomm(
        address(slot),
        UUID.fromString("00001101-0000-1000-8000-00805f9b34fb"),
    )

    private fun address(slot: Int) = listOf(2, 0, 0, 0, 0, slot).joinToString(":") { it.toString(16).padStart(2, '0') }
}
