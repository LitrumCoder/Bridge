package io.bridge.app.ui.screens

import android.text.format.Formatter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.FolderOpen
import androidx.compose.material.icons.filled.Send
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.bridge.app.R
import io.bridge.app.model.UiAppState
import io.bridge.app.ui.components.HintBubble
import io.bridge.app.ui.components.HintTailPosition
import io.bridge.app.ui.theme.BridgeThemeTokens
import io.bridge.app.ui.theme.HoneyButton
import io.bridge.app.ui.theme.InkOutlinedButton
import io.bridge.app.ui.theme.SkyInkCard

@Composable
fun FilesScreen(
    state: UiAppState,
    onPickDownloadFolder: () -> Unit,
    onPickFilesToSend: () -> Unit,
    onSendFiles: (String, List<String>) -> Unit,
    onAccept: (String) -> Unit,
    onDecline: (String) -> Unit,
    onCancel: (String) -> Unit,
) {
    val context = LocalContext.current
    val palette = BridgeThemeTokens.palette

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        SkyInkCard(
            warm = state.downloadTreeUri == null,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text(
                text = if (state.downloadTreeUri == null) {
                    stringResource(R.string.files_folder_missing)
                } else {
                    stringResource(R.string.files_folder_ready)
                },
                style = MaterialTheme.typography.titleSmall,
            )
            if (state.downloadTreeUri != null) {
                Spacer(Modifier.height(4.dp))
                Text(
                    text = state.downloadTreeUri,
                    style = MaterialTheme.typography.bodySmall,
                    color = palette.textMuted,
                )
            }
            Spacer(Modifier.height(8.dp))
            InkOutlinedButton(
                onClick = onPickDownloadFolder,
                modifier = Modifier.testTag("pick_saf_folder_btn"),
            ) {
                Icon(Icons.Filled.FolderOpen, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text(
                    if (state.downloadTreeUri == null) {
                        stringResource(R.string.files_select_folder)
                    } else {
                        stringResource(R.string.files_change_folder)
                    },
                )
            }
        }

        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            HoneyButton(
                onClick = onPickFilesToSend,
                enabled = state.peers.any { it.connected } && !state.busy,
                modifier = Modifier.testTag("pick_files_send_btn"),
            ) {
                Icon(Icons.Filled.Send, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text(stringResource(R.string.files_send_btn))
            }
        }

        Text(
            text = stringResource(R.string.files_transfers_header, state.transfers.size),
            style = MaterialTheme.typography.titleMedium,
            color = palette.textPrimary,
        )
        if (state.transfers.isEmpty()) {
            HintBubble(
                text = stringResource(R.string.files_empty_hint),
                icon = Icons.Filled.FolderOpen,
                tailPosition = HintTailPosition.BottomStart,
            )
        } else {
            state.transfers.forEach { tr ->
                val doneFmt = Formatter.formatShortFileSize(context, tr.doneBytes)
                val totalFmt = Formatter.formatShortFileSize(context, tr.bytes)
                val progress = if (tr.bytes > 0L) {
                    (tr.doneBytes.toFloat() / tr.bytes.toFloat()).coerceIn(0f, 1f)
                } else {
                    1f
                }
                SkyInkCard(modifier = Modifier.fillMaxWidth()) {
                    val dirLabel = if (tr.outgoing) {
                        stringResource(R.string.files_sending)
                    } else {
                        stringResource(R.string.files_receiving)
                    }
                    Text(
                        text = "$dirLabel: ${tr.names.joinToString(", ").ifBlank { tr.id.take(8) }}",
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Spacer(Modifier.height(6.dp))
                    LinearProgressIndicator(
                        progress = { progress },
                        color = palette.honey,
                        trackColor = palette.cloudAccent,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        text = "${tr.state} • $doneFmt / $totalFmt",
                        style = MaterialTheme.typography.bodySmall,
                        color = palette.textMuted,
                    )
                    when (tr.state) {
                        "pending" -> {
                            Spacer(Modifier.height(8.dp))
                            Row {
                                HoneyButton(onClick = { onAccept(tr.id) }) {
                                    Text(stringResource(R.string.action_accept))
                                }
                                Spacer(Modifier.width(8.dp))
                                InkOutlinedButton(onClick = { onDecline(tr.id) }) {
                                    Text(stringResource(R.string.action_decline))
                                }
                            }
                        }

                        "running" -> TextButton(onClick = { onCancel(tr.id) }) {
                            Text(stringResource(R.string.action_cancel), color = palette.error)
                        }
                    }
                }
            }
        }
        // Keep parameter referenced for future direct-send callers without altering signature.
        @Suppress("UNUSED_EXPRESSION")
        onSendFiles
    }
}
