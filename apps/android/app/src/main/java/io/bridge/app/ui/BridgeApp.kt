package io.bridge.app.ui

import android.text.format.Formatter
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ContentPaste
import androidx.compose.material.icons.filled.Devices
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Security
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.TouchApp
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CenterAlignedTopAppBar
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.bridge.app.R
import io.bridge.app.model.AppTab
import io.bridge.app.model.UiAppState
import io.bridge.app.model.UiUpdateStatus
import io.bridge.app.ui.components.HintBubble
import io.bridge.app.ui.components.HintTailPosition
import io.bridge.app.ui.screens.ClipboardScreen
import io.bridge.app.ui.screens.DevicesScreen
import io.bridge.app.ui.screens.FilesScreen
import io.bridge.app.ui.screens.SettingsScreen
import io.bridge.app.ui.screens.TouchpadScreen
import io.bridge.app.ui.theme.BridgeBeeMark
import io.bridge.app.ui.theme.BridgeThemeMode
import io.bridge.app.ui.theme.BridgeThemeTokens
import io.bridge.app.ui.theme.HoneyButton
import io.bridge.app.ui.theme.InkOutlinedButton
import io.bridge.app.ui.theme.SkyInkCard
import io.bridge.app.ui.theme.StatusPill

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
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
    onThemeModeChanged: (BridgeThemeMode) -> Unit = { viewModel.setThemeMode(it) },
    onAutoCheckUpdatesChanged: (Boolean) -> Unit = {},
    onCheckForUpdates: () -> Unit = {},
    onInstallUpdate: (UiUpdateStatus.Ready) -> Unit = {},
    onSkipUpdateVersion: (String) -> Unit = { viewModel.skipUpdateVersion(it) },
    onOpenInstallPermissionSettings: () -> Unit = {},
) {
    var tab by remember { mutableStateOf(AppTab.Devices) }
    val snackbarHostState = remember { SnackbarHostState() }
    val context = LocalContext.current
    val palette = BridgeThemeTokens.palette

    LaunchedEffect(state.error, state.notice) {
        val message = state.error ?: state.notice ?: return@LaunchedEffect
        snackbarHostState.showSnackbar(message)
        viewModel.clearMessage()
    }

    val pendingOffer = state.pendingOffers.firstOrNull()

    Scaffold(
        containerColor = palette.canvas,
        topBar = {
            Column {
                CenterAlignedTopAppBar(
                    colors = TopAppBarDefaults.centerAlignedTopAppBarColors(
                        containerColor = palette.skyHeader,
                        titleContentColor = palette.textPrimary,
                    ),
                    title = {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            BridgeBeeMark()
                            Text(
                                text = if (state.status.name.isNotBlank()) {
                                    "Bridge — ${state.status.name}"
                                } else {
                                    stringResource(R.string.app_name)
                                },
                                style = MaterialTheme.typography.titleMedium,
                                color = palette.textPrimary,
                            )
                        }
                    },
                    actions = {
                        val tierLabel = when (state.license.tier) {
                            "pro" -> "PRO"
                            "team" -> "TEAM"
                            "trial" -> "TRIAL"
                            else -> "FREE"
                        }
                        val tierDot = when (state.license.tier) {
                            "pro", "team" -> palette.online
                            "trial" -> palette.honey
                            else -> palette.textMuted
                        }
                        StatusPill(
                            label = tierLabel,
                            dotColor = tierDot,
                            backgroundColor = if (state.license.active) palette.cardWarm else palette.card,
                            modifier = Modifier.padding(end = 10.dp),
                        )
                    },
                )
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(palette.borderWidth)
                        .background(palette.border),
                )
            }
        },
        snackbarHost = { SnackbarHost(snackbarHostState) },
        bottomBar = {
            Column {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(palette.borderWidth)
                        .background(palette.border),
                )
                NavigationBar(
                    containerColor = palette.skyHeader,
                    contentColor = palette.textPrimary,
                ) {
                    val navColors = NavigationBarItemDefaults.colors(
                        selectedIconColor = palette.onHoney,
                        selectedTextColor = palette.textPrimary,
                        indicatorColor = palette.honey,
                        unselectedIconColor = palette.textPrimary.copy(alpha = 0.78f),
                        unselectedTextColor = palette.textPrimary.copy(alpha = 0.78f),
                    )
                    NavigationBarItem(
                        selected = tab == AppTab.Devices,
                        onClick = { tab = AppTab.Devices },
                        icon = { Icon(Icons.Filled.Devices, contentDescription = null) },
                        label = { Text(stringResource(R.string.tab_devices)) },
                        colors = navColors,
                        modifier = Modifier.testTag("tab_devices"),
                    )
                    NavigationBarItem(
                        selected = tab == AppTab.Touchpad,
                        onClick = { tab = AppTab.Touchpad },
                        icon = { Icon(Icons.Filled.TouchApp, contentDescription = null) },
                        label = { Text(stringResource(R.string.tab_touchpad)) },
                        colors = navColors,
                        modifier = Modifier.testTag("tab_touchpad"),
                    )
                    NavigationBarItem(
                        selected = tab == AppTab.Files,
                        onClick = { tab = AppTab.Files },
                        icon = { Icon(Icons.Filled.Folder, contentDescription = null) },
                        label = { Text(stringResource(R.string.tab_files)) },
                        colors = navColors,
                        modifier = Modifier.testTag("tab_files"),
                    )
                    NavigationBarItem(
                        selected = tab == AppTab.Clipboard,
                        onClick = { tab = AppTab.Clipboard },
                        icon = { Icon(Icons.Filled.ContentPaste, contentDescription = null) },
                        label = { Text(stringResource(R.string.tab_clipboard)) },
                        colors = navColors,
                        modifier = Modifier.testTag("tab_clipboard"),
                    )
                    NavigationBarItem(
                        selected = tab == AppTab.Settings,
                        onClick = { tab = AppTab.Settings },
                        icon = { Icon(Icons.Filled.Settings, contentDescription = null) },
                        label = { Text(stringResource(R.string.tab_settings)) },
                        colors = navColors,
                        modifier = Modifier.testTag("tab_settings"),
                    )
                }
            }
        },
    ) { innerPadding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .background(palette.canvas)
                .padding(innerPadding),
        ) {
            when (val upd = state.updateStatus) {
                is UiUpdateStatus.Downloading -> {
                    val doneFmt = Formatter.formatShortFileSize(context, upd.downloaded)
                    val total = upd.total
                    SkyInkCard(
                        warm = true,
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 12.dp, vertical = 6.dp)
                            .testTag("update_banner"),
                    ) {
                        val text = if (total != null && total > 0L) {
                            val pct = ((upd.downloaded * 100L) / total).coerceIn(0L, 100L).toInt()
                            val totalFmt = Formatter.formatShortFileSize(context, total)
                            stringResource(
                                R.string.settings_update_downloading_pct,
                                upd.version,
                                pct,
                                doneFmt,
                                totalFmt,
                            )
                        } else {
                            stringResource(
                                R.string.settings_update_downloading_indet,
                                upd.version,
                                doneFmt,
                            )
                        }
                        Text(text = text, style = MaterialTheme.typography.titleSmall)
                        Spacer(Modifier.height(6.dp))
                        if (total != null && total > 0L) {
                            LinearProgressIndicator(
                                progress = { (upd.downloaded.toFloat() / total.toFloat()).coerceIn(0f, 1f) },
                                color = palette.honey,
                                trackColor = palette.cloudAccent,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        } else {
                            LinearProgressIndicator(
                                color = palette.honey,
                                trackColor = palette.cloudAccent,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }

                is UiUpdateStatus.Ready -> {
                    if (state.dismissedUpdateVersion != upd.version &&
                        state.skippedUpdateVersion != upd.version
                    ) {
                        SkyInkCard(
                            warm = true,
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 12.dp, vertical = 6.dp)
                                .testTag("update_banner"),
                        ) {
                            Text(
                                text = stringResource(R.string.settings_update_ready, upd.version),
                                style = MaterialTheme.typography.titleSmall,
                            )
                            if (upd.notes.isNotBlank()) {
                                Spacer(Modifier.height(4.dp))
                                Text(
                                    text = upd.notes.take(180),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = palette.textMuted,
                                )
                            }
                            if (!state.canInstallPackages) {
                                Spacer(Modifier.height(8.dp))
                                HintBubble(
                                    title = stringResource(R.string.settings_update_unknown_sources_title),
                                    text = stringResource(R.string.settings_update_unknown_sources_hint),
                                    icon = Icons.Filled.Security,
                                    tailPosition = HintTailPosition.TopStart,
                                    actionLabel = stringResource(R.string.action_open_settings),
                                    onAction = onOpenInstallPermissionSettings,
                                )
                            }
                            Spacer(Modifier.height(8.dp))
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                HoneyButton(
                                    onClick = { onInstallUpdate(upd) },
                                    modifier = Modifier.testTag("install_update_btn"),
                                ) {
                                    Text(stringResource(R.string.action_install))
                                }
                                InkOutlinedButton(onClick = { onSkipUpdateVersion(upd.version) }) {
                                    Text(stringResource(R.string.action_skip_version))
                                }
                                TextButton(onClick = { viewModel.dismissUpdateBanner() }) {
                                    Text(stringResource(R.string.action_later))
                                }
                            }
                        }
                    }
                }

                else -> Unit
            }

            if (pendingOffer != null) {
                val sizeLabel = Formatter.formatShortFileSize(context, pendingOffer.bytes)
                SkyInkCard(
                    warm = true,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 6.dp)
                        .testTag("incoming_offer_banner"),
                ) {
                    Text(
                        text = stringResource(R.string.files_incoming_banner, pendingOffer.items, sizeLabel),
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        text = pendingOffer.names.joinToString(", ").ifBlank { pendingOffer.id.take(8) },
                        style = MaterialTheme.typography.bodySmall,
                        color = palette.textMuted,
                    )
                    Spacer(Modifier.height(8.dp))
                    Row {
                        HoneyButton(
                            onClick = { viewModel.acceptTransfer(pendingOffer.id) },
                            modifier = Modifier.testTag("accept_offer_btn"),
                        ) {
                            Text(stringResource(R.string.action_accept))
                        }
                        Spacer(Modifier.width(8.dp))
                        InkOutlinedButton(
                            onClick = { viewModel.declineTransfer(pendingOffer.id) },
                            modifier = Modifier.testTag("decline_offer_btn"),
                        ) {
                            Text(stringResource(R.string.action_decline))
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
                    onRequestPairing = { target -> viewModel.requestPairing(target) },
                    onAcceptPairing = { id -> viewModel.acceptPairing(id) },
                    onDeclinePairing = { id -> viewModel.declinePairing(id) },
                    onParseQr = { uri -> viewModel.parseQrUri(uri) },
                    onValidateUrl = { url -> viewModel.isValidOpenUrl(url) },
                    onConnectManual = { id, addr -> viewModel.connectManual(id, addr) },
                    onUnpair = { id -> viewModel.unpair(id) },
                    onTogglePerm = { id, code -> viewModel.togglePermission(id, code) },
                    onSendControl = { id, cmd -> viewModel.sendControl(id, cmd) },
                    onWakePeer = { id -> viewModel.wakePeer(id) },
                    onDiagnoseNetwork = { viewModel.diagnoseNetwork() },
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
                    onThemeModeChanged = onThemeModeChanged,
                    onActivateLicense = { viewModel.activateLicense(it) },
                    onClearLicense = { viewModel.clearLicense() },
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
                    onSkipUpdateVersion = onSkipUpdateVersion,
                    onOpenInstallPermissionSettings = onOpenInstallPermissionSettings,
                )
            }
        }
    }

    if (pendingSharePaths.isNotEmpty()) {
        AlertDialog(
            onDismissRequest = onDismissSharePicker,
            containerColor = palette.card,
            titleContentColor = palette.textPrimary,
            textContentColor = palette.textPrimary,
            title = { Text(stringResource(R.string.files_share_dialog_title, pendingSharePaths.size)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (state.peers.isEmpty()) {
                        Text(stringResource(R.string.files_share_no_peers))
                    } else {
                        state.peers.forEach { peer ->
                            HoneyButton(
                                onClick = { onConfirmShareTarget(peer.id) },
                                enabled = peer.connected,
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                val onlineLabel = if (peer.connected) {
                                    stringResource(R.string.devices_online)
                                } else {
                                    stringResource(R.string.devices_offline)
                                }
                                Text("${peer.name ?: peer.fingerprint} ($onlineLabel)")
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = onDismissSharePicker) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }
}
