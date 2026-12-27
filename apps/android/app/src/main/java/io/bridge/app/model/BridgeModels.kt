package io.bridge.app.model

import io.bridge.app.ui.theme.BridgeThemeMode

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

enum class UiMediaAction {
    PlayPause,
    Next,
    Prev,
    Stop,
}

sealed interface UiControlCommand {
    data class SetVolume(val percent: Int) : UiControlCommand
    data class SetMute(val muted: Boolean) : UiControlCommand
    data class Media(val action: UiMediaAction) : UiControlCommand
    data object LockScreen : UiControlCommand
    data object Sleep : UiControlCommand
    data object DisplayOff : UiControlCommand
    data class OpenUrl(val url: String) : UiControlCommand
    data object PingDevice : UiControlCommand
    data object Pause : UiControlCommand
    data object Resume : UiControlCommand
}

data class UiControlResult(
    val ok: Boolean,
    val message: String,
)

sealed interface UiAndroidControlEvent {
    data class SetVolume(val percent: Int) : UiAndroidControlEvent
    data class SetMute(val muted: Boolean) : UiAndroidControlEvent
    data class Media(val action: UiMediaAction) : UiAndroidControlEvent
    data class OpenUrl(val url: String) : UiAndroidControlEvent
    data object Ping : UiAndroidControlEvent
    data object LockScreen : UiAndroidControlEvent
}

data class UiPeerTelemetry(
    val batteryPercent: Int? = null,
    val batteryCharging: Boolean = false,
    val volume: Int? = null,
    val muted: Boolean = false,
    val screenLocked: Boolean? = null,
    val activeNetwork: String? = null,
    val appVersion: String = "",
    val canVolume: Boolean = false,
    val canMedia: Boolean = false,
    val canLock: Boolean = false,
    val canSleep: Boolean = false,
    val canDisplayOff: Boolean = false,
    val canOpenUrl: Boolean = false,
    val canPing: Boolean = false,
)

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
    val appVersion: String? = null,
    val macAddrs: List<String> = emptyList(),
    val telemetry: UiPeerTelemetry? = null,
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

data class UiIncomingPairRequest(
    val deviceId: String,
    val fingerprint: String,
    val sas: String,
    val name: String,
    val platform: String,
    val addr: String?,
    val receivedAt: Long,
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

data class UiLicenseStatus(
    val tier: String = "trial",
    val active: Boolean = true,
    val holder: String? = null,
    val licenseId: String? = null,
    val expiresAt: Long? = null,
    val trialDaysLeft: Int = 14,
    val maxDevices: Int = 0,
    val fleetControlEnabled: Boolean = true,
    val advancedMidiEnabled: Boolean = true,
    val expired: Boolean = false,
)

data class UiDiagnosticIssue(
    val code: String,
    val severity: String,
    val title: String,
    val detail: String,
    val recommendation: String,
    val autoFixable: Boolean,
)

data class UiNetworkDiagnosis(
    val os: String = "android",
    val selectedLanIp: String? = null,
    val advertisedAddrs: List<String> = emptyList(),
    val vpnDefaultRoute: Boolean = false,
    val vpnAdapterNames: List<String> = emptyList(),
    val mdnsActive: Boolean = false,
    val udpBeaconActive: Boolean = false,
    val udpBeaconPort: Int = 47801,
    val quicPort: Int = 47800,
    val issues: List<UiDiagnosticIssue> = emptyList(),
)

sealed interface BridgeEvent {
    data object PeersChanged : BridgeEvent
    data object NearbyChanged : BridgeEvent
    data class StateChanged(val state: String) : BridgeEvent
    data class Paired(val deviceId: String, val fingerprint: String) : BridgeEvent
    data class PairingFailed(val reason: String) : BridgeEvent
    data class Unpaired(val deviceId: String) : BridgeEvent
    data class IncomingPairingRequest(val request: UiIncomingPairRequest) : BridgeEvent
    data class IncomingTransfer(val offer: UiIncomingOffer) : BridgeEvent
    data class TransferUpdated(val transfer: UiTransfer) : BridgeEvent
    data class ClipboardText(val text: String) : BridgeEvent
    data class ClipboardImage(val png: ByteArray) : BridgeEvent {
        override fun equals(other: Any?): Boolean =
            this === other || (other is ClipboardImage && png.contentEquals(other.png))

        override fun hashCode(): Int = png.contentHashCode()
    }
    data class ControlCommand(val command: UiAndroidControlEvent) : BridgeEvent
}

sealed interface UiUpdateStatus {
    data object Idle : UiUpdateStatus
    data object Checking : UiUpdateStatus
    data class UpToDate(val current: String) : UiUpdateStatus
    data class Skipped(val version: String) : UiUpdateStatus
    data class Downloading(
        val version: String,
        val downloaded: Long,
        val total: Long?,
        val resumed: Boolean = false,
    ) : UiUpdateStatus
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
    val pendingPairingRequests: List<UiIncomingPairRequest> = emptyList(),
    val profiles: List<UiProfile> = emptyList(),
    val license: UiLicenseStatus = UiLicenseStatus(),
    val networkDiagnosis: UiNetworkDiagnosis? = null,
    val pairingInvite: UiPairingInvite? = null,
    val activeTouchpadTargetId: String? = null,
    val lastRemoteClipboard: String = "",
    val lastLocalClipboard: String = "",
    val downloadTreeUri: String? = null,
    val hideName: Boolean = false,
    val confirmIncoming: Boolean = false,
    val autoSyncClipboardOnOpen: Boolean = true,
    val autoCheckUpdates: Boolean = true,
    val themeMode: BridgeThemeMode = BridgeThemeMode.DaySky,
    val updateStatus: UiUpdateStatus = UiUpdateStatus.Idle,
    val dismissedUpdateVersion: String? = null,
    val skippedUpdateVersion: String? = null,
    val canInstallPackages: Boolean = true,
    val version: String = "0.2.0",
    val busy: Boolean = false,
    val error: String? = null,
    val notice: String? = null,
)

object PermissionCodes {
    const val INPUT = 1
    const val FILES = 2
    const val CLIPBOARD = 3
    const val MIDI = 4
    const val CONTROL = 5
}
