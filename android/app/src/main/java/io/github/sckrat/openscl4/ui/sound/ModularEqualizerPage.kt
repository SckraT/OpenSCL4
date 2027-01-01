@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
)

package io.github.sckrat.openscl4.ui.sound

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.lib.bindings.translateSettingId
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.lib.wrapper.Value
import io.github.sckrat.openscl4.lib.wrapper.blockedReason
import io.github.sckrat.openscl4.lib.wrapper.isAvailable
import io.github.sckrat.openscl4.lib.wrapper.toValue

private const val PRESET_PROFILE = "presetEqualizerProfile"
private const val VOLUME_ADJUSTMENTS = "volumeAdjustments"
private val PRESET_FADE_WIDTH = 20.dp

/**
 * One horizontal edge fade over the factory profile row: [startX]..[endX] in pixels, drawn from
 * [colors] at the outer edge to transparent inward.
 */
internal data class PresetEdgeFade(val startX: Float, val endX: Float, val colors: List<Color>)

/**
 * The edge fades the factory profile row draws while more profiles are hidden beyond an edge.
 *
 * Left and right are physical edges: in RTL the layout end is at the physical left, so
 * [LayoutDirection.Rtl] swaps which scroll direction hides content behind each edge.
 */
internal fun presetEdgeFades(
    width: Float,
    fadeWidth: Float,
    fadeColor: Color,
    canScrollBackward: Boolean,
    canScrollForward: Boolean,
    layoutDirection: LayoutDirection,
): List<PresetEdgeFade> {
    val rtl = layoutDirection == LayoutDirection.Rtl
    val leftEdgeFaded = if (rtl) canScrollForward else canScrollBackward
    val rightEdgeFaded = if (rtl) canScrollBackward else canScrollForward
    return buildList {
        if (leftEdgeFaded) {
            add(PresetEdgeFade(0f, fadeWidth, listOf(fadeColor, Color.Transparent)))
        }
        if (rightEdgeFaded) {
            add(PresetEdgeFade(width - fadeWidth, width, listOf(Color.Transparent, fadeColor)))
        }
    }
}

/**
 * The modular equalizer page: the factory profiles and band curve the shared catalog reported.
 *
 * Every option, label, band frequency, range, precision and read-only state comes from the catalog's
 * `presetEqualizerProfile` and `volumeAdjustments` rows of the displayed confirmed revision; the page keeps
 * no model table of its own. A factory profile is one typed catalog write. A band position is published
 * through the session's live equalizer channel as it changes (the session alone coalesces and orders the
 * values, so there is no second timer here), and the release commits the same curve as one typed catalog
 * write whose result the screen's write feedback shows. The displayed curve is always the confirmed value,
 * with the local drag and the pending requested value overlaid as waiting markers only; the confirmed
 * snapshot itself is never changed by this page. Local named profiles and import/export belong to #426 and
 * are not offered here.
 */
@Composable
internal fun ModularEqualizerPage(
    settings: List<Pair<String, Setting>>,
    setSettings: (List<Pair<String, Value>>) -> Unit,
    setLiveEqualizer: (List<Short>) -> Unit,
    /** Whether the displayed confirmed snapshot is not from a Ready connection (recovering, lost or read-only). */
    connectionReadOnly: Boolean,
) {
    val settingsById = settings.toMap()
    val equalizer = settingsById[VOLUME_ADJUSTMENTS] as? Setting.EqualizerSetting
    val preset = settingsById[PRESET_PROFILE] as? Setting.PresetEqualizerProfileSelect
    val availability = LocalSettingAvailability.current
    val pendingWrites = LocalPendingSettingWrites.current
    val pendingPreset = when (val value = pendingWrites[PRESET_PROFILE]?.requestedValue) {
        is Value.StringValue -> value.value
        is Value.OptionalStringValue -> value.value
        else -> null
    }
    val pendingVolume = (pendingWrites[VOLUME_ADJUSTMENTS]?.requestedValue as? Value.I16VecValue)?.value
    val anyPending = pendingWrites.isNotEmpty()

    Column(
        modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text(stringResource(R.string.sound_profile_eq_heading), style = MaterialTheme.typography.headlineLarge)
        Text(
            stringResource(R.string.sound_profile_eq_description),
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )

        if (preset != null) {
            val presetAvailability = settingAvailability(availability, PRESET_PROFILE)
            val presetEnabled = !connectionReadOnly && !anyPending && presetAvailability.isAvailable()
            val displayedPreset = pendingPreset ?: preset.value
            val presetScrollState = rememberScrollState()
            val density = LocalDensity.current
            val presetRequesters = remember(preset.select.options) {
                preset.select.options.associateWith { BringIntoViewRequester() }
            }
            val presetChipSizes = remember(preset.select.options) { mutableStateMapOf<String, IntSize>() }
            // Read the selected chip's size so a late measurement or a font/metrics change re-reveals it.
            val selectedChipSize = presetChipSizes[displayedPreset]
            LaunchedEffect(displayedPreset, preset.select.options, selectedChipSize) {
                // An unmeasured pass must not reveal anything: the chip has no size yet, so a reveal
                // would expand to the chip alone without the fade margin. Publishing the measured
                // size through onSizeChanged restarts this effect and reveals with the margin below.
                if (selectedChipSize == null) {
                    return@LaunchedEffect
                }
                val requester = presetRequesters[displayedPreset] ?: return@LaunchedEffect
                // Wait for the row to be measured before revealing the confirmed or pending selection.
                withFrameNanos { }
                // Keep the selected chip clear of the edge fades that hint at horizontal scrolling.
                val fade = with(density) { PRESET_FADE_WIDTH.toPx() }
                requester.bringIntoView(
                    Rect(-fade, 0f, selectedChipSize.width + fade, selectedChipSize.height.toFloat()),
                )
            }
            val fadeColor = MaterialTheme.colorScheme.surface
            Column(
                modifier = Modifier.fillMaxWidth().testTag("sound_setting_$PRESET_PROFILE"),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(translateSettingId(PRESET_PROFILE), style = MaterialTheme.typography.titleMedium)
                BoxWithConstraints(
                    modifier = Modifier.fillMaxWidth().drawWithContent {
                        drawContent()
                        presetEdgeFades(
                            width = size.width,
                            fadeWidth = PRESET_FADE_WIDTH.toPx(),
                            fadeColor = fadeColor,
                            canScrollBackward = presetScrollState.canScrollBackward,
                            canScrollForward = presetScrollState.canScrollForward,
                            layoutDirection = layoutDirection,
                        ).forEach { fade ->
                            drawRect(
                                brush = Brush.horizontalGradient(
                                    colors = fade.colors,
                                    startX = fade.startX,
                                    endX = fade.endX,
                                ),
                                topLeft = Offset(fade.startX, 0f),
                                size = Size(fade.endX - fade.startX, size.height),
                            )
                        }
                    },
                ) {
                    val maxChipWidth = (maxWidth - PRESET_FADE_WIDTH * 2).coerceAtLeast(PRESET_FADE_WIDTH)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .horizontalScroll(presetScrollState)
                            .testTag("modular_eq_presets_row")
                            .padding(horizontal = PRESET_FADE_WIDTH),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        preset.select.options.forEachIndexed { index, option ->
                            val selected = displayedPreset == option
                            val applyFactoryEqualizerPreset = {
                                setSettings(listOf(PRESET_PROFILE to option.toValue()))
                            }
                            FilterChip(
                                selected = selected,
                                onClick = applyFactoryEqualizerPreset,
                                enabled = presetEnabled,
                                label = {
                                    Text(
                                        preset.select.localizedLabel(index),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                },
                                leadingIcon = if (selected) {
                                    { Icon(painterResource(R.drawable.check_24px), contentDescription = null) }
                                } else {
                                    null
                                },
                                modifier = Modifier
                                    .widthIn(max = maxChipWidth)
                                    .onSizeChanged { presetChipSizes[option] = it }
                                    .testTag("modular_eq_preset_$option")
                                    .bringIntoViewRequester(presetRequesters.getValue(option)),
                            )
                        }
                    }
                }
                presetAvailability.blockedReason()?.let { reason ->
                    Text(
                        stringResource(availabilityReasonText(reason)),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                if (pendingPreset != null) {
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                }
            }
        }

        if (equalizer != null &&
            equalizer.value.isNotEmpty() &&
            equalizer.setting.bandHz.size == equalizer.value.size &&
            equalizer.setting.min < equalizer.setting.max
        ) {
            val eqAvailability = settingAvailability(availability, VOLUME_ADJUSTMENTS)
            val curveEnabled = !connectionReadOnly && !anyPending && !equalizer.readOnly &&
                eqAvailability.isAvailable()
            val displayedValues = displayedEqualizerValues(equalizer.value, pendingVolume)
            var editedBands by remember(equalizer.setting) { mutableStateOf<Map<Int, Short>>(emptyMap()) }
            val editedValues = displayedValues.mapIndexed { index, value -> editedBands[index] ?: value }
            val editBand: (Int, Short) -> Unit = { index, value ->
                if (curveEnabled) {
                    val updated = editedBands + (index to value)
                    editedBands = updated
                    setLiveEqualizer(displayedValues.mapIndexed { old_index, old -> updated[old_index] ?: old })
                }
            }
            val commitEdit: () -> Unit = {
                if (editedBands.isNotEmpty() && curveEnabled) {
                    val values = displayedValues.mapIndexed { index, old -> editedBands[index] ?: old }
                    setSettings(listOf(VOLUME_ADJUSTMENTS to values.toValue()))
                }
                editedBands = emptyMap()
            }
            var showNumericEntry by rememberSaveable { mutableStateOf(false) }

            Card(
                modifier = Modifier.fillMaxWidth().testTag("sound_setting_$VOLUME_ADJUSTMENTS"),
                shape = RoundedCornerShape(24.dp),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLowest),
            ) {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        Text(
                            stringResource(R.string.sound_profile_band_count, equalizer.setting.bandHz.size),
                            style = MaterialTheme.typography.labelLarge,
                            modifier = Modifier.weight(1f),
                        )
                        Text(stringResource(R.string.sound_profile_db), style = MaterialTheme.typography.labelMedium)
                    }
                    EqualizerChart(
                        values = editedValues,
                        equalizer = equalizer.setting,
                        enabled = curveEnabled,
                        onEdit = editBand,
                        onCommit = commitEdit,
                        onCancel = { editedBands = emptyMap() },
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.SpaceEvenly,
                    ) {
                        equalizer.setting.bandHz.forEachIndexed { index, hz ->
                            Column(
                                modifier = Modifier.width(56.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(4.dp),
                            ) {
                                val frequency = frequencyLabel(hz)
                                Text(
                                    formatEqualizerValue(editedValues[index], equalizer.setting.fractionDigits),
                                    style = MaterialTheme.typography.labelLarge,
                                    color = MaterialTheme.colorScheme.primary,
                                )
                                BandSlider(
                                    value = editedValues[index],
                                    equalizer = equalizer.setting,
                                    enabled = curveEnabled,
                                    label = frequency,
                                    onValueChange = { editBand(index, it) },
                                    onValueChangeFinished = commitEdit,
                                )
                                Text(frequency, style = MaterialTheme.typography.labelSmall)
                            }
                        }
                    }
                }
            }

            eqAvailability.blockedReason()?.let { reason ->
                Text(
                    stringResource(availabilityReasonText(reason)),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            if (equalizer.readOnly) {
                Text(
                    stringResource(R.string.sound_profile_read_only),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else if (connectionReadOnly) {
                Text(
                    stringResource(R.string.sound_profile_connection_read_only),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else {
                FlowRow(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OutlinedButton(enabled = curveEnabled, onClick = { showNumericEntry = true }) {
                        Text(stringResource(R.string.sound_profile_enter_values))
                    }
                    OutlinedButton(
                        enabled = curveEnabled,
                        onClick = {
                            editedBands = emptyMap()
                            setSettings(
                                listOf(
                                    VOLUME_ADJUSTMENTS to List(equalizer.value.size) { 0.toShort() }.toValue(),
                                ),
                            )
                        },
                    ) { Text(stringResource(R.string.sound_profile_reset)) }
                }
            }
            if (pendingVolume != null) {
                LinearProgressIndicator(Modifier.fillMaxWidth())
            }
            if (showNumericEntry && !equalizer.readOnly && curveEnabled) {
                NumericEqualizerSheet(
                    equalizer = equalizer,
                    onDismiss = { showNumericEntry = false },
                    onApply = { values ->
                        editedBands = emptyMap()
                        setSettings(listOf(VOLUME_ADJUSTMENTS to values.toValue()))
                        showNumericEntry = false
                    },
                )
            }
        } else {
            Text(stringResource(R.string.sound_profile_eq_unavailable))
        }

        // Any other equalizer row stays with the shared generic editor instead of being guessed here.
        settings
            .filter { it.first != VOLUME_ADJUSTMENTS && it.first != PRESET_PROFILE }
            .forEach { (settingId, setting) ->
                SoundSettingEditor(settingId, setting, setSettings)
            }
    }
}
