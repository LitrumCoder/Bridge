package io.bridge.app.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.bridge.app.bridge.BridgeClient
import io.bridge.app.model.BridgeEvent
import io.bridge.app.model.MouseButtonKind
import io.bridge.app.model.QrPreview
import io.bridge.app.model.UiAppState
import io.bridge.app.model.UiControlCommand
import io.bridge.app.model.UiUpdateStatus
import io.bridge.app.ui.theme.BridgeThemeMode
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
    val themeMode: BridgeThemeMode = BridgeThemeMode.DaySky,
    val skippedUpdateVersion: String? = null,
    val canInstallPackages: Boolean = true,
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
            themeMode = initialSettings.themeMode,
            skippedUpdateVersion = initialSettings.skippedUpdateVersion,
            canInstallPackages = initialSettings.canInstallPackages,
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
        val pendingPairings = client.pendingPairingRequests()
        val license = client.licenseStatus()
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
                pendingPairingRequests = pendingPairings,
                license = license,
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

            is BridgeEvent.IncomingPairingRequest -> {
                _state.update { prev ->
                    val list = prev.pendingPairingRequests.filterNot {
                        it.deviceId == ev.request.deviceId
                    } + ev.request
                    prev.copy(pendingPairingRequests = list)
                }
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

            is BridgeEvent.ControlCommand -> Unit
        }
    }

    fun parseQrUri(uri: String): QrPreview? = client.parseQrUri(uri)

    fun isValidOpenUrl(url: String): Boolean = client.isValidOpenUrl(url)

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

    fun requestPairing(target: String) {
        viewModelScope.launch {
            _state.update { it.copy(busy = true, error = null) }
            client.requestPairing(target)
                .onSuccess {
                    _state.update { it.copy(busy = false, notice = "Paired successfully") }
                    refresh()
                }
                .onFailure { err ->
                    _state.update { it.copy(busy = false, error = err.message ?: "Pairing request failed") }
                }
        }
    }

    fun acceptPairing(deviceId: String) {
        viewModelScope.launch {
            client.acceptPairing(deviceId)
                .onSuccess {
                    _state.update { prev ->
                        prev.copy(
                            pendingPairingRequests = prev.pendingPairingRequests.filterNot {
                                it.deviceId == deviceId
                            },
                            notice = "Pairing approved",
                        )
                    }
                    refresh()
                }
                .onFailure { err ->
                    _state.update { it.copy(error = err.message ?: "Cannot approve pairing") }
                }
        }
    }

    fun declinePairing(deviceId: String) {
        viewModelScope.launch {
            client.declinePairing(deviceId)
                .onSuccess {
                    _state.update { prev ->
                        prev.copy(
                            pendingPairingRequests = prev.pendingPairingRequests.filterNot {
                                it.deviceId == deviceId
                            },
                            notice = "Pairing declined",
                        )
                    }
                    refresh()
                }
                .onFailure { err ->
                    _state.update { it.copy(error = err.message ?: "Cannot decline pairing") }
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

    fun sendControl(deviceId: String, command: UiControlCommand) {
        viewModelScope.launch {
            client.sendControl(deviceId, command)
                .onSuccess { res ->
                    if (res.ok) {
                        val msg = when (command) {
                            UiControlCommand.PingDevice -> "Ping acknowledged (${res.message})"
                            UiControlCommand.LockScreen -> "Screen locked"
                            UiControlCommand.Sleep -> "Sleep command sent"
                            UiControlCommand.DisplayOff -> "Display turned off"
                            is UiControlCommand.OpenUrl -> "Opened URL on remote device"
                            else -> null
                        }
                        if (msg != null) {
                            _state.update { it.copy(notice = msg) }
                        }
                        refresh()
                    } else {
                        _state.update { it.copy(error = res.message.ifBlank { "Command failed" }) }
                    }
                }
                .onFailure { err ->
                    _state.update { it.copy(error = err.message ?: "Control command failed") }
                }
        }
    }

    fun wakePeer(deviceId: String) {
        viewModelScope.launch {
            client.wakePeer(deviceId)
                .onSuccess {
                    _state.update { it.copy(notice = "Wake-on-LAN packet sent") }
                }
                .onFailure { err ->
                    _state.update { it.copy(error = err.message ?: "Wake-on-LAN failed") }
                }
        }
    }

    fun diagnoseNetwork() {
        viewModelScope.launch {
            _state.update { it.copy(busy = true, error = null) }
            client.diagnoseNetwork()
                .onSuccess { diag ->
                    _state.update { it.copy(busy = false, networkDiagnosis = diag) }
                }
                .onFailure { err ->
                    _state.update { it.copy(busy = false, error = err.message ?: "Network check failed") }
                }
        }
    }

    fun activateLicense(key: String) {
        val trimmed = key.trim()
        if (trimmed.isEmpty()) return
        viewModelScope.launch {
            _state.update { it.copy(busy = true, error = null) }
            client.activateLicense(trimmed)
                .onSuccess { status ->
                    _state.update {
                        it.copy(
                            busy = false,
                            license = status,
                            notice = "License activated (${status.tier.uppercase()})",
                        )
                    }
                }
                .onFailure { err ->
                    _state.update {
                        it.copy(busy = false, error = err.message ?: "Invalid license key")
                    }
                }
        }
    }

    fun clearLicense() {
        viewModelScope.launch {
            _state.update { it.copy(busy = true, error = null) }
            client.clearLicense()
                .onSuccess { status ->
                    _state.update {
                        it.copy(
                            busy = false,
                            license = status,
                            notice = "License key cleared",
                        )
                    }
                }
                .onFailure { err ->
                    _state.update { it.copy(busy = false, error = err.message) }
                }
        }
    }

    fun setThemeMode(mode: BridgeThemeMode) {
        _state.update { it.copy(themeMode = mode) }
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

    fun setCanInstallPackages(allowed: Boolean) {
        _state.update { it.copy(canInstallPackages = allowed) }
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

    fun skipUpdateVersion(version: String) {
        _state.update { prev ->
            prev.copy(
                skippedUpdateVersion = version,
                dismissedUpdateVersion = version,
                updateStatus = UiUpdateStatus.Skipped(version),
                notice = "Skipped update v$version",
            )
        }
    }

    private fun removePendingOffer(id: String) {
        _state.update { prev ->
            prev.copy(pendingOffers = prev.pendingOffers.filterNot { it.id == id })
        }
    }
}
