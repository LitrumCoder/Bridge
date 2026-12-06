package io.bridge.app.ui.screens

import android.text.format.Formatter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import io.bridge.app.model.UiAppState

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
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Card(
            modifier = Modifier.fillMaxWidth(),
            colors = CardDefaults.cardColors(
                containerColor = if (state.downloadTreeUri == null) {
                    MaterialTheme.colorScheme.tertiaryContainer
                } else {
                    MaterialTheme.colorScheme.surfaceVariant
                },
            ),
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = if (state.downloadTreeUri == null) {
                        "Choose a folder for received files (SAF)"
                    } else {
                        "Incoming folder configured"
                    },
                    style = MaterialTheme.typography.titleSmall,
                )
                if (state.downloadTreeUri != null) {
                    Text(
                        text = state.downloadTreeUri,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                OutlinedButton(
                    onClick = onPickDownloadFolder,
                    modifier = Modifier.testTag("pick_saf_folder_btn"),
                ) {
                    Text(if (state.downloadTreeUri == null) "Select folder" else "Change folder")
                }
            }
        }

        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(
                onClick = onPickFilesToSend,
                enabled = state.peers.any { it.connected } && !state.busy,
                modifier = Modifier.testTag("pick_files_send_btn"),
            ) {
                Text("Send files")
            }
        }

        Text("Transfers (${state.transfers.size})", style = MaterialTheme.typography.titleSmall)
        if (state.transfers.isEmpty()) {
            Text(
                text = "No file transfers yet. You can also use Android Share -> Bridge.",
                style = MaterialTheme.typography.bodySmall,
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
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(
                        modifier = Modifier.padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = "${if (tr.outgoing) "Sending" else "Receiving"}: ${tr.names.joinToString(", ").ifBlank { tr.id.take(8) }}",
                            style = MaterialTheme.typography.titleSmall,
                        )
                        LinearProgressIndicator(
                            progress = { progress },
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Text(
                            text = "${tr.state} • $doneFmt / $totalFmt",
                            style = MaterialTheme.typography.bodySmall,
                        )
                        when (tr.state) {
                            "pending" -> Row {
                                Button(onClick = { onAccept(tr.id) }) { Text("Accept") }
                                Spacer(Modifier.width(8.dp))
                                OutlinedButton(onClick = { onDecline(tr.id) }) { Text("Decline") }
                            }

                            "running" -> TextButton(onClick = { onCancel(tr.id) }) {
                                Text("Cancel")
                            }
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
