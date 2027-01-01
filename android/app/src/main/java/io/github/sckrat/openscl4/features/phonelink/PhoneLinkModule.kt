package io.github.sckrat.openscl4.features.phonelink

import dagger.Binds
import dagger.Module
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent
import javax.inject.Singleton

@Module
@InstallIn(SingletonComponent::class)
abstract class PhoneLinkModule {
    @Binds
    @Singleton
    abstract fun bindPhoneLinkMonitor(monitor: AndroidPhoneLinkMonitor): PhoneLinkMonitor
}
