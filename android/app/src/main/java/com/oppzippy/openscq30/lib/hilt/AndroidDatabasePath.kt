package com.oppzippy.openscq30.lib.hilt

import android.content.Context
import com.oppzippy.openscq30.lib.bindings.AndroidDatabaseLocation
import com.oppzippy.openscq30.lib.bindings.AndroidDatabaseRecoveryCandidate
import com.oppzippy.openscq30.lib.bindings.listAndroidDatabaseCandidates
import com.oppzippy.openscq30.lib.bindings.recoverAndroidDatabase
import com.oppzippy.openscq30.lib.bindings.resolveAndroidDatabase
import dagger.hilt.android.qualifiers.ApplicationContext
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
