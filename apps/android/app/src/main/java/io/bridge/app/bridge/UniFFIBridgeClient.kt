package io.bridge.app.bridge

import io.bridge.app.model.BridgeEvent
import io.bridge.app.model.MouseButtonKind
import io.bridge.app.model.QrPreview
import io.bridge.app.model.UiIncomingOffer
import io.bridge.app.model.UiNearby
import io.bridge.app.model.UiPairingInvite
import io.bridge.app.model.UiPeer
import io.bridge.app.model.UiProfile
import io.bridge.app.model.UiStatus
import io.bridge.app.model.UiTransfer
import io.bridge.ffi.BridgeEventListener
import io.bridge.ffi.BridgeNode
import io.bridge.ffi.FfiConfig
import io.bridge.ffi.FfiException
import io.bridge.ffi.FfiMouseButton
import io.bridge.ffi.FfiNodeEvent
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

    override fun version(): String = runCatching { bridgeVersion() }.getOrDefault("0.1.0")

    override fun parseQrUri(uri: String): QrPreview? {
        val preview = io.bridge.ffi.parseQrUri(uri) ?: return null
        return QrPreview(
            deviceId = preview.deviceId,
            fingerprint = preview.fingerprint,
            addrs = preview.addrs,
        )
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
            is FfiException.Message -> e.message.removePrefix("message=")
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

private fun MouseButtonKind.toFfi(): FfiMouseButton = when (this) {
    MouseButtonKind.Left -> FfiMouseButton.LEFT
    MouseButtonKind.Right -> FfiMouseButton.RIGHT
    MouseButtonKind.Middle -> FfiMouseButton.MIDDLE
    MouseButtonKind.Back -> FfiMouseButton.BACK
    MouseButtonKind.Forward -> FfiMouseButton.FORWARD
}
