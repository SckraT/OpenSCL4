package com.oppzippy.openscq30.features.modular

import android.content.Context
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.phonelink.PhoneLinkMonitor
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.soundcoredevice.AndroidRfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.android.qualifiers.ApplicationContext
import dagger.hilt.components.SingletonComponent
import javax.inject.Singleton
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

@Module
@InstallIn(SingletonComponent::class)
object ModularDeviceServiceModule {
    /**
     * The session must outlive the Compose screen, so the service is application-scoped and only an explicit
     * [ModularDeviceService.closeSession] releases the link and the subscription.
     */
    @Provides
    @Singleton
    fun provideModularDeviceService(@ApplicationContext context: Context): ModularDeviceService =
        ModularDeviceService(context)

    /** The coordinator recovers the shared session even while the screen is closed. */
    @Provides
    @Singleton
    fun provideAutoConnectCoordinator(
        service: ModularDeviceService,
        preferences: Preferences,
        savedDevices: SavedDevicesCatalog,
        phoneLinkMonitor: PhoneLinkMonitor,
        @ApplicationContext context: Context,
    ): AutoConnectCoordinator = AutoConnectCoordinator(
        isAutoConnectEnabled = { preferences.autoConnect },
        session = service,
        scope = CoroutineScope(SupervisorJob() + Dispatchers.Default),
        targetResolver = ModularTargetResolver(
            savedDevices = { savedDevices.list() },
            discovery = AndroidRfcommServiceDiscovery(context.applicationContext),
        ),
        phoneLinkSignals = phoneLinkMonitor.snapshot,
    )

    /** The Android sink of the one shared pilot surface projection. */
    @Provides
    @Singleton
    fun provideModularPilotSurfaceSink(sink: AndroidModularPilotSurfaceSink): ModularPilotSurfaceSink = sink
}
