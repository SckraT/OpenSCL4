package com.oppzippy.openscq30.ui.modular

import androidx.compose.foundation.background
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
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.modular.ModularPilotBattery
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotCycle
import com.oppzippy.openscq30.features.modular.ModularPilotFailure
import com.oppzippy.openscq30.features.modular.ModularPilotOperationError
import com.oppzippy.openscq30.features.modular.ModularPilotSnapshot
import com.oppzippy.openscq30.features.modular.ModularPilotUiState
import com.oppzippy.openscq30.features.modular.ModularPilotViewModel
import com.oppzippy.openscq30.features.modular.ModularPilotWriteOutcome
import com.oppzippy.openscq30.features.modular.failureRes
import com.oppzippy.openscq30.features.modular.statusRes
import com.oppzippy.openscq30.features.modular.summaryRes

/**
 * Pilot screen of the modular session.
 *
 * The screen only renders the service state; the session itself is owned by `ModularDeviceService` and
 * survives the screen being left.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ModularPilotScreen(onBackClick: () -> Unit, viewModel: ModularPilotViewModel = hiltViewModel()) {
    val state by viewModel.uiState.collectAsState()
    DisposableEffect(Unit) {
        onDispose { viewModel.onScreenLeft() }
    }
    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        topBar = {
            TopAppBar(
                title = {
                    Text(
                        stringResource(R.string.modular_pilot_title),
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
            item { StatusCard(state) }
            item { SnapshotCard(state.snapshot()) }
            item { WriteResultCard(state.cycle) }
            state.operationError?.let { error ->
                item { OperationErrorCard(error) }
            }
            item {
                Actions(
                    state = state,
                    onOpenSession = viewModel::openSession,
                    onRetrySession = viewModel::retrySession,
                    onChangeMode = viewModel::changeModeAndRestore,
                    onCloseSession = viewModel::closeSession,
                )
            }
        }
    }
}

@Composable
private fun StatusCard(state: ModularPilotUiState) {
    val connection = state.view.connection
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                stringResource(R.string.modular_pilot_connection_label),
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
                    stringResource(connection.statusRes()),
                    style = MaterialTheme.typography.titleMedium,
                )
            }
            if (connection is ModularPilotConnection.ReadOnly) {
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
            if (connection is ModularPilotConnection.Reconnecting) {
                FailureStage(connection.failure)
            }
            if (connection is ModularPilotConnection.Failed) {
                FailureStage(connection.failure)
            }
        }
    }
}

@Composable
private fun FailureStage(failure: ModularPilotFailure) {
    val stage = when (failure) {
        is ModularPilotFailure.Transport -> failure.stage
        is ModularPilotFailure.Timeout -> failure.stage
        else -> null
    } ?: return
    Text(
        stringResource(R.string.modular_pilot_failure_stage, stringResource(stage.summaryRes())),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun SnapshotCard(snapshot: ModularPilotSnapshot?) {
    if (snapshot == null) {
        Text(
            stringResource(R.string.modular_pilot_no_snapshot),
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
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(
                stringResource(R.string.modular_pilot_confirmed_state),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.primary,
            )
            LabeledValue(
                stringResource(R.string.modular_pilot_model),
                snapshot.model,
            )
            snapshot.firmware?.let { firmware ->
                LabeledValue(stringResource(R.string.modular_pilot_firmware), firmware)
            }
            snapshot.mode?.let { mode ->
                LabeledValue(
                    stringResource(R.string.modular_pilot_current_mode),
                    stringResource(mode.summaryRes()),
                )
            }
            BatteryRows(snapshot.battery)
            if (snapshot.charging == true) {
                LabeledValue(
                    stringResource(R.string.modular_pilot_battery),
                    stringResource(R.string.modular_pilot_charging),
                )
            }
        }
    }
}

@Composable
private fun BatteryRows(battery: ModularPilotBattery) {
    val rows = listOfNotNull(
        battery.left?.let { stringResource(R.string.modular_pilot_battery_left) to it },
        battery.right?.let { stringResource(R.string.modular_pilot_battery_right) to it },
        battery.case?.let { stringResource(R.string.modular_pilot_battery_case) to it },
        battery.device?.let { stringResource(R.string.modular_pilot_battery_device) to it },
    )
    if (rows.isEmpty()) {
        return
    }
    LabeledValue(
        stringResource(R.string.modular_pilot_battery),
        rows.joinToString(" · ") { (label, level) ->
            "$label $level%"
        },
    )
}

@Composable
private fun WriteResultCard(cycle: ModularPilotCycle?) {
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
                stringResource(R.string.modular_pilot_write_result),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.primary,
            )
            if (cycle == null) {
                Text(
                    stringResource(R.string.modular_pilot_no_write),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                return@Column
            }
            WriteResultRow(stringResource(R.string.modular_pilot_changed), cycle.changed)
            HorizontalDivider(color = MaterialTheme.colorScheme.surfaceContainer)
            WriteResultRow(stringResource(R.string.modular_pilot_restored), cycle.restored)
        }
    }
}

@Composable
private fun WriteResultRow(label: String, outcome: ModularPilotWriteOutcome) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        LabeledValue(label, stringResource(outcome.summaryRes()))
        val detail = when (outcome) {
            is ModularPilotWriteOutcome.Rejected -> stringResource(outcome.reason.summaryRes())

            is ModularPilotWriteOutcome.Failed -> stringResource(outcome.failure.summaryRes())

            is ModularPilotWriteOutcome.Applied -> outcome.snapshot.mode?.let {
                stringResource(it.summaryRes())
            }

            is ModularPilotWriteOutcome.AlreadyInState -> outcome.snapshot.mode?.let {
                stringResource(it.summaryRes())
            }

            is ModularPilotWriteOutcome.Accepted -> outcome.snapshot.mode?.let {
                stringResource(it.summaryRes())
            }

            is ModularPilotWriteOutcome.UnsupportedOutcome -> null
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
private fun OperationErrorCard(error: ModularPilotOperationError) {
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.errorContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(
            stringResource(error.summaryRes()),
            modifier = Modifier.padding(16.dp),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onErrorContainer,
        )
    }
}

@Composable
private fun Actions(
    state: ModularPilotUiState,
    onOpenSession: () -> Unit,
    onRetrySession: () -> Unit,
    onChangeMode: () -> Unit,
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
                    Text(stringResource(R.string.modular_pilot_close_session))
                }
            }

            state.isClosed -> {
                Button(
                    onClick = onOpenSession,
                    enabled = !state.busy,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) {
                    Text(stringResource(R.string.modular_pilot_open_session))
                }
            }

            else -> {
                Button(
                    onClick = onChangeMode,
                    enabled = state.canChangeMode,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) {
                    Text(stringResource(R.string.modular_pilot_change_and_restore))
                }
                OutlinedButton(
                    onClick = onCloseSession,
                    enabled = !state.busy,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) {
                    Text(stringResource(R.string.modular_pilot_close_session))
                }
            }
        }
    }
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

/** The confirmed snapshot the screen displays, retained through link loss. */
private fun ModularPilotUiState.snapshot(): ModularPilotSnapshot? = when (val connection = view.connection) {
    is ModularPilotConnection.Ready -> connection.snapshot
    is ModularPilotConnection.Reconnecting -> connection.lastConfirmed
    is ModularPilotConnection.ReadOnly -> connection.lastConfirmed
    is ModularPilotConnection.Failed -> connection.lastConfirmed
    else -> null
}
