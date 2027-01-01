package io.github.sckrat.openscl4.features.modular

import androidx.annotation.StringRes
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.migration.LegacyProfileMigrationFailure
import io.github.sckrat.openscl4.features.migration.LegacyProfileMigrationResult
import io.github.sckrat.openscl4.features.migration.LegacyProfileMigrationState

/** Resource of the connection status line. */
@StringRes
internal fun SessionConnection.statusRes(): Int = when (this) {
    is SessionConnection.Connecting -> R.string.session_status_connecting
    is SessionConnection.Ready -> R.string.session_status_connected
    is SessionConnection.Reconnecting -> R.string.session_status_reconnecting
    is SessionConnection.ReadOnly -> R.string.session_status_read_only
    is SessionConnection.PoweringOff -> R.string.session_status_powering_off
    is SessionConnection.PoweredOff -> R.string.session_status_powered_off
    is SessionConnection.Closed -> R.string.session_status_closed
    is SessionConnection.Failed -> R.string.session_status_failed
}

/** Resource of the failure summary of a connection. */
@StringRes
internal fun SessionConnection.failureRes(): Int? = when (this) {
    is SessionConnection.Reconnecting -> failure.summaryRes()
    is SessionConnection.Failed -> failure.summaryRes()
    else -> null
}

/** Resource of a read-only reason. */
@StringRes
internal fun SessionReadOnlyReason.summaryRes(): Int = when (this) {
    SessionReadOnlyReason.UNKNOWN_IDENTITY -> R.string.session_read_only_unknown_identity
    SessionReadOnlyReason.AMBIGUOUS_MODEL -> R.string.session_read_only_ambiguous_model
    SessionReadOnlyReason.INCOMPATIBLE_STATE -> R.string.session_read_only_incompatible_state
}

/** Resource of a typed session failure. */
@StringRes
internal fun SessionFailure.summaryRes(): Int = when (this) {
    is SessionFailure.Transport -> when (failure) {
        SessionTransportFailure.DISCONNECTED -> R.string.session_failure_disconnected
        SessionTransportFailure.ACCESS_DENIED -> R.string.session_failure_access_denied
        else -> R.string.session_failure_transport
    }

    is SessionFailure.Timeout -> R.string.session_failure_timeout

    is SessionFailure.Encode -> R.string.session_failure_encode

    is SessionFailure.Model -> R.string.session_failure_model

    is SessionFailure.Closed -> R.string.session_failure_closed
}

/** Resource of the I/O stage in a transport or timeout failure. */
@StringRes
internal fun SessionIoStage.summaryRes(): Int = when (this) {
    SessionIoStage.CONNECT -> R.string.session_stage_connect
    SessionIoStage.SEND -> R.string.session_stage_send
    SessionIoStage.RECEIVE -> R.string.session_stage_receive
    SessionIoStage.CLOSE -> R.string.session_stage_close
}

/** Resource of a sound mode. */
@StringRes
internal fun SessionMode.summaryRes(): Int = when (this) {
    SessionMode.NORMAL -> R.string.session_mode_normal
    SessionMode.NOISE_CANCELING -> R.string.session_mode_noise_canceling
    SessionMode.TRANSPARENCY -> R.string.session_mode_transparency
    SessionMode.AIRPLANE_MODE -> R.string.session_mode_airplane
}

/** Resource of the outcome line of one write. */
@StringRes
internal fun SessionWriteOutcome.summaryRes(): Int = when (this) {
    is SessionWriteOutcome.Applied -> R.string.session_write_applied
    is SessionWriteOutcome.AlreadyInState -> R.string.session_write_already_in_state
    is SessionWriteOutcome.Accepted -> R.string.session_write_accepted
    is SessionWriteOutcome.Rejected -> R.string.session_write_rejected
    is SessionWriteOutcome.Failed -> R.string.session_write_failed
    is SessionWriteOutcome.SleepAudioPartial -> R.string.session_write_sleep_audio_partial
    is SessionWriteOutcome.SleepAudioMismatch -> R.string.session_write_sleep_audio_mismatch
    is SessionWriteOutcome.UnsupportedOutcome -> R.string.session_write_unsupported
}

/** Resource of the typed cause of a refused write. */
@StringRes
internal fun SessionRejection.summaryRes(): Int = when (this) {
    SessionRejection.NOT_READY,
    SessionRejection.QUEUE_FULL,
    SessionRejection.EXPIRED_IN_QUEUE,
    -> R.string.session_rejection_not_ready

    SessionRejection.CLOSED -> R.string.session_rejection_closed

    SessionRejection.READ_ONLY -> R.string.session_rejection_read_only

    SessionRejection.UNSUPPORTED_SETTING,
    SessionRejection.UNAVAILABLE_SETTING,
    SessionRejection.INVALID_VALUE,
    -> R.string.session_rejection_unsupported

    SessionRejection.UNCONFIRMED_ACTION,
    SessionRejection.PEER_LIST_UNAVAILABLE,
    SessionRejection.PEER_NOT_FOUND,
    -> R.string.session_rejection_unconfirmed

    SessionRejection.UNSUPPORTED_SOUND_MODE -> R.string.session_rejection_sound_mode

    SessionRejection.STALE_SESSION -> R.string.session_rejection_stale_session

    SessionRejection.STALE_REVISION -> R.string.session_rejection_stale_revision

    SessionRejection.STALE_STORED_PRESET -> R.string.session_rejection_stale_stored_preset
}

/** Resource of the typed cause of a failed write. */
@StringRes
internal fun SessionCommandFailure.summaryRes(): Int = when (this) {
    is SessionCommandFailure.Session -> failure.summaryRes()

    is SessionCommandFailure.ReadTimeout -> R.string.session_failure_timeout

    is SessionCommandFailure.Disconnected -> R.string.session_failure_disconnected

    is SessionCommandFailure.ConfirmationInterrupted -> R.string.session_write_unconfirmed

    is SessionCommandFailure.PeerListChanged -> R.string.modular_peer_list_changed

    is SessionCommandFailure.PeerListMismatch -> R.string.modular_peer_list_mismatch

    is SessionCommandFailure.PeerListUnavailable -> R.string.modular_peer_list_unavailable

    is SessionCommandFailure.EqualizerMismatch -> R.string.modular_equalizer_read_back_mismatch

    is SessionCommandFailure.Unconfirmed -> R.string.session_write_unconfirmed

    is SessionCommandFailure.AcknowledgementAmbiguous ->
        R.string.session_write_acknowledgement_ambiguous

    is SessionCommandFailure.Rejected -> reason.summaryRes()

    is SessionCommandFailure.PresetStopped -> when (reason) {
        SessionPresetStopReason.ReadBackMismatch -> R.string.modular_preset_stop_read_back_mismatch

        is SessionPresetStopReason.ConfirmationInterrupted ->
            R.string.modular_preset_stop_interrupted
    }
}

/** Resource of why a setting cannot be written in the confirmed state. */
@StringRes
internal fun SessionAvailability.summaryRes(): Int? = when (this) {
    is SessionAvailability.Available -> null
    is SessionAvailability.ReadOnly -> reason.summaryRes()
    is SessionAvailability.Unavailable -> reason.summaryRes()
}

/** Resource of one availability reason. */
@StringRes
internal fun SessionAvailabilityReason.summaryRes(): Int = when (this) {
    SessionAvailabilityReason.MODEL_WITHOUT_WRITE -> R.string.session_availability_model_without_write

    SessionAvailabilityReason.NOT_REPORTED -> R.string.session_availability_not_reported

    SessionAvailabilityReason.WRITE_NOT_ADMITTED ->
        R.string.session_availability_write_not_admitted

    SessionAvailabilityReason.REQUIRES_BOTH_EARBUDS ->
        R.string.setting_availability_requires_both_earbuds

    SessionAvailabilityReason.NO_READ_BACK -> R.string.setting_availability_no_read_back

    SessionAvailabilityReason.NO_DEVICE_STATE -> R.string.setting_availability_no_device_state
}

/** Resource of a mode code stored in a persisted surface state. */
@StringRes
internal fun modularModeSummaryRes(modeCode: String): Int? = SessionMode.entries
    .firstOrNull { it.name == modeCode }
    ?.summaryRes()

/** Resource of a typed lifecycle failure of a session operation. */
@StringRes
internal fun SessionOperationError.summaryRes(): Int = when (this) {
    SessionOperationError.ALREADY_OPEN -> R.string.session_error_already_open

    SessionOperationError.NOT_OPEN -> R.string.session_error_not_open

    SessionOperationError.NOT_READY -> R.string.session_error_not_ready

    SessionOperationError.RUNTIME_UNAVAILABLE -> R.string.session_error_runtime_unavailable

    SessionOperationError.CLOSE_FAILED -> R.string.session_error_close_failed

    SessionOperationError.SOUND_MODE_UNAVAILABLE ->
        R.string.session_error_sound_mode_unavailable

    SessionOperationError.SOUND_MODE_UNSUPPORTED ->
        R.string.session_error_sound_mode_unsupported

    SessionOperationError.PROFILE_STORE_UNAVAILABLE ->
        R.string.session_error_profile_store_unavailable

    SessionOperationError.PROFILE_STORE_REVISION_EXHAUSTED ->
        R.string.session_error_profile_store_revision_exhausted

    SessionOperationError.STORED_PRESET_NOT_FOUND ->
        R.string.session_error_stored_preset_not_found

    SessionOperationError.STORED_PRESET_MODEL_MISMATCH ->
        R.string.session_error_stored_preset_model_mismatch

    SessionOperationError.LOCAL_STORAGE_UNAVAILABLE ->
        R.string.session_error_local_storage_unavailable
}

/** Resource of the 1.x profile migration status line. */
@StringRes
internal fun LegacyProfileMigrationState.summaryRes(): Int = when (this) {
    LegacyProfileMigrationState.NotStarted,
    LegacyProfileMigrationState.Running,
    -> R.string.session_migration_running

    LegacyProfileMigrationState.NotNeeded -> R.string.session_migration_not_needed

    is LegacyProfileMigrationState.Completed -> when (result) {
        LegacyProfileMigrationResult.IMPORTED -> R.string.session_migration_imported
        LegacyProfileMigrationResult.ALREADY_ACTIVE -> R.string.session_migration_already_active
    }

    is LegacyProfileMigrationState.Failed -> R.string.session_migration_failed
}

/** Resource of a typed local profile read-out failure. */
@StringRes
internal fun SessionProfileStoreFailure.summaryRes(): Int = when (this) {
    SessionProfileStoreFailure.UNREADABLE -> R.string.modular_profile_store_unreadable
    SessionProfileStoreFailure.UNSUPPORTED_VERSION -> R.string.modular_profile_store_unsupported_version
    SessionProfileStoreFailure.INVALID_DATA -> R.string.modular_profile_store_invalid_data
}

/** Resource of the typed cause of an unreadable migrated preset library. */
@StringRes
internal fun StoredQuickPresetFailure.summaryRes(): Int = when (this) {
    StoredQuickPresetFailure.MISSING -> R.string.session_presets_failure_missing

    StoredQuickPresetFailure.UNREADABLE -> R.string.session_presets_failure_unreadable

    StoredQuickPresetFailure.UNSUPPORTED_VERSION ->
        R.string.session_presets_failure_unsupported_version

    StoredQuickPresetFailure.INVALID_DATA -> R.string.session_presets_failure_invalid_data

    StoredQuickPresetFailure.MIGRATION_INCOMPLETE ->
        R.string.session_presets_failure_migration_incomplete

    StoredQuickPresetFailure.UNEXPECTED -> R.string.session_presets_failure_unexpected
}

/** Resource of the typed cause of a failed 1.x profile migration. */
@StringRes
internal fun LegacyProfileMigrationFailure.summaryRes(): Int = when (this) {
    LegacyProfileMigrationFailure.DATABASE_AMBIGUOUS -> R.string.saved_database_ambiguous

    LegacyProfileMigrationFailure.DATABASE_INVALID -> R.string.saved_database_invalid

    LegacyProfileMigrationFailure.DATABASE_IO -> R.string.saved_database_io

    LegacyProfileMigrationFailure.PATHS_OVERLAP -> R.string.session_migration_failure_paths_overlap

    LegacyProfileMigrationFailure.IO -> R.string.session_migration_failure_io

    LegacyProfileMigrationFailure.LEGACY_DATABASE ->
        R.string.session_migration_failure_legacy_database

    LegacyProfileMigrationFailure.INVALID_LEGACY_RECORD ->
        R.string.session_migration_failure_invalid_legacy_record

    LegacyProfileMigrationFailure.STORE_UNREADABLE ->
        R.string.session_migration_failure_store_unreadable

    LegacyProfileMigrationFailure.UNSUPPORTED_STORE_VERSION ->
        R.string.session_migration_failure_unsupported_store_version

    LegacyProfileMigrationFailure.INVALID_STORE_DATA ->
        R.string.session_migration_failure_invalid_store_data

    LegacyProfileMigrationFailure.STORE_IO -> R.string.session_migration_failure_store_io

    LegacyProfileMigrationFailure.STORE_REVISION_EXHAUSTED ->
        R.string.session_migration_failure_store_revision_exhausted

    LegacyProfileMigrationFailure.MIGRATION_MARKER_INVALID ->
        R.string.session_migration_failure_marker_invalid

    LegacyProfileMigrationFailure.MIGRATION_MARKER_UNSUPPORTED ->
        R.string.session_migration_failure_marker_unsupported

    LegacyProfileMigrationFailure.MIGRATION_MARKER_IO ->
        R.string.session_migration_failure_marker_io

    LegacyProfileMigrationFailure.UNEXPECTED -> R.string.session_migration_failure_unexpected
}
