package io.bridge.app.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import io.bridge.app.model.UiAppState
import io.bridge.app.model.UiUpdateStatus

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SettingsScreen(
    state: UiAppState,
    onStateCommand: (String) -> Unit,
    onHideNameChanged: (Boolean) -> Unit,
    onConfirmIncomingChanged: (Boolean) -> Unit,
    onAutoSyncClipboardChanged: (Boolean) -> Unit,
    onDeviceNameChanged: (String) -> Unit,
    onSaveProfile: (String, Boolean) -> Unit,
    onForgetProfile: (String) -> Unit,
    onAutoCheckUpdatesChanged: (Boolean) -> Unit = {},
    onCheckForUpdates: () -> Unit = {},
    onInstallUpdate: (UiUpdateStatus.Ready) -> Unit = {},
) {
    var nameDraft by remember(state.status.name) { mutableStateOf(state.status.name) }
    var profileName by remember { mutableStateOf("") }
    var profileAutoJoin by remember { mutableStateOf(true) }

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
                Text("Device identity", style = MaterialTheme.typography.titleSmall)
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    OutlinedTextField(
                        value = nameDraft,
                        onValueChange = { nameDraft = it },
                        label = { Text("Device name") },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                    Button(onClick = { onDeviceNameChanged(nameDraft.trim()) }) {
                        Text("Save")
                    }
                }
                SwitchRow(
                    title = "Hide name in mDNS",
                    checked = state.hideName,
                    onCheckedChange = onHideNameChanged,
                )
                SwitchRow(
                    title = "Confirm incoming files",
                    checked = state.confirmIncoming,
                    onCheckedChange = onConfirmIncomingChanged,
                )
                SwitchRow(
                    title = "Auto-sync clipboard on focus",
                    checked = state.autoSyncClipboardOnOpen,
                    onCheckedChange = onAutoSyncClipboardChanged,
                )
            }
        }

        Card(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("Group state (${state.status.state})", style = MaterialTheme.typography.titleSmall)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = { onStateCommand("pause") }) { Text("Pause") }
                    OutlinedButton(onClick = { onStateCommand("resume") }) { Text("Resume") }
                    OutlinedButton(onClick = { onStateCommand("leave") }) { Text("Leave") }
                    Button(onClick = { onStateCommand("rejoin") }) { Text("Rejoin") }
                }
            }
        }

        Card(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("Network profiles", style = MaterialTheme.typography.titleSmall)
                OutlinedTextField(
                    value = profileName,
                    onValueChange = { profileName = it },
                    label = { Text("Save current network as") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(
                        checked = profileAutoJoin,
                        onCheckedChange = { profileAutoJoin = it },
                    )
                    Text("Auto-rejoin on this network")
                }
                Button(
                    onClick = {
                        if (profileName.isNotBlank()) {
                            onSaveProfile(profileName.trim(), profileAutoJoin)
                            profileName = ""
                        }
                    },
                    enabled = profileName.isNotBlank(),
                ) {
                    Text("Save network profile")
                }

                state.profiles.forEach { profile ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = "${profile.name}${if (profile.current) " (current)" else ""} • ${profile.networks} net(s)",
                            style = MaterialTheme.typography.bodySmall,
                        )
                        TextButton(onClick = { onForgetProfile(profile.name) }) {
                            Text("Forget")
                        }
                    }
                }
            }
        }

        Card(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("Updates", style = MaterialTheme.typography.titleSmall)
                SwitchRow(
                    title = "Auto-check and download updates on launch",
                    checked = state.autoCheckUpdates,
                    onCheckedChange = onAutoCheckUpdatesChanged,
                )
                val busy = state.updateStatus is UiUpdateStatus.Checking ||
                    state.updateStatus is UiUpdateStatus.Downloading
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    OutlinedButton(
                        onClick = onCheckForUpdates,
                        enabled = !busy,
                    ) {
                        Text("Check now")
                    }
                    val ready = state.updateStatus as? UiUpdateStatus.Ready
                    if (ready != null) {
                        Button(onClick = { onInstallUpdate(ready) }) {
                            Text("Install v${ready.version}")
                        }
                    }
                }
                val statusText = when (val st = state.updateStatus) {
                    UiUpdateStatus.Idle -> ""
                    UiUpdateStatus.Checking -> "Checking for updates…"
                    is UiUpdateStatus.UpToDate -> "Up to date (v${st.current})"
                    is UiUpdateStatus.Downloading -> {
                        val total = st.total
                        if (total != null && total > 0L) {
                            val pct = ((st.downloaded * 100L) / total).coerceIn(0L, 100L)
                            "Downloading v${st.version} ($pct%)"
                        } else {
                            "Downloading v${st.version}…"
                        }
                    }

                    is UiUpdateStatus.Ready -> "Update v${st.version} downloaded and verified"
                    is UiUpdateStatus.Error -> "Update error: ${st.message}"
                }
                if (statusText.isNotEmpty()) {
                    Text(statusText, style = MaterialTheme.typography.bodySmall)
                }
            }
        }

        Text(
            text = "Bridge Android v${state.version}",
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

@Composable
private fun SwitchRow(
    title: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, style = MaterialTheme.typography.bodyMedium)
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}
