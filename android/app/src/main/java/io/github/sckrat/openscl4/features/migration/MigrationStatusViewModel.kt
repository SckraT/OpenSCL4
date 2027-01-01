package io.github.sckrat.openscl4.features.migration

import androidx.lifecycle.ViewModel
import dagger.hilt.android.lifecycle.HiltViewModel
import javax.inject.Inject
import kotlinx.coroutines.flow.StateFlow

/**
 * Renders the first-launch 1.x profile migration on the demo screen.
 *
 * The migration belongs to the application, not to the screen: leaving and
 * re-entering the demo keeps its state, and a failed attempt keeps the 1.x data
 * and offers the explicit Retry action.
 */
@HiltViewModel
class MigrationStatusViewModel @Inject constructor(private val migration: LegacyProfileMigration) : ViewModel() {
    val state: StateFlow<LegacyProfileMigrationState> = migration.state

    /** Retries a failed migration; a completed migration is not run again. */
    fun retry() = migration.retry()
}
