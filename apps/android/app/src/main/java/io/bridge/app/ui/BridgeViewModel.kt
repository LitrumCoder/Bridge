package io.bridge.app.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.bridge.app.bridge.BridgeClient
import io.bridge.app.model.BridgeEvent
import io.bridge.app.model.MouseButtonKind
import io.bridge.app.model.QrPreview
import io.bridge.app.model.UiAppState
import io.bridge.app.model.UiIncomingOffer
import io.bridge.app.model.UiUpdateStatus
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class BridgeViewSettings(
    val hideName: Boolean = false,
    val confirmIncoming: Boolean = false,
    val autoSyncClipboardOnOpen: Boolean = true,
    val autoCheckUpdates: Boolean = true,
    val downloadTreeUri: String? = null,
)

class BridgeViewModel(
    private val client: BridgeClient,
    initialSettings: BridgeViewSettings = BridgeViewSettings(),
) : ViewModel() {

    private val _state = MutableStateFlow(
        UiAppState(
            started = client.isStarted(),
            version = client.version(),
            hideName = initialSettings.hideName,
            confirmIncoming = initialSettings.confirmIncoming,
            autoSyncClipboardOnOpen = initialSettings.autoSyncClipboardOnOpen,
            autoCheckUpdates = initialSettings.autoCheckUpdates,
            downloadTreeUri = initialSettings.downloadTreeUri,
        ),
    )
    val state: StateFlow<UiAppState> = _state.asStateFlow()

    init {
        refresh()
        viewModelScope.launch {
            client.events.collect { ev -> handleEvent(ev) }
        }
    }

    fun refresh() {
        val started = client.isStarted()
        if (!started) {
            _state.update { it.copy(started = false) }
            return
        }
        val status = client.status()
        val peers = client.devices()
        val nearby = client.nearby()
        val transfers = client.transfers()
        val profiles = client.profiles()
        _state.update { prev ->
            val targetId = prev.activeTouchpadTargetId
                ?.takeIf { id -> peers.any { it.id == id } }
                ?: peers.firstOrNull { it.connected }?.id
                ?: peers.firstOrNull()?.id
            val pending = prev.pendingOffers.filter { offer ->
                transfers.none { t -> t.id == offer.id && t.state != "pending" }
            }
            prev.copy(
                started = true,
                status = status,
                peers = peers,
                nearby = nearby,
                transfers = transfers,
                profiles = profiles,
                pendingOffers = pending,
                activeTouchpadTargetId = targetId,
            )
        }
    }

    private fun handleEvent(ev: BridgeEvent) {
        when (ev) {
            is BridgeEvent.PeersChanged,
            is BridgeEvent.NearbyChanged,
            is BridgeEvent.StateChanged,
            -> refresh()

            is BridgeEvent.Paired -> {
                _state.update {
                    it.copy(
                        pairingInvite = null,
                        notice = "Paired with ${ev.fingerprint}",
                    )
                }
                refresh()
            }

            is BridgeEvent.PairingFailed -> _state.update { it.copy(error = ev.reason) }
            is BridgeEvent.Unpaired -> {
                _state.update { it.copy(notice = "Device unpaired") }
                refresh()
            }

            is BridgeEvent.IncomingTransfer -> {
                _state.update { prev ->
                    val list = (prev.pendingOffers.filterNot { it.id == ev.offer.id } + ev.offer)
                    prev.copy(pendingOffers = list)
                }
                refresh()
            }

            is BridgeEvent.TransferUpdated -> {
                _state.update { prev ->
                    val list = prev.transfers.filterNot { it.id == ev.transfer.id } + ev.transfer
                    val pending = if (ev.transfer.state == "pending") {
                        prev.pendingOffers
                    } else {
                        prev.pendingOffers.filterNot { it.id == ev.transfer.id }
                    }
                    prev.copy(transfers = list.sortedBy { it.id }, pendingOffers = pending)
                }
            }

            is BridgeEvent.ClipboardText -> _state.update {
                it.copy(lastRemoteClipboard = ev.text)
            }

            is BridgeEvent.ClipboardImage -> _state.update {
                it.copy(notice = "Received image (${ev.png.size / 1024} KB)")
            }
        }
    }

    fun parseQrUri(uri: String): QrPreview? = client.parseQrUri(uri)

    fun openPairing() {
        viewModelScope.launch {
            _state.update { it.copy(busy = true, error = null) }
            client.openPairing()
                .onSuccess { invite ->
                    _state.update { it.copy(busy = false, pairingInvite = invite) }
                }
                .onFailure { err ->
                    _state.update { it.copy(busy = false, error = err.message ?: "Pairing failed") }
                }
        }
    }

    fun closePairing() {
        viewModelScope.launch {
            client.closePairing()
            _state.update { it.copy(pairingInvite = null) }
        }
    }

    fun pairCode(target: String, code: String) {
        viewModelScope.launch {
            _state.update { it.copy(busy = true, error = null) }
            client.pairCode(target, code)
                .onSuccess {
                    _state.update { it.copy(busy = false, notice = "Paired successfully") }
                    refresh()
                }
                .onFailure { err ->
                    _state.update { it.copy(busy = false, error = err.message ?: "Pairing failed") }
                }
        }
    }

    fun pairUri(uri: String) {
        viewModelScope.launch {
            _state.update { it.copy(busy = true, error = null) }
            client.pairUri(uri)
                .onSuccess {
                    _state.update { it.copy(busy = false, notice = "Paired via QR") }
                    refresh()
                }
                .onFailure { err ->
                    _state.update { it.copy(busy = false, error = err.message ?: "QR pairing failed") }
                }
        }
    }

    fun connectManual(deviceId: String, addr: String) {
        viewModelScope.launch {
            client.connectManual(deviceId, addr)
                .onSuccess {
                    _state.update { it.copy(notice = "Connecting…") }
                    refresh()
                }
                .onFailure { err ->
                    _state.update { it.copy(error = err.message ?: "Connect failed") }
                }
        }
    }

    fun unpair(deviceId: String) {
        viewModelScope.launch {
            client.unpair(deviceId)
                .onSuccess { refresh() }
                .onFailure { err ->
                    _state.update { it.copy(error = err.message ?: "Unpair failed") }
                }
        }
    }

    fun togglePermission(deviceId: String, permCode: Int) {
        val peer = _state.value.peers.firstOrNull { it.id == deviceId } ?: return
        val next = if (peer.granted.contains(permCode)) {
            peer.granted - permCode
        } else {
            peer.granted + permCode
        }
        viewModelScope.launch {
            client.setPermissions(deviceId, next)
                .onSuccess { refresh() }
                .onFailure { err ->
                    _state.update { it.copy(error = err.message ?: "Permission update failed") }
                }
        }
    }

    fun setStateCommand(command: String) {
        viewModelScope.launch {
            client.setState(command)
                .onSuccess { refresh() }
                .onFailure { err ->
                    _state.update { it.copy(error = err.message ?: "State update failed") }
                }
        }
    }

    fun setHideName(hide: Boolean) {
        client.setHideName(hide)
        _state.update { it.copy(hideName = hide) }
    }

    fun setConfirmIncoming(confirm: Boolean) {
        client.setConfirmIncoming(confirm)
        _state.update { it.copy(confirmIncoming = confirm) }
    }

    fun setAutoSyncClipboardOnOpen(enabled: Boolean) {
        _state.update { it.copy(autoSyncClipboardOnOpen = enabled) }
    }

    fun setDownloadTreeUri(uri: String?) {
        _state.update { it.copy(downloadTreeUri = uri, notice = "Download folder updated") }
    }

    fun saveProfile(name: String, autoJoin: Boolean) {
        viewModelScope.launch {
            client.saveProfile(name, autoJoin)
                .onSuccess {
                    _state.update { it.copy(notice = "Profile '$name' saved") }
                    refresh()
                }
                .onFailure { err ->
                    _state.update { it.copy(error = err.message ?: "Save profile failed") }
                }
        }
    }

    fun forgetProfile(name: String) {
        viewModelScope.launch {
            client.forgetProfile(name)
            refresh()
        }
    }

    fun sendFiles(deviceId: String, paths: List<String>) {
        if (paths.isEmpty()) return
        viewModelScope.launch {
            _state.update { it.copy(busy = true, error = null) }
            client.sendFiles(deviceId, paths)
                .onSuccess {
                    _state.update { it.copy(busy = false, notice = "Transfer started") }
                    refresh()
                }
                .onFailure { err ->
                    _state.update { it.copy(busy = false, error = err.message ?: "Send failed") }
                }
        }
    }

    fun acceptTransfer(id: String) {
        viewModelScope.launch {
            client.acceptTransfer(id)
                .onSuccess {
                    removePendingOffer(id)
                    refresh()
                }
                .onFailure { err -> _state.update { it.copy(error = err.message) } }
        }
    }

    fun declineTransfer(id: String) {
        viewModelScope.launch {
            client.declineTransfer(id)
                .onSuccess {
                    removePendingOffer(id)
                    refresh()
                }
                .onFailure { err -> _state.update { it.copy(error = err.message) } }
        }
    }

    fun cancelTransfer(id: String) {
        viewModelScope.launch {
            client.cancelTransfer(id)
                .onSuccess { refresh() }
                .onFailure { err -> _state.update { it.copy(error = err.message) } }
        }
    }

    fun pushClipboardText(text: String) {
        if (text.isBlank()) return
        client.pushClipboardText(text)
        _state.update { it.copy(lastLocalClipboard = text, notice = "Clipboard sent") }
    }

    fun recordRemoteClipboard(text: String) {
        _state.update { it.copy(lastRemoteClipboard = text) }
    }

    fun selectTouchpadTarget(deviceId: String) {
        _state.update { it.copy(activeTouchpadTargetId = deviceId) }
    }

    fun touchpadMove(dx: Int, dy: Int) {
        val target = _state.value.activeTouchpadTargetId ?: return
        client.touchpadMove(target, dx, dy)
    }

    fun touchpadButton(button: MouseButtonKind, down: Boolean) {
        val target = _state.value.activeTouchpadTargetId ?: return
        client.touchpadButton(target, button, down)
    }

    fun touchpadClick(button: MouseButtonKind) {
        val target = _state.value.activeTouchpadTargetId ?: return
        client.touchpadClick(target, button)
    }

    fun touchpadWheel(dx: Int, dy: Int) {
        val target = _state.value.activeTouchpadTargetId ?: return
        client.touchpadWheel(target, dx, dy)
    }

    fun touchpadKey(hidUsage: Int, down: Boolean) {
        val target = _state.value.activeTouchpadTargetId ?: return
        client.touchpadKey(target, hidUsage, down)
    }

    fun touchpadText(text: String) {
        val target = _state.value.activeTouchpadTargetId ?: return
        if (text.isNotEmpty()) {
            client.touchpadText(target, text)
        }
    }

    fun touchpadReleaseAll() {
        val target = _state.value.activeTouchpadTargetId ?: return
        client.touchpadReleaseAll(target)
    }

    fun clearMessage() {
        _state.update { it.copy(error = null, notice = null) }
    }

    fun showNotice(message: String) {
        _state.update { it.copy(notice = message) }
    }

    fun setAutoCheckUpdates(enabled: Boolean) {
        _state.update { it.copy(autoCheckUpdates = enabled) }
    }

    fun setUpdateStatus(status: UiUpdateStatus) {
        _state.update { prev ->
            val dismissed = if (status is UiUpdateStatus.Checking) null else prev.dismissedUpdateVersion
            prev.copy(updateStatus = status, dismissedUpdateVersion = dismissed)
        }
    }

    fun dismissUpdateBanner() {
        _state.update { prev ->
            val ready = prev.updateStatus as? UiUpdateStatus.Ready ?: return@update prev
            prev.copy(dismissedUpdateVersion = ready.version)
        }
    }

    private fun removePendingOffer(id: String) {
        _state.update { prev ->
            prev.copy(pendingOffers = prev.pendingOffers.filterNot { it.id == id })
        }
    }
}
