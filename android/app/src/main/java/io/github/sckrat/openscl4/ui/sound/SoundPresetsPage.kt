package io.github.sckrat.openscl4.ui.sound

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.lib.bindings.clientPresetFields
import io.github.sckrat.openscl4.lib.bindings.clientPresetSummary
import io.github.sckrat.openscl4.lib.bindings.clientPresetsUseBlockedSettings
import io.github.sckrat.openscl4.lib.bindings.translateSettingId
import io.github.sckrat.openscl4.lib.bindings.translateValue
import io.github.sckrat.openscl4.lib.wrapper.QuickPreset
import io.github.sckrat.openscl4.lib.wrapper.QuickPresetField
import io.github.sckrat.openscl4.lib.wrapper.Setting

internal fun soundPresetFields(quickPreset: QuickPreset): List<QuickPresetField> = clientPresetFields(quickPreset)

internal fun presetsUseBlockedSettings(quickPresets: List<QuickPreset>, settings: Map<String, Setting>): Boolean =
    clientPresetsUseBlockedSettings(quickPresets, settings)

internal enum class SoundPresetStatus { Applied, MatchesCurrent, NotApplied }

// Keep the confirmation bound to the record and connection that opened the dialog.
// Recreating the composition must never restore a destructive action by name alone.
private data class PendingDeletion(val name: String, val confirm: () -> Unit)

@Composable
fun SoundPresetsPage(
    quickPresets: List<QuickPreset>,
    settings: List<Pair<String, Setting>>,
    lastAppliedName: String?,
    onApplyStoredQuickPreset: (String) -> Unit,
    onSaveQuickPreset: (String) -> Unit,
    onEdit: (String) -> Unit,
    onDeleteQuickPreset: (QuickPreset) -> Unit,
    notice: (@Composable () -> Unit)? = null,
) {
    val settingsById = remember(settings) { settings.toMap() }
    var showCreate by rememberSaveable { mutableStateOf(false) }
    var pendingDeletion by remember { mutableStateOf<PendingDeletion?>(null) }
    // Saving, editing or deleting a preset writes to the device session, so the phone-link gate
    // (published through LocalSettingsReadOnly) disables every preset control that starts a write.
    val readOnly = LocalSettingsReadOnly.current

    if (showCreate) {
        SoundCreatePresetDialog(
            existingNames = quickPresets.map { it.name },
            enabled = !readOnly,
            onDismiss = { showCreate = false },
            onSaveQuickPreset = { name ->
                showCreate = false
                onSaveQuickPreset(name)
            },
        )
    }

    pendingDeletion?.let { deletion ->
        AlertDialog(
            onDismissRequest = { pendingDeletion = null },
            title = { Text(stringResource(R.string.sound_preset_delete_title)) },
            text = { Text(stringResource(R.string.sound_preset_delete_message, deletion.name)) },
            confirmButton = {
                TextButton(
                    enabled = !readOnly,
                    onClick = {
                        pendingDeletion = null
                        deletion.confirm()
                    },
                ) { Text(stringResource(R.string.delete)) }
            },
            dismissButton = {
                TextButton(onClick = { pendingDeletion = null }) { Text(stringResource(R.string.cancel)) }
            },
        )
    }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(
                    text = stringResource(R.string.sound_preset_heading),
                    style = MaterialTheme.typography.headlineLarge,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    text = stringResource(R.string.sound_preset_intro),
                    style = MaterialTheme.typography.bodyLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (notice != null) {
            item { notice() }
        }
        if (quickPresets.isEmpty()) {
            item {
                Card(
                    shape = RoundedCornerShape(24.dp),
                    colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.secondaryContainer),
                ) {
                    Column(
                        modifier = Modifier.padding(24.dp),
                        verticalArrangement = Arrangement.spacedBy(16.dp),
                    ) {
                        Icon(painterResource(R.drawable.equalizer_24px), contentDescription = null)
                        Text(
                            stringResource(R.string.sound_preset_empty_title),
                            style = MaterialTheme.typography.titleLarge,
                        )
                        Text(stringResource(R.string.sound_preset_empty_message))
                        Button(onClick = { showCreate = true }, enabled = !readOnly) {
                            Text(stringResource(R.string.sound_preset_create))
                        }
                    }
                }
            }
        } else {
            items(quickPresets, key = { it.name }) { preset ->
                val summary = remember(preset, settingsById, lastAppliedName) {
                    clientPresetSummary(preset, settingsById, lastAppliedName)
                }
                SoundPresetCard(
                    preset = preset,
                    settings = settingsById,
                    enabledFields = summary.fields,
                    status = SoundPresetStatus.valueOf(summary.status),
                    onApplyStoredQuickPreset = { onApplyStoredQuickPreset(preset.name) },
                    onEdit = { onEdit(preset.name) },
                    onDeleteQuickPreset = {
                        pendingDeletion =
                            PendingDeletion(preset.name) { onDeleteQuickPreset(preset) }
                    },
                )
            }
            item {
                OutlinedButton(
                    onClick = { showCreate = true },
                    enabled = !readOnly,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(painterResource(R.drawable.add_24px), contentDescription = null)
                    Text(stringResource(R.string.sound_preset_create), modifier = Modifier.padding(start = 8.dp))
                }
            }
        }
    }
}

@Composable
private fun SoundPresetCard(
    preset: QuickPreset,
    settings: Map<String, Setting>,
    enabledFields: List<QuickPresetField>,
    status: SoundPresetStatus,
    onApplyStoredQuickPreset: () -> Unit,
    onEdit: () -> Unit,
    onDeleteQuickPreset: () -> Unit,
) {
    val applied = status == SoundPresetStatus.Applied
    var showMenu by remember { mutableStateOf(false) }
    val menuDescription = stringResource(R.string.sound_preset_more, preset.name)
    val readOnly = LocalSettingsReadOnly.current
    Card(
        modifier = Modifier.fillMaxWidth().testTag("sound_preset_${preset.name}"),
        shape = RoundedCornerShape(24.dp),
        colors = CardDefaults.cardColors(
            containerColor = if (applied) {
                MaterialTheme.colorScheme.secondaryContainer
            } else {
                MaterialTheme.colorScheme.surfaceContainerLow
            },
        ),
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(painterResource(R.drawable.equalizer_24px), contentDescription = null)
                Text(
                    preset.name,
                    modifier = Modifier.weight(1f).padding(start = 12.dp),
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.SemiBold,
                )
                Box {
                    IconButton(onClick = { showMenu = true }, enabled = !readOnly) {
                        Text(
                            "⋮",
                            style = MaterialTheme.typography.headlineSmall,
                            modifier = Modifier.clearAndSetSemantics { contentDescription = menuDescription },
                        )
                    }
                    DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.delete)) },
                            enabled = !readOnly,
                            onClick = {
                                showMenu = false
                                onDeleteQuickPreset()
                            },
                        )
                    }
                }
            }
            if (enabledFields.isEmpty()) {
                Text(
                    stringResource(R.string.sound_preset_choose_fields),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    enabledFields.take(3).forEach { field ->
                        Surface(
                            color = MaterialTheme.colorScheme.surface,
                            shape = RoundedCornerShape(12.dp),
                        ) {
                            Text(
                                stringResource(
                                    R.string.sound_preset_field_summary,
                                    translateSettingId(field.settingId),
                                    translateValue(settings[field.settingId], field.value),
                                ),
                                modifier = Modifier.padding(horizontal = 10.dp, vertical = 7.dp),
                                style = MaterialTheme.typography.labelMedium,
                            )
                        }
                    }
                    if (enabledFields.size > 3) {
                        Text(
                            stringResource(R.string.sound_preset_more_fields, enabledFields.size - 3),
                            modifier = Modifier.padding(8.dp),
                            style = MaterialTheme.typography.labelMedium,
                        )
                    }
                }
            }
            if (status != SoundPresetStatus.NotApplied) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    // A matching preset is not necessarily the one applied last.
                    if (applied) {
                        Icon(painterResource(R.drawable.check_circle_24px), contentDescription = null)
                    }
                    Text(
                        stringResource(
                            if (applied) R.string.sound_preset_last_applied else R.string.sound_preset_matches,
                        ),
                        style = MaterialTheme.typography.labelLarge,
                    )
                }
            }
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Button(
                    onClick = onApplyStoredQuickPreset,
                    enabled = enabledFields.isNotEmpty() && !applied && !readOnly,
                ) {
                    Text(stringResource(if (applied) R.string.sound_preset_applied else R.string.sound_preset_apply))
                }
                TextButton(onClick = onEdit, enabled = !readOnly) { Text(stringResource(R.string.sound_preset_edit)) }
            }
        }
    }
}

@Composable
private fun SoundCreatePresetDialog(
    existingNames: List<String>,
    enabled: Boolean = true,
    onDismiss: () -> Unit,
    onSaveQuickPreset: (String) -> Unit,
) {
    var name by rememberSaveable { mutableStateOf("") }
    var replaceName by rememberSaveable { mutableStateOf<String?>(null) }
    val trimmedName = name.trim()
    if (replaceName != null) {
        AlertDialog(
            onDismissRequest = { replaceName = null },
            title = { Text(stringResource(R.string.sound_preset_replace_title)) },
            text = { Text(stringResource(R.string.sound_preset_replace_message, replaceName.orEmpty())) },
            confirmButton = {
                TextButton(enabled = enabled, onClick = { replaceName?.let(onSaveQuickPreset) }) {
                    Text(stringResource(R.string.sound_preset_replace))
                }
            },
            dismissButton = {
                TextButton(onClick = { replaceName = null }) { Text(stringResource(R.string.cancel)) }
            },
        )
    } else {
        AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(stringResource(R.string.sound_preset_create)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
                    Text(stringResource(R.string.sound_preset_create_message))
                    OutlinedTextField(
                        value = name,
                        onValueChange = { name = it },
                        singleLine = true,
                        label = { Text(stringResource(R.string.name)) },
                    )
                }
            },
            confirmButton = {
                TextButton(
                    enabled = trimmedName.isNotEmpty() && enabled,
                    onClick = {
                        if (trimmedName in existingNames) replaceName = trimmedName else onSaveQuickPreset(trimmedName)
                    },
                ) { Text(stringResource(R.string.create)) }
            },
            dismissButton = {
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) }
            },
        )
    }
}

@Composable
fun SoundPresetEditorPage(
    quickPreset: QuickPreset,
    settings: Map<String, Setting>,
    onSetQuickPresetFieldEnabled: (QuickPreset, String, Boolean) -> Unit,
    onSaveQuickPreset: () -> Unit,
) {
    val fields = remember(quickPreset) { soundPresetFields(quickPreset) }
    var showLoadConfirmation by rememberSaveable(quickPreset.name) { mutableStateOf(false) }
    val readOnly = LocalSettingsReadOnly.current
    if (showLoadConfirmation) {
        AlertDialog(
            onDismissRequest = { showLoadConfirmation = false },
            title = { Text(stringResource(R.string.sound_preset_load_title)) },
            text = { Text(stringResource(R.string.sound_preset_load_message)) },
            confirmButton = {
                TextButton(
                    enabled = !readOnly,
                    onClick = {
                        showLoadConfirmation = false
                        onSaveQuickPreset()
                    },
                ) { Text(stringResource(R.string.sound_preset_load)) }
            },
            dismissButton = {
                TextButton(onClick = { showLoadConfirmation = false }) { Text(stringResource(R.string.cancel)) }
            },
        )
    }

    LazyColumn(
        modifier = Modifier.fillMaxSize().testTag("sound_preset_editor"),
        contentPadding = PaddingValues(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(quickPreset.name, style = MaterialTheme.typography.headlineMedium)
                Text(
                    stringResource(R.string.sound_preset_editor_intro),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                OutlinedButton(
                    onClick = { showLoadConfirmation = true },
                    enabled = !readOnly,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.sound_preset_load_title))
                }
            }
        }
        if (fields.isEmpty()) {
            item { Text(stringResource(R.string.sound_preset_editor_empty)) }
        }
        items(fields, key = { it.settingId }) { field ->
            Card(
                modifier = Modifier.fillMaxWidth().toggleable(
                    value = field.isEnabled,
                    enabled = !readOnly,
                    role = Role.Switch,
                    onValueChange = { enabled -> onSetQuickPresetFieldEnabled(quickPreset, field.settingId, enabled) },
                ),
                shape = RoundedCornerShape(24.dp),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
            ) {
                Row(
                    modifier = Modifier.padding(20.dp),
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(
                            translateSettingId(field.settingId),
                            style = MaterialTheme.typography.titleMedium,
                        )
                        Text(
                            translateValue(settings[field.settingId], field.value),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Switch(checked = field.isEnabled, onCheckedChange = null)
                }
            }
        }
    }
}
