package io.bridge.app.ui.screens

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
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.ContentPaste
import androidx.compose.material.icons.filled.Send
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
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
fun ClipboardScreen(
    state: UiAppState,
    onPushSystemClipboard: () -> Unit,
    onPushManualText: (String) -> Unit,
    onCopyRemote: (String) -> Unit,
) {
    val palette = BridgeThemeTokens.palette
    var draft by remember { mutableStateOf("") }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        HintBubble(
            title = stringResource(R.string.clipboard_sync_title),
            text = stringResource(R.string.clipboard_sync_hint),
            icon = Icons.Filled.ContentPaste,
            tailPosition = HintTailPosition.BottomStart,
        )

        SkyInkCard(warm = true, modifier = Modifier.fillMaxWidth()) {
            HoneyButton(
                onClick = onPushSystemClipboard,
                modifier = Modifier
                    .fillMaxWidth()
                    .testTag("push_system_clip_btn"),
            ) {
                Icon(Icons.Filled.Send, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text(stringResource(R.string.clipboard_push_btn))
            }
        }

        SkyInkCard(modifier = Modifier.fillMaxWidth()) {
            Text(
                text = stringResource(R.string.clipboard_custom_title),
                style = MaterialTheme.typography.titleSmall,
            )
            Spacer(Modifier.height(8.dp))
            OutlinedTextField(
                value = draft,
                onValueChange = { draft = it },
                label = { Text(stringResource(R.string.clipboard_custom_label)) },
                modifier = Modifier
                    .fillMaxWidth()
                    .testTag("clip_custom_input"),
            )
            Spacer(Modifier.height(8.dp))
            InkOutlinedButton(
                onClick = {
                    if (draft.isNotBlank()) {
                        onPushManualText(draft)
                        draft = ""
                    }
                },
                enabled = draft.isNotBlank(),
                modifier = Modifier.testTag("clip_send_custom_btn"),
            ) {
                Text(stringResource(R.string.clipboard_send_text))
            }
        }

        SkyInkCard(modifier = Modifier.fillMaxWidth()) {
            Text(
                text = stringResource(R.string.clipboard_remote_title),
                style = MaterialTheme.typography.titleSmall,
            )
            Spacer(Modifier.height(6.dp))
            Text(
                text = state.lastRemoteClipboard.ifBlank {
                    stringResource(R.string.clipboard_remote_empty)
                },
                style = MaterialTheme.typography.bodyMedium,
                color = if (state.lastRemoteClipboard.isBlank()) palette.textMuted else palette.textPrimary,
                modifier = Modifier.testTag("remote_clip_preview"),
            )
            Spacer(Modifier.height(8.dp))
            Row {
                InkOutlinedButton(
                    onClick = { onCopyRemote(state.lastRemoteClipboard) },
                    enabled = state.lastRemoteClipboard.isNotBlank(),
                ) {
                    Icon(Icons.Filled.ContentCopy, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.clipboard_copy_phone))
                }
            }
        }
    }
}
