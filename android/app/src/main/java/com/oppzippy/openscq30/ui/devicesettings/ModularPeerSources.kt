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
import androidx.compose.runtime.LaunchedEffect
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
 * Rows show only an ordinal label and the confirmed active/remembered state; a name, address or position is
 * never an identity. Every action submits the opaque token of the row the user saw, and the service binds
 * that token to the displayed revision. The list itself is never edited optimistically.
 */
@Composable
internal fun ModularPeerSources(
    peers: List<ModularPilotPeer>?,
    enabled: Boolean,
    onAction: (ModularPilotPeer, ModularPilotPeerAction) -> Unit,
) {
    if (peers == null) return
    var forgetCandidate by remember { mutableStateOf<ModularPilotPeer?>(null) }
    LaunchedEffect(peers) { forgetCandidate = null }
    forgetCandidate?.let { candidate ->
        AlertDialog(
            onDismissRequest = { forgetCandidate = null },
            title = { Text(stringResource(R.string.modular_source_forget_title)) },
            text = { Text(stringResource(R.string.modular_source_forget_text)) },
            confirmButton = {
                TextButton(
                    enabled = enabled,
                    modifier = Modifier.testTag("modular_source_confirm_forget_${candidate.id}"),
                    onClick = {
                        forgetCandidate = null
                        if (enabled) onAction(candidate, ModularPilotPeerAction.FORGET)
                    },
                ) { Text(stringResource(R.string.modular_source_forget)) }
            },
            dismissButton = {
                TextButton(onClick = { forgetCandidate = null }) {
                    Text(stringResource(R.string.cancel))
                }
            },
        )
    }
    Column(
        Modifier.fillMaxWidth().testTag("modular_sources_section"),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            stringResource(R.string.modular_sources_title),
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.semantics { heading() },
        )
        Text(
            stringResource(R.string.modular_sources_description),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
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
            key(peer.id) {
                val sourceLabel = stringResource(R.string.modular_source_label, index + 1)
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
                                    enabled = enabled,
                                    outlined = true,
                                ) { onAction(peer, ModularPilotPeerAction.DISCONNECT) }
                            } else {
                                PeerActionButton(
                                    label = stringResource(R.string.modular_source_connect),
                                    tag = "modular_source_connect_${peer.id}",
                                    describedLabel = sourceLabel,
                                    enabled = enabled,
                                    outlined = true,
                                ) { onAction(peer, ModularPilotPeerAction.CONNECT) }
                            }
                            PeerActionButton(
                                label = stringResource(R.string.modular_source_forget),
                                tag = "modular_source_forget_${peer.id}",
                                describedLabel = sourceLabel,
                                enabled = enabled,
                                outlined = false,
                                onClick = { if (enabled) forgetCandidate = peer },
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
