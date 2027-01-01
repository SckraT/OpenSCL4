package io.github.sckrat.openscl4.ui.modular

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.hilt.lifecycle.viewmodel.compose.hiltViewModel
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.migration.LegacyProfileMigrationState
import io.github.sckrat.openscl4.features.migration.MigrationStatusViewModel
import io.github.sckrat.openscl4.features.modular.DemoSessionUiState
import io.github.sckrat.openscl4.features.modular.DemoSessionViewModel
import io.github.sckrat.openscl4.features.modular.SessionAvailability
import io.github.sckrat.openscl4.features.modular.SessionBattery
import io.github.sckrat.openscl4.features.modular.SessionConnection
import io.github.sckrat.openscl4.features.modular.SessionCycle
import io.github.sckrat.openscl4.features.modular.SessionEqualizer
import io.github.sckrat.openscl4.features.modular.SessionFailure
import io.github.sckrat.openscl4.features.modular.SessionModeOption
import io.github.sckrat.openscl4.features.modular.SessionOperationError
import io.github.sckrat.openscl4.features.modular.SessionQuickPreset
import io.github.sckrat.openscl4.features.modular.SessionSnapshot
import io.github.sckrat.openscl4.features.modular.SessionStoredPresetResult
import io.github.sckrat.openscl4.features.modular.SessionToggle
import io.github.sckrat.openscl4.features.modular.SessionWriteOutcome
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetFailure
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetTarget
import io.github.sckrat.openscl4.features.modular.failureRes
import io.github.sckrat.openscl4.features.modular.formatGainTenths
import io.github.sckrat.openscl4.features.modular.summaryRes
import io.github.sckrat.openscl4.ui.sessionConnectionStatusRes
import io.github.sckrat.openscl4.ui.sessionSnapshotPresentation
import io.github.sckrat.openscl4.ui.showPhoneLinkBanner

/**
 * Demo screen of the modular session.
 *
 * The screen only renders the service state; the session itself is owned by `ModularDeviceService` and
 * survives the screen being left. Setting controls are enabled only from the write admission the shared
 * state projection carries, and every action renders the session's typed result instead of assuming that
 * the requested value was applied.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DemoSessionScreen(
    onBackClick: () -> Unit,
    viewModel: DemoSessionViewModel = hiltViewModel(),
    migrationViewModel: MigrationStatusViewModel = hiltViewModel(),
) {
    val state by viewModel.uiState.collectAsState()
    val migration by migrationViewModel.state.collectAsState()
    DisposableEffect(Unit) {
        onDispose { viewModel.onScreenLeft() }
    }
    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        topBar = {
            TopAppBar(
                title = {
                    Text(
                        stringResource(R.string.demo_title),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.background,
                ),
                navigationIcon = {
                    IconButton(onClick = onBackClick) {
                        Icon(
                            painterResource(R.drawable.arrow_back_24px),
                            contentDescription = stringResource(R.string.back),
                        )
                    }
                },
            )
        },
    ) { innerPadding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(innerPadding),
            contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 8.dp, bottom = 32.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            if (state.awaitingAudioProfile ||
                showPhoneLinkBanner(state.view.connection, state.phoneLinkBlocked, state.phoneLinkSyncing)
            ) {
                item { PhoneLinkBanner(syncing = !state.awaitingAudioProfile && state.phoneLinkSyncing) }
            }
            item { StatusCard(state) }
            item {
                MigrationCard(
                    state = migration,
                    onRetry = migrationViewModel::retry,
                )
            }
            item {
                ModeCard(
                    state = state,
                    onChangeMode = viewModel::setSoundMode,
                    onChangeAndRestore = viewModel::changeModeAndRestore,
                )
            }
            item { SnapshotCard(state.snapshot, state.phoneLinkBlocked) }
            item {
                EqualizerCard(
                    equalizer = state.snapshot?.equalizer,
                    writable = state.canChangeEqualizer,
                    onChangeAndRestore = viewModel::changeEqualizerAndRestore,
                )
            }
            item {
                LdacCard(
                    ldac = state.snapshot?.ldac,
                    writable = state.canToggleLdac,
                    onToggle = viewModel::toggleLdac,
                )
            }
            item {
                QuickPresetCard(
                    preset = state.quickPreset,
                    result = state.quickPresetResult,
                    canCapture = state.canCaptureQuickPreset,
                    canApply = state.canApplyQuickPreset,
                    onCapture = viewModel::captureQuickPreset,
                    onApply = viewModel::applyQuickPreset,
                )
            }
            if (state.showsStoredPresetCard) {
                item {
                    StoredPresetsCard(
                        presets = state.storedPresetTargets,
                        failure = state.storedPresetsFailure,
                        result = state.storedPresetResult,
                        canApply = state.canApplyStoredPreset,
                        onApplyStoredQuickPreset = viewModel::applyStoredQuickPreset,
                    )
                }
            }
            item {
                WriteResultCard(
                    lastWrite = state.lastWrite,
                    cycle = state.cycle,
                    equalizerCycle = state.equalizerCycle,
                )
            }
            state.operationError?.let { error ->
                item { OperationErrorCard(error) }
            }
            item {
                Actions(
                    state = state,
                    onOpenSession = viewModel::openSession,
                    onRetrySession = viewModel::retrySession,
                    onCloseSession = viewModel::closeSession,
                )
            }
        }
    }
}

@Composable
private fun PhoneLinkBanner(syncing: Boolean) {
    Surface(
        color = if (syncing) {
            MaterialTheme.colorScheme.secondaryContainer
        } else {
            MaterialTheme.colorScheme.errorContainer
        },
        contentColor = if (syncing) {
            MaterialTheme.colorScheme.onSecondaryContainer
        } else {
            MaterialTheme.colorScheme.onErrorContainer
        },
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(
            stringResource(
                if (syncing) R.string.modular_phone_link_syncing else R.string.modular_phone_link_not_linked,
            ),
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}

@Composable
private fun StatusCard(state: DemoSessionUiState) {
    val connection = state.view.connection
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                stringResource(R.string.session_connection_label),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.primary,
            )
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (state.busy) {
                    CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                }
                Text(
                    stringResource(
                        sessionConnectionStatusRes(
                            connection,
                            state.phoneLinkBlocked,
                            state.phoneLinkSyncing,
                        ),
                    ),
                    style = MaterialTheme.typography.titleMedium,
                )
            }
            if (connection is SessionConnection.ReadOnly) {
                Text(
                    stringResource(connection.reason.summaryRes()),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            connection.failureRes()?.let { failureRes ->
                Text(
                    stringResource(failureRes),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.error,
                )
            }
            if (connection is SessionConnection.Reconnecting) {
                FailureStage(connection.failure)
            }
            if (connection is SessionConnection.Failed) {
                FailureStage(connection.failure)
            }
        }
    }
}

/**
 * The first-launch 1.x profile migration.
 *
 * The card renders the shared migration's outcome: a failure keeps the 1.x data
 * and offers the explicit Retry action, and a completed migration says which
 * snapshot is active instead of repeating the import.
 */
@Composable
private fun MigrationCard(state: LegacyProfileMigrationState, onRetry: () -> Unit) {
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SectionTitle(stringResource(R.string.session_migration_section))
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (state is LegacyProfileMigrationState.Running) {
                    CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                }
                Text(
                    stringResource(state.summaryRes()),
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
            if (state is LegacyProfileMigrationState.Failed) {
                Text(
                    stringResource(state.failure.summaryRes()),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                )
                Button(
                    onClick = onRetry,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) {
                    Text(stringResource(R.string.session_migration_retry))
                }
            }
        }
    }
}

/**
 * The quick presets migrated from 1.x, resolved by the confirmed model and the
 * identity of the listed record; applying one reports the session's typed result and the
 * number of 1.x fields outside the session projection that stay in the store.
 */
@Composable
private fun StoredPresetsCard(
    presets: List<StoredQuickPresetTarget>,
    failure: StoredQuickPresetFailure?,
    result: SessionStoredPresetResult?,
    canApply: Boolean,
    onApplyStoredQuickPreset: (StoredQuickPresetTarget) -> Unit,
) {
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            SectionTitle(stringResource(R.string.demo_stored_presets_section))
            if (failure != null) {
                Text(
                    stringResource(
                        R.string.demo_stored_presets_failure,
                        stringResource(failure.summaryRes()),
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                )
            }
            presets.forEach { target ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        modifier = Modifier.weight(1f),
                        text = target.name,
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    OutlinedButton(
                        onClick = { onApplyStoredQuickPreset(target) },
                        enabled = canApply,
                        modifier = Modifier.heightIn(min = 48.dp),
                    ) {
                        Text(stringResource(R.string.demo_stored_preset_apply))
                    }
                }
            }
            result?.let { stored ->
                WriteResultRow(stringResource(R.string.demo_stored_preset_result), stored.outcome)
                if (stored.omittedFields > 0) {
                    Text(
                        stringResource(
                            R.string.demo_stored_preset_omitted,
                            stored.omittedFields,
                        ),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

@Composable
private fun FailureStage(failure: SessionFailure) {
    val stage = when (failure) {
        is SessionFailure.Transport -> failure.stage
        is SessionFailure.Timeout -> failure.stage
        else -> null
    } ?: return
    Text(
        stringResource(R.string.session_failure_stage, stringResource(stage.summaryRes())),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun ModeCard(
    state: DemoSessionUiState,
    onChangeMode: (SessionModeOption) -> Unit,
    onChangeAndRestore: () -> Unit,
) {
    val snapshot = state.snapshot ?: return
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            SectionTitle(stringResource(R.string.session_mode_section))
            if (snapshot.modeOptions.isEmpty()) {
                AvailabilityText(snapshot.modeAvailability)
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    snapshot.modeOptions.forEach { option ->
                        OutlinedButton(
                            onClick = { onChangeMode(option) },
                            enabled = state.canChangeMode,
                            modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                        ) {
                            Text(stringResource(option.mode.summaryRes()), maxLines = 1)
                        }
                    }
                }
                if (state.canChangeMode) {
                    Button(
                        onClick = onChangeAndRestore,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                    ) {
                        Text(stringResource(R.string.demo_change_and_restore))
                    }
                } else {
                    AvailabilityText(snapshot.modeAvailability)
                }
            }
        }
    }
}

@Composable
private fun SnapshotCard(snapshot: SessionSnapshot?, phoneLinkBlocked: Boolean) {
    if (snapshot == null) {
        Text(
            stringResource(R.string.session_no_snapshot),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        return
    }
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        modifier = Modifier.fillMaxWidth(),
    ) {
        val presentation = sessionSnapshotPresentation(phoneLinkBlocked)
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            SectionTitle(
                stringResource(
                    if (presentation.showStaleStateNotice) {
                        R.string.session_last_confirmed_state
                    } else {
                        R.string.session_confirmed_state
                    },
                ),
            )
            if (presentation.showStaleStateNotice) {
                Text(
                    stringResource(R.string.modular_phone_link_stale_values),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            LabeledValue(stringResource(R.string.session_model), snapshot.model)
            if (presentation.showFirmware) {
                snapshot.firmware?.let { firmware ->
                    LabeledValue(stringResource(R.string.session_firmware), firmware)
                }
            }
            snapshot.mode?.let { mode ->
                LabeledValue(
                    stringResource(R.string.session_current_mode),
                    stringResource(mode.summaryRes()),
                )
            }
            if (presentation.showBatteries) {
                BatteryRows(snapshot.battery)
            }
            if (presentation.showCharging && snapshot.charging == true) {
                LabeledValue(
                    stringResource(R.string.session_battery),
                    stringResource(R.string.session_charging),
                )
            }
        }
    }
}

@Composable
private fun EqualizerCard(equalizer: SessionEqualizer?, writable: Boolean, onChangeAndRestore: () -> Unit) {
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            SectionTitle(stringResource(R.string.session_equalizer_section))
            if (equalizer == null) {
                Text(
                    stringResource(R.string.session_equalizer_absent),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else {
                Text(
                    stringResource(
                        R.string.session_equalizer_summary,
                        equalizer.gainsTenths.size,
                        equalizer.presetId,
                    ),
                    style = MaterialTheme.typography.bodyMedium,
                )
                Text(
                    stringResource(
                        R.string.session_equalizer_gains,
                        equalizer.gainsTenths.joinToString(" · ") { formatGainTenths(it) },
                    ),
                    style = MaterialTheme.typography.bodyMedium,
                )
                if (writable) {
                    Button(
                        onClick = onChangeAndRestore,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                    ) {
                        Text(stringResource(R.string.demo_change_equalizer_and_restore))
                    }
                } else {
                    AvailabilityText(equalizer.availability)
                }
            }
        }
    }
}

@Composable
private fun LdacCard(ldac: SessionToggle?, writable: Boolean, onToggle: () -> Unit) {
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            SectionTitle(stringResource(R.string.session_ldac_section))
            if (ldac == null) {
                Text(
                    stringResource(R.string.session_ldac_absent),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else {
                LabeledValue(
                    stringResource(R.string.session_ldac_section),
                    stringResource(
                        if (ldac.enabled) {
                            R.string.session_ldac_on
                        } else {
                            R.string.session_ldac_off
                        },
                    ),
                )
                if (writable) {
                    OutlinedButton(
                        onClick = onToggle,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                    ) {
                        Text(stringResource(R.string.demo_ldac_toggle))
                    }
                } else {
                    AvailabilityText(ldac.availability)
                }
            }
        }
    }
}

@Composable
private fun QuickPresetCard(
    preset: SessionQuickPreset?,
    result: SessionWriteOutcome?,
    canCapture: Boolean,
    canApply: Boolean,
    onCapture: () -> Unit,
    onApply: () -> Unit,
) {
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            SectionTitle(stringResource(R.string.demo_quick_preset_section))
            if (preset == null) {
                Text(
                    stringResource(R.string.demo_quick_preset_none),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else {
                Text(
                    stringResource(R.string.demo_quick_preset_captured, description(preset)),
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    onClick = onCapture,
                    enabled = canCapture,
                    modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                ) {
                    Text(stringResource(R.string.demo_quick_preset_capture), maxLines = 1)
                }
                Button(
                    onClick = onApply,
                    enabled = canApply,
                    modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                ) {
                    Text(stringResource(R.string.demo_quick_preset_apply), maxLines = 1)
                }
            }
            result?.let { WriteResultRow(stringResource(R.string.demo_action_result), it) }
        }
    }
}

@Composable
private fun description(preset: SessionQuickPreset): String = when {
    preset.mode != null && preset.equalizer != null -> stringResource(
        R.string.demo_quick_preset_mode_and_equalizer,
        stringResource(preset.mode.mode.summaryRes()),
    )

    preset.mode != null -> stringResource(
        R.string.demo_quick_preset_mode_only,
        stringResource(preset.mode.mode.summaryRes()),
    )

    else -> stringResource(R.string.demo_quick_preset_equalizer_only)
}

@Composable
private fun WriteResultCard(lastWrite: SessionWriteOutcome?, cycle: SessionCycle?, equalizerCycle: SessionCycle?) {
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SectionTitle(stringResource(R.string.demo_write_result))
            when {
                // The action that ran last is the one the screen shows; a previous cycle result is cleared
                // when a new action starts, so a refusal of a single write is never hidden behind it.
                lastWrite != null ->
                    WriteResultRow(stringResource(R.string.demo_action_result), lastWrite)

                cycle != null || equalizerCycle != null -> {
                    val results = cycle ?: requireNotNull(equalizerCycle)
                    WriteResultRow(stringResource(R.string.demo_changed), results.changed)
                    HorizontalDivider(color = MaterialTheme.colorScheme.surfaceContainer)
                    WriteResultRow(stringResource(R.string.demo_restored), results.restored)
                }

                else -> Text(
                    stringResource(R.string.demo_no_write),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun WriteResultRow(label: String, outcome: SessionWriteOutcome) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        LabeledValue(label, stringResource(outcome.summaryRes()))
        val detail = when (outcome) {
            is SessionWriteOutcome.Rejected -> stringResource(outcome.reason.summaryRes())

            is SessionWriteOutcome.Failed -> stringResource(outcome.failure.summaryRes())

            is SessionWriteOutcome.SleepAudioPartial -> stringResource(outcome.failure.summaryRes())

            is SessionWriteOutcome.SleepAudioMismatch -> null

            is SessionWriteOutcome.Applied -> outcome.snapshot.mode?.let {
                stringResource(it.summaryRes())
            }

            is SessionWriteOutcome.AlreadyInState -> outcome.snapshot.mode?.let {
                stringResource(it.summaryRes())
            }

            is SessionWriteOutcome.Accepted -> outcome.snapshot.mode?.let {
                stringResource(it.summaryRes())
            }

            is SessionWriteOutcome.UnsupportedOutcome -> null
        }
        detail?.let {
            Text(
                it,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun BatteryRows(battery: SessionBattery) {
    val rows = listOfNotNull(
        battery.left?.let { stringResource(R.string.session_battery_left) to it },
        battery.right?.let { stringResource(R.string.session_battery_right) to it },
        battery.case?.let { stringResource(R.string.session_battery_case) to it },
        battery.device?.let { stringResource(R.string.session_battery_device) to it },
    )
    if (rows.isEmpty()) {
        return
    }
    LabeledValue(
        stringResource(R.string.session_battery),
        rows.joinToString(" · ") { (label, level) ->
            "$label $level%"
        },
    )
}

@Composable
private fun OperationErrorCard(error: SessionOperationError) {
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.errorContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
                stringResource(R.string.session_operation_error),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onErrorContainer,
            )
            Text(
                stringResource(error.summaryRes()),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onErrorContainer,
            )
        }
    }
}

@Composable
private fun Actions(
    state: DemoSessionUiState,
    onOpenSession: () -> Unit,
    onRetrySession: () -> Unit,
    onCloseSession: () -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        when {
            // The coordinator ended the recovery window: the typed cause is on the status card and the
            // user restarts the session from here.
            state.canRetry -> {
                Button(
                    onClick = onRetrySession,
                    enabled = !state.busy,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) {
                    Text(stringResource(R.string.sound_device_bluetooth_retry))
                }
                OutlinedButton(
                    onClick = onCloseSession,
                    enabled = !state.busy,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) {
                    Text(stringResource(R.string.demo_close_session))
                }
            }

            state.isClosed -> {
                Button(
                    onClick = onOpenSession,
                    enabled = !state.busy,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) {
                    Text(stringResource(R.string.demo_open_session))
                }
            }

            else -> {
                OutlinedButton(
                    onClick = onCloseSession,
                    enabled = !state.busy,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) {
                    Text(stringResource(R.string.demo_close_session))
                }
            }
        }
    }
}

@Composable
private fun SectionTitle(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.primary,
    )
}

@Composable
private fun AvailabilityText(availability: SessionAvailability) {
    val reason = availability.summaryRes() ?: return
    Text(
        stringResource(R.string.session_setting_read_only, stringResource(reason)),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun LabeledValue(label: String, value: String) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            label,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Spacer(Modifier.weight(1f))
        Text(value, style = MaterialTheme.typography.bodyMedium)
    }
}
