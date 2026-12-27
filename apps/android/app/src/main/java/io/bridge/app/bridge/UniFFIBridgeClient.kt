package io.bridge.app.bridge

import io.bridge.app.model.BridgeEvent
import io.bridge.app.model.MouseButtonKind
import io.bridge.app.model.QrPreview
import io.bridge.app.model.UiAndroidControlEvent
import io.bridge.app.model.UiControlCommand
import io.bridge.app.model.UiControlResult
import io.bridge.app.model.UiDiagnosticIssue
import io.bridge.app.model.UiIncomingOffer
import io.bridge.app.model.UiIncomingPairRequest
import io.bridge.app.model.UiLicenseStatus
import io.bridge.app.model.UiMediaAction
import io.bridge.app.model.UiNearby
import io.bridge.app.model.UiNetworkDiagnosis
import io.bridge.app.model.UiPairingInvite
import io.bridge.app.model.UiPeer
import io.bridge.app.model.UiPeerTelemetry
import io.bridge.app.model.UiProfile
import io.bridge.app.model.UiStatus
import io.bridge.app.model.UiTransfer
import io.bridge.ffi.AndroidControlEvent
import io.bridge.ffi.BridgeEventListener
import io.bridge.ffi.BridgeNode
import io.bridge.ffi.ControlCommand
import io.bridge.ffi.FfiConfig
import io.bridge.ffi.FfiException
import io.bridge.ffi.FfiIncomingPairRequest
import io.bridge.ffi.FfiMediaAction
import io.bridge.ffi.FfiMouseButton
import io.bridge.ffi.FfiNodeEvent
import io.bridge.ffi.LicenseStatus
import io.bridge.ffi.NetworkDiagnosis
import io.bridge.ffi.PeerTelemetry
import io.bridge.ffi.bridgeVersion
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.withContext

class UniFFIBridgeClient : BridgeClient {
    private val _events = MutableSharedFlow<BridgeEvent>(extraBufferCapacity = 128)
    override val events: Flow<BridgeEvent> = _events.asSharedFlow()

    @Volatile
    private var node: BridgeNode? = null

    private val listener = object : BridgeEventListener {
        override fun onEvent(event: FfiNodeEvent) {
            val mapped = when (event) {
                is FfiNodeEvent.PeersChanged -> BridgeEvent.PeersChanged
                is FfiNodeEvent.NearbyChanged -> BridgeEvent.NearbyChanged
                is FfiNodeEvent.StateChanged -> BridgeEvent.StateChanged(event.state)
                is FfiNodeEvent.Paired -> BridgeEvent.Paired(event.deviceId, event.fingerprint)
                is FfiNodeEvent.PairingFailed -> BridgeEvent.PairingFailed(event.reason)
                is FfiNodeEvent.Unpaired -> BridgeEvent.Unpaired(event.deviceId)
                is FfiNodeEvent.IncomingPairingRequest ->
                    BridgeEvent.IncomingPairingRequest(event.request.toUi())
                is FfiNodeEvent.IncomingTransfer -> BridgeEvent.IncomingTransfer(
                    UiIncomingOffer(
                        id = event.id,
                        deviceId = event.deviceId,
                        items = event.items.toInt(),
                        bytes = event.bytes.toLong(),
                        names = event.names,
                    ),
                )
                is FfiNodeEvent.TransferUpdated -> BridgeEvent.TransferUpdated(event.transfer.toUi())
                is FfiNodeEvent.ClipboardText -> BridgeEvent.ClipboardText(event.text)
                is FfiNodeEvent.ClipboardImage -> BridgeEvent.ClipboardImage(event.png)
                is FfiNodeEvent.ControlCommand ->
                    BridgeEvent.ControlCommand(event.command.toUi())
            }
            _events.tryEmit(mapped)
        }
    }

    @Synchronized
    fun start(
        name: String,
        dataDir: String,
        incomingDir: String,
        port: Int = 47800,
        hideName: Boolean = false,
        confirmIncoming: Boolean = false,
        enableMdns: Boolean = true,
    ) {
        if (node != null) return
        val cfg = FfiConfig(
            name = name,
            dataDir = dataDir,
            incomingDir = incomingDir,
            port = port.coerceIn(0, 65535).toUShort(),
            hideName = hideName,
            confirmIncomingFiles = confirmIncoming,
            enableMdns = enableMdns,
        )
        node = BridgeNode.start(cfg, listener)
    }

    override fun isStarted(): Boolean = node != null

    override fun version(): String = runCatching { bridgeVersion() }.getOrDefault("0.2.0")

    override fun parseQrUri(uri: String): QrPreview? {
        val preview = io.bridge.ffi.parseQrUri(uri) ?: return null
        return QrPreview(
            deviceId = preview.deviceId,
            fingerprint = preview.fingerprint,
            addrs = preview.addrs,
        )
    }

    override fun isValidOpenUrl(url: String): Boolean =
        runCatching { io.bridge.ffi.isValidOpenUrl(url) }.getOrElse {
            val trimmed = url.trim()
            (trimmed.startsWith("https://") || trimmed.startsWith("http://")) &&
                trimmed.length > 8 &&
                !trimmed.any { it.isWhitespace() || it.isISOControl() }
        }

    override fun status(): UiStatus {
        val current = node ?: return UiStatus()
        val s = current.status()
        return UiStatus(
            deviceId = s.deviceId,
            fingerprint = s.fingerprint,
            name = s.name,
            listenAddr = s.listenAddr,
            state = s.state,
            networkProfile = s.networkProfile,
        )
    }

    override fun devices(): List<UiPeer> {
        val current = node ?: return emptyList()
        return current.devices().map { p ->
            UiPeer(
                id = p.id,
                fingerprint = p.fingerprint,
                name = p.name,
                platform = p.platform,
                connected = p.connected,
                state = p.state,
                granted = p.granted.map { it.toInt() }.toSet(),
                rttUs = p.rttUs?.toLong(),
                lastSeen = p.lastSeen?.toLong(),
                addrs = p.addrs,
                appVersion = p.appVersion,
                macAddrs = p.macAddrs,
                telemetry = p.telemetry?.toUi(),
            )
        }
    }

    override fun nearby(): List<UiNearby> {
        val current = node ?: return emptyList()
        return current.nearby().map { n ->
            UiNearby(
                id = n.id,
                fingerprint = n.fingerprint,
                name = n.name,
                addrs = n.addrs,
                paired = n.paired,
                state = n.state,
            )
        }
    }

    override fun transfers(): List<UiTransfer> {
        val current = node ?: return emptyList()
        return current.transfers().map { it.toUi() }
    }

    override fun profiles(): List<UiProfile> {
        val current = node ?: return emptyList()
        return current.profiles().map { p ->
            UiProfile(
                name = p.name,
                autoJoin = p.autoJoin,
                networks = p.networks.toInt(),
                current = p.current,
            )
        }
    }

    override fun pendingPairingRequests(): List<UiIncomingPairRequest> {
        val current = node ?: return emptyList()
        return current.pendingPairingRequests().map { it.toUi() }
    }

    override fun licenseStatus(): UiLicenseStatus {
        val current = node ?: return UiLicenseStatus()
        return current.licenseStatus().toUi()
    }

    override suspend fun openPairing(): Result<UiPairingInvite> = withNode { current ->
        val invite = current.openPairing()
        UiPairingInvite(
            code = invite.code,
            qrUri = invite.qrUri,
            expiresSecs = invite.expiresSecs.toLong(),
        )
    }

    override suspend fun closePairing() {
        withContext(Dispatchers.IO) {
            node?.closePairing()
        }
    }

    override suspend fun pairCode(target: String, code: String): Result<String> = withNode {
        it.pairCode(target, code)
    }

    override suspend fun pairUri(uri: String): Result<String> = withNode {
        it.pairUri(uri)
    }

    override suspend fun requestPairing(target: String): Result<String> = withNode {
        it.requestPairing(target)
    }

    override suspend fun acceptPairing(device: String): Result<String> = withNode {
        it.acceptPairing(device)
    }

    override suspend fun declinePairing(device: String): Result<String> = withNode {
        it.declinePairing(device)
    }

    override suspend fun connectManual(deviceId: String, addr: String): Result<Unit> = withNode {
        it.connectManual(deviceId, addr)
    }

    override suspend fun unpair(deviceId: String): Result<Unit> = withNode {
        it.unpair(deviceId)
    }

    override suspend fun setPermissions(deviceId: String, granted: Set<Int>): Result<Unit> =
        withNode {
            it.setPermissions(deviceId, granted.map { code -> code.toUShort() })
        }

    override suspend fun sendControl(
        deviceId: String,
        command: UiControlCommand,
    ): Result<UiControlResult> = withNode { current ->
        val res = current.sendControl(deviceId, command.toFfi())
        UiControlResult(ok = res.ok, message = res.message)
    }

    override suspend fun wakePeer(deviceId: String): Result<Unit> = withNode {
        it.wakePeer(deviceId)
    }

    override fun updateLocalTelemetry(
        batteryPercent: Int?,
        batteryCharging: Boolean,
        volume: Int?,
        muted: Boolean,
        screenLocked: Boolean?,
        activeNetwork: String?,
    ) {
        runCatching {
            node?.updateLocalTelemetry(
                batteryPercent = batteryPercent?.coerceIn(0, 100)?.toUByte(),
                batteryCharging = batteryCharging,
                volume = volume?.coerceIn(0, 100)?.toUByte(),
                muted = muted,
                screenLocked = screenLocked,
                activeNetwork = activeNetwork,
            )
        }
    }

    override suspend fun diagnoseNetwork(): Result<UiNetworkDiagnosis> = withNode { current ->
        current.diagnoseNetwork().toUi()
    }

    override suspend fun activateLicense(key: String): Result<UiLicenseStatus> = withNode {
        it.activateLicense(key).toUi()
    }

    override suspend fun clearLicense(): Result<UiLicenseStatus> = withNode {
        it.clearLicense().toUi()
    }

    override suspend fun setState(state: String): Result<Unit> = withNode {
        it.setState(state)
    }

    override fun setHideName(hide: Boolean) {
        node?.setHideName(hide)
    }

    override fun setNetworkFingerprint(identityBytes: ByteArray?) {
        node?.setNetworkFingerprint(identityBytes)
    }

    override suspend fun saveProfile(name: String, autoJoin: Boolean): Result<Unit> = withNode {
        it.saveProfile(name, autoJoin)
    }

    override suspend fun forgetProfile(name: String): Boolean = withContext(Dispatchers.IO) {
        node?.forgetProfile(name) ?: false
    }

    override suspend fun sendFiles(deviceId: String, paths: List<String>): Result<String> =
        withNode {
            it.sendFiles(deviceId, paths)
        }

    override suspend fun acceptTransfer(id: String): Result<Unit> = withNode {
        it.acceptTransfer(id)
    }

    override suspend fun declineTransfer(id: String): Result<Unit> = withNode {
        it.declineTransfer(id)
    }

    override suspend fun cancelTransfer(id: String): Result<Unit> = withNode {
        it.cancelTransfer(id)
    }

    override fun setConfirmIncoming(confirm: Boolean) {
        node?.setConfirmIncoming(confirm)
    }

    override fun pushClipboardText(text: String) {
        node?.pushClipboardText(text)
    }

    override fun pushClipboardImage(png: ByteArray) {
        node?.pushClipboardImage(png)
    }

    override fun touchpadMove(deviceId: String, dx: Int, dy: Int) {
        runCatching { node?.touchpadMove(deviceId, dx, dy) }
    }

    override fun touchpadButton(deviceId: String, button: MouseButtonKind, down: Boolean) {
        runCatching { node?.touchpadButton(deviceId, button.toFfi(), down) }
    }

    override fun touchpadClick(deviceId: String, button: MouseButtonKind) {
        runCatching { node?.touchpadClick(deviceId, button.toFfi()) }
    }

    override fun touchpadWheel(deviceId: String, dx: Int, dy: Int) {
        runCatching { node?.touchpadWheel(deviceId, dx, dy) }
    }

    override fun touchpadKey(deviceId: String, hidUsage: Int, down: Boolean) {
        runCatching { node?.touchpadKey(deviceId, hidUsage.toUShort(), down) }
    }

    override fun touchpadText(deviceId: String, text: String) {
        runCatching { node?.touchpadText(deviceId, text) }
    }

    override fun touchpadReleaseAll(deviceId: String) {
        runCatching { node?.touchpadReleaseAll(deviceId) }
    }

    @Synchronized
    override fun shutdown() {
        val current = node ?: return
        node = null
        runCatching {
            current.shutdown()
            current.close()
        }
    }

    private suspend fun <T> withNode(block: (BridgeNode) -> T): Result<T> =
        withContext(Dispatchers.IO) {
            val current = node ?: return@withContext Result.failure(
                IllegalStateException("Bridge node is not running"),
            )
            try {
                Result.success(block(current))
            } catch (e: FfiException) {
                Result.failure(IllegalStateException(cleanErrorMessage(e)))
            } catch (t: Throwable) {
                Result.failure(t)
            }
        }

    private fun cleanErrorMessage(e: FfiException): String =
        when (e) {
            is FfiException.Message -> e.detail
        }
}

private fun io.bridge.ffi.FfiTransfer.toUi(): UiTransfer = UiTransfer(
    id = id,
    deviceId = deviceId,
    outgoing = outgoing,
    items = items.toInt(),
    bytes = bytes.toLong(),
    doneBytes = doneBytes.toLong(),
    resumedBytes = resumedBytes.toLong(),
    state = state,
    names = names,
    savedPaths = savedPaths,
)

private fun PeerTelemetry.toUi(): UiPeerTelemetry = UiPeerTelemetry(
    batteryPercent = batteryPercent?.toInt(),
    batteryCharging = batteryCharging,
    volume = volume?.toInt(),
    muted = muted,
    screenLocked = screenLocked,
    activeNetwork = activeNetwork,
    appVersion = appVersion,
    canVolume = canVolume,
    canMedia = canMedia,
    canLock = canLock,
    canSleep = canSleep,
    canDisplayOff = canDisplayOff,
    canOpenUrl = canOpenUrl,
    canPing = canPing,
)

private fun FfiIncomingPairRequest.toUi(): UiIncomingPairRequest = UiIncomingPairRequest(
    deviceId = deviceId,
    fingerprint = fingerprint,
    sas = sas,
    name = name,
    platform = platform,
    addr = addr,
    receivedAt = receivedAt.toLong(),
    expiresSecs = expiresSecs.toLong(),
)

private fun LicenseStatus.toUi(): UiLicenseStatus = UiLicenseStatus(
    tier = tier,
    active = active,
    holder = holder,
    licenseId = licenseId,
    expiresAt = expiresAt?.toLong(),
    trialDaysLeft = trialDaysLeft.toInt(),
    maxDevices = maxDevices.toInt(),
    fleetControlEnabled = fleetControlEnabled,
    advancedMidiEnabled = advancedMidiEnabled,
    expired = expired,
)

private fun NetworkDiagnosis.toUi(): UiNetworkDiagnosis = UiNetworkDiagnosis(
    os = os,
    selectedLanIp = selectedLanIp,
    advertisedAddrs = advertisedAddrs,
    vpnDefaultRoute = vpnDefaultRoute,
    vpnAdapterNames = vpnAdapterNames,
    mdnsActive = mdnsActive,
    udpBeaconActive = udpBeaconActive,
    udpBeaconPort = udpBeaconPort.toInt(),
    quicPort = quicPort.toInt(),
    issues = issues.map { i ->
        UiDiagnosticIssue(
            code = i.code,
            severity = i.severity,
            title = i.title,
            detail = i.detail,
            recommendation = i.recommendation,
            autoFixable = i.autoFixable,
        )
    },
)

private fun AndroidControlEvent.toUi(): UiAndroidControlEvent = when (this) {
    is AndroidControlEvent.SetVolume -> UiAndroidControlEvent.SetVolume(percent.toInt())
    is AndroidControlEvent.SetMute -> UiAndroidControlEvent.SetMute(muted)
    is AndroidControlEvent.Media -> UiAndroidControlEvent.Media(action.toUi())
    is AndroidControlEvent.OpenUrl -> UiAndroidControlEvent.OpenUrl(url)
    is AndroidControlEvent.Ping -> UiAndroidControlEvent.Ping
    is AndroidControlEvent.LockScreen -> UiAndroidControlEvent.LockScreen
}

private fun FfiMediaAction.toUi(): UiMediaAction = when (this) {
    FfiMediaAction.PLAY_PAUSE -> UiMediaAction.PlayPause
    FfiMediaAction.NEXT -> UiMediaAction.Next
    FfiMediaAction.PREV -> UiMediaAction.Prev
    FfiMediaAction.STOP -> UiMediaAction.Stop
}

private fun UiMediaAction.toFfi(): FfiMediaAction = when (this) {
    UiMediaAction.PlayPause -> FfiMediaAction.PLAY_PAUSE
    UiMediaAction.Next -> FfiMediaAction.NEXT
    UiMediaAction.Prev -> FfiMediaAction.PREV
    UiMediaAction.Stop -> FfiMediaAction.STOP
}

private fun UiControlCommand.toFfi(): ControlCommand = when (this) {
    is UiControlCommand.SetVolume -> ControlCommand.SetVolume(percent.coerceIn(0, 100).toUByte())
    is UiControlCommand.SetMute -> ControlCommand.SetMute(muted)
    is UiControlCommand.Media -> ControlCommand.Media(action.toFfi())
    UiControlCommand.LockScreen -> ControlCommand.LockScreen
    UiControlCommand.Sleep -> ControlCommand.Sleep
    UiControlCommand.DisplayOff -> ControlCommand.DisplayOff
    is UiControlCommand.OpenUrl -> ControlCommand.OpenUrl(url)
    UiControlCommand.PingDevice -> ControlCommand.PingDevice
    UiControlCommand.Pause -> ControlCommand.Pause
    UiControlCommand.Resume -> ControlCommand.Resume
}

private fun MouseButtonKind.toFfi(): FfiMouseButton = when (this) {
    MouseButtonKind.Left -> FfiMouseButton.LEFT
    MouseButtonKind.Right -> FfiMouseButton.RIGHT
    MouseButtonKind.Middle -> FfiMouseButton.MIDDLE
    MouseButtonKind.Back -> FfiMouseButton.BACK
    MouseButtonKind.Forward -> FfiMouseButton.FORWARD
}
