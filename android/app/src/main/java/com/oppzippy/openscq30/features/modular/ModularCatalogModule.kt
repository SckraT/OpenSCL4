package com.oppzippy.openscq30.features.modular

import android.content.Context
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.lib.bindings.ModularDiscovery
import com.oppzippy.openscq30.lib.bindings.ModularSavedDevices
import com.oppzippy.openscq30.lib.bindings.modularDemoDescriptor
import com.oppzippy.openscq30.lib.hilt.openscq30DatabasePath
import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.android.qualifiers.ApplicationContext
import dagger.hilt.components.SingletonComponent
import javax.inject.Singleton

@Module
@InstallIn(SingletonComponent::class)
object ModularCatalogModule {
    /** The shared catalog opens the existing SQLite database. */
    @Provides
    @Singleton
    fun provideSavedDevicesCatalog(@ApplicationContext context: Context): SavedDevicesCatalog =
        ModularSavedDevicesCatalog(UniFfiSavedDevicesBridge(ModularSavedDevices(openscq30DatabasePath(context))))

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
