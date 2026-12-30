package com.oppzippy.openscq30.features.modular

import androidx.annotation.StringRes
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.migration.LegacyProfileMigrationFailure
import com.oppzippy.openscq30.features.migration.LegacyProfileMigrationResult
import com.oppzippy.openscq30.features.migration.LegacyProfileMigrationState

/** Resource of the connection status line. */
@StringRes
internal fun ModularPilotConnection.statusRes(): Int = when (this) {
    is ModularPilotConnection.Connecting -> R.string.modular_pilot_status_connecting
    is ModularPilotConnection.Ready -> R.string.modular_pilot_status_connected
    is ModularPilotConnection.Reconnecting -> R.string.modular_pilot_status_reconnecting
    is ModularPilotConnection.ReadOnly -> R.string.modular_pilot_status_read_only
    is ModularPilotConnection.PoweringOff -> R.string.modular_pilot_status_powering_off
    is ModularPilotConnection.PoweredOff -> R.string.modular_pilot_status_powered_off
    is ModularPilotConnection.Closed -> R.string.modular_pilot_status_closed
    is ModularPilotConnection.Failed -> R.string.modular_pilot_status_failed
}

/** Resource of the failure summary of a connection. */
@StringRes
internal fun ModularPilotConnection.failureRes(): Int? = when (this) {
    is ModularPilotConnection.Reconnecting -> failure.summaryRes()
    is ModularPilotConnection.Failed -> failure.summaryRes()
    else -> null
}

/** Resource of a read-only reason. */
@StringRes
internal fun ModularPilotReadOnlyReason.summaryRes(): Int = when (this) {
    ModularPilotReadOnlyReason.UNKNOWN_IDENTITY -> R.string.modular_pilot_read_only_unknown_identity
    ModularPilotReadOnlyReason.AMBIGUOUS_MODEL -> R.string.modular_pilot_read_only_ambiguous_model
    ModularPilotReadOnlyReason.INCOMPATIBLE_STATE -> R.string.modular_pilot_read_only_incompatible_state
}

/** Resource of a typed session failure. */
@StringRes
internal fun ModularPilotFailure.summaryRes(): Int = when (this) {
    is ModularPilotFailure.Transport -> when (failure) {
        ModularPilotTransportFailure.DISCONNECTED -> R.string.modular_pilot_failure_disconnected
        ModularPilotTransportFailure.ACCESS_DENIED -> R.string.modular_pilot_failure_access_denied
        else -> R.string.modular_pilot_failure_transport
    }

    is ModularPilotFailure.Timeout -> R.string.modular_pilot_failure_timeout

    is ModularPilotFailure.Encode -> R.string.modular_pilot_failure_encode

    is ModularPilotFailure.Model -> R.string.modular_pilot_failure_model

    is ModularPilotFailure.Closed -> R.string.modular_pilot_failure_closed
}

/** Resource of the I/O stage in a transport or timeout failure. */
@StringRes
internal fun ModularPilotIoStage.summaryRes(): Int = when (this) {
    ModularPilotIoStage.CONNECT -> R.string.modular_pilot_stage_connect
    ModularPilotIoStage.SEND -> R.string.modular_pilot_stage_send
    ModularPilotIoStage.RECEIVE -> R.string.modular_pilot_stage_receive
    ModularPilotIoStage.CLOSE -> R.string.modular_pilot_stage_close
}

/** Resource of a sound mode. */
@StringRes
internal fun ModularPilotMode.summaryRes(): Int = when (this) {
    ModularPilotMode.NORMAL -> R.string.modular_pilot_mode_normal
    ModularPilotMode.NOISE_CANCELING -> R.string.modular_pilot_mode_noise_canceling
    ModularPilotMode.TRANSPARENCY -> R.string.modular_pilot_mode_transparency
    ModularPilotMode.AIRPLANE_MODE -> R.string.modular_pilot_mode_airplane
}

/** Resource of the outcome line of one write. */
@StringRes
internal fun ModularPilotWriteOutcome.summaryRes(): Int = when (this) {
    is ModularPilotWriteOutcome.Applied -> R.string.modular_pilot_write_applied
    is ModularPilotWriteOutcome.AlreadyInState -> R.string.modular_pilot_write_already_in_state
    is ModularPilotWriteOutcome.Accepted -> R.string.modular_pilot_write_accepted
    is ModularPilotWriteOutcome.Rejected -> R.string.modular_pilot_write_rejected
    is ModularPilotWriteOutcome.Failed -> R.string.modular_pilot_write_failed
    is ModularPilotWriteOutcome.SleepAudioPartial -> R.string.modular_pilot_write_sleep_audio_partial
    is ModularPilotWriteOutcome.SleepAudioMismatch -> R.string.modular_pilot_write_sleep_audio_mismatch
    is ModularPilotWriteOutcome.UnsupportedOutcome -> R.string.modular_pilot_write_unsupported
}

/** Resource of the typed cause of a refused write. */
@StringRes
internal fun ModularPilotRejection.summaryRes(): Int = when (this) {
    ModularPilotRejection.NOT_READY,
    ModularPilotRejection.QUEUE_FULL,
    ModularPilotRejection.EXPIRED_IN_QUEUE,
    -> R.string.modular_pilot_rejection_not_ready

    ModularPilotRejection.CLOSED -> R.string.modular_pilot_rejection_closed

    ModularPilotRejection.READ_ONLY -> R.string.modular_pilot_rejection_read_only

    ModularPilotRejection.UNSUPPORTED_SETTING,
    ModularPilotRejection.UNAVAILABLE_SETTING,
    ModularPilotRejection.INVALID_VALUE,
    -> R.string.modular_pilot_rejection_unsupported

    ModularPilotRejection.UNCONFIRMED_ACTION,
    ModularPilotRejection.PEER_LIST_UNAVAILABLE,
    ModularPilotRejection.PEER_NOT_FOUND,
    -> R.string.modular_pilot_rejection_unconfirmed

    ModularPilotRejection.UNSUPPORTED_SOUND_MODE -> R.string.modular_pilot_rejection_sound_mode

    ModularPilotRejection.STALE_SESSION -> R.string.modular_pilot_rejection_stale_session

    ModularPilotRejection.STALE_REVISION -> R.string.modular_pilot_rejection_stale_revision

    ModularPilotRejection.STALE_STORED_PRESET -> R.string.modular_pilot_rejection_stale_stored_preset
}

/** Resource of the typed cause of a failed write. */
@StringRes
internal fun ModularPilotCommandFailure.summaryRes(): Int = when (this) {
    is ModularPilotCommandFailure.Session -> failure.summaryRes()

    is ModularPilotCommandFailure.ReadTimeout -> R.string.modular_pilot_failure_timeout

    is ModularPilotCommandFailure.Disconnected -> R.string.modular_pilot_failure_disconnected

    is ModularPilotCommandFailure.ConfirmationInterrupted -> R.string.modular_pilot_write_unconfirmed

    is ModularPilotCommandFailure.PeerListChanged -> R.string.modular_peer_list_changed

    is ModularPilotCommandFailure.PeerListMismatch -> R.string.modular_peer_list_mismatch

    is ModularPilotCommandFailure.PeerListUnavailable -> R.string.modular_peer_list_unavailable

    is ModularPilotCommandFailure.EqualizerMismatch -> R.string.modular_equalizer_read_back_mismatch

    is ModularPilotCommandFailure.Unconfirmed -> R.string.modular_pilot_write_unconfirmed

    is ModularPilotCommandFailure.AcknowledgementAmbiguous ->
        R.string.modular_pilot_write_acknowledgement_ambiguous

    is ModularPilotCommandFailure.Rejected -> reason.summaryRes()

    is ModularPilotCommandFailure.PresetStopped -> when (reason) {
        ModularPilotPresetStopReason.ReadBackMismatch -> R.string.modular_preset_stop_read_back_mismatch

        is ModularPilotPresetStopReason.ConfirmationInterrupted ->
            R.string.modular_preset_stop_interrupted
    }
}

/** Resource of why a setting cannot be written in the confirmed state. */
@StringRes
internal fun ModularPilotAvailability.summaryRes(): Int? = when (this) {
    is ModularPilotAvailability.Available -> null
    is ModularPilotAvailability.ReadOnly -> reason.summaryRes()
    is ModularPilotAvailability.Unavailable -> reason.summaryRes()
}

/** Resource of one availability reason. */
@StringRes
internal fun ModularPilotAvailabilityReason.summaryRes(): Int = when (this) {
    ModularPilotAvailabilityReason.MODEL_WITHOUT_WRITE -> R.string.modular_pilot_availability_model_without_write

    ModularPilotAvailabilityReason.NOT_REPORTED -> R.string.modular_pilot_availability_not_reported

    ModularPilotAvailabilityReason.WRITE_NOT_ADMITTED ->
        R.string.modular_pilot_availability_write_not_admitted

    ModularPilotAvailabilityReason.REQUIRES_BOTH_EARBUDS ->
        R.string.setting_availability_requires_both_earbuds

    ModularPilotAvailabilityReason.NO_READ_BACK -> R.string.setting_availability_no_read_back

    ModularPilotAvailabilityReason.NO_DEVICE_STATE -> R.string.setting_availability_no_device_state
}

/** Resource of a mode code stored in a persisted surface state. */
@StringRes
internal fun modularModeSummaryRes(modeCode: String): Int? = ModularPilotMode.entries
    .firstOrNull { it.name == modeCode }
    ?.summaryRes()

/** Resource of a typed lifecycle failure of a pilot operation. */
@StringRes
internal fun ModularPilotOperationError.summaryRes(): Int = when (this) {
    ModularPilotOperationError.ALREADY_OPEN -> R.string.modular_pilot_error_already_open

    ModularPilotOperationError.NOT_OPEN -> R.string.modular_pilot_error_not_open

    ModularPilotOperationError.NOT_READY -> R.string.modular_pilot_error_not_ready

    ModularPilotOperationError.RUNTIME_UNAVAILABLE -> R.string.modular_pilot_error_runtime_unavailable

    ModularPilotOperationError.CLOSE_FAILED -> R.string.modular_pilot_error_close_failed

    ModularPilotOperationError.SOUND_MODE_UNAVAILABLE ->
        R.string.modular_pilot_error_sound_mode_unavailable

    ModularPilotOperationError.SOUND_MODE_UNSUPPORTED ->
        R.string.modular_pilot_error_sound_mode_unsupported

    ModularPilotOperationError.PROFILE_STORE_UNAVAILABLE ->
        R.string.modular_pilot_error_profile_store_unavailable

    ModularPilotOperationError.PROFILE_STORE_REVISION_EXHAUSTED ->
        R.string.modular_pilot_error_profile_store_revision_exhausted

    ModularPilotOperationError.STORED_PRESET_NOT_FOUND ->
        R.string.modular_pilot_error_stored_preset_not_found

    ModularPilotOperationError.STORED_PRESET_MODEL_MISMATCH ->
        R.string.modular_pilot_error_stored_preset_model_mismatch

    ModularPilotOperationError.LOCAL_STORAGE_UNAVAILABLE ->
        R.string.modular_pilot_error_local_storage_unavailable
}

/** Resource of the 1.x profile migration status line. */
@StringRes
internal fun LegacyProfileMigrationState.summaryRes(): Int = when (this) {
    LegacyProfileMigrationState.NotStarted,
    LegacyProfileMigrationState.Running,
    -> R.string.modular_pilot_migration_running

    LegacyProfileMigrationState.NotNeeded -> R.string.modular_pilot_migration_not_needed

    is LegacyProfileMigrationState.Completed -> when (result) {
        LegacyProfileMigrationResult.IMPORTED -> R.string.modular_pilot_migration_imported
        LegacyProfileMigrationResult.ALREADY_ACTIVE -> R.string.modular_pilot_migration_already_active
    }

    is LegacyProfileMigrationState.Failed -> R.string.modular_pilot_migration_failed
}

/** Resource of a typed local profile read-out failure. */
@StringRes
internal fun ModularPilotProfileStoreFailure.summaryRes(): Int = when (this) {
    ModularPilotProfileStoreFailure.UNREADABLE -> R.string.modular_profile_store_unreadable
    ModularPilotProfileStoreFailure.UNSUPPORTED_VERSION -> R.string.modular_profile_store_unsupported_version
    ModularPilotProfileStoreFailure.INVALID_DATA -> R.string.modular_profile_store_invalid_data
}

/** Resource of the typed cause of an unreadable migrated preset library. */
@StringRes
internal fun StoredQuickPresetFailure.summaryRes(): Int = when (this) {
    StoredQuickPresetFailure.MISSING -> R.string.modular_pilot_presets_failure_missing

    StoredQuickPresetFailure.UNREADABLE -> R.string.modular_pilot_presets_failure_unreadable

    StoredQuickPresetFailure.UNSUPPORTED_VERSION ->
        R.string.modular_pilot_presets_failure_unsupported_version

    StoredQuickPresetFailure.INVALID_DATA -> R.string.modular_pilot_presets_failure_invalid_data

    StoredQuickPresetFailure.MIGRATION_INCOMPLETE ->
        R.string.modular_pilot_presets_failure_migration_incomplete

    StoredQuickPresetFailure.UNEXPECTED -> R.string.modular_pilot_presets_failure_unexpected
}

/** Resource of the typed cause of a failed 1.x profile migration. */
@StringRes
internal fun LegacyProfileMigrationFailure.summaryRes(): Int = when (this) {
    LegacyProfileMigrationFailure.DATABASE_AMBIGUOUS -> R.string.saved_database_ambiguous

    LegacyProfileMigrationFailure.DATABASE_INVALID -> R.string.saved_database_invalid

    LegacyProfileMigrationFailure.DATABASE_IO -> R.string.saved_database_io

    LegacyProfileMigrationFailure.PATHS_OVERLAP -> R.string.modular_pilot_migration_failure_paths_overlap

    LegacyProfileMigrationFailure.IO -> R.string.modular_pilot_migration_failure_io

    LegacyProfileMigrationFailure.LEGACY_DATABASE ->
        R.string.modular_pilot_migration_failure_legacy_database

    LegacyProfileMigrationFailure.INVALID_LEGACY_RECORD ->
        R.string.modular_pilot_migration_failure_invalid_legacy_record

    LegacyProfileMigrationFailure.STORE_UNREADABLE ->
        R.string.modular_pilot_migration_failure_store_unreadable

    LegacyProfileMigrationFailure.UNSUPPORTED_STORE_VERSION ->
        R.string.modular_pilot_migration_failure_unsupported_store_version

    LegacyProfileMigrationFailure.INVALID_STORE_DATA ->
        R.string.modular_pilot_migration_failure_invalid_store_data

    LegacyProfileMigrationFailure.STORE_IO -> R.string.modular_pilot_migration_failure_store_io

    LegacyProfileMigrationFailure.STORE_REVISION_EXHAUSTED ->
        R.string.modular_pilot_migration_failure_store_revision_exhausted

    LegacyProfileMigrationFailure.MIGRATION_MARKER_INVALID ->
        R.string.modular_pilot_migration_failure_marker_invalid

    LegacyProfileMigrationFailure.MIGRATION_MARKER_UNSUPPORTED ->
        R.string.modular_pilot_migration_failure_marker_unsupported

    LegacyProfileMigrationFailure.MIGRATION_MARKER_IO ->
        R.string.modular_pilot_migration_failure_marker_io

    LegacyProfileMigrationFailure.UNEXPECTED -> R.string.modular_pilot_migration_failure_unexpected
}
