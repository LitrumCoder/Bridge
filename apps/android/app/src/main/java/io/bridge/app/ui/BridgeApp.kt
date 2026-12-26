package io.bridge.app.ui

import android.text.format.Formatter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ContentPaste
import androidx.compose.material.icons.filled.Devices
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.TouchApp
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CenterAlignedTopAppBar
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import io.bridge.app.model.AppTab
import io.bridge.app.model.UiAppState
import io.bridge.app.model.UiUpdateStatus
import io.bridge.app.ui.screens.ClipboardScreen
import io.bridge.app.ui.screens.DevicesScreen
import io.bridge.app.ui.screens.FilesScreen
import io.bridge.app.ui.screens.SettingsScreen
import io.bridge.app.ui.screens.TouchpadScreen

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BridgeApp(
    state: UiAppState,
    pendingSharePaths: List<String>,
    pendingQrUri: String?,
    onConsumeQrUri: () -> Unit,
    onDismissSharePicker: () -> Unit,
    onConfirmShareTarget: (String) -> Unit,
    onPickFilesToSend: () -> Unit,
    onPickDownloadFolder: () -> Unit,
    onPushClipboardFromSystem: () -> Unit,
    onCopyToSystemClipboard: (String) -> Unit,
    onHideNameChanged: (Boolean) -> Unit,
    onConfirmIncomingChanged: (Boolean) -> Unit,
    onAutoSyncClipboardChanged: (Boolean) -> Unit,
    onDeviceNameChanged: (String) -> Unit,
    viewModel: BridgeViewModel,
    onAutoCheckUpdatesChanged: (Boolean) -> Unit = {},
    onCheckForUpdates: () -> Unit = {},
    onInstallUpdate: (UiUpdateStatus.Ready) -> Unit = {},
) {
    var tab by remember { mutableStateOf(AppTab.Devices) }
    val snackbarHostState = remember { SnackbarHostState() }
    val context = LocalContext.current

    LaunchedEffect(state.error, state.notice) {
        val message = state.error ?: state.notice ?: return@LaunchedEffect
        snackbarHostState.showSnackbar(message)
        viewModel.clearMessage()
    }

    val pendingOffer = state.pendingOffers.firstOrNull()

    Scaffold(
        topBar = {
            CenterAlignedTopAppBar(
                title = {
                    Text(
                        text = if (state.status.name.isNotBlank()) {
                            "Bridge — ${state.status.name}"
                        } else {
                            "Bridge"
                        },
                    )
                },
            )
        },
        snackbarHost = { SnackbarHost(snackbarHostState) },
        bottomBar = {
            NavigationBar {
                NavigationBarItem(
                    selected = tab == AppTab.Devices,
                    onClick = { tab = AppTab.Devices },
                    icon = { Icon(Icons.Filled.Devices, contentDescription = null) },
                    label = { Text("Devices") },
                    modifier = Modifier.testTag("tab_devices"),
                )
                NavigationBarItem(
                    selected = tab == AppTab.Touchpad,
                    onClick = { tab = AppTab.Touchpad },
                    icon = { Icon(Icons.Filled.TouchApp, contentDescription = null) },
                    label = { Text("Touchpad") },
                    modifier = Modifier.testTag("tab_touchpad"),
                )
                NavigationBarItem(
                    selected = tab == AppTab.Files,
                    onClick = { tab = AppTab.Files },
                    icon = { Icon(Icons.Filled.Folder, contentDescription = null) },
                    label = { Text("Files") },
                    modifier = Modifier.testTag("tab_files"),
                )
                NavigationBarItem(
                    selected = tab == AppTab.Clipboard,
                    onClick = { tab = AppTab.Clipboard },
                    icon = { Icon(Icons.Filled.ContentPaste, contentDescription = null) },
                    label = { Text("Clipboard") },
                    modifier = Modifier.testTag("tab_clipboard"),
                )
                NavigationBarItem(
                    selected = tab == AppTab.Settings,
                    onClick = { tab = AppTab.Settings },
                    icon = { Icon(Icons.Filled.Settings, contentDescription = null) },
                    label = { Text("Settings") },
                    modifier = Modifier.testTag("tab_settings"),
                )
            }
        },
    ) { innerPadding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding),
        ) {
            when (val upd = state.updateStatus) {
                is UiUpdateStatus.Downloading -> {
                    Card(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 12.dp, vertical = 6.dp)
                            .testTag("update_banner"),
                        colors = CardDefaults.cardColors(
                            containerColor = MaterialTheme.colorScheme.secondaryContainer,
                        ),
                    ) {
                        Column(
                            modifier = Modifier.padding(12.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text(
                                text = "Downloading update v${upd.version}…",
                                style = MaterialTheme.typography.titleSmall,
                            )
                            val total = upd.total
                            if (total != null && total > 0L) {
                                LinearProgressIndicator(
                                    progress = { (upd.downloaded.toFloat() / total.toFloat()).coerceIn(0f, 1f) },
                                    modifier = Modifier.fillMaxWidth(),
                                )
                            } else {
                                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                            }
                        }
                    }
                }

                is UiUpdateStatus.Ready -> {
                    if (state.dismissedUpdateVersion != upd.version) {
                        Card(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 12.dp, vertical = 6.dp)
                                .testTag("update_banner"),
                            colors = CardDefaults.cardColors(
                                containerColor = MaterialTheme.colorScheme.primaryContainer,
                            ),
                        ) {
                            Column(
                                modifier = Modifier.padding(12.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Text(
                                    text = "Update v${upd.version} is ready to install",
                                    style = MaterialTheme.typography.titleSmall,
                                )
                                Row {
                                    Button(
                                        onClick = { onInstallUpdate(upd) },
                                        modifier = Modifier.testTag("install_update_btn"),
                                    ) {
                                        Text("Install")
                                    }
                                    Spacer(Modifier.width(8.dp))
                                    OutlinedButton(onClick = { viewModel.dismissUpdateBanner() }) {
                                        Text("Later")
                                    }
                                }
                            }
                        }
                    }
                }

                else -> Unit
            }

            if (pendingOffer != null) {
                val sizeLabel = Formatter.formatShortFileSize(context, pendingOffer.bytes)
                Card(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 6.dp)
                        .testTag("incoming_offer_banner"),
                    colors = CardDefaults.cardColors(
                        containerColor = MaterialTheme.colorScheme.secondaryContainer,
                    ),
                ) {
                    Column(
                        modifier = Modifier.padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = "Incoming files (${pendingOffer.items}, $sizeLabel)",
                            style = MaterialTheme.typography.titleSmall,
                        )
                        Text(
                            text = pendingOffer.names.joinToString(", ").ifBlank { pendingOffer.id.take(8) },
                            style = MaterialTheme.typography.bodySmall,
                        )
                        Row {
                            Button(
                                onClick = { viewModel.acceptTransfer(pendingOffer.id) },
                                modifier = Modifier.testTag("accept_offer_btn"),
                            ) {
                                Text("Accept")
                            }
                            Spacer(Modifier.width(8.dp))
                            OutlinedButton(
                                onClick = { viewModel.declineTransfer(pendingOffer.id) },
                                modifier = Modifier.testTag("decline_offer_btn"),
                            ) {
                                Text("Decline")
                            }
                        }
                    }
                }
            }

            when (tab) {
                AppTab.Devices -> DevicesScreen(
                    state = state,
                    pendingQrUri = pendingQrUri,
                    onConsumeQrUri = onConsumeQrUri,
                    onRefresh = { viewModel.refresh() },
                    onOpenPairing = { viewModel.openPairing() },
                    onClosePairing = { viewModel.closePairing() },
                    onPairCode = { target, code -> viewModel.pairCode(target, code) },
                    onPairUri = { uri -> viewModel.pairUri(uri) },
                    onParseQr = { uri -> viewModel.parseQrUri(uri) },
                    onConnectManual = { id, addr -> viewModel.connectManual(id, addr) },
                    onUnpair = { id -> viewModel.unpair(id) },
                    onTogglePerm = { id, code -> viewModel.togglePermission(id, code) },
                )

                AppTab.Touchpad -> TouchpadScreen(
                    state = state,
                    onSelectTarget = { viewModel.selectTouchpadTarget(it) },
                    onMove = { dx, dy -> viewModel.touchpadMove(dx, dy) },
                    onClick = { viewModel.touchpadClick(it) },
                    onButton = { b, down -> viewModel.touchpadButton(b, down) },
                    onWheel = { dx, dy -> viewModel.touchpadWheel(dx, dy) },
                    onKey = { usage, down -> viewModel.touchpadKey(usage, down) },
                    onSendText = { viewModel.touchpadText(it) },
                    onReleaseAll = { viewModel.touchpadReleaseAll() },
                )

                AppTab.Files -> FilesScreen(
                    state = state,
                    onPickDownloadFolder = onPickDownloadFolder,
                    onPickFilesToSend = onPickFilesToSend,
                    onSendFiles = { peerId, paths -> viewModel.sendFiles(peerId, paths) },
                    onAccept = { viewModel.acceptTransfer(it) },
                    onDecline = { viewModel.declineTransfer(it) },
                    onCancel = { viewModel.cancelTransfer(it) },
                )

                AppTab.Clipboard -> ClipboardScreen(
                    state = state,
                    onPushSystemClipboard = onPushClipboardFromSystem,
                    onPushManualText = { viewModel.pushClipboardText(it) },
                    onCopyRemote = onCopyToSystemClipboard,
                )

                AppTab.Settings -> SettingsScreen(
                    state = state,
                    onStateCommand = { viewModel.setStateCommand(it) },
                    onHideNameChanged = onHideNameChanged,
                    onConfirmIncomingChanged = onConfirmIncomingChanged,
                    onAutoSyncClipboardChanged = onAutoSyncClipboardChanged,
                    onDeviceNameChanged = onDeviceNameChanged,
                    onSaveProfile = { name, auto -> viewModel.saveProfile(name, auto) },
                    onForgetProfile = { viewModel.forgetProfile(it) },
                    onAutoCheckUpdatesChanged = onAutoCheckUpdatesChanged,
                    onCheckForUpdates = onCheckForUpdates,
                    onInstallUpdate = onInstallUpdate,
                )
            }
        }
    }

    if (pendingSharePaths.isNotEmpty()) {
        AlertDialog(
            onDismissRequest = onDismissSharePicker,
            title = { Text("Send ${pendingSharePaths.size} shared file(s) to") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (state.peers.isEmpty()) {
                        Text("No paired devices available. Pair a computer first.")
                    } else {
                        state.peers.forEach { peer ->
                            Button(
                                onClick = { onConfirmShareTarget(peer.id) },
                                enabled = peer.connected,
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Text(
                                    "${peer.name ?: peer.fingerprint} (${if (peer.connected) "online" else "offline"})",
                                )
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = onDismissSharePicker) {
                    Text("Cancel")
                }
            },
        )
    }
}
