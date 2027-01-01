package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.lib.bindings.AndroidDatabaseMigrationException
import io.github.sckrat.openscl4.lib.bindings.ModularSavedDevices
import io.github.sckrat.openscl4.lib.bindings.ModularSavedDevicesException
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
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
    DATABASE_AMBIGUOUS,
    DATABASE_INVALID,
    DATABASE_IO,
}

/** A typed saved-device catalog failure; it never carries an address or a record. */
class SavedDevicesCatalogException(val failure: SavedDevicesFailure) : Exception(failure.name)

/**
 * The saved-device catalog used by the selection screen, autoconnect, the service and the widget.
 *
 * The shared Rust catalog opens the existing SQLite database.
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
internal class UniFfiSavedDevicesBridge(open: () -> ModularSavedDevices) : SavedDevicesBridge {
    constructor(store: ModularSavedDevices) : this({ store })

    private val store by lazy(open)
    override fun initialize() = wrap { store.initialize() }

    override fun list(): List<PairedDevice> = wrap { store.list() }

    override fun add(device: PairedDevice) = wrap { store.add(device) }

    override fun remove(macAddress: String) = wrap { store.remove(macAddress) }

    private inline fun <T> wrap(block: () -> T): T = try {
        block()
    } catch (error: AndroidDatabaseMigrationException) {
        throw SavedDevicesCatalogException(error.toSavedDevicesFailure())
    } catch (error: ModularSavedDevicesException) {
        throw error.toCatalogException()
    }
}

internal fun AndroidDatabaseMigrationException.toSavedDevicesFailure(): SavedDevicesFailure = when (this) {
    is AndroidDatabaseMigrationException.Ambiguous -> SavedDevicesFailure.DATABASE_AMBIGUOUS
    is AndroidDatabaseMigrationException.InvalidDatabase -> SavedDevicesFailure.DATABASE_INVALID
    is AndroidDatabaseMigrationException.Io -> SavedDevicesFailure.DATABASE_IO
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
