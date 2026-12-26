package io.bridge.app.model

enum class AppTab {
    Devices,
    Touchpad,
    Files,
    Clipboard,
    Settings,
}

enum class MouseButtonKind {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

data class UiStatus(
    val deviceId: String = "",
    val fingerprint: String = "",
    val name: String = "Android",
    val listenAddr: String = "",
    val state: String = "connected",
    val networkProfile: String? = null,
)

data class UiPeer(
    val id: String,
    val fingerprint: String,
    val name: String?,
    val platform: String,
    val connected: Boolean,
    val state: String,
    val granted: Set<Int>,
    val rttUs: Long?,
    val lastSeen: Long?,
    val addrs: List<String>,
)

data class UiNearby(
    val id: String,
    val fingerprint: String,
    val name: String?,
    val addrs: List<String>,
    val paired: Boolean,
    val state: String,
)

data class UiPairingInvite(
    val code: String,
    val qrUri: String,
    val expiresSecs: Long,
)

data class QrPreview(
    val deviceId: String,
    val fingerprint: String,
    val addrs: List<String>,
)

data class UiTransfer(
    val id: String,
    val deviceId: String,
    val outgoing: Boolean,
    val items: Int,
    val bytes: Long,
    val doneBytes: Long,
    val resumedBytes: Long,
    val state: String,
    val names: List<String>,
    val savedPaths: List<String> = emptyList(),
)

data class UiIncomingOffer(
    val id: String,
    val deviceId: String,
    val items: Int,
    val bytes: Long,
    val names: List<String>,
)

data class UiProfile(
    val name: String,
    val autoJoin: Boolean,
    val networks: Int,
    val current: Boolean,
)

sealed interface BridgeEvent {
    data object PeersChanged : BridgeEvent
    data object NearbyChanged : BridgeEvent
    data class StateChanged(val state: String) : BridgeEvent
    data class Paired(val deviceId: String, val fingerprint: String) : BridgeEvent
    data class PairingFailed(val reason: String) : BridgeEvent
    data class Unpaired(val deviceId: String) : BridgeEvent
    data class IncomingTransfer(val offer: UiIncomingOffer) : BridgeEvent
    data class TransferUpdated(val transfer: UiTransfer) : BridgeEvent
    data class ClipboardText(val text: String) : BridgeEvent
    data class ClipboardImage(val png: ByteArray) : BridgeEvent {
        override fun equals(other: Any?): Boolean =
            this === other || (other is ClipboardImage && png.contentEquals(other.png))

        override fun hashCode(): Int = png.contentHashCode()
    }
}

sealed interface UiUpdateStatus {
    data object Idle : UiUpdateStatus
    data object Checking : UiUpdateStatus
    data class UpToDate(val current: String) : UiUpdateStatus
    data class Downloading(val version: String, val downloaded: Long, val total: Long?) : UiUpdateStatus
    data class Ready(
        val version: String,
        val apkPath: String,
        val sha256: String,
        val notes: String = "",
    ) : UiUpdateStatus

    data class Error(val message: String) : UiUpdateStatus
}

data class UiAppState(
    val started: Boolean = false,
    val status: UiStatus = UiStatus(),
    val peers: List<UiPeer> = emptyList(),
    val nearby: List<UiNearby> = emptyList(),
    val transfers: List<UiTransfer> = emptyList(),
    val pendingOffers: List<UiIncomingOffer> = emptyList(),
    val profiles: List<UiProfile> = emptyList(),
    val pairingInvite: UiPairingInvite? = null,
    val activeTouchpadTargetId: String? = null,
    val lastRemoteClipboard: String = "",
    val lastLocalClipboard: String = "",
    val downloadTreeUri: String? = null,
    val hideName: Boolean = false,
    val confirmIncoming: Boolean = false,
    val autoSyncClipboardOnOpen: Boolean = true,
    val autoCheckUpdates: Boolean = true,
    val updateStatus: UiUpdateStatus = UiUpdateStatus.Idle,
    val dismissedUpdateVersion: String? = null,
    val version: String = "0.1.0",
    val busy: Boolean = false,
    val error: String? = null,
    val notice: String? = null,
)

object PermissionCodes {
    const val INPUT = 1
    const val FILES = 2
    const val CLIPBOARD = 3
    const val MIDI = 4
}
