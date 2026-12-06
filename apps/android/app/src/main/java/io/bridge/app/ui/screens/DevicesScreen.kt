package io.bridge.app.ui.screens

import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import io.bridge.app.model.PermissionCodes
import io.bridge.app.model.QrPreview
import io.bridge.app.model.UiAppState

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
    onParseQr: (String) -> QrPreview?,
    onConnectManual: (String, String) -> Unit,
    onUnpair: (String) -> Unit,
    onTogglePerm: (String, Int) -> Unit,
) {
    var targetInput by remember { mutableStateOf("") }
    var codeInput by remember { mutableStateOf("") }
    var uriInput by remember { mutableStateOf("") }
    var showScanner by remember { mutableStateOf(false) }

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
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = "This phone: ${state.status.fingerprint.ifBlank { "starting…" }}",
                    style = MaterialTheme.typography.titleMedium,
                )
                Text(
                    text = "State: ${state.status.state} • Listen: ${state.status.listenAddr.ifBlank { "—" }}",
                    style = MaterialTheme.typography.bodySmall,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        onClick = onOpenPairing,
                        enabled = !state.busy,
                        modifier = Modifier.testTag("show_code_btn"),
                    ) {
                        Text("Show code & QR")
                    }
                    OutlinedButton(onClick = { showScanner = true }) {
                        Text("Scan QR")
                    }
                    TextButton(onClick = onRefresh) {
                        Text("Refresh")
                    }
                }
            }
        }

        Card(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("Pair with a computer", style = MaterialTheme.typography.titleSmall)
                OutlinedTextField(
                    value = targetInput,
                    onValueChange = { targetInput = it },
                    label = { Text("Device fingerprint prefix or IP:port") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = codeInput,
                    onValueChange = { codeInput = it.filter(Char::isDigit).take(6) },
                    label = { Text("6-digit code") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Button(
                    onClick = { onPairCode(targetInput.trim(), codeInput.trim()) },
                    enabled = targetInput.isNotBlank() && codeInput.length == 6 && !state.busy,
                ) {
                    Text("Pair by code")
                }

                Spacer(Modifier.height(4.dp))
                OutlinedTextField(
                    value = uriInput,
                    onValueChange = { uriInput = it },
                    label = { Text("bridge://pair?fp=... link") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                val preview = remember(uriInput) {
                    if (uriInput.isNotBlank()) onParseQr(uriInput) else null
                }
                if (preview != null) {
                    Text(
                        text = "Target: ${preview.fingerprint} (${preview.addrs.joinToString()})",
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                OutlinedButton(
                    onClick = { onPairUri(uriInput.trim()) },
                    enabled = preview != null && !state.busy,
                ) {
                    Text("Pair by QR link")
                }
            }
        }

        Text("Nearby (${state.nearby.size})", style = MaterialTheme.typography.titleSmall)
        if (state.nearby.isEmpty()) {
            Text(
                text = "No nearby devices announced via mDNS yet.",
                style = MaterialTheme.typography.bodySmall,
            )
        } else {
            state.nearby.forEach { n ->
                Card(modifier = Modifier.fillMaxWidth()) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(12.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(n.name ?: n.fingerprint, style = MaterialTheme.typography.bodyMedium)
                            Text(
                                text = "${n.fingerprint} • ${n.addrs.firstOrNull() ?: "no addr"}",
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                        if (!n.paired) {
                            OutlinedButton(onClick = { targetInput = n.fingerprint }) {
                                Text("Select")
                            }
                        } else if (n.addrs.isNotEmpty()) {
                            OutlinedButton(onClick = { onConnectManual(n.id, n.addrs.first()) }) {
                                Text("Connect")
                            }
                        }
                    }
                }
            }
        }

        Text("Paired devices (${state.peers.size})", style = MaterialTheme.typography.titleSmall)
        if (state.peers.isEmpty()) {
            Text(
                text = "No paired devices yet.",
                style = MaterialTheme.typography.bodySmall,
            )
        } else {
            state.peers.forEach { peer ->
                Card(
                    modifier = Modifier
                        .fillMaxWidth()
                        .testTag("peer_card_${peer.fingerprint}"),
                ) {
                    Column(
                        modifier = Modifier.padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column {
                                Text(
                                    text = peer.name ?: peer.fingerprint,
                                    style = MaterialTheme.typography.titleSmall,
                                )
                                val rtt = peer.rttUs?.let { "${it / 1000.0} ms" } ?: "—"
                                Text(
                                    text = "${if (peer.connected) "online" else "offline"} • ${peer.platform} • RTT $rtt",
                                    style = MaterialTheme.typography.bodySmall,
                                )
                            }
                            TextButton(onClick = { onUnpair(peer.id) }) {
                                Text("Unpair")
                            }
                        }

                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf(
                                PermissionCodes.INPUT to "Input",
                                PermissionCodes.FILES to "Files",
                                PermissionCodes.CLIPBOARD to "Clipboard",
                                PermissionCodes.MIDI to "MIDI",
                            ).forEach { (code, label) ->
                                FilterChip(
                                    selected = peer.granted.contains(code),
                                    onClick = { onTogglePerm(peer.id, code) },
                                    label = { Text(label) },
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    val invite = state.pairingInvite
    if (invite != null) {
        val qrBitmap = remember(invite.qrUri) { renderQrBitmap(invite.qrUri, 420) }
        AlertDialog(
            onDismissRequest = onClosePairing,
            title = { Text("Pairing code") },
            text = {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        text = invite.code,
                        style = MaterialTheme.typography.headlineMedium,
                        modifier = Modifier.testTag("pairing_code_value"),
                    )
                    if (qrBitmap != null) {
                        Image(
                            bitmap = qrBitmap.asImageBitmap(),
                            contentDescription = "Pairing QR code",
                            modifier = Modifier.size(210.dp),
                        )
                    }
                    Text(
                        text = "Expires in ${invite.expiresSecs} s",
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            },
            confirmButton = {
                TextButton(onClick = onClosePairing) {
                    Text("Close")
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

private fun renderQrBitmap(content: String, sizePx: Int): Bitmap? =
    runCatching {
        val matrix = QRCodeWriter().encode(content, BarcodeFormat.QR_CODE, sizePx, sizePx)
        val bmp = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
        for (x in 0 until sizePx) {
            for (y in 0 until sizePx) {
                bmp.setPixel(x, y, if (matrix[x, y]) Color.BLACK else Color.WHITE)
            }
        }
        bmp
    }.getOrNull()
