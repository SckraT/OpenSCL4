package io.github.sckrat.openscl4.features.equalizer.storage

import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent
import io.github.sckrat.openscl4.room.AppDatabase
import javax.inject.Singleton

@Module
@InstallIn(SingletonComponent::class)
class LegacyEqualizerProfileDaoModule {
    @Provides
    @Singleton
    fun provideCustomProfileDao(database: AppDatabase): LegacyEqualizerProfileDao = database.equalizerCustomProfileDao()
}
