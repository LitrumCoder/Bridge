package io.bridge.app

import io.bridge.app.bridge.BridgeClient
import io.bridge.app.model.BridgeEvent
import io.bridge.app.model.MouseButtonKind
import io.bridge.app.model.PermissionCodes
import io.bridge.app.model.QrPreview
import io.bridge.app.model.UiNearby
import io.bridge.app.model.UiPairingInvite
import io.bridge.app.model.UiPeer
import io.bridge.app.model.UiProfile
import io.bridge.app.model.UiStatus
import io.bridge.app.model.UiTransfer
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow

class FakeBridgeClient : BridgeClient {
    val flow = MutableSharedFlow<BridgeEvent>(extraBufferCapacity = 32)
    override val events: Flow<BridgeEvent> = flow

    var started = true
    var currentStatus = UiStatus(
        deviceId = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        fingerprint = "aaaaaaaa",
        name = "Pixel Test",
        listenAddr = "0.0.0.0:47800",
        state = "connected",
    )
    val peerList = mutableListOf(
        UiPeer(
            id = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            fingerprint = "bbbbbbbb",
            name = "Workstation",
            platform = "windows",
            connected = true,
            state = "connected",
            granted = setOf(
                PermissionCodes.INPUT,
                PermissionCodes.FILES,
                PermissionCodes.CLIPBOARD,
                PermissionCodes.MIDI,
            ),
            rttUs = 1500L,
            lastSeen = null,
            addrs = listOf("192.168.1.10:47800"),
        ),
    )
    val nearbyList = mutableListOf<UiNearby>()
    val transferList = mutableListOf<UiTransfer>()
    val profileList = mutableListOf<UiProfile>()

    val acceptedIds = mutableListOf<String>()
    val declinedIds = mutableListOf<String>()
    val sentClipboard = mutableListOf<String>()
    val touchpadActions = mutableListOf<String>()
    var hideNameFlag = false
    var confirmIncomingFlag = false

    override fun isStarted(): Boolean = started
    override fun version(): String = "0.1.0-test"
    override fun parseQrUri(uri: String): QrPreview? =
        if (uri.startsWith("bridge://pair?")) {
            QrPreview("cccccccc", "cccccccc", listOf("192.168.1.50:47800"))
        } else {
            null
        }

    override fun status(): UiStatus = currentStatus
    override fun devices(): List<UiPeer> = peerList.toList()
    override fun nearby(): List<UiNearby> = nearbyList.toList()
    override fun transfers(): List<UiTransfer> = transferList.toList()
    override fun profiles(): List<UiProfile> = profileList.toList()

    override suspend fun openPairing(): Result<UiPairingInvite> = Result.success(
        UiPairingInvite(
            code = "123456",
            qrUri = "bridge://pair?fp=aaaa&addr=192.168.1.2:47800&s=abcd",
            expiresSecs = 120L,
        ),
    )

    override suspend fun closePairing() {}
    override suspend fun pairCode(target: String, code: String): Result<String> =
        Result.success("paired-$target")

    override suspend fun pairUri(uri: String): Result<String> = Result.success("paired-qr")
    override suspend fun connectManual(deviceId: String, addr: String): Result<Unit> =
        Result.success(Unit)

    override suspend fun unpair(deviceId: String): Result<Unit> {
        peerList.removeAll { it.id == deviceId }
        return Result.success(Unit)
    }

    override suspend fun setPermissions(deviceId: String, granted: Set<Int>): Result<Unit> {
        val idx = peerList.indexOfFirst { it.id == deviceId }
        if (idx >= 0) {
            peerList[idx] = peerList[idx].copy(granted = granted)
        }
        return Result.success(Unit)
    }

    override suspend fun setState(state: String): Result<Unit> {
        currentStatus = currentStatus.copy(
            state = when (state) {
                "pause" -> "paused"
                "leave" -> "left"
                else -> "connected"
            },
        )
        return Result.success(Unit)
    }

    override fun setHideName(hide: Boolean) {
        hideNameFlag = hide
    }

    override fun setNetworkFingerprint(identityBytes: ByteArray?) {}

    override suspend fun saveProfile(name: String, autoJoin: Boolean): Result<Unit> {
        profileList.add(UiProfile(name, autoJoin, 1, true))
        return Result.success(Unit)
    }

    override suspend fun forgetProfile(name: String): Boolean =
        profileList.removeAll { it.name == name }

    override suspend fun sendFiles(deviceId: String, paths: List<String>): Result<String> {
        val id = "tx-${transferList.size + 1}"
        transferList.add(
            UiTransfer(
                id = id,
                deviceId = deviceId,
                outgoing = true,
                items = paths.size,
                bytes = 1024L,
                doneBytes = 0L,
                resumedBytes = 0L,
                state = "running",
                names = paths,
            ),
        )
        return Result.success(id)
    }

    override suspend fun acceptTransfer(id: String): Result<Unit> {
        acceptedIds += id
        return Result.success(Unit)
    }

    override suspend fun declineTransfer(id: String): Result<Unit> {
        declinedIds += id
        return Result.success(Unit)
    }

    override suspend fun cancelTransfer(id: String): Result<Unit> = Result.success(Unit)

    override fun setConfirmIncoming(confirm: Boolean) {
        confirmIncomingFlag = confirm
    }

    override fun pushClipboardText(text: String) {
        sentClipboard += text
    }

    override fun pushClipboardImage(png: ByteArray) {}

    override fun touchpadMove(deviceId: String, dx: Int, dy: Int) {
        touchpadActions += "move:$dx,$dy"
    }

    override fun touchpadButton(deviceId: String, button: MouseButtonKind, down: Boolean) {
        touchpadActions += "btn:$button:$down"
    }

    override fun touchpadClick(deviceId: String, button: MouseButtonKind) {
        touchpadActions += "click:$button"
    }

    override fun touchpadWheel(deviceId: String, dx: Int, dy: Int) {
        touchpadActions += "wheel:$dx,$dy"
    }

    override fun touchpadKey(deviceId: String, hidUsage: Int, down: Boolean) {
        touchpadActions += "key:$hidUsage:$down"
    }

    override fun touchpadText(deviceId: String, text: String) {
        touchpadActions += "text:$text"
    }

    override fun touchpadReleaseAll(deviceId: String) {
        touchpadActions += "releaseAll"
    }

    override fun shutdown() {
        started = false
    }
}
