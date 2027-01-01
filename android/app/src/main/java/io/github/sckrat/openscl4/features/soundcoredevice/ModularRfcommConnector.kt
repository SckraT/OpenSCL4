package io.github.sckrat.openscl4.features.soundcoredevice

import android.Manifest
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothSocket
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.ActivityCompat
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommConnector
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommException
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommLink
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommLinkException
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommService
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommTarget
import java.io.IOException
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout

/** Where one modular RFCOMM read loop hands its chunks and its end. */
internal interface ModularRfcommLinkSink {
    /**
     * Queues one chunk read from the socket. Returns false when the Rust link closed; the read loop
     * must then stop. The call blocks while the bounded Rust queue is full (backpressure), so it runs
     * on the read loop's I/O dispatcher and never on the main thread.
     */
    fun pushChunk(chunk: ByteArray): Boolean

    /** Reports a clean EOF or the typed socket failure of the read loop. */
    fun readEnded(error: AndroidRfcommException)
}

private class GeneratedModularRfcommLinkSink(private val link: AndroidRfcommLink) : ModularRfcommLinkSink {
    override fun pushChunk(chunk: ByteArray): Boolean = try {
        link.pushChunk(chunk)
        true
    } catch (_: AndroidRfcommLinkException) {
        false
    }

    override fun readEnded(error: AndroidRfcommException) {
        link.readEnded(error)
    }
}

/**
 * Kotlin side of the real modular RFCOMM transport.
 *
 * One instance owns at most one `BluetoothSocket` and its read loop. [open] connects the socket for the
 * selected target on an I/O dispatcher, starts the read loop off the main thread and returns the metadata
 * the platform reports for the connected socket. The remote address is read from the connected socket's
 * `remoteDevice`; Android's `BluetoothSocket` does not expose the opened UUID, so [ModularRfcommService]
 * carries the [ModularRfcommTarget.serviceUuid] the connector selected from the target and passed to
 * `createRfcommSocketToServiceRecord`. Writes run on the I/O dispatcher independently of the read loop.
 * [closeSocket] is synchronous (the Rust bridge calls it from its drop guards), idempotent, cancels the
 * read loop and closes the socket; a connect in progress observes the same close request before it
 * starts the read loop.
 *
 * Read chunks go straight into the generated [AndroidRfcommLink]: the bounded queue, the streaming frame
 * decoder and the session that frames every packet live on the Rust side. Kotlin never parses or assembles
 * packets, and it never logs device addresses or names.
 */
internal class AndroidRfcommConnectorImpl(
    private val context: Context,
    private val coroutineScope: CoroutineScope,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val connectTimeoutMs: Long = CONNECT_TIMEOUT_MS,
    private val sdkInt: Int = Build.VERSION.SDK_INT,
    private val hasPermission: (String) -> Boolean = { permission ->
        ActivityCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED
    },
    private val createSocket: (BluetoothDevice, UUID) -> BluetoothSocket = { device, uuid ->
        device.createRfcommSocketToServiceRecord(uuid)
    },
    private val linkSink: (AndroidRfcommLink) -> ModularRfcommLinkSink = { GeneratedModularRfcommLinkSink(it) },
    private val stillAuthorized: () -> Boolean = { true },
) : AndroidRfcommConnector {
    companion object {
        /** Same per-attempt budget as the legacy Android RFCOMM path. */
        const val CONNECT_TIMEOUT_MS = 5_000L

        /** Size of one read from the socket; the streaming decoder reassembles the frames. */
        const val READ_BUFFER_SIZE = 1_000
    }

    private val lock = Any()

    /** Incremented by every close request so a concurrent connect can observe it. */
    private var generation = 0L
    private var connecting: BluetoothSocket? = null
    private var active: Attempt? = null

    private class Attempt(val socket: BluetoothSocket, val sink: ModularRfcommLinkSink) {
        var readJob: Job? = null
    }

    override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService =
        connect(target, linkSink(link))

    /**
     * Testable core of [open] over a [ModularRfcommLinkSink]: opens the socket for [target], starts the
     * read loop and returns the metadata the platform reports for the connected socket.
     */
    internal suspend fun connect(target: ModularRfcommTarget, sink: ModularRfcommLinkSink): ModularRfcommService {
        // A reused connector must not keep the previous socket or its read loop alive.
        closeSocket()
        val attemptGeneration = synchronized(lock) { generation }
        requireSessionAuthorization()
        requireBluetoothPermission()
        val manager = context.getSystemService(BluetoothManager::class.java)
            ?: throw AndroidRfcommException.AdapterUnavailable()
        val adapter = manager.adapter ?: throw AndroidRfcommException.AdapterUnavailable()
        if (!adapter.isEnabled) {
            throw AndroidRfcommException.AdapterUnavailable()
        }
        val bondedDevices = try {
            adapter.bondedDevices
        } catch (_: SecurityException) {
            throw AndroidRfcommException.PermissionDenied()
        } ?: throw AndroidRfcommException.AdapterUnavailable()
        // The selected target carries the coordinator's canonical address; Android reports upper-case
        // addresses, so the bonded device is matched case-insensitively (the shared MacAddr6 comparison
        // on the Rust side is case-insensitive as well).
        val device = bondedDevices.firstOrNull { it.address.equals(target.macAddress, ignoreCase = true) }
            ?: throw AndroidRfcommException.DeviceNotFound()
        val socket = try {
            createSocket(device, target.serviceUuid)
        } catch (_: SecurityException) {
            throw AndroidRfcommException.PermissionDenied()
        } catch (_: IOException) {
            throw AndroidRfcommException.ServiceUnavailable()
        }
        var handedOff = false
        try {
            synchronized(lock) {
                if (generation != attemptGeneration) throw AndroidRfcommException.Closed()
                connecting = socket
            }
            withTimeout(connectTimeoutMs) {
                connectSocket(socket, attemptGeneration)
            }
            // A close (or a dropped Rust future) can arrive right after connect() succeeded.
            // Do not install the attempt or start the read loop on a closed request.
            currentCoroutineContext().ensureActive()
            val openedAddress = socket.remoteDevice.address
            requireSessionAuthorization()
            val attempt = Attempt(socket, sink)
            val installed = synchronized(lock) {
                if (generation == attemptGeneration) {
                    connecting = null
                    active = attempt
                    true
                } else {
                    false
                }
            }
            if (!installed) {
                throw AndroidRfcommException.Closed()
            }
            val job = coroutineScope.launch(ioDispatcher, start = CoroutineStart.LAZY) {
                readLoop(socket, sink)
            }
            val started = synchronized(lock) {
                if (active === attempt) {
                    attempt.readJob = job
                    true
                } else {
                    false
                }
            }
            if (!started) {
                // closeSocket() raced the successful connect; it must not leave a read loop behind.
                job.cancel()
                throw AndroidRfcommException.Closed()
            }
            job.start()
            handedOff = true
            return ModularRfcommService(macAddress = openedAddress, serviceUuid = target.serviceUuid)
        } catch (_: TimeoutCancellationException) {
            throw AndroidRfcommException.TimedOut()
        } catch (error: CancellationException) {
            throw error
        } catch (_: SecurityException) {
            throw AndroidRfcommException.PermissionDenied()
        } catch (_: IOException) {
            throw AndroidRfcommException.Io()
        } finally {
            if (!handedOff) {
                synchronized(lock) {
                    if (connecting === socket) {
                        connecting = null
                    }
                }
                closeSocketOf(socket)
            }
        }
    }

    override suspend fun write(data: ByteArray) {
        val attempt = synchronized(lock) { active } ?: throw AndroidRfcommException.Closed()
        try {
            withContext(ioDispatcher) {
                val output = attempt.socket.outputStream
                if (synchronized(lock) { active !== attempt }) throw AndroidRfcommException.Closed()
                // The bridge may have queued this frame before an audio loss. Recheck at the socket so
                // neither waiting on the dispatcher nor returning audio can authorize the old session.
                if (!stillAuthorized()) {
                    val closing = synchronized(lock) {
                        active?.takeIf { it === attempt }?.also { active = null }
                    }
                    closing?.let(::closeAttempt)
                    throw AndroidRfcommException.Closed()
                }
                output.write(data)
            }
        } catch (error: CancellationException) {
            throw error
        } catch (_: SecurityException) {
            throw AndroidRfcommException.PermissionDenied()
        } catch (_: IOException) {
            throw AndroidRfcommException.Io()
        }
    }

    /**
     * Closes the active socket, cancels the read loop and any connect attempt that is still in progress.
     * Called synchronously from the Rust bridge's close and drop guards, so it never suspends; repeated
     * calls and a call while connecting are harmless.
     */
    override fun closeSocket() {
        val closing: Attempt?
        val connectingSocket: BluetoothSocket?
        synchronized(lock) {
            generation += 1
            closing = active
            active = null
            connectingSocket = connecting
            connecting = null
        }
        connectingSocket?.let { runCatching { it.close() } }
        closing?.let(::closeAttempt)
    }

    private fun closeAttempt(attempt: Attempt) {
        attempt.readJob?.cancel()
        runCatching { attempt.socket.close() }
    }

    private fun requireSessionAuthorization() {
        if (!stillAuthorized()) throw AndroidRfcommException.Closed()
    }

    private fun requireBluetoothPermission() {
        if (sdkInt >= Build.VERSION_CODES.S && !hasPermission(Manifest.permission.BLUETOOTH_CONNECT)) {
            throw AndroidRfcommException.PermissionDenied()
        }
        if (
            sdkInt in Build.VERSION_CODES.Q..Build.VERSION_CODES.R &&
            !hasPermission(Manifest.permission.ACCESS_FINE_LOCATION)
        ) {
            throw AndroidRfcommException.PermissionDenied()
        }
    }

    /**
     * Runs the blocking `BluetoothSocket.connect()` on [ioDispatcher] while the calling coroutine stays
     * cancellable. Cancellation (the Rust session timeout or an explicit close) closes the socket, which
     * unblocks the parked connect and drops its late result.
     */
    private suspend fun connectSocket(socket: BluetoothSocket, attemptGeneration: Long) {
        suspendCancellableCoroutine<Unit> { continuation ->
            continuation.invokeOnCancellation {
                runCatching { socket.close() }
            }
            coroutineScope.launch(ioDispatcher) {
                try {
                    if (synchronized(lock) { generation != attemptGeneration }) throw AndroidRfcommException.Closed()
                    requireSessionAuthorization()
                    socket.connect()
                    continuation.resume(Unit)
                } catch (error: Throwable) {
                    continuation.resumeWithException(error)
                }
            }
        }
    }

    private suspend fun closeSocketOf(socket: BluetoothSocket) {
        withContext(NonCancellable + ioDispatcher) {
            runCatching { socket.close() }
        }
    }

    private suspend fun readLoop(socket: BluetoothSocket, sink: ModularRfcommLinkSink) {
        try {
            val input = socket.inputStream
            val buffer = ByteArray(READ_BUFFER_SIZE)
            while (currentCoroutineContext().isActive) {
                val size = try {
                    input.read(buffer)
                } catch (_: SecurityException) {
                    if (currentCoroutineContext().isActive) {
                        sink.readEnded(AndroidRfcommException.PermissionDenied())
                    }
                    return
                } catch (_: IOException) {
                    // A close initiated by the session has already closed the Rust link, so reporting
                    // the end is a no-op there; a spontaneous socket failure becomes the typed error.
                    if (currentCoroutineContext().isActive) {
                        sink.readEnded(AndroidRfcommException.Io())
                    }
                    return
                }
                if (size < 0) {
                    sink.readEnded(AndroidRfcommException.EndOfStream())
                    return
                }
                if (size == 0) {
                    continue
                }
                if (!sink.pushChunk(buffer.copyOf(size))) {
                    return
                }
            }
        } catch (error: CancellationException) {
            throw error
        } catch (_: SecurityException) {
            if (currentCoroutineContext().isActive) {
                runCatching { sink.readEnded(AndroidRfcommException.PermissionDenied()) }
            }
        } catch (_: Throwable) {
            // A platform failure in the read setup must not leave the session waiting forever.
            if (currentCoroutineContext().isActive) {
                runCatching { sink.readEnded(AndroidRfcommException.Io()) }
            }
        } finally {
            runCatching { socket.close() }
        }
    }
}
