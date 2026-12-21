package com.oppzippy.openscq30.features.modular

import android.content.Context
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.lib.bindings.ModularDiscovery
import com.oppzippy.openscq30.lib.bindings.ModularSavedDevices
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.bindings.modularDemoDescriptor
import com.oppzippy.openscq30.lib.hilt.openscq30DatabasePath
import dagger.Lazy
import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.android.qualifiers.ApplicationContext
import dagger.hilt.components.SingletonComponent
import javax.inject.Singleton

@Module
@InstallIn(SingletonComponent::class)
object ModularCatalogModule {
    /**
     * The one saved-device catalog of the app.
     *
     * Closed mode reads and writes the shared SQLite database through the modular UniFFI store;
     * with the preference off the legacy session is used lazily, exactly as before.
     */
    @Provides
    @Singleton
    fun provideSavedDevicesCatalog(
        @ApplicationContext context: Context,
        preferences: Preferences,
        session: Lazy<OpenScq30Session>,
    ): SavedDevicesCatalog = DeviceCatalog(
        isModular = { preferences.modularSession },
        modular = ModularSavedDevicesCatalog(
            UniFfiSavedDevicesBridge(ModularSavedDevices(openscq30DatabasePath(context))),
        ),
        legacy = LegacySavedDevicesCatalog(session),
    )

    /** Shared discovery over the Android bonded-device source; it creates no session or socket. */
    @Provides
    @Singleton
    fun provideModularDiscovery(@ApplicationContext context: Context): ModularDiscovery =
        ModularDiscovery(AndroidModularDiscoverySource(context))

    /** The add-device list: shared discovery in closed mode, the unchanged legacy list otherwise. */
    @Provides
    @Singleton
    fun provideDeviceSelectionDiscovery(
        @ApplicationContext context: Context,
        preferences: Preferences,
        discovery: ModularDiscovery,
        session: Lazy<OpenScq30Session>,
    ): DeviceSelectionDiscovery = AppDeviceSelectionDiscovery(
        isModular = { preferences.modularSession },
        modular = ModularDeviceSelectionDiscovery(
            bridge = UniFfiDiscoveryBridge(discovery),
            demoDescriptor = { model -> runCatching { modularDemoDescriptor(model) }.getOrNull() },
            unknownName = { context.getString(R.string.unknown) },
        ),
        legacySession = session,
        application = context,
    )
}
