package io.github.sckrat.openscl4.features.soundcoredevice

import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.BluetoothSocket
import android.content.Context
import android.content.pm.ApplicationInfo
import android.os.Build
import io.github.sckrat.openscl4.features.modular.ModularDeviceService
import io.github.sckrat.openscl4.features.modular.ModularSessionTarget
import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkMonitorCore
import io.github.sckrat.openscl4.features.phonelink.phoneLinkBlocksControl
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommConnector
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommException
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommLink
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularIoStage
import io.github.sckrat.openscl4.lib.bindings.ModularLiveEqualizerOutcome
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommService
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommTarget
import io.github.sckrat.openscl4.lib.bindings.ModularSessionFailure
import io.github.sckrat.openscl4.lib.bindings.ModularSessionListener
import io.github.sckrat.openscl4.lib.bindings.ModularSessionService
import io.github.sckrat.openscl4.lib.bindings.ModularSessionView
import io.github.sckrat.openscl4.lib.bindings.ModularTransportFailure
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.lib.wrapper.Value
import io.mockk.Runs
import io.mockk.clearAllMocks
import io.mockk.every
import io.mockk.junit4.MockKRule
import io.mockk.just
import io.mockk.mockk
import io.mockk.verify
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.util.Base64
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

private const val TEST_ADDRESS = "02:00:00:00:00:01"
private const val TEST_SERVICE_UUID = "0cf12d31-fac3-4553-bd80-d6832e703954"

/** The measured A3954 `01 01` state frame from `core/data/a3954-state.bin`. */
private const val A3954_STATE_BASE64 =
    "Cf8AAAEBAa8AAQFgYgAAMDQuMjkwNC4yOTAwMDAwMDAwMDAwMDAwMDAwMS41OAkAAAAAAAD+/oqA" +
        "eHh4eHh4eHj/////////////AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA" +
        "AAAAAAAAAApmZjIz//9ERDMACwAB/wH/AAABAGIBMQEBAQEBAgBaAAAAAAAAADEAAAEAAP8AABERgQ=="

private val a3954StateFrame: ByteArray by lazy { Base64.getDecoder().decode(A3954_STATE_BASE64) }

private fun inboundFrame(command: ByteArray, body: ByteArray = ByteArray(0)): ByteArray {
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

private fun a3954IdentityFrame(): ByteArray =
    inboundFrame(byteArrayOf(0x01, 0x05), "04.2904.29A3954DEMO0000000".toByteArray(Charsets.US_ASCII))

private fun ByteArray.hasCommand(group: Int, opcode: Int): Boolean =
    size >= 7 && this[5] == group.toByte() && this[6] == opcode.toByte()

private fun target(address: String = TEST_ADDRESS, service: String = TEST_SERVICE_UUID) =
    ModularRfcommTarget(address, UUID.fromString(service), false)

private fun awaitCondition(description: String, timeoutMillis: Long = 15_000, condition: () -> Boolean) {
    val deadline = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(timeoutMillis)
    while (!condition()) {
        if (System.nanoTime() >= deadline) {
            fail(description)
        }
        Thread.sleep(10)
    }
}

/** A blocking socket input stream the test feeds the way a BluetoothSocket would deliver reads. */
internal class RfcommTestInputStream : InputStream() {
    private sealed interface Item {
        class Data(val bytes: ByteArray) : Item
        class Failure(val error: Throwable) : Item
        data object EndOfStream : Item
    }

    private val queue = LinkedBlockingQueue<Item>()
    private var pending: ByteArray? = null
    private var offset = 0

    fun feed(bytes: ByteArray) {
        queue.put(Item.Data(bytes.copyOf()))
    }

    fun end() {
        queue.put(Item.EndOfStream)
    }

    fun fail(error: Throwable) {
        queue.put(Item.Failure(error))
    }

    override fun read(): Int {
        val one = ByteArray(1)
        val count = read(one, 0, 1)
        return if (count < 0) -1 else one[0].toInt() and 0xff
    }

    override fun read(b: ByteArray, off: Int, len: Int): Int {
        if (len == 0) {
            return 0
        }
        var data = pending
        if (data == null) {
            when (val item = queue.take()) {
                is Item.EndOfStream -> return -1

                is Item.Failure -> throw item.error

                is Item.Data -> {
                    data = item.bytes
                    pending = data
                    offset = 0
                }
            }
        }
        val source = data
        val count = minOf(len, source.size - offset)
        System.arraycopy(source, offset, b, off, count)
        offset += count
        if (offset >= source.size) {
            pending = null
        }
        return count
    }

    override fun close() {
        queue.put(Item.Failure(IOException("socket closed")))
    }
}

private class RecordingSink : ModularRfcommLinkSink {
    val chunks = CopyOnWriteArrayList<ByteArray>()
    val threads = CopyOnWriteArrayList<Thread>()
    val errors = CopyOnWriteArrayList<AndroidRfcommException>()
    private val ended = CountDownLatch(1)

    override fun pushChunk(chunk: ByteArray): Boolean {
        chunks += chunk
        threads += Thread.currentThread()
        return true
    }

    override fun readEnded(error: AndroidRfcommException) {
        errors += error
        ended.countDown()
    }

    fun awaitEnd(timeoutMillis: Long = 10_000): Boolean = ended.await(timeoutMillis, TimeUnit.MILLISECONDS)
}

private class BluetoothMocks {
    val context: Context = mockk()
    val manager: BluetoothManager = mockk()
    val adapter: BluetoothAdapter = mockk()
    val device: BluetoothDevice = mockk()

    init {
        every { context.getSystemService(BluetoothManager::class.java) } returns manager
        every { manager.adapter } returns adapter
        every { adapter.isEnabled } returns true
        every { adapter.bondedDevices } returns setOf(device)
        every { device.address } returns TEST_ADDRESS
    }
}

/** Generated-binding connector used to prove the UniFFI surface itself reaches a real target. */
private class ScriptedBindingsConnector : AndroidRfcommConnector {
    val targets = CopyOnWriteArrayList<ModularRfcommTarget>()

    @Volatile
    var link: AndroidRfcommLink? = null

    @Volatile
    var closeCalls = 0

    override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService {
        targets += target
        this.link = link
        return ModularRfcommService(target.macAddress, target.serviceUuid)
    }

    override suspend fun write(data: ByteArray) {
        val link = link ?: return
        when {
            data.hasCommand(0x01, 0x05) -> link.pushChunk(a3954IdentityFrame())
            data.hasCommand(0x01, 0x01) -> link.pushChunk(a3954StateFrame)
        }
    }

    override fun closeSocket() {
        closeCalls++
    }
}

class ModularRfcommTransportTest {
    @get:Rule
    val mockkRule = MockKRule(this)

    @get:Rule
    val temporaryFolder = TemporaryFolder()

    @After
    fun tearDown() {
        clearAllMocks()
    }

    private fun connector(
        mocks: BluetoothMocks = BluetoothMocks(),
        scope: CoroutineScope,
        ioDispatcher: kotlinx.coroutines.CoroutineDispatcher = Dispatchers.IO,
        connectTimeoutMs: Long = AndroidRfcommConnectorImpl.CONNECT_TIMEOUT_MS,
        sdkInt: Int = 0,
        hasPermission: (String) -> Boolean = { true },
        createSocket: (BluetoothDevice, UUID) -> BluetoothSocket,
    ): AndroidRfcommConnectorImpl = AndroidRfcommConnectorImpl(
        context = mocks.context,
        coroutineScope = scope,
        ioDispatcher = ioDispatcher,
        connectTimeoutMs = connectTimeoutMs,
        sdkInt = sdkInt,
        hasPermission = hasPermission,
        createSocket = createSocket,
    )

    private fun testScope() = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    private fun mockSocket(
        input: RfcommTestInputStream,
        output: OutputStream,
        address: String = TEST_ADDRESS,
    ): BluetoothSocket {
        val remote = mockk<BluetoothDevice>()
        every { remote.address } returns address
        val socket = mockk<BluetoothSocket>()
        every { socket.connect() } just Runs
        every { socket.inputStream } returns input
        every { socket.outputStream } returns output
        every { socket.remoteDevice } returns remote
        every { socket.close() } answers { input.close() }
        return socket
    }

    private fun fakeA3954OutputStream(input: RfcommTestInputStream): OutputStream = object : OutputStream() {
        override fun write(b: Int) {
            write(byteArrayOf(b.toByte()))
        }

        override fun write(b: ByteArray) {
            when {
                b.hasCommand(0x01, 0x05) -> input.feed(a3954IdentityFrame())
                b.hasCommand(0x01, 0x01) -> input.feed(a3954StateFrame)
            }
        }
    }

    @Test(timeout = 60_000)
    fun theSelectedTargetAddressFindsTheBondedDeviceIgnoringCase() = runBlocking {
        val mocks = BluetoothMocks()
        val scope = testScope()
        val input = RfcommTestInputStream()
        val socket = mockSocket(input, fakeA3954OutputStream(input))
        var openedAddress: String? = null
        val connector = connector(mocks, scope) { device, _ ->
            openedAddress = device.address
            socket
        }
        try {
            // The coordinator's target carries the canonical lower-case address; Android reports the
            // bonded device in upper case.
            connector.connect(
                ModularRfcommTarget(TEST_ADDRESS.lowercase(), UUID.fromString(TEST_SERVICE_UUID), false),
                RecordingSink(),
            )
            assertEquals("the lower-case target selects the bonded device", TEST_ADDRESS, openedAddress)
        } finally {
            connector.closeSocket()
            scope.cancel()
        }
    }

    @Test(timeout = 60_000)
    fun theAndroidConnectorOpensTheSelectedTargetUuidAndFeedsChunksFromAnIoThread() = runBlocking {
        val mocks = BluetoothMocks()
        val scope = testScope()
        val input = RfcommTestInputStream()
        val output = fakeA3954OutputStream(input)
        val socket = mockSocket(input, output)
        var openedUuid: UUID? = null
        var openedAddress: String? = null
        val connector = connector(mocks, scope) { device, uuid ->
            openedUuid = uuid
            openedAddress = device.address
            socket
        }
        val sink = RecordingSink()
        try {
            val opened = connector.connect(target(), sink)
            assertEquals(TEST_ADDRESS, opened.macAddress)
            assertEquals(UUID.fromString(TEST_SERVICE_UUID), opened.serviceUuid)
            assertEquals(UUID.fromString(TEST_SERVICE_UUID), openedUuid)
            assertEquals(TEST_ADDRESS, openedAddress)

            input.feed(byteArrayOf(1, 2, 3))
            input.feed(byteArrayOf(4))
            input.end()
            assertTrue("the read loop reports EOF", sink.awaitEnd())
            assertEquals(2, sink.chunks.size)
            assertArrayEquals(byteArrayOf(1, 2, 3), sink.chunks[0])
            assertArrayEquals(byteArrayOf(4), sink.chunks[1])
            assertTrue(sink.errors.single() is AndroidRfcommException.EndOfStream)
            assertTrue(
                "the read loop runs on an I/O thread, not on the caller's thread",
                sink.threads.all { it != Thread.currentThread() },
            )
        } finally {
            connector.closeSocket()
            scope.cancel()
        }
    }

    @Test(timeout = 60_000)
    fun writesRunOnAnIoThreadWhileTheReadLoopIsWaiting() = runBlocking {
        val scope = testScope()
        val input = RfcommTestInputStream()
        val written = CopyOnWriteArrayList<ByteArray>()
        val writtenOn = AtomicReference<Thread>()
        val output = object : OutputStream() {
            override fun write(b: Int) {
                write(byteArrayOf(b.toByte()))
            }

            override fun write(b: ByteArray) {
                written += b.copyOf()
                writtenOn.set(Thread.currentThread())
            }
        }
        val socket = mockSocket(input, output)
        val connector = connector(scope = scope) { _, _ -> socket }
        val sink = RecordingSink()
        try {
            connector.connect(target(), sink)
            connector.write(byteArrayOf(9, 8, 7))
            assertEquals(1, written.size)
            assertArrayEquals(byteArrayOf(9, 8, 7), written.single())
            assertNotEquals(Thread.currentThread(), writtenOn.get())
            // The write completed while the read loop is still parked in read().
            input.feed(byteArrayOf(5))
            awaitCondition("the read loop still delivers chunks after the write") { sink.chunks.size == 1 }
            assertArrayEquals(byteArrayOf(5), sink.chunks.single())
        } finally {
            connector.closeSocket()
            scope.cancel()
        }
    }

    @Test(timeout = 60_000)
    fun permissionDenialAndUnavailableBluetoothAreTypedBeforeOpeningASocket() = runBlocking {
        val scope = testScope()
        val mocks = BluetoothMocks()
        var socketCalls = 0
        val denied = connector(
            mocks,
            scope,
            sdkInt = Build.VERSION_CODES.S,
            hasPermission = { false },
        ) { _, _ ->
            socketCalls++
            mockk()
        }
        try {
            denied.connect(target(), RecordingSink())
            fail("missing BLUETOOTH_CONNECT must be refused")
        } catch (_: AndroidRfcommException.PermissionDenied) {
            // expected
        }
        assertEquals(0, socketCalls)

        val fineLocationDenied = connector(
            mocks,
            scope,
            sdkInt = Build.VERSION_CODES.R,
            hasPermission = { permission ->
                permission == android.Manifest.permission.BLUETOOTH_CONNECT
            },
        ) { _, _ ->
            socketCalls++
            mockk()
        }
        try {
            fineLocationDenied.connect(target(), RecordingSink())
            fail("missing ACCESS_FINE_LOCATION on API 30 must be refused")
        } catch (_: AndroidRfcommException.PermissionDenied) {
            // expected
        }
        assertEquals(0, socketCalls)

        every { mocks.adapter.isEnabled } returns false
        try {
            connector(mocks, scope) { _, _ -> mockk() }.connect(target(), RecordingSink())
            fail("a disabled adapter is unavailable")
        } catch (_: AndroidRfcommException.AdapterUnavailable) {
            // expected
        }
        every { mocks.adapter.isEnabled } returns true
        every { mocks.adapter.bondedDevices } returns emptySet()
        try {
            connector(mocks, scope) { _, _ -> mockk() }.connect(target(), RecordingSink())
            fail("a missing paired device is typed")
        } catch (_: AndroidRfcommException.DeviceNotFound) {
            // expected
        }
        every { mocks.adapter.bondedDevices } returns setOf(mocks.device)
        scope.cancel()
    }

    @Test(timeout = 60_000)
    fun socketCreationAndConnectFailuresMapToTypedErrors() = runBlocking {
        val scope = testScope()
        val mocks = BluetoothMocks()
        try {
            connector(mocks, scope) { _, _ -> throw SecurityException("denied") }
                .let { instance ->
                    try {
                        instance.connect(target(), RecordingSink())
                        fail("a security failure creating the socket is a permission denial")
                    } catch (_: AndroidRfcommException.PermissionDenied) {
                        // expected
                    }
                }
            connector(mocks, scope) { _, _ -> throw IOException("no service") }
                .let { instance ->
                    try {
                        instance.connect(target(), RecordingSink())
                        fail("an I/O failure creating the socket is a service failure")
                    } catch (_: AndroidRfcommException.ServiceUnavailable) {
                        // expected
                    }
                }
            val failingConnect = mockk<BluetoothSocket>()
            every { failingConnect.connect() } answers { throw IOException("connect failed") }
            every { failingConnect.close() } just Runs
            try {
                connector(mocks, scope) { _, _ -> failingConnect }.connect(target(), RecordingSink())
                fail("a failed connect is typed")
            } catch (_: AndroidRfcommException.Io) {
                // expected
            }
            verify { failingConnect.close() }

            val revokedConnect = mockk<BluetoothSocket>()
            every { revokedConnect.connect() } answers { throw SecurityException("revoked") }
            every { revokedConnect.close() } just Runs
            try {
                connector(mocks, scope) { _, _ -> revokedConnect }.connect(target(), RecordingSink())
                fail("a revoked permission during connect is typed")
            } catch (_: AndroidRfcommException.PermissionDenied) {
                // expected
            }
        } finally {
            scope.cancel()
        }
    }

    @Test(timeout = 60_000)
    fun readAndWriteFailuresReportTypedErrors() = runBlocking {
        val scope = testScope()
        val input = RfcommTestInputStream()
        val output = object : OutputStream() {
            override fun write(b: Int) {
                write(byteArrayOf(b.toByte()))
            }

            override fun write(b: ByteArray): Unit = throw IOException("write failed")
        }
        val inputClose = CountDownLatch(1)
        val remote = mockk<BluetoothDevice>()
        every { remote.address } returns TEST_ADDRESS
        val socket = mockk<BluetoothSocket>()
        every { socket.connect() } just Runs
        every { socket.inputStream } returns input
        every { socket.outputStream } returns output
        every { socket.remoteDevice } returns remote
        every { socket.close() } answers {
            inputClose.countDown()
            input.close()
        }
        val connector = connector(scope = scope) { _, _ -> socket }
        try {
            val sink = RecordingSink()
            connector.connect(target(), sink)
            input.fail(IOException("read failed"))
            assertTrue("the failed read ends the loop", sink.awaitEnd())
            assertTrue(sink.errors.single() is AndroidRfcommException.Io)
            try {
                connector.write(byteArrayOf(1))
                fail("a write error is surfaced")
            } catch (_: AndroidRfcommException.Io) {
                // expected
            }
            inputClose.await(5, TimeUnit.SECONDS)
        } finally {
            connector.closeSocket()
            scope.cancel()
        }

        val revokedInput = RfcommTestInputStream()
        val revokedSocket = mockSocket(revokedInput, OutputStream.nullOutputStream())
        val revokedConnector = connector(scope = testScope()) { _, _ -> revokedSocket }
        val revokedSink = RecordingSink()
        try {
            revokedConnector.connect(target(), revokedSink)
            revokedInput.fail(SecurityException("permission revoked"))
            assertTrue(revokedSink.awaitEnd())
            assertTrue(revokedSink.errors.single() is AndroidRfcommException.PermissionDenied)
        } finally {
            revokedConnector.closeSocket()
        }
    }

    @Test(timeout = 60_000)
    fun closeCancelsTheReadLoopClosesTheSocketAndIsIdempotent() = runBlocking {
        val scope = testScope()
        val input = RfcommTestInputStream()
        val socket = mockSocket(input, OutputStream.nullOutputStream())
        val closeCalls = AtomicInteger()
        every { socket.close() } answers {
            closeCalls.incrementAndGet()
            input.close()
        }
        val connector = connector(scope = scope) { _, _ -> socket }
        try {
            val sink = RecordingSink()
            connector.connect(target(), sink)
            connector.closeSocket()
            connector.closeSocket()
            assertTrue("close released the socket", closeCalls.get() >= 1)
            assertFalse("closing the link does not report a spurious I/O failure", sink.awaitEnd(300))
            try {
                connector.write(byteArrayOf(1))
                fail("write after close is a typed closed refusal")
            } catch (_: AndroidRfcommException.Closed) {
                // expected
            }
        } finally {
            connector.closeSocket()
            scope.cancel()
        }
    }

    @Test(timeout = 60_000)
    fun aConnectTimeoutClosesTheConnectingSocket() = runBlocking {
        val scope = testScope()
        val entered = CountDownLatch(1)
        val released = CountDownLatch(1)
        val socket = mockk<BluetoothSocket>()
        every { socket.connect() } answers {
            entered.countDown()
            released.await(10, TimeUnit.SECONDS)
            throw IOException("closed after timeout")
        }
        every { socket.close() } answers { released.countDown() }
        val connector = connector(scope = scope, connectTimeoutMs = 100) { _, _ -> socket }
        try {
            try {
                connector.connect(target(), RecordingSink())
                fail("the connect attempt times out")
            } catch (_: AndroidRfcommException.TimedOut) {
                // expected
            }
            assertTrue(entered.await(2, TimeUnit.SECONDS))
            assertTrue("the timed out socket is closed", released.await(2, TimeUnit.SECONDS))
            verify(timeout = 3000) { socket.close() }
        } finally {
            connector.closeSocket()
            scope.cancel()
        }
    }

    @Test(timeout = 60_000)
    fun cancellingConnectClosesTheSocketBeforeItConnects() = runBlocking {
        val scope = testScope()
        val entered = CountDownLatch(1)
        val released = CountDownLatch(1)
        val socket = mockk<BluetoothSocket>()
        every { socket.connect() } answers {
            entered.countDown()
            released.await(10, TimeUnit.SECONDS)
            throw IOException("cancelled")
        }
        every { socket.close() } answers { released.countDown() }
        val connector = connector(scope = scope) { _, _ -> socket }
        val attempt = scope.async { connector.connect(target(), RecordingSink()) }
        try {
            assertTrue(entered.await(2, TimeUnit.SECONDS))
            attempt.cancelAndJoin()
            assertTrue("cancellation closes the connecting socket", released.await(2, TimeUnit.SECONDS))
            assertTrue(attempt.isCancelled)
        } finally {
            connector.closeSocket()
            scope.cancel()
        }
    }

    @Test
    fun anAttemptRevokedWhileWaitingForItsDispatcherNeverConnectsTheSocket() = runTest {
        val mocks = BluetoothMocks()
        val socket = mockSocket(RfcommTestInputStream(), OutputStream.nullOutputStream())
        var socketCreated = false
        var authorized = true
        val connector = AndroidRfcommConnectorImpl(
            context = mocks.context,
            coroutineScope = backgroundScope,
            ioDispatcher = StandardTestDispatcher(testScheduler),
            sdkInt = 0,
            createSocket = { _, _ ->
                socketCreated = true
                socket
            },
            stillAuthorized = { authorized },
        )

        val attempt = async(start = CoroutineStart.UNDISPATCHED) {
            runCatching { connector.connect(target(), RecordingSink()) }
        }
        assertTrue("the socket is already created while its connect is queued", socketCreated)
        authorized = false

        assertTrue(attempt.await().exceptionOrNull() is AndroidRfcommException.Closed)
        connector.closeSocket()
        verify(exactly = 0) { socket.connect() }
        verify(exactly = 1) { socket.close() }
    }

    @Test(timeout = 60_000)
    fun switchingTargetsClosesThePreviousSocketAndIsolatesTheReadLoops() = runBlocking {
        val scope = testScope()
        val firstInput = RfcommTestInputStream()
        val secondInput = RfcommTestInputStream()
        val firstSocket = mockSocket(firstInput, OutputStream.nullOutputStream())
        val secondSocket = mockSocket(secondInput, OutputStream.nullOutputStream())
        val firstClosed = CountDownLatch(1)
        every { firstSocket.close() } answers {
            firstClosed.countDown()
            firstInput.close()
        }
        val sockets = ArrayDeque(listOf(firstSocket, secondSocket))
        val opened = CopyOnWriteArrayList<UUID>()
        val connector = connector(scope = scope) { _, uuid ->
            opened += uuid
            sockets.removeFirst()
        }
        try {
            val firstSink = RecordingSink()
            connector.connect(target(), firstSink)
            val secondTarget = target(service = "0cf12d31-fac3-4553-bd80-d6832e703955")
            val secondSink = RecordingSink()
            connector.connect(secondTarget, secondSink)
            assertTrue("the previous socket is closed on a target switch", firstClosed.await(2, TimeUnit.SECONDS))
            assertEquals(
                listOf(UUID.fromString(TEST_SERVICE_UUID), secondTarget.serviceUuid),
                opened,
            )
            secondInput.feed(byteArrayOf(7))
            awaitCondition("the new read loop delivers its chunk") { secondSink.chunks.size == 1 }
            assertTrue("the old sink receives nothing after the switch", firstSink.chunks.isEmpty())
        } finally {
            connector.closeSocket()
            scope.cancel()
        }
    }

    @Test(timeout = 60_000)
    fun generatedBindingsOpenARealTargetThroughTheConnector() {
        val service = ModularSessionService()
        val connector = ScriptedBindingsConnector()
        val target = target()
        try {
            service.openReal(target, connector)
            awaitCondition("the real target reaches Ready over the generated bindings") {
                service.currentView().connection is ModularConnection.Ready
            }
            val ready = service.currentView().connection as ModularConnection.Ready
            assertEquals("A3954", ready.snapshot.model)
            assertEquals(listOf(target), connector.targets)
            assertNotNull(connector.link)
            service.closeSession()
            assertTrue(service.currentView().connection is ModularConnection.Closed)
            assertEquals(1, connector.closeCalls)
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
        }
    }

    @Test(timeout = 60_000)
    fun generatedBindingsWithTheAndroidConnectorAndAFakeSocketReachReady() {
        val mocks = BluetoothMocks()
        val scope = testScope()
        val input = RfcommTestInputStream()
        val socket = mockSocket(input, fakeA3954OutputStream(input))
        val closed = CountDownLatch(1)
        every { socket.close() } answers {
            closed.countDown()
            input.close()
        }
        val openedUuid = AtomicReference<UUID>()
        val connector = connector(mocks, scope) { device, uuid ->
            assertEquals(TEST_ADDRESS, device.address)
            openedUuid.set(uuid)
            socket
        }
        val service = ModularSessionService()
        try {
            service.openReal(target(), connector)
            awaitCondition("the fake A3954 socket reaches Ready over the real bindings", 20_000) {
                service.currentView().connection is ModularConnection.Ready
            }
            val ready = service.currentView().connection as ModularConnection.Ready
            assertEquals("A3954", ready.snapshot.model)
            assertEquals(UUID.fromString(TEST_SERVICE_UUID), openedUuid.get())
            verify { socket.connect() }
            service.closeSession()
            assertTrue("closing the session closes the socket", closed.await(5, TimeUnit.SECONDS))
            assertTrue(service.currentView().connection is ModularConnection.Closed)
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
            scope.cancel()
        }
    }

    @Test(timeout = 60_000)
    fun queuedLiveEqDoesNotReachTheSocketAfterAudioIsLostAndReturns() = runBlocking {
        val mocks = BluetoothMocks()
        val input = RfcommTestInputStream()
        val replies = fakeA3954OutputStream(input)
        val holdNextFrame = AtomicBoolean(false)
        val atOutputStream = CountDownLatch(1)
        val releaseOutputStream = CountDownLatch(1)
        val socketClosed = CountDownLatch(1)
        val outboundAfterQueueing = AtomicInteger()
        val output = object : OutputStream() {
            override fun write(b: Int) = write(byteArrayOf(b.toByte()))

            override fun write(b: ByteArray) {
                if (holdNextFrame.get()) outboundAfterQueueing.incrementAndGet()
                replies.write(b)
            }
        }
        val socket = mockSocket(input, output)
        every { socket.outputStream } answers {
            if (holdNextFrame.get()) {
                atOutputStream.countDown()
                check(releaseOutputStream.await(5, TimeUnit.SECONDS))
            }
            output
        }
        every { socket.close() } answers {
            socketClosed.countDown()
            input.close()
        }
        every { mocks.device.createRfcommSocketToServiceRecord(UUID.fromString(TEST_SERVICE_UUID)) } returns socket
        val applicationInfo = mockk<ApplicationInfo>().apply { dataDir = temporaryFolder.root.absolutePath }
        every { mocks.context.applicationInfo } returns applicationInfo
        every { mocks.context.applicationContext } returns mocks.context
        val service = ModularDeviceService(mocks.context)
        val phone = PhoneLinkMonitorCore().apply {
            applyScan(BluetoothAccess.Ready, emptySet())
            onAudioProfileConnected(BluetoothProfile.A2DP, TEST_ADDRESS)
        }
        val audioEpoch = phone.snapshot.value.audioLossEpochs[TEST_ADDRESS] ?: 0L
        val target = ModularSessionTarget.Rfcomm(TEST_ADDRESS, UUID.fromString(TEST_SERVICE_UUID))
        try {
            val opened = service.openSessionIfAllowed(target) {
                val signals = phone.snapshot.value
                (signals.audioLossEpochs[TEST_ADDRESS] ?: 0L) == audioEpoch &&
                    !phoneLinkBlocksControl(signals, TEST_ADDRESS, liveSession = true)
            }
            assertTrue(opened)
            awaitCondition("the real A3954 session reaches Ready") {
                service.sessionView.value.connection is ModularConnection.Ready
            }
            val ready = service.sessionView.value
            val snapshot = (ready.connection as ModularConnection.Ready).snapshot
            val entry = snapshot.catalog.single { it.settingId == "volumeAdjustments" }
            val confirmed = (entry.setting as Setting.EqualizerSetting).value
            val changed = confirmed.toMutableList().also { it[0] = if (it[0] == 30.toShort()) 60 else 30 }
            val token = requireNotNull(service.activeSessionToken)

            holdNextFrame.set(true)
            assertEquals(
                ModularLiveEqualizerOutcome.Queued,
                service.setLiveEqualizer(Value.I16VecValue(changed), ready.revision.toLong(), token),
            )
            assertTrue(
                "the queued frame is waiting on the socket's I/O thread",
                atOutputStream.await(5, TimeUnit.SECONDS),
            )
            phone.onAudioProfileDisconnected(BluetoothProfile.A2DP, TEST_ADDRESS, previouslyConnected = true)
            phone.onAudioProfileConnected(BluetoothProfile.A2DP, TEST_ADDRESS)
            assertFalse(phoneLinkBlocksControl(phone.snapshot.value, TEST_ADDRESS, liveSession = true))
            releaseOutputStream.countDown()

            awaitCondition("the invalidated write is resolved") {
                outboundAfterQueueing.get() != 0 || socketClosed.count == 0L
            }
            assertEquals("no frame reached the obsolete socket", 0, outboundAfterQueueing.get())
            assertEquals("the obsolete socket was closed", 0L, socketClosed.count)
        } finally {
            releaseOutputStream.countDown()
            runCatching { service.closeSession() }
        }
    }

    @Test(timeout = 60_000)
    fun aRefusedRealTargetNeverFallsBackToTheDemoSession() {
        val mocks = BluetoothMocks()
        val scope = testScope()
        val connector = connector(
            mocks,
            scope,
            sdkInt = Build.VERSION_CODES.S,
            hasPermission = { permission -> permission != android.Manifest.permission.BLUETOOTH_CONNECT },
        ) { _, _ ->
            throw AssertionError("the socket must not be created without permission")
        }
        val service = ModularSessionService()
        val views = CopyOnWriteArrayList<ModularSessionView>()
        val subscription = service.subscribe(
            object : ModularSessionListener {
                override fun onView(view: ModularSessionView) {
                    views += view
                }
            },
        )
        try {
            service.openReal(target(), connector)
            awaitCondition("the refused real target fails with the typed cause") {
                service.currentView().connection is ModularConnection.Failed
            }
            val failed = service.currentView().connection as ModularConnection.Failed
            assertEquals(
                ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.ACCESS_DENIED),
                failed.failure,
            )
            assertTrue(
                "no Ready snapshot of the virtual A3954 may be published after the refusal",
                views.none { it.connection is ModularConnection.Ready },
            )
            assertTrue(
                "the failed session did not turn into a read-only session",
                service.currentView().connection !is ModularConnection.ReadOnly,
            )
        } finally {
            runCatching { subscription.unsubscribe() }
            runCatching { subscription.destroy() }
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
            scope.cancel()
        }
    }

    @Test(timeout = 60_000)
    fun closingTheSessionCancelsAConnectingSocketThroughTheRealBindings() {
        val mocks = BluetoothMocks()
        val scope = testScope()
        val connectEntered = CountDownLatch(1)
        val connectReleased = CountDownLatch(1)
        val closeCalls = AtomicInteger()
        val socket = mockk<BluetoothSocket>()
        every { socket.connect() } answers {
            connectEntered.countDown()
            connectReleased.await(10, TimeUnit.SECONDS)
            throw IOException("cancelled")
        }
        every { socket.close() } answers {
            closeCalls.incrementAndGet()
            connectReleased.countDown()
        }
        val connector = connector(mocks, scope) { _, _ -> socket }
        val service = ModularSessionService()
        try {
            service.openReal(target(), connector)
            assertTrue("the socket connect starts", connectEntered.await(5, TimeUnit.SECONDS))
            val started = System.nanoTime()
            service.closeSession()
            val elapsedMs = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - started)
            assertTrue("close returns without waiting for the connect timeout: ${elapsedMs}ms", elapsedMs < 5_000)
            assertTrue("cancellation closed the connecting socket", connectReleased.await(2, TimeUnit.SECONDS))
            assertTrue(closeCalls.get() >= 1)
            assertTrue(service.currentView().connection is ModularConnection.Closed)
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
            scope.cancel()
        }
    }

    @Test(timeout = 60_000)
    fun aCloseRequestedWhileConnectingStopsTheAttemptAfterConnectReturns() = runBlocking {
        val mocks = BluetoothMocks()
        val scope = testScope()
        val input = RfcommTestInputStream()
        val socket = mockSocket(input, OutputStream.nullOutputStream())
        val closeCalls = AtomicInteger()
        every { socket.close() } answers {
            closeCalls.incrementAndGet()
            input.close()
        }
        lateinit var connector: AndroidRfcommConnectorImpl
        every { socket.connect() } answers {
            // A close/cancel racing the successful connect: the request arrives before the
            // connector installs the attempt and launches the read loop.
            connector.closeSocket()
        }
        connector = connector(mocks, scope) { _, _ -> socket }
        val sink = RecordingSink()
        try {
            connector.connect(target(), sink)
            fail("a close observed after connect must not install the read loop")
        } catch (_: AndroidRfcommException.Closed) {
            // expected
        }
        assertTrue("the socket is closed by the racing request", closeCalls.get() >= 1)
        assertTrue(sink.chunks.isEmpty())
        assertFalse("no socket-read error is reported after the deliberate close", sink.awaitEnd(200))
        try {
            connector.write(byteArrayOf(1))
            fail("no active socket remains")
        } catch (_: AndroidRfcommException.Closed) {
            // expected
        }
        scope.cancel()
    }

    @Test(timeout = 60_000)
    fun theConnectorReportsTheRemoteAddressOfTheConnectedSocket() = runBlocking {
        val mocks = BluetoothMocks()
        val scope = testScope()
        val input = RfcommTestInputStream()
        val socket = mockSocket(input, OutputStream.nullOutputStream(), address = "02:00:00:00:00:99")
        val connector = connector(mocks, scope) { _, _ -> socket }
        try {
            val opened = connector.connect(target(), RecordingSink())
            assertEquals(
                "the address is observed from the connected socket's remoteDevice",
                "02:00:00:00:00:99",
                opened.macAddress,
            )
            assertEquals(UUID.fromString(TEST_SERVICE_UUID), opened.serviceUuid)
        } finally {
            connector.closeSocket()
            scope.cancel()
        }
    }

    @Test(timeout = 60_000)
    fun aSecurityFailureOpeningTheSocketStreamIsAPermissionDenial() = runBlocking {
        val mocks = BluetoothMocks()
        val scope = testScope()
        val remote = mockk<BluetoothDevice>()
        every { remote.address } returns TEST_ADDRESS
        val socket = mockk<BluetoothSocket>()
        every { socket.connect() } just Runs
        every { socket.remoteDevice } returns remote
        every { socket.inputStream } answers { throw SecurityException("revoked before read") }
        every { socket.close() } just Runs
        val connector = connector(mocks, scope) { _, _ -> socket }
        val sink = RecordingSink()
        try {
            connector.connect(target(), sink)
            assertTrue("the read setup failure is reported", sink.awaitEnd())
            assertTrue(sink.errors.single() is AndroidRfcommException.PermissionDenied)
        } finally {
            connector.closeSocket()
            scope.cancel()
        }
    }
}
