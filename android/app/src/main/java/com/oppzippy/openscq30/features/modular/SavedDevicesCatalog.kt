package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.ModularSavedDevices
import com.oppzippy.openscq30.lib.bindings.ModularSavedDevicesException
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import dagger.Lazy
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** Typed failure of one saved-device catalog operation. */
enum class SavedDevicesFailure {
    NOT_FOUND,
    TARGET_MISMATCH,
    UNMIGRATED_SCHEMA,
    MISSING_DATABASE,
    STORAGE,
    TASK_FAILED,
    RUNTIME_UNAVAILABLE,
}

/** A typed saved-device catalog failure; it never carries an address or a record. */
class SavedDevicesCatalogException(val failure: SavedDevicesFailure) : Exception(failure.name)

/**
 * The saved-device catalog used by the selection screen, autoconnect, the service and the widget.
 *
 * In closed mode it is backed by the shared Rust catalog over the legacy SQLite database; with
 * closed mode off it delegates to the unchanged legacy OpenScq30Session.
 */
interface SavedDevicesCatalog {
    suspend fun list(): List<PairedDevice>

    suspend fun pair(device: PairedDevice)

    suspend fun unpair(macAddress: String)
}

/** Synchronous surface of the generated saved-device store, replaceable in JVM tests. */
internal interface SavedDevicesBridge {
    fun initialize()

    fun list(): List<PairedDevice>

    fun add(device: PairedDevice)

    fun remove(macAddress: String)
}

/** Production bridge over the generated UniFFI saved-device store. */
internal class UniFfiSavedDevicesBridge(private val store: ModularSavedDevices) : SavedDevicesBridge {
    override fun initialize() = wrap { store.initialize() }

    override fun list(): List<PairedDevice> = wrap { store.list() }

    override fun add(device: PairedDevice) = wrap { store.add(device) }

    override fun remove(macAddress: String) = wrap { store.remove(macAddress) }

    private inline fun <T> wrap(block: () -> T): T = try {
        block()
    } catch (error: ModularSavedDevicesException) {
        throw error.toCatalogException()
    }
}

internal fun ModularSavedDevicesException.toCatalogException(): SavedDevicesCatalogException = when (this) {
    is ModularSavedDevicesException.NotFound ->
        SavedDevicesCatalogException(SavedDevicesFailure.NOT_FOUND)

    is ModularSavedDevicesException.TargetMismatch ->
        SavedDevicesCatalogException(SavedDevicesFailure.TARGET_MISMATCH)

    is ModularSavedDevicesException.UnmigratedSchema ->
        SavedDevicesCatalogException(SavedDevicesFailure.UNMIGRATED_SCHEMA)

    is ModularSavedDevicesException.MissingDatabase ->
        SavedDevicesCatalogException(SavedDevicesFailure.MISSING_DATABASE)

    is ModularSavedDevicesException.Storage ->
        SavedDevicesCatalogException(SavedDevicesFailure.STORAGE)

    is ModularSavedDevicesException.TaskFailed ->
        SavedDevicesCatalogException(SavedDevicesFailure.TASK_FAILED)

    is ModularSavedDevicesException.RuntimeUnavailable ->
        SavedDevicesCatalogException(SavedDevicesFailure.RUNTIME_UNAVAILABLE)
}

/**
 * The shared saved-device catalog over the legacy SQLite database.
 *
 * The first operation initializes an existing older database through the shared store; a missing
 * database is the empty catalog and is not created by a read. A database of an unsupported schema
 * is reported as UNMIGRATED_SCHEMA without a write.
 */
internal class ModularSavedDevicesCatalog(
    private val bridge: SavedDevicesBridge,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) : SavedDevicesCatalog {
    private val initMutex = Mutex()

    @Volatile
    private var initialized = false

    override suspend fun list(): List<PairedDevice> = withContext(ioDispatcher) {
        ensureInitialized()
        bridge.list()
    }

    override suspend fun pair(device: PairedDevice) {
        withContext(ioDispatcher) {
            ensureInitialized()
            bridge.add(device)
        }
    }

    override suspend fun unpair(macAddress: String) {
        withContext(ioDispatcher) {
            ensureInitialized()
            bridge.remove(macAddress)
        }
    }

    private suspend fun ensureInitialized() {
        if (initialized) return
        initMutex.withLock {
            if (initialized) return@withLock
            try {
                bridge.initialize()
            } catch (error: SavedDevicesCatalogException) {
                // A missing database is the empty catalog; the first write creates it. Every other
                // refusal, including an unsupported schema, stays an error without a write.
                if (error.failure != SavedDevicesFailure.MISSING_DATABASE) throw error
            }
            initialized = true
        }
    }
}

/** The unchanged legacy session path, kept until #278 switches the default. */
internal class LegacySavedDevicesCatalog(
    private val session: Lazy<OpenScq30Session>,
) : SavedDevicesCatalog {
    override suspend fun list(): List<PairedDevice> = session.get().pairedDevices()

    override suspend fun pair(device: PairedDevice) = session.get().pair(device)

    override suspend fun unpair(macAddress: String) = session.get().unpair(macAddress)
}

/** Chooses the modular catalog or the legacy session on every call from the current preference. */
internal class DeviceCatalog(
    private val isModular: () -> Boolean,
    private val modular: SavedDevicesCatalog,
    private val legacy: SavedDevicesCatalog,
) : SavedDevicesCatalog {
    private fun current(): SavedDevicesCatalog = if (isModular()) modular else legacy

    override suspend fun list(): List<PairedDevice> = current().list()

    override suspend fun pair(device: PairedDevice) = current().pair(device)

    override suspend fun unpair(macAddress: String) = current().unpair(macAddress)
}
