package io.bridge.app.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import io.bridge.app.model.UiAppState

@Composable
fun ClipboardScreen(
    state: UiAppState,
    onPushSystemClipboard: () -> Unit,
    onPushManualText: (String) -> Unit,
    onCopyRemote: (String) -> Unit,
) {
    var draft by remember { mutableStateOf("") }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("Clipboard sync (Android 10+)", style = MaterialTheme.typography.titleSmall)
                Text(
                    text = "Android allows background apps to read the clipboard only when focused. Use this button or add the Bridge Quick Settings Tile.",
                    style = MaterialTheme.typography.bodySmall,
                )
                Button(
                    onClick = onPushSystemClipboard,
                    modifier = Modifier.testTag("push_system_clip_btn"),
                ) {
                    Text("Push Android clipboard")
                }
            }
        }

        Card(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("Send custom text", style = MaterialTheme.typography.titleSmall)
                OutlinedTextField(
                    value = draft,
                    onValueChange = { draft = it },
                    label = { Text("Text for paired devices") },
                    modifier = Modifier
                        .fillMaxWidth()
                        .testTag("clip_custom_input"),
                )
                OutlinedButton(
                    onClick = {
                        if (draft.isNotBlank()) {
                            onPushManualText(draft)
                            draft = ""
                        }
                    },
                    enabled = draft.isNotBlank(),
                    modifier = Modifier.testTag("clip_send_custom_btn"),
                ) {
                    Text("Send text")
                }
            }
        }

        Card(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("Last received from peers", style = MaterialTheme.typography.titleSmall)
                Text(
                    text = state.lastRemoteClipboard.ifBlank { "Nothing received yet" },
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.testTag("remote_clip_preview"),
                )
                Row {
                    OutlinedButton(
                        onClick = { onCopyRemote(state.lastRemoteClipboard) },
                        enabled = state.lastRemoteClipboard.isNotBlank(),
                    ) {
                        Text("Copy to phone")
                    }
                }
            }
        }
    }
}
