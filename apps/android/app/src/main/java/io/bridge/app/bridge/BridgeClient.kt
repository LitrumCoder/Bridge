package io.bridge.app.bridge

import io.bridge.app.model.BridgeEvent
import io.bridge.app.model.MouseButtonKind
import io.bridge.app.model.QrPreview
import io.bridge.app.model.UiNearby
import io.bridge.app.model.UiPairingInvite
import io.bridge.app.model.UiPeer
import io.bridge.app.model.UiProfile
import io.bridge.app.model.UiStatus
import io.bridge.app.model.UiTransfer
import kotlinx.coroutines.flow.Flow

interface BridgeClient {
    val events: Flow<BridgeEvent>

    fun isStarted(): Boolean
    fun version(): String
    fun parseQrUri(uri: String): QrPreview?

    fun status(): UiStatus
    fun devices(): List<UiPeer>
    fun nearby(): List<UiNearby>
    fun transfers(): List<UiTransfer>
    fun profiles(): List<UiProfile>

    suspend fun openPairing(): Result<UiPairingInvite>
    suspend fun closePairing()
    suspend fun pairCode(target: String, code: String): Result<String>
    suspend fun pairUri(uri: String): Result<String>
    suspend fun connectManual(deviceId: String, addr: String): Result<Unit>
    suspend fun unpair(deviceId: String): Result<Unit>
    suspend fun setPermissions(deviceId: String, granted: Set<Int>): Result<Unit>

    suspend fun setState(state: String): Result<Unit>
    fun setHideName(hide: Boolean)
    fun setNetworkFingerprint(identityBytes: ByteArray?)
    suspend fun saveProfile(name: String, autoJoin: Boolean): Result<Unit>
    suspend fun forgetProfile(name: String): Boolean

    suspend fun sendFiles(deviceId: String, paths: List<String>): Result<String>
    suspend fun acceptTransfer(id: String): Result<Unit>
    suspend fun declineTransfer(id: String): Result<Unit>
    suspend fun cancelTransfer(id: String): Result<Unit>
    fun setConfirmIncoming(confirm: Boolean)

    fun pushClipboardText(text: String)
    fun pushClipboardImage(png: ByteArray)

    fun touchpadMove(deviceId: String, dx: Int, dy: Int)
    fun touchpadButton(deviceId: String, button: MouseButtonKind, down: Boolean)
    fun touchpadClick(deviceId: String, button: MouseButtonKind)
    fun touchpadWheel(deviceId: String, dx: Int, dy: Int)
    fun touchpadKey(deviceId: String, hidUsage: Int, down: Boolean)
    fun touchpadText(deviceId: String, text: String)
    fun touchpadReleaseAll(deviceId: String)

    fun shutdown()
}
