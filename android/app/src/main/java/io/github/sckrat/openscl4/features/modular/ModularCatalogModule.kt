package io.github.sckrat.openscl4.features.modular

import android.content.Context
import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.android.qualifiers.ApplicationContext
import dagger.hilt.components.SingletonComponent
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.lib.bindings.ModularDiscovery
import io.github.sckrat.openscl4.lib.bindings.ModularSavedDevices
import io.github.sckrat.openscl4.lib.bindings.modularDemoDescriptor
import io.github.sckrat.openscl4.lib.hilt.AndroidDatabasePath
import javax.inject.Singleton

@Module
@InstallIn(SingletonComponent::class)
object ModularCatalogModule {
    /** The shared catalog opens the existing SQLite database. */
    @Provides
    @Singleton
    fun provideSavedDevicesCatalog(database: AndroidDatabasePath): SavedDevicesCatalog =
        ModularSavedDevicesCatalog(UniFfiSavedDevicesBridge { ModularSavedDevices(database.resolve().path) })

    /** Shared discovery over the Android bonded-device source; it creates no session or socket. */
    @Provides
    @Singleton
    fun provideModularDiscovery(@ApplicationContext context: Context): ModularDiscovery =
        ModularDiscovery(AndroidModularDiscoverySource(context))

    /** The add-device list reads Android's bonded devices through shared discovery. */
    @Provides
    @Singleton
    fun provideDeviceSelectionDiscovery(
        @ApplicationContext context: Context,
        discovery: ModularDiscovery,
    ): DeviceSelectionDiscovery = ModularDeviceSelectionDiscovery(
        bridge = UniFfiDiscoveryBridge(discovery),
        demoDescriptor = { model -> runCatching { modularDemoDescriptor(model) }.getOrNull() },
        unknownName = { context.getString(R.string.unknown) },
    )
}
