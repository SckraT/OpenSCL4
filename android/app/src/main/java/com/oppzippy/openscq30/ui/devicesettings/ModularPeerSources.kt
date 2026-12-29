package com.oppzippy.openscq30.ui.devicesettings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.modular.ModularPilotPeer
import com.oppzippy.openscq30.features.modular.ModularPilotPeerAction

/**
 * Remembered multipoint sources of the confirmed snapshot.
 *
 * Rows show a sanitized display label or a localized fallback and the confirmed active/remembered state.
 * Actions address peers by an unambiguous opaque token bound by the service to the displayed revision.
 * Duplicate, blank, malformed and oversized labels fall back. The list is updated from confirmed snapshots.
 */
internal sealed interface ModularSourceLabel {
    data class Name(val text: String) : ModularSourceLabel
    data class Fallback(val ordinal: Int) : ModularSourceLabel
    data object ThisPhone : ModularSourceLabel
}

/**
 * Resolves stable labels for one composition.
 *
 * A usable unique name is shown as reported. Duplicate names, malformed names and missing names use a
 * localized ordinal; the ordinal is allocated per opaque token and is never reused for another token, so
 * reordering the same peers keeps their labels and replacing a peer cannot inherit the old fallback.
 * The connected source matching the local adapter is labelled as this phone.
 */
internal data class ModularSourcePresentation(
    val labels: Map<Long, ModularSourceLabel>,
    val controlsThisDevice: Map<Long, Boolean?>,
    val ambiguousPeerIds: Set<Long>,
) {
    fun canActOn(peerId: Long): Boolean = peerId in labels && peerId !in ambiguousPeerIds
}

internal class ModularSourceLabelMemory {
    private val fallbackOrdinals = mutableMapOf<Long, Int>()

    fun labels(peers: List<ModularPilotPeer>): Map<Long, ModularSourceLabel> = presentation(peers).labels

    fun presentation(peers: List<ModularPilotPeer>): ModularSourcePresentation {
        // The control marker is decided once per confirmed list by the shared Rust rule (ADR-0006).
        // Defend against malformed DTOs with multiple controlling claims or repeated opaque identities.
        val ambiguousControls = peers.count { peer -> peer.controlsThisDevice == true } > 1
        val ambiguousPeerIds = peers.groupingBy { it.id }.eachCount().filterValues { it > 1 }.keys
        val controls: Map<Long, Boolean?> = peers.associate { peer ->
            peer.id to if (ambiguousControls || peer.id in ambiguousPeerIds) null else peer.controlsThisDevice
        }
        val availableNames = peers.filter { it.id !in ambiguousPeerIds }
            .associate { peer -> peer.id to usableSourceName(peer.sourceName) }
        val counts = availableNames.values.filterNotNull().groupingBy { it.lowercase() }.eachCount()
        val labels = peers.associate { peer ->
            val uniqueName = availableNames[peer.id]?.takeIf { counts.getValue(it.lowercase()) == 1 }
            peer.id to when {
                uniqueName != null -> ModularSourceLabel.Name(uniqueName)
                controls[peer.id] == true -> ModularSourceLabel.ThisPhone
                else -> ModularSourceLabel.Fallback(fallbackOrdinal(peer.id))
            }
        }
        return ModularSourcePresentation(labels, controls, ambiguousPeerIds)
    }

    private fun fallbackOrdinal(id: Long): Int =
        fallbackOrdinals.getOrPut(id) { (fallbackOrdinals.values.maxOrNull() ?: 0) + 1 }
}

/**
 * A pending source confirmation bound to the exact list it was opened from.
 *
 * A changed confirmed list invalidates the selection, so a delayed confirmation can never send an action
 * for a token chosen from a stale list.
 */
internal data class ModularSourceSelection(val peerId: Long, val peers: List<ModularPilotPeer>) {
    fun currentPeer(peers: List<ModularPilotPeer>): ModularPilotPeer? =
        if (peers == this.peers) peers.singleOrNull { it.id == peerId } else null
}

/**
 * Defensive re-check of the display name published by the bridge.
 *
 * The Rust rule in `normalized_name_text` and `contains_private_identifier` in
 * `core/crates/models/src/dual_connections.rs` already trims the label, collapses whitespace and
 * rejects private identifiers, and `PeerSourceName::parse` enforces the `PEER_NAME_CAPACITY` limit
 * of 32 UTF-8 bytes before the value crosses the UniFFI boundary. Kotlin does not repeat the
 * private-identifier heuristic or whitespace collapsing; it only re-checks the part that must never
 * reach the UI even from a malformed DTO: empty names, control characters, bidirectional and
 * replacement characters, and the 32-byte UTF-8 limit. A failed check yields no name so the row uses
 * its localized fallback.
 */
private fun usableSourceName(raw: String?): String? {
    val name = raw?.trim()?.takeIf { it.isNotEmpty() } ?: return null
    val unsafe = name.any { character ->
        character.isISOControl() ||
            character == '\uFFFD' ||
            character == '\u061C' ||
            character == '\u200E' ||
            character == '\u200F' ||
            character in '\u202A'..'\u202E' ||
            character in '\u2066'..'\u2069'
    }
    if (unsafe || name.toByteArray(Charsets.UTF_8).size > 32) return null
    return name
}

@Composable
internal fun ModularPeerSources(
    peers: List<ModularPilotPeer>?,
    labelMemory: ModularSourceLabelMemory,
    enabled: Boolean,
    onAction: (ModularPilotPeer, ModularPilotPeerAction) -> Unit,
    onRefresh: (() -> Unit)? = null,
) {
    if (peers == null) return
    val presentation = labelMemory.presentation(peers)
    val labels = presentation.labels
    val controlsThisDevice = presentation.controlsThisDevice
    var forgetSelection by remember(peers) { mutableStateOf<ModularSourceSelection?>(null) }
    var disconnectSelection by remember(peers) { mutableStateOf<ModularSourceSelection?>(null) }
    val forgetCandidate = forgetSelection?.currentPeer(peers)
    val disconnectCurrentCandidate = disconnectSelection?.currentPeer(peers)
    disconnectCurrentCandidate?.let { candidate ->
        val controlsThisPhone = controlsThisDevice[candidate.id] == true
        AlertDialog(
            onDismissRequest = { disconnectSelection = null },
            title = {
                Text(
                    stringResource(
                        if (controlsThisPhone) {
                            R.string.modular_source_disconnect_current_title
                        } else {
                            R.string.modular_source_disconnect_unresolved_title
                        },
                    ),
                )
            },
            text = {
                Text(
                    stringResource(
                        if (controlsThisPhone) {
                            R.string.modular_source_disconnect_current_text
                        } else {
                            R.string.modular_source_disconnect_unresolved_text
                        },
                    ),
                )
            },
            confirmButton = {
                TextButton(
                    enabled = enabled,
                    modifier = Modifier.testTag("modular_source_confirm_disconnect_current_${candidate.id}"),
                    onClick = {
                        disconnectSelection = null
                        if (enabled) onAction(candidate, ModularPilotPeerAction.DISCONNECT)
                    },
                ) { Text(stringResource(R.string.modular_source_disconnect)) }
            },
            dismissButton = {
                TextButton(onClick = { disconnectSelection = null }) {
                    Text(stringResource(R.string.cancel))
                }
            },
        )
    }
    forgetCandidate?.let { candidate ->
        AlertDialog(
            onDismissRequest = { forgetSelection = null },
            title = { Text(stringResource(R.string.modular_source_forget_title)) },
            text = { Text(stringResource(R.string.modular_source_forget_text)) },
            confirmButton = {
                TextButton(
                    enabled = enabled,
                    modifier = Modifier.testTag("modular_source_confirm_forget_${candidate.id}"),
                    onClick = {
                        forgetSelection = null
                        if (enabled) onAction(candidate, ModularPilotPeerAction.FORGET)
                    },
                ) { Text(stringResource(R.string.modular_source_forget)) }
            },
            dismissButton = {
                TextButton(onClick = { forgetSelection = null }) {
                    Text(stringResource(R.string.cancel))
                }
            },
        )
    }
    Column(
        Modifier.fillMaxWidth().testTag("modular_sources_section"),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                stringResource(R.string.modular_sources_title),
                style = MaterialTheme.typography.titleLarge,
                modifier = Modifier.semantics { heading() },
            )
            if (onRefresh != null) {
                TextButton(
                    onClick = onRefresh,
                    modifier = Modifier.testTag("modular_sources_refresh"),
                ) { Text(stringResource(R.string.modular_sources_refresh)) }
            }
        }
        Text(
            stringResource(R.string.modular_sources_description),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Text(
            stringResource(R.string.modular_source_current_control_hint),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.primary,
            modifier = Modifier.testTag("modular_source_current_control_hint"),
        )
        if (peers.isEmpty()) {
            Text(
                stringResource(R.string.modular_sources_empty),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.testTag("modular_sources_empty"),
            )
        }
        peers.forEachIndexed { index, peer ->
            key(peer.id, index.takeIf { peer.id in presentation.ambiguousPeerIds }) {
                val actionsEnabled = enabled && presentation.canActOn(peer.id)
                val sourceLabel = when (val label = labels.getValue(peer.id)) {
                    is ModularSourceLabel.Name -> label.text

                    is ModularSourceLabel.Fallback ->
                        stringResource(R.string.modular_source_label, label.ordinal)

                    ModularSourceLabel.ThisPhone -> stringResource(R.string.modular_source_this_phone)
                }
                val stateLabel = stringResource(
                    if (peer.connected) {
                        R.string.modular_source_connected
                    } else {
                        R.string.modular_source_remembered
                    },
                )
                Surface(
                    shape = RoundedCornerShape(24.dp),
                    color = MaterialTheme.colorScheme.surfaceContainerLowest,
                    modifier = Modifier.fillMaxWidth().testTag("modular_source_${peer.id}"),
                ) {
                    Column(
                        Modifier.fillMaxWidth().padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Row(
                            Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(sourceLabel, style = MaterialTheme.typography.titleMedium)
                                Text(
                                    stateLabel,
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = if (peer.connected) {
                                        MaterialTheme.colorScheme.primary
                                    } else {
                                        MaterialTheme.colorScheme.onSurfaceVariant
                                    },
                                    modifier = Modifier.testTag("modular_source_state_${peer.id}"),
                                )
                                if (controlsThisDevice[peer.id] == true) {
                                    Text(
                                        stringResource(R.string.modular_source_controls_this_device),
                                        style = MaterialTheme.typography.labelLarge,
                                        color = MaterialTheme.colorScheme.primary,
                                        modifier = Modifier.testTag("modular_source_controls_${peer.id}"),
                                    )
                                }
                            }
                        }
                        FlowRow(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            if (peer.connected) {
                                PeerActionButton(
                                    label = stringResource(R.string.modular_source_disconnect),
                                    tag = "modular_source_disconnect_${peer.id}",
                                    describedLabel = sourceLabel,
                                    enabled = actionsEnabled,
                                    outlined = true,
                                ) {
                                    if (actionsEnabled) {
                                        if (controlsThisDevice[peer.id] != false) {
                                            disconnectSelection = ModularSourceSelection(peer.id, peers)
                                        } else {
                                            onAction(peer, ModularPilotPeerAction.DISCONNECT)
                                        }
                                    }
                                }
                            } else {
                                PeerActionButton(
                                    label = stringResource(R.string.modular_source_connect),
                                    tag = "modular_source_connect_${peer.id}",
                                    describedLabel = sourceLabel,
                                    enabled = actionsEnabled,
                                    outlined = true,
                                ) {
                                    if (actionsEnabled) onAction(peer, ModularPilotPeerAction.CONNECT)
                                }
                            }
                            PeerActionButton(
                                label = stringResource(R.string.modular_source_forget),
                                tag = "modular_source_forget_${peer.id}",
                                describedLabel = sourceLabel,
                                enabled = actionsEnabled,
                                outlined = false,
                                onClick = {
                                    if (actionsEnabled) forgetSelection = ModularSourceSelection(peer.id, peers)
                                },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun PeerActionButton(
    label: String,
    tag: String,
    describedLabel: String,
    enabled: Boolean,
    outlined: Boolean,
    onClick: () -> Unit,
) {
    val modifier = Modifier
        .heightIn(min = 48.dp)
        .testTag(tag)
        .semantics { contentDescription = "$label, $describedLabel" }
    if (outlined) {
        OutlinedButton(onClick = onClick, enabled = enabled, modifier = modifier) { Text(label) }
    } else {
        TextButton(onClick = onClick, enabled = enabled, modifier = modifier) { Text(label) }
    }
}
