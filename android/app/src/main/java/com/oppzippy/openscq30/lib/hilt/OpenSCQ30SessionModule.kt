package com.oppzippy.openscq30.lib.hilt

import android.content.Context
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.bindings.newSession
import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.android.qualifiers.ApplicationContext
import dagger.hilt.components.SingletonComponent
import javax.inject.Singleton
import kotlin.io.path.Path
import kotlin.io.path.pathString
import kotlinx.coroutines.runBlocking

/** The SQLite database shared by the legacy session and the modular saved-device catalog. */
internal fun openscq30DatabasePath(context: Context): String =
    Path(context.applicationInfo.dataDir).resolve("openscq30_lib.sqlite").pathString

@Module
@InstallIn(SingletonComponent::class)
object OpenSCQ30SessionModule {
    @Provides
    @Singleton
    fun provideOpenSCQ30Session(@ApplicationContext context: Context): OpenScq30Session {
        val path = openscq30DatabasePath(context)
        return runBlocking { newSession(path) }
    }
}
