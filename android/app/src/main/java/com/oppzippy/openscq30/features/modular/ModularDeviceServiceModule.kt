package com.oppzippy.openscq30.features.modular

import android.content.Context
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.phonelink.PhoneLinkMonitor
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.soundcoredevice.AndroidRfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import com.oppzippy.openscq30.features.soundcoredevice.service.LegacyConnectionGate
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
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

    /**
     * The owner of opening and reopening the modular pilot session is application-scoped too: it has to
     * recover the session while the screen is closed.
     *
     * Its queue must be able to wait while the screen is gone, so it runs on its own scope instead of a
     * view-model scope. The legacy autoconnect path keeps its own coordinator in `AutoConnectService` for the
     * device service it owns, and that service forwards every allowed OS event it acts on into this instance,
     * so this queue is the production owner of the one modular session: the pilot screen's explicit demo
     * and the standard `DeviceService`'s closed mode select their targets through it before a socket opens.
     */
    @Provides
    @Singleton
    fun provideAutoConnectCoordinator(
        service: ModularDeviceService,
        preferences: Preferences,
        savedDevices: SavedDevicesCatalog,
        legacyGate: LegacyConnectionGate,
        phoneLinkMonitor: PhoneLinkMonitor,
        @ApplicationContext context: Context,
    ): AutoConnectCoordinator = AutoConnectCoordinator(
        isAutoConnectEnabled = { preferences.autoConnect },
        session = service,
        scope = CoroutineScope(SupervisorJob() + Dispatchers.Default),
        savedPilotAddress = { savedA3954Address(savedDevices.list()) },
        targetResolver = ModularTargetResolver(
            savedDevices = { savedDevices.list() },
            discovery = AndroidRfcommServiceDiscovery(context.applicationContext),
        ),
        closedMode = { preferences.modularSession },
        submitPresenceOpen = { macAddress -> legacyGate.submitPresenceOpen(macAddress) },
        phoneLinkSignals = phoneLinkMonitor.snapshot,
    )

    /** The Android sink of the one shared pilot surface projection. */
    @Provides
    @Singleton
    fun provideModularPilotSurfaceSink(sink: AndroidModularPilotSurfaceSink): ModularPilotSurfaceSink = sink
}

/** A pilot launch can bind system events to a saved A3954 when the choice is unambiguous. */
internal fun savedA3954Address(devices: List<PairedDevice>): String? = devices
    .singleOrNull { !it.isDemo && it.model == "SoundcoreA3954" }
    ?.macAddress
