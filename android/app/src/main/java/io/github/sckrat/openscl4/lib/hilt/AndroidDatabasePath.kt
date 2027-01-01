package io.github.sckrat.openscl4.lib.hilt

import android.content.Context
import dagger.hilt.android.qualifiers.ApplicationContext
import io.github.sckrat.openscl4.lib.bindings.AndroidDatabaseLocation
import io.github.sckrat.openscl4.lib.bindings.AndroidDatabaseRecoveryCandidate
import io.github.sckrat.openscl4.lib.bindings.listAndroidDatabaseCandidates
import io.github.sckrat.openscl4.lib.bindings.recoverAndroidDatabase
import io.github.sckrat.openscl4.lib.bindings.resolveAndroidDatabase
import javax.inject.Inject
import javax.inject.Singleton

/** Shared, blocking selection. Both consumers invoke it on their I/O dispatcher, before opening SQLite. */
@Singleton
class AndroidDatabasePath @Inject constructor(@ApplicationContext private val context: Context) {
    fun resolve(): AndroidDatabaseLocation = resolveAndroidDatabase(context.applicationInfo.dataDir)

    fun candidates(): List<AndroidDatabaseRecoveryCandidate> =
        listAndroidDatabaseCandidates(context.applicationInfo.dataDir)

    fun recover(choice: AndroidDatabaseRecoveryCandidate): AndroidDatabaseLocation =
        recoverAndroidDatabase(context.applicationInfo.dataDir, choice)
}
