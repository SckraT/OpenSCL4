package com.oppzippy.openscq30.features.modular

import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent
import javax.inject.Singleton

@Module
@InstallIn(SingletonComponent::class)
object ModularDeviceServiceModule {
    /**
     * The session must outlive the Compose screen, so the service is application-scoped and only an explicit
     * [ModularDeviceService.closeSession] releases the link and the subscription.
     */
    @Provides
    @Singleton
    fun provideModularDeviceService(): ModularDeviceService = ModularDeviceService()
}
