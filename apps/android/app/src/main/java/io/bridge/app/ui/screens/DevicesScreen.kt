package io.bridge.app.ui.screens

import android.graphics.Bitmap
import android.graphics.Color as AndroidColor
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.BatteryChargingFull
import androidx.compose.material.icons.filled.BatteryStd
import androidx.compose.material.icons.filled.Bedtime
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.DesktopAccessDisabled
import androidx.compose.material.icons.filled.HealthAndSafety
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Laptop
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.NotificationsActive
import androidx.compose.material.icons.filled.OpenInBrowser
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.PowerSettingsNew
import androidx.compose.material.icons.filled.QrCode2
import androidx.compose.material.icons.filled.QrCodeScanner
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material.icons.filled.Smartphone
import androidx.compose.material.icons.filled.VolumeOff
import androidx.compose.material.icons.filled.VolumeUp
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material.icons.filled.WorkspacePremium
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import io.bridge.app.R
import io.bridge.app.model.PermissionCodes
import io.bridge.app.model.QrPreview
import io.bridge.app.model.UiAppState
import io.bridge.app.model.UiControlCommand
import io.bridge.app.model.UiMediaAction
import io.bridge.app.model.UiPeer
import io.bridge.app.ui.components.HintBubble
import io.bridge.app.ui.components.HintTailPosition
import io.bridge.app.ui.theme.BridgeThemeTokens
import io.bridge.app.ui.theme.HoneyButton
import io.bridge.app.ui.theme.InkOutlinedButton
import io.bridge.app.ui.theme.SkyInkCard
import io.bridge.app.ui.theme.StatusPill
import kotlin.math.roundToInt

private data class PendingConfirmPower(
    val peerId: String,
    val peerLabel: String,
    val command: UiControlCommand,
)

private data class PendingUrlTarget(
    val peerId: String,
    val peerLabel: String,
)

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun DevicesScreen(
    state: UiAppState,
    pendingQrUri: String?,
    onConsumeQrUri: () -> Unit,
    onRefresh: () -> Unit,
    onOpenPairing: () -> Unit,
    onClosePairing: () -> Unit,
    onPairCode: (String, String) -> Unit,
    onPairUri: (String) -> Unit,
    onRequestPairing: (String) -> Unit,
    onAcceptPairing: (String) -> Unit,
    onDeclinePairing: (String) -> Unit,
    onParseQr: (String) -> QrPreview?,
    onValidateUrl: (String) -> Boolean,
    onConnectManual: (String, String) -> Unit,
    onUnpair: (String) -> Unit,
    onTogglePerm: (String, Int) -> Unit,
    onSendControl: (String, UiControlCommand) -> Unit,
    onWakePeer: (String) -> Unit,
    onDiagnoseNetwork: () -> Unit,
) {
    val palette = BridgeThemeTokens.palette
    var targetInput by remember { mutableStateOf("") }
    var codeInput by remember { mutableStateOf("") }
    var uriInput by remember { mutableStateOf("") }
    var showScanner by remember { mutableStateOf(false) }
    var confirmPower by remember { mutableStateOf<PendingConfirmPower?>(null) }
    var openUrlTarget by remember { mutableStateOf<PendingUrlTarget?>(null) }
    var openUrlDraft by remember { mutableStateOf("https://") }

    LaunchedEffect(pendingQrUri) {
        if (!pendingQrUri.isNullOrBlank()) {
            uriInput = pendingQrUri
            onConsumeQrUri()
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // Local phone identity & quick pairing bar
        SkyInkCard(warm = true, modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = stringResource(
                            R.string.devices_this_phone,
                            state.status.fingerprint.ifBlank { stringResource(R.string.devices_starting) },
                        ),
                        style = MaterialTheme.typography.titleMedium,
                    )
                    Spacer(Modifier.height(2.dp))
                    Text(
                        text = stringResource(
                            R.string.devices_state_listen,
                            state.status.state,
                            state.status.listenAddr.ifBlank { "—" },
                        ),
                        style = MaterialTheme.typography.bodySmall,
                        color = palette.textMuted,
                    )
                }
                StatusPill(
                    label = state.status.state,
                    dotColor = if (state.status.state == "connected") palette.online else palette.amber,
                )
            }
            Spacer(Modifier.height(10.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                HoneyButton(
                    onClick = onOpenPairing,
                    enabled = !state.busy,
                    modifier = Modifier.testTag("show_code_btn"),
                ) {
                    Icon(Icons.Filled.QrCode2, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.devices_show_code_qr))
                }
                InkOutlinedButton(onClick = { showScanner = true }) {
                    Icon(Icons.Filled.QrCodeScanner, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.devices_scan_qr))
                }
                InkOutlinedButton(onClick = onRefresh) {
                    Icon(Icons.Filled.Refresh, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(4.dp))
                    Text(stringResource(R.string.action_refresh))
                }
            }
        }

        // Incoming confirmation-based pairing requests with 8-character SAS
        if (state.pendingPairingRequests.isNotEmpty()) {
            state.pendingPairingRequests.forEach { req ->
                SkyInkCard(
                    warm = true,
                    modifier = Modifier
                        .fillMaxWidth()
                        .testTag("incoming_pair_card_${req.fingerprint}"),
                ) {
                    Text(
                        text = stringResource(R.string.devices_incoming_pair_title),
                        style = MaterialTheme.typography.titleSmall,
                        color = palette.amber,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        text = "${req.name} (${req.platform}) • ${req.fingerprint}",
                        style = MaterialTheme.typography.titleMedium,
                    )
                    Spacer(Modifier.height(8.dp))
                    Surface(
                        shape = RoundedCornerShape(10.dp),
                        color = palette.honey,
                        border = BorderStroke(palette.borderWidth, palette.border),
                    ) {
                        Text(
                            text = stringResource(R.string.devices_incoming_pair_sas, req.sas),
                            style = MaterialTheme.typography.titleMedium.copy(
                                fontFamily = FontFamily.Monospace,
                                fontWeight = FontWeight.ExtraBold,
                            ),
                            color = palette.onHoney,
                            modifier = Modifier
                                .padding(horizontal = 12.dp, vertical = 6.dp)
                                .testTag("incoming_pair_sas"),
                        )
                    }
                    Spacer(Modifier.height(8.dp))
                    HintBubble(
                        text = stringResource(R.string.devices_incoming_pair_hint, req.name),
                        icon = Icons.Filled.Info,
                        tailPosition = HintTailPosition.TopStart,
                    )
                    Spacer(Modifier.height(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        HoneyButton(
                            onClick = { onAcceptPairing(req.deviceId) },
                            modifier = Modifier.testTag("accept_pair_btn_${req.fingerprint}"),
                        ) {
                            Text(stringResource(R.string.action_accept))
                        }
                        InkOutlinedButton(
                            onClick = { onDeclinePairing(req.deviceId) },
                            modifier = Modifier.testTag("decline_pair_btn_${req.fingerprint}"),
                        ) {
                            Text(stringResource(R.string.action_decline))
                        }
                    }
                }
            }
        }

        // Paired devices & PC Remote Control (Fleet Control)
        Text(
            text = stringResource(R.string.devices_paired_header, state.peers.size),
            style = MaterialTheme.typography.titleMedium,
            color = palette.textPrimary,
        )
        if (state.peers.isEmpty()) {
            HintBubble(
                text = stringResource(R.string.devices_paired_empty),
                icon = Icons.Filled.Computer,
                tailPosition = HintTailPosition.BottomStart,
            )
        } else {
            if (!state.license.fleetControlEnabled) {
                HintBubble(
                    text = stringResource(R.string.fleet_pro_locked_hint),
                    icon = Icons.Filled.WorkspacePremium,
                    tailPosition = HintTailPosition.BottomStart,
                )
            }
            state.peers.forEach { peer ->
                PeerFleetCard(
                    peer = peer,
                    fleetEnabled = state.license.fleetControlEnabled,
                    onUnpair = { onUnpair(peer.id) },
                    onTogglePerm = { code -> onTogglePerm(peer.id, code) },
                    onSendControl = { cmd -> onSendControl(peer.id, cmd) },
                    onConfirmPower = { cmd ->
                        confirmPower = PendingConfirmPower(
                            peerId = peer.id,
                            peerLabel = peer.name ?: peer.fingerprint,
                            command = cmd,
                        )
                    },
                    onOpenUrlDialog = {
                        openUrlDraft = "https://"
                        openUrlTarget = PendingUrlTarget(
                            peerId = peer.id,
                            peerLabel = peer.name ?: peer.fingerprint,
                        )
                    },
                    onWakePeer = { onWakePeer(peer.id) },
                )
            }
        }

        // Nearby LAN devices (mDNS + UDP beacon)
        Text(
            text = stringResource(R.string.devices_nearby_header, state.nearby.size),
            style = MaterialTheme.typography.titleMedium,
            color = palette.textPrimary,
        )
        if (state.nearby.isEmpty()) {
            SkyInkCard(modifier = Modifier.fillMaxWidth()) {
                Text(
                    text = stringResource(R.string.devices_nearby_empty),
                    style = MaterialTheme.typography.bodySmall,
                    color = palette.textMuted,
                )
            }
        } else {
            state.nearby.forEach { n ->
                SkyInkCard(modifier = Modifier.fillMaxWidth()) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(n.name ?: n.fingerprint, style = MaterialTheme.typography.titleSmall)
                            Text(
                                text = "${n.fingerprint} • ${n.addrs.firstOrNull() ?: stringResource(R.string.devices_no_addr)}",
                                style = MaterialTheme.typography.bodySmall,
                                color = palette.textMuted,
                            )
                        }
                        if (!n.paired) {
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                HoneyButton(
                                    onClick = { onRequestPairing(n.fingerprint) },
                                    enabled = !state.busy,
                                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                                ) {
                                    Text(stringResource(R.string.devices_request_pair))
                                }
                                InkOutlinedButton(
                                    onClick = { targetInput = n.fingerprint },
                                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                                ) {
                                    Text(stringResource(R.string.action_select))
                                }
                            }
                        } else if (n.addrs.isNotEmpty()) {
                            InkOutlinedButton(onClick = { onConnectManual(n.id, n.addrs.first()) }) {
                                Text(stringResource(R.string.action_connect))
                            }
                        }
                    }
                }
            }
        }

        // Manual code / QR URI pairing card
        SkyInkCard(modifier = Modifier.fillMaxWidth()) {
            Text(
                text = stringResource(R.string.devices_pair_title),
                style = MaterialTheme.typography.titleSmall,
            )
            Spacer(Modifier.height(6.dp))
            HintBubble(
                text = stringResource(R.string.devices_pair_hint),
                icon = Icons.Filled.QrCodeScanner,
                tailPosition = HintTailPosition.BottomStart,
            )
            Spacer(Modifier.height(8.dp))
            OutlinedTextField(
                value = targetInput,
                onValueChange = { targetInput = it },
                label = { Text(stringResource(R.string.devices_target_label)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(8.dp))
            OutlinedTextField(
                value = codeInput,
                onValueChange = { codeInput = it.filter(Char::isDigit).take(6) },
                label = { Text(stringResource(R.string.devices_code_label)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(8.dp))
            HoneyButton(
                onClick = { onPairCode(targetInput.trim(), codeInput.trim()) },
                enabled = targetInput.isNotBlank() && codeInput.length == 6 && !state.busy,
            ) {
                Text(stringResource(R.string.devices_pair_by_code))
            }

            Spacer(Modifier.height(10.dp))
            OutlinedTextField(
                value = uriInput,
                onValueChange = { uriInput = it },
                label = { Text(stringResource(R.string.devices_pair_uri_label)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            val preview = remember(uriInput) {
                if (uriInput.isNotBlank()) onParseQr(uriInput) else null
            }
            if (preview != null) {
                Spacer(Modifier.height(4.dp))
                Text(
                    text = stringResource(
                        R.string.devices_pair_target_preview,
                        preview.fingerprint,
                        preview.addrs.joinToString(),
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = palette.online,
                )
            }
            Spacer(Modifier.height(8.dp))
            InkOutlinedButton(
                onClick = { onPairUri(uriInput.trim()) },
                enabled = preview != null && !state.busy,
            ) {
                Text(stringResource(R.string.devices_pair_by_qr))
            }
        }

        // Embedded Mini Network Doctor block
        SkyInkCard(
            modifier = Modifier
                .fillMaxWidth()
                .testTag("network_doctor_card"),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = Icons.Filled.HealthAndSafety,
                        contentDescription = null,
                        tint = palette.amber,
                    )
                    Text(
                        text = stringResource(R.string.doctor_title),
                        style = MaterialTheme.typography.titleSmall,
                    )
                }
                InkOutlinedButton(
                    onClick = onDiagnoseNetwork,
                    enabled = !state.busy,
                    modifier = Modifier.testTag("run_doctor_btn"),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                ) {
                    Text(stringResource(R.string.doctor_run))
                }
            }
            val diag = state.networkDiagnosis
            if (diag != null) {
                Spacer(Modifier.height(8.dp))
                Text(
                    text = stringResource(
                        R.string.doctor_lan_ip,
                        diag.selectedLanIp ?: "—",
                        diag.quicPort,
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = palette.textPrimary,
                )
                Spacer(Modifier.height(2.dp))
                Text(
                    text = stringResource(
                        R.string.doctor_discovery_line,
                        if (diag.mdnsActive) stringResource(R.string.doctor_active) else stringResource(R.string.doctor_inactive),
                        if (diag.udpBeaconActive) stringResource(R.string.doctor_active) else stringResource(R.string.doctor_inactive),
                        diag.udpBeaconPort,
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = palette.textMuted,
                )
                if (diag.vpnDefaultRoute) {
                    Spacer(Modifier.height(8.dp))
                    HintBubble(
                        text = stringResource(
                            R.string.doctor_vpn_warning,
                            diag.vpnAdapterNames.joinToString().ifBlank { "VPN" },
                        ),
                        icon = Icons.Filled.Warning,
                        tailPosition = HintTailPosition.TopStart,
                    )
                }
                Spacer(Modifier.height(6.dp))
                if (diag.issues.isEmpty()) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Filled.CheckCircle,
                            contentDescription = null,
                            tint = palette.online,
                            modifier = Modifier.size(16.dp),
                        )
                        Text(
                            text = stringResource(R.string.doctor_no_issues),
                            style = MaterialTheme.typography.bodySmall,
                            color = palette.online,
                        )
                    }
                } else {
                    diag.issues.forEach { issue ->
                        val tint = when (issue.severity) {
                            "error" -> palette.error
                            "warning" -> palette.amber
                            else -> palette.textMuted
                        }
                        Column(modifier = Modifier.padding(top = 6.dp)) {
                            Text(
                                text = issue.title,
                                style = MaterialTheme.typography.labelLarge,
                                color = tint,
                            )
                            Text(
                                text = issue.recommendation,
                                style = MaterialTheme.typography.bodySmall,
                                color = palette.textMuted,
                            )
                        }
                    }
                }
            }
        }
    }

    // Pairing code + QR modal
    val invite = state.pairingInvite
    if (invite != null) {
        val qrBitmap = remember(invite.qrUri) { renderQrBitmap(invite.qrUri, 420) }
        AlertDialog(
            onDismissRequest = onClosePairing,
            containerColor = palette.card,
            titleContentColor = palette.textPrimary,
            textContentColor = palette.textPrimary,
            title = { Text(stringResource(R.string.devices_pairing_code_title)) },
            text = {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Surface(
                        shape = RoundedCornerShape(12.dp),
                        color = palette.honey,
                        border = BorderStroke(palette.borderWidth, palette.border),
                    ) {
                        Text(
                            text = invite.code,
                            style = MaterialTheme.typography.headlineMedium,
                            color = palette.onHoney,
                            modifier = Modifier
                                .padding(horizontal = 16.dp, vertical = 6.dp)
                                .testTag("pairing_code_value"),
                        )
                    }
                    if (qrBitmap != null) {
                        Image(
                            bitmap = qrBitmap.asImageBitmap(),
                            contentDescription = stringResource(R.string.devices_pairing_code_title),
                            modifier = Modifier.size(210.dp),
                        )
                    }
                    Text(
                        text = stringResource(R.string.devices_pairing_expires, invite.expiresSecs),
                        style = MaterialTheme.typography.bodySmall,
                        color = palette.textMuted,
                    )
                }
            },
            confirmButton = {
                TextButton(onClick = onClosePairing) {
                    Text(stringResource(R.string.action_close))
                }
            },
        )
    }

    // Confirmation dialog for destructive/disruptive remote power actions (Lock / Sleep / Display Off)
    val powerReq = confirmPower
    if (powerReq != null) {
        val bodyText = when (powerReq.command) {
            UiControlCommand.LockScreen -> stringResource(R.string.fleet_confirm_lock, powerReq.peerLabel)
            UiControlCommand.Sleep -> stringResource(R.string.fleet_confirm_sleep, powerReq.peerLabel)
            UiControlCommand.DisplayOff -> stringResource(R.string.fleet_confirm_display_off, powerReq.peerLabel)
            else -> ""
        }
        AlertDialog(
            onDismissRequest = { confirmPower = null },
            containerColor = palette.card,
            titleContentColor = palette.textPrimary,
            textContentColor = palette.textPrimary,
            title = { Text(stringResource(R.string.fleet_confirm_title)) },
            text = { Text(bodyText) },
            confirmButton = {
                HoneyButton(
                    onClick = {
                        onSendControl(powerReq.peerId, powerReq.command)
                        confirmPower = null
                    },
                    modifier = Modifier.testTag("confirm_power_yes_btn"),
                ) {
                    Text(stringResource(R.string.fleet_confirm_yes))
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmPower = null }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }

    // Open URL dialog with strict http(s):// validation
    val urlReq = openUrlTarget
    if (urlReq != null) {
        val urlValid = remember(openUrlDraft) { onValidateUrl(openUrlDraft.trim()) }
        AlertDialog(
            onDismissRequest = { openUrlTarget = null },
            containerColor = palette.card,
            titleContentColor = palette.textPrimary,
            textContentColor = palette.textPrimary,
            title = { Text(stringResource(R.string.fleet_open_url_title, urlReq.peerLabel)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedTextField(
                        value = openUrlDraft,
                        onValueChange = { openUrlDraft = it },
                        label = { Text(stringResource(R.string.fleet_open_url_label)) },
                        singleLine = true,
                        isError = openUrlDraft.isNotBlank() && !urlValid,
                        modifier = Modifier
                            .fillMaxWidth()
                            .testTag("open_url_input"),
                    )
                    if (openUrlDraft.isNotBlank() && !urlValid) {
                        Text(
                            text = stringResource(R.string.fleet_open_url_invalid),
                            style = MaterialTheme.typography.bodySmall,
                            color = palette.error,
                        )
                    }
                }
            },
            confirmButton = {
                HoneyButton(
                    onClick = {
                        onSendControl(urlReq.peerId, UiControlCommand.OpenUrl(openUrlDraft.trim()))
                        openUrlTarget = null
                    },
                    enabled = urlValid,
                    modifier = Modifier.testTag("open_url_send_btn"),
                ) {
                    Text(stringResource(R.string.action_send))
                }
            },
            dismissButton = {
                TextButton(onClick = { openUrlTarget = null }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }

    if (showScanner) {
        QrScannerDialog(
            onScanned = { raw ->
                showScanner = false
                uriInput = raw
                onPairUri(raw)
            },
            onDismiss = { showScanner = false },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PeerFleetCard(
    peer: UiPeer,
    fleetEnabled: Boolean,
    onUnpair: () -> Unit,
    onTogglePerm: (Int) -> Unit,
    onSendControl: (UiControlCommand) -> Unit,
    onConfirmPower: (UiControlCommand) -> Unit,
    onOpenUrlDialog: () -> Unit,
    onWakePeer: () -> Unit,
) {
    val palette = BridgeThemeTokens.palette
    val telemetry = peer.telemetry
    var volumeDraft by remember(peer.id, telemetry?.volume) {
        mutableFloatStateOf((telemetry?.volume ?: 50).toFloat())
    }

    SkyInkCard(
        modifier = Modifier
            .fillMaxWidth()
            .testTag("peer_card_${peer.fingerprint}"),
    ) {
        // Header: device icon, name, status pill, unpair
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                modifier = Modifier.weight(1f),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    color = if (peer.connected) palette.cloudAccent else palette.cardWarm,
                    border = BorderStroke(1.2.dp, palette.border),
                ) {
                    Icon(
                        imageVector = platformIcon(peer.platform),
                        contentDescription = peer.platform,
                        tint = palette.textPrimary,
                        modifier = Modifier.padding(8.dp).size(20.dp),
                    )
                }
                Column {
                    Text(
                        text = peer.name ?: peer.fingerprint,
                        style = MaterialTheme.typography.titleMedium,
                    )
                    val rtt = peer.rttUs?.let { "${"%.1f".format(it / 1000.0)} ms" } ?: "—"
                    val ver = telemetry?.appVersion?.takeIf { it.isNotBlank() } ?: peer.appVersion
                    val meta = buildList {
                        add(peer.platform)
                        add("RTT $rtt")
                        if (!ver.isNullOrBlank()) add("v$ver")
                    }.joinToString(" • ")
                    Text(
                        text = meta,
                        style = MaterialTheme.typography.bodySmall,
                        color = palette.textMuted,
                    )
                }
            }
            Column(horizontalAlignment = Alignment.End) {
                StatusPill(
                    label = if (peer.connected) {
                        stringResource(R.string.devices_online)
                    } else {
                        stringResource(R.string.devices_offline)
                    },
                    dotColor = if (peer.connected) palette.online else palette.textMuted,
                )
                TextButton(
                    onClick = onUnpair,
                    contentPadding = PaddingValues(horizontal = 6.dp, vertical = 2.dp),
                ) {
                    Text(stringResource(R.string.action_unpair), color = palette.error)
                }
            }
        }

        // Live telemetry chips (battery, network, lock state)
        if (telemetry != null && (telemetry.batteryPercent != null || !telemetry.activeNetwork.isNullOrBlank())) {
            Spacer(Modifier.height(8.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                telemetry.batteryPercent?.let { pct ->
                    Surface(
                        shape = RoundedCornerShape(999.dp),
                        color = palette.cardWarm,
                        border = BorderStroke(1.2.dp, palette.border),
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 9.dp, vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Icon(
                                imageVector = if (telemetry.batteryCharging) {
                                    Icons.Filled.BatteryChargingFull
                                } else {
                                    Icons.Filled.BatteryStd
                                },
                                contentDescription = null,
                                tint = if (telemetry.batteryCharging) palette.online else palette.textPrimary,
                                modifier = Modifier.size(15.dp),
                            )
                            Text(
                                text = if (telemetry.batteryCharging) {
                                    stringResource(R.string.fleet_battery_charging, pct)
                                } else {
                                    stringResource(R.string.fleet_battery_percent, pct)
                                },
                                style = MaterialTheme.typography.labelSmall,
                            )
                        }
                    }
                }
                telemetry.activeNetwork?.takeIf { it.isNotBlank() }?.let { net ->
                    StatusPill(
                        label = net,
                        dotColor = palette.online,
                        backgroundColor = palette.cardWarm,
                    )
                }
            }
        }

        // Connected PC Remote Control Deck
        if (peer.connected) {
            Spacer(Modifier.height(10.dp))
            HorizontalDivider(thickness = 1.dp, color = palette.border.copy(alpha = 0.25f))
            Spacer(Modifier.height(10.dp))

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = stringResource(R.string.fleet_remote_title),
                    style = MaterialTheme.typography.titleSmall,
                )
                if (!fleetEnabled) {
                    StatusPill(
                        label = stringResource(R.string.fleet_pro_badge),
                        dotColor = palette.amber,
                        backgroundColor = palette.honey,
                        textColor = palette.onHoney,
                    )
                }
            }

            // Volume slider + Mute
            if (telemetry == null || telemetry.canVolume) {
                Spacer(Modifier.height(6.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = stringResource(R.string.fleet_volume_label, volumeDraft.roundToInt()),
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.width(96.dp),
                    )
                    Slider(
                        value = volumeDraft,
                        onValueChange = { volumeDraft = it },
                        onValueChangeFinished = {
                            onSendControl(UiControlCommand.SetVolume(volumeDraft.roundToInt()))
                        },
                        valueRange = 0f..100f,
                        enabled = fleetEnabled,
                        colors = SliderDefaults.colors(
                            thumbColor = palette.honey,
                            activeTrackColor = palette.amber,
                            inactiveTrackColor = palette.cloudAccent,
                        ),
                        modifier = Modifier.weight(1f),
                    )
                    val isMuted = telemetry?.muted == true
                    InkOutlinedButton(
                        onClick = { onSendControl(UiControlCommand.SetMute(!isMuted)) },
                        enabled = fleetEnabled,
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                        modifier = Modifier.testTag("mute_btn_${peer.fingerprint}"),
                    ) {
                        Icon(
                            imageVector = if (isMuted) Icons.Filled.VolumeOff else Icons.Filled.VolumeUp,
                            contentDescription = if (isMuted) {
                                stringResource(R.string.fleet_unmute)
                            } else {
                                stringResource(R.string.fleet_mute)
                            },
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
            }

            // Media transport (Prev / PlayPause / Next)
            if (telemetry == null || telemetry.canMedia) {
                Spacer(Modifier.height(6.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    InkOutlinedButton(
                        onClick = { onSendControl(UiControlCommand.Media(UiMediaAction.Prev)) },
                        enabled = fleetEnabled,
                        modifier = Modifier.weight(1f),
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 6.dp),
                    ) {
                        Icon(Icons.Filled.SkipPrevious, contentDescription = stringResource(R.string.fleet_media_prev))
                    }
                    HoneyButton(
                        onClick = { onSendControl(UiControlCommand.Media(UiMediaAction.PlayPause)) },
                        enabled = fleetEnabled,
                        modifier = Modifier
                            .weight(1.2f)
                            .testTag("media_play_btn_${peer.fingerprint}"),
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 6.dp),
                    ) {
                        Icon(Icons.Filled.PlayArrow, contentDescription = stringResource(R.string.fleet_media_play_pause))
                    }
                    InkOutlinedButton(
                        onClick = { onSendControl(UiControlCommand.Media(UiMediaAction.Next)) },
                        enabled = fleetEnabled,
                        modifier = Modifier.weight(1f),
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 6.dp),
                    ) {
                        Icon(Icons.Filled.SkipNext, contentDescription = stringResource(R.string.fleet_media_next))
                    }
                }
            }

            // Power (with confirmation), Open URL, Ping
            Spacer(Modifier.height(8.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (telemetry == null || telemetry.canLock) {
                    InkOutlinedButton(
                        onClick = { onConfirmPower(UiControlCommand.LockScreen) },
                        enabled = fleetEnabled,
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                        modifier = Modifier.testTag("lock_btn_${peer.fingerprint}"),
                    ) {
                        Icon(Icons.Filled.Lock, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text(stringResource(R.string.fleet_lock))
                    }
                }
                if (telemetry == null || telemetry.canSleep) {
                    InkOutlinedButton(
                        onClick = { onConfirmPower(UiControlCommand.Sleep) },
                        enabled = fleetEnabled,
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                    ) {
                        Icon(Icons.Filled.Bedtime, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text(stringResource(R.string.fleet_sleep))
                    }
                }
                if (telemetry == null || telemetry.canDisplayOff) {
                    InkOutlinedButton(
                        onClick = { onConfirmPower(UiControlCommand.DisplayOff) },
                        enabled = fleetEnabled,
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                    ) {
                        Icon(Icons.Filled.DesktopAccessDisabled, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text(stringResource(R.string.fleet_display_off))
                    }
                }
                if (telemetry == null || telemetry.canOpenUrl) {
                    InkOutlinedButton(
                        onClick = onOpenUrlDialog,
                        enabled = fleetEnabled,
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                        modifier = Modifier.testTag("open_url_btn_${peer.fingerprint}"),
                    ) {
                        Icon(Icons.Filled.OpenInBrowser, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text(stringResource(R.string.fleet_open_url))
                    }
                }
                if (telemetry == null || telemetry.canPing) {
                    InkOutlinedButton(
                        onClick = { onSendControl(UiControlCommand.PingDevice) },
                        enabled = fleetEnabled,
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                        modifier = Modifier.testTag("ping_btn_${peer.fingerprint}"),
                    ) {
                        Icon(Icons.Filled.NotificationsActive, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text(stringResource(R.string.fleet_ping))
                    }
                }
            }
        } else if (peer.macAddrs.isNotEmpty()) {
            // Offline PC with saved MAC address -> Wake-on-LAN button
            Spacer(Modifier.height(10.dp))
            HoneyButton(
                onClick = onWakePeer,
                enabled = fleetEnabled,
                modifier = Modifier
                    .fillMaxWidth()
                    .testTag("wol_btn_${peer.fingerprint}"),
            ) {
                Icon(Icons.Filled.PowerSettingsNew, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text("${stringResource(R.string.fleet_wol_wake)} (${peer.macAddrs.first()})")
            }
        }

        // All 5 permissions including Control (code 5)
        Spacer(Modifier.height(10.dp))
        HorizontalDivider(thickness = 1.dp, color = palette.border.copy(alpha = 0.25f))
        Spacer(Modifier.height(6.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            val perms = listOf(
                PermissionCodes.INPUT to stringResource(R.string.perm_input),
                PermissionCodes.FILES to stringResource(R.string.perm_files),
                PermissionCodes.CLIPBOARD to stringResource(R.string.perm_clipboard),
                PermissionCodes.MIDI to stringResource(R.string.perm_midi),
                PermissionCodes.CONTROL to stringResource(R.string.perm_control),
            )
            perms.forEach { (code, label) ->
                FilterChip(
                    selected = peer.granted.contains(code),
                    onClick = { onTogglePerm(code) },
                    label = { Text(label) },
                    colors = FilterChipDefaults.filterChipColors(
                        selectedContainerColor = palette.honey,
                        selectedLabelColor = palette.onHoney,
                        containerColor = palette.card,
                        labelColor = palette.textPrimary,
                    ),
                    border = FilterChipDefaults.filterChipBorder(
                        enabled = true,
                        selected = peer.granted.contains(code),
                        borderColor = palette.border,
                        selectedBorderColor = palette.border,
                        borderWidth = 1.2.dp,
                        selectedBorderWidth = 1.5.dp,
                    ),
                )
            }
        }
    }
}

private fun platformIcon(platform: String): ImageVector = when (platform.lowercase()) {
    "android" -> Icons.Filled.Smartphone
    "macos" -> Icons.Filled.Laptop
    else -> Icons.Filled.Computer
}

private fun renderQrBitmap(content: String, sizePx: Int): Bitmap? =
    runCatching {
        val matrix = QRCodeWriter().encode(content, BarcodeFormat.QR_CODE, sizePx, sizePx)
        val bmp = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
        for (x in 0 until sizePx) {
            for (y in 0 until sizePx) {
                bmp.setPixel(x, y, if (matrix[x, y]) AndroidColor.BLACK else AndroidColor.WHITE)
            }
        }
        bmp
    }.getOrNull()
