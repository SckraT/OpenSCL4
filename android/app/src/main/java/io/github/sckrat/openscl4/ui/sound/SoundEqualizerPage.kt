@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
)

package io.github.sckrat.openscl4.ui.sound

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.equalizer.storage.LegacyEqualizerProfile
import io.github.sckrat.openscl4.lib.bindings.clientEqualizerFrequency
import io.github.sckrat.openscl4.lib.wrapper.Equalizer
import io.github.sckrat.openscl4.lib.wrapper.ModifiableSelectCommandInner
import io.github.sckrat.openscl4.lib.wrapper.Select
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.lib.wrapper.Value
import io.github.sckrat.openscl4.lib.wrapper.toValue
import kotlin.math.roundToInt

@Composable
internal fun BandSlider(
    value: Short,
    equalizer: Equalizer,
    enabled: Boolean,
    label: String,
    onValueChange: (Short) -> Unit,
    onValueChangeFinished: () -> Unit,
) {
    val description = stringResource(
        R.string.sound_profile_band_accessibility,
        label,
        formatEqualizerValue(value, equalizer.fractionDigits),
    )
    Slider(
        value = value.toFloat(),
        onValueChange = { onValueChange(it.roundToInt().toShort()) },
        onValueChangeFinished = onValueChangeFinished,
        steps = (equalizer.max.toInt() - equalizer.min.toInt() - 1).coerceAtLeast(0),
        valueRange = equalizer.min.toFloat()..equalizer.max.toFloat(),
        enabled = enabled,
        modifier = Modifier.width(48.dp).height(168.dp)
            .semantics { contentDescription = description }
            .layout { measurable, constraints ->
                // Measure the public horizontal control in landscape, then expose its
                // rotated 48 dp touch target to the surrounding band column.
                val placeable = measurable.measure(Constraints.fixed(constraints.maxHeight, constraints.maxWidth))
                layout(placeable.height, placeable.width) {
                    placeable.place(
                        x = (placeable.height - placeable.width) / 2,
                        y = (placeable.width - placeable.height) / 2,
                    )
                }
            }
            .rotate(-90f),
    )
}

@Composable
internal fun EqualizerChart(
    values: List<Short>,
    equalizer: Equalizer,
    enabled: Boolean,
    onEdit: (Int, Short) -> Unit,
    onCommit: () -> Unit,
    onCancel: () -> Unit,
) {
    val primary = MaterialTheme.colorScheme.primary
    val guide = MaterialTheme.colorScheme.outlineVariant
    val currentEdit by rememberUpdatedState(onEdit)
    val currentCommit by rememberUpdatedState(onCommit)
    val currentCancel by rememberUpdatedState(onCancel)
    val description = stringResource(R.string.sound_profile_chart_description)
    Canvas(
        modifier = Modifier.fillMaxWidth().height(96.dp).semantics { contentDescription = description }
            .pointerInput(equalizer, enabled) {
                if (enabled) {
                    fun edit(position: Offset) {
                        val index = ((position.x / size.width) * (values.size - 1)).roundToInt().coerceIn(
                            values.indices,
                        )
                        val ratio = (1f - position.y / size.height).coerceIn(0f, 1f)
                        val value = (equalizer.min + ratio * (equalizer.max - equalizer.min)).roundToInt().toShort()
                        currentEdit(index, value)
                    }
                    detectDragGestures(
                        onDragStart = ::edit,
                        onDragEnd = { currentCommit() },
                        onDragCancel = { currentCancel() },
                        onDrag = { change, _ ->
                            change.consume()
                            edit(change.position)
                        },
                    )
                }
            },
    ) {
        val range = (equalizer.max - equalizer.min).toFloat()
        val inset = 5.dp.toPx()
        fun point(index: Int, value: Short): Offset = Offset(
            inset + (size.width - inset * 2) * index / (values.size - 1).coerceAtLeast(1),
            inset + (size.height - inset * 2) * (1f - (value - equalizer.min) / range),
        )
        val zeroY = point(0, 0).y.coerceIn(inset, size.height - inset)
        drawLine(guide, Offset(inset, zeroY), Offset(size.width - inset, zeroY), strokeWidth = 1.dp.toPx())
        val points = values.mapIndexed(::point)
        if (points.isEmpty()) return@Canvas
        val path = Path().apply {
            moveTo(points.first().x, points.first().y)
            equalizerCurve(points).forEach { segment ->
                cubicTo(
                    segment.control1.x,
                    segment.control1.y,
                    segment.control2.x,
                    segment.control2.y,
                    segment.end.x,
                    segment.end.y,
                )
            }
        }
        drawPath(path, primary, style = Stroke(width = 2.5.dp.toPx()))
        points.forEach { drawCircle(primary, 3.dp.toPx(), it) }
    }
}

@Composable
internal fun NumericEqualizerSheet(
    equalizer: Setting.EqualizerSetting,
    onDismiss: () -> Unit,
    onApply: (List<Short>) -> Unit,
) {
    // A rotation or other activity recreation shouldn't throw away values that were typed but not applied yet
    var values by rememberSaveable(stateSaver = listSaver<List<String>, String>(save = { it }, restore = { it })) {
        mutableStateOf(equalizer.value.map { formatEqualizerValue(it, equalizer.setting.fractionDigits) })
    }
    val parsed = values.map { parseEqualizerValue(it, equalizer.setting) }
    val rangeText = stringResource(
        R.string.sound_profile_numeric_range,
        formatEqualizerValue(equalizer.setting.min, equalizer.setting.fractionDigits),
        formatEqualizerValue(equalizer.setting.max, equalizer.setting.fractionDigits),
    )
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        Column(
            modifier = Modifier.imePadding().navigationBarsPadding().verticalScroll(
                rememberScrollState(),
            ).padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(stringResource(R.string.sound_profile_precise_title), style = MaterialTheme.typography.headlineSmall)
            Text(
                rangeText,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                equalizer.setting.bandHz.forEachIndexed { index, hz ->
                    val signDescription = stringResource(R.string.sound_profile_change_sign, frequencyLabel(hz))
                    OutlinedTextField(
                        modifier = Modifier.width(152.dp),
                        value = values[index],
                        onValueChange = { text ->
                            values = values.mapIndexed { i, old ->
                                if (i ==
                                    index
                                ) {
                                    text
                                } else {
                                    old
                                }
                            }
                        },
                        label = { Text(frequencyLabel(hz)) },
                        singleLine = true,
                        isError = parsed[index] == null,
                        supportingText = if (parsed[index] == null) {
                            { Text(stringResource(R.string.sound_profile_invalid_value)) }
                        } else {
                            null
                        },
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal),
                        trailingIcon = if (equalizer.setting.min < 0) {
                            {
                                // Decimal keyboards do not consistently expose a minus key.
                                IconButton(onClick = {
                                    values = values.mapIndexed { i, old ->
                                        if (i != index) {
                                            old
                                        } else if (old.startsWith('-')) {
                                            old.drop(1)
                                        } else {
                                            "-$old"
                                        }
                                    }
                                }) {
                                    Text("±", modifier = Modifier.semantics { contentDescription = signDescription })
                                }
                            }
                        } else {
                            null
                        },
                    )
                }
            }
            Button(
                modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp),
                enabled = parsed.all { it != null },
                onClick = { if (parsed.all { it != null }) onApply(parsed.filterNotNull()) },
            ) { Text(stringResource(R.string.sound_profile_apply)) }
            TextButton(modifier = Modifier.fillMaxWidth(), onClick = onDismiss) {
                Text(stringResource(R.string.cancel))
            }
        }
    }
}

@Composable
internal fun SaveEqualizerDialog(existingNames: List<String>, onDismiss: () -> Unit, onSave: (String) -> Unit) {
    var name by rememberSaveable { mutableStateOf("") }
    var confirmOverwrite by rememberSaveable { mutableStateOf(false) }
    val writeName = remember(name, existingNames) { profileWriteName(name, existingNames) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.sound_profile_save)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(stringResource(R.string.sound_profile_save_description))
                OutlinedTextField(
                    value = name,
                    onValueChange = {
                        name = it
                        confirmOverwrite = false
                    },
                    label = { Text(stringResource(R.string.name)) },
                    singleLine = true,
                )
                if (confirmOverwrite) {
                    Text(
                        stringResource(R.string.sound_profile_overwrite_warning, writeName),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(
                enabled = writeName.isNotEmpty(),
                onClick = {
                    if (writeName in existingNames &&
                        !confirmOverwrite
                    ) {
                        confirmOverwrite = true
                    } else {
                        onSave(writeName)
                    }
                },
            ) {
                Text(
                    stringResource(
                        if (confirmOverwrite) R.string.sound_profile_replace else R.string.sound_profile_save_short,
                    ),
                )
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

internal fun Select.localizedLabel(index: Int): String = localizedOptions.getOrNull(index) ?: options[index]

@Composable
internal fun frequencyLabel(hz: UShort): String {
    val frequency = clientEqualizerFrequency(hz)
    return if (frequency.khz) {
        stringResource(R.string.khz, frequency.value)
    } else {
        stringResource(R.string.hz, hz.toInt())
    }
}
