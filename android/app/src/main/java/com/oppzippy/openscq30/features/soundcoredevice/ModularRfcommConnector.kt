package com.oppzippy.openscq30.features.soundcoredevice

import android.Manifest
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothSocket
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.ActivityCompat
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnector
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommException
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommLink
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommLinkException
import com.oppzippy.openscq30.lib.bindings.ModularRfcommService
import com.oppzippy.openscq30.lib.bindings.ModularRfcommTarget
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
 * of the service that was actually opened. Writes run on the I/O dispatcher independently of the read
 * loop. [close] cancels the read loop and closes the socket; it is idempotent.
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
) : AndroidRfcommConnector {
    companion object {
        /** Same per-attempt budget as the legacy Android RFCOMM path. */
        const val CONNECT_TIMEOUT_MS = 5_000L

        /** Size of one read from the socket; the streaming decoder reassembles the frames. */
        const val READ_BUFFER_SIZE = 1_000
    }

    private val lock = Any()
    private var active: ActiveSocket? = null

    private class ActiveSocket(val socket: BluetoothSocket, val sink: ModularRfcommLinkSink) {
        var readJob: Job? = null
    }

    override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService =
        connect(target, linkSink(link))

    /**
     * Testable core of [open] over a [ModularRfcommLinkSink]: opens the socket for [target], starts the
     * read loop and returns the metadata of the service that was actually opened.
     */
    internal suspend fun connect(target: ModularRfcommTarget, sink: ModularRfcommLinkSink): ModularRfcommService {
        // A reused connector must not keep the previous socket or its read loop alive.
        close()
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
        val device = bondedDevices.firstOrNull { it.address == target.macAddress }
            ?: throw AndroidRfcommException.DeviceNotFound()
        val socket = try {
            createSocket(device, target.serviceUuid)
        } catch (_: SecurityException) {
            throw AndroidRfcommException.PermissionDenied()
        } catch (_: IOException) {
            throw AndroidRfcommException.ServiceUnavailable()
        }

        var connected = false
        try {
            withTimeout(connectTimeoutMs) {
                connectSocket(socket)
            }
            connected = true
        } catch (_: TimeoutCancellationException) {
            throw AndroidRfcommException.TimedOut()
        } catch (error: CancellationException) {
            throw error
        } catch (_: SecurityException) {
            throw AndroidRfcommException.PermissionDenied()
        } catch (_: IOException) {
            throw AndroidRfcommException.Io()
        } finally {
            if (!connected) {
                closeSocket(socket)
            }
        }

        val opened = ActiveSocket(socket, sink)
        synchronized(lock) { active = opened }
        val job = coroutineScope.launch(ioDispatcher, start = CoroutineStart.LAZY) {
            readLoop(socket, sink)
        }
        synchronized(lock) {
            if (active === opened) {
                opened.readJob = job
                job.start()
            } else {
                // close() raced the successful connect; it must not leave a read loop behind.
                job.cancel()
            }
        }
        return ModularRfcommService(macAddress = target.macAddress, serviceUuid = target.serviceUuid)
    }

    override suspend fun write(data: ByteArray) {
        val socket = synchronized(lock) { active }?.socket ?: throw AndroidRfcommException.Closed()
        try {
            withContext(ioDispatcher) {
                socket.outputStream.write(data)
            }
        } catch (error: CancellationException) {
            throw error
        } catch (_: SecurityException) {
            throw AndroidRfcommException.PermissionDenied()
        } catch (_: IOException) {
            throw AndroidRfcommException.Io()
        }
    }

    override suspend fun closeSocket() {
        close()
    }

    /**
     * Releases the active socket and cancels its read loop. Idempotent; a connect that is still in
     * progress is closed by the cancellation of its coroutine instead.
     */
    suspend fun close() {
        val closing = synchronized(lock) {
            val current = active
            active = null
            current
        } ?: return
        closing.readJob?.cancel()
        withContext(NonCancellable + ioDispatcher) {
            runCatching { closing.socket.close() }
        }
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
    private suspend fun connectSocket(socket: BluetoothSocket) {
        suspendCancellableCoroutine<Unit> { continuation ->
            continuation.invokeOnCancellation {
                runCatching { socket.close() }
            }
            coroutineScope.launch(ioDispatcher) {
                try {
                    socket.connect()
                    continuation.resume(Unit)
                } catch (error: Throwable) {
                    continuation.resumeWithException(error)
                }
            }
        }
    }

    private suspend fun closeSocket(socket: BluetoothSocket) {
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
                    // the end is a no-op there; a spontaneous socket failure becomes the typed EOF.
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
