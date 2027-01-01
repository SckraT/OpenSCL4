package io.github.sckrat.openscl4.features.modular

import android.content.Context
import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.android.qualifiers.ApplicationContext
import dagger.hilt.components.SingletonComponent
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkMonitor
import io.github.sckrat.openscl4.features.preferences.Preferences
import io.github.sckrat.openscl4.features.soundcoredevice.AndroidRfcommServiceDiscovery
import io.github.sckrat.openscl4.features.soundcoredevice.ModularTargetResolver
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

    /** The Android sink of the one shared device surface projection. */
    @Provides
    @Singleton
    fun provideDeviceSurfaceSink(sink: AndroidDeviceSurfaceSink): DeviceSurfaceSink = sink
}
