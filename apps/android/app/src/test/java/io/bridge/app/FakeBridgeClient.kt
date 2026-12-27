package io.bridge.app

import io.bridge.app.bridge.BridgeClient
import io.bridge.app.model.BridgeEvent
import io.bridge.app.model.MouseButtonKind
import io.bridge.app.model.PermissionCodes
import io.bridge.app.model.QrPreview
import io.bridge.app.model.UiControlCommand
import io.bridge.app.model.UiControlResult
import io.bridge.app.model.UiDiagnosticIssue
import io.bridge.app.model.UiIncomingPairRequest
import io.bridge.app.model.UiLicenseStatus
import io.bridge.app.model.UiNearby
import io.bridge.app.model.UiNetworkDiagnosis
import io.bridge.app.model.UiPairingInvite
import io.bridge.app.model.UiPeer
import io.bridge.app.model.UiPeerTelemetry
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
                PermissionCodes.CONTROL,
            ),
            rttUs = 1500L,
            lastSeen = null,
            addrs = listOf("192.168.1.10:47800"),
            appVersion = "0.2.0",
            macAddrs = listOf("aa:bb:cc:dd:ee:01"),
            telemetry = UiPeerTelemetry(
                batteryPercent = 85,
                batteryCharging = true,
                volume = 60,
                muted = false,
                screenLocked = false,
                activeNetwork = "Studio-5G",
                appVersion = "0.2.0",
                canVolume = true,
                canMedia = true,
                canLock = true,
                canSleep = true,
                canDisplayOff = true,
                canOpenUrl = true,
                canPing = true,
            ),
        ),
    )
    val nearbyList = mutableListOf<UiNearby>()
    val transferList = mutableListOf<UiTransfer>()
    val profileList = mutableListOf<UiProfile>()
    val pendingPairList = mutableListOf<UiIncomingPairRequest>()
    var currentLicense = UiLicenseStatus(
        tier = "trial",
        active = true,
        trialDaysLeft = 14,
        maxDevices = 0,
        fleetControlEnabled = true,
        advancedMidiEnabled = true,
    )
    var currentDiagnosis = UiNetworkDiagnosis(
        os = "android",
        selectedLanIp = "192.168.1.42",
        advertisedAddrs = listOf("192.168.1.42:47800"),
        vpnDefaultRoute = false,
        vpnAdapterNames = emptyList(),
        mdnsActive = true,
        udpBeaconActive = true,
        udpBeaconPort = 47801,
        quicPort = 47800,
        issues = listOf(
            UiDiagnosticIssue(
                code = "ok_info",
                severity = "info",
                title = "All good",
                detail = "Both discovery layers active",
                recommendation = "No action needed",
                autoFixable = false,
            ),
        ),
    )

    val acceptedIds = mutableListOf<String>()
    val declinedIds = mutableListOf<String>()
    val acceptedPairIds = mutableListOf<String>()
    val declinedPairIds = mutableListOf<String>()
    val sentControls = mutableListOf<Pair<String, UiControlCommand>>()
    val wokenPeers = mutableListOf<String>()
    val sentClipboard = mutableListOf<String>()
    val touchpadActions = mutableListOf<String>()
    var hideNameFlag = false
    var confirmIncomingFlag = false

    override fun isStarted(): Boolean = started
    override fun version(): String = "0.2.0-test"
    override fun parseQrUri(uri: String): QrPreview? =
        if (uri.startsWith("bridge://pair?")) {
            QrPreview("cccccccc", "cccccccc", listOf("192.168.1.50:47800"))
        } else {
            null
        }

    override fun isValidOpenUrl(url: String): Boolean {
        val t = url.trim()
        return (t.startsWith("https://") || t.startsWith("http://")) &&
            t.length > 8 &&
            !t.any { it.isWhitespace() || it.isISOControl() }
    }

    override fun status(): UiStatus = currentStatus
    override fun devices(): List<UiPeer> = peerList.toList()
    override fun nearby(): List<UiNearby> = nearbyList.toList()
    override fun transfers(): List<UiTransfer> = transferList.toList()
    override fun profiles(): List<UiProfile> = profileList.toList()
    override fun pendingPairingRequests(): List<UiIncomingPairRequest> = pendingPairList.toList()
    override fun licenseStatus(): UiLicenseStatus = currentLicense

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
    override suspend fun requestPairing(target: String): Result<String> =
        Result.success("requested-$target")

    override suspend fun acceptPairing(device: String): Result<String> {
        acceptedPairIds += device
        pendingPairList.removeAll { it.deviceId == device }
        return Result.success(device)
    }

    override suspend fun declinePairing(device: String): Result<String> {
        declinedPairIds += device
        pendingPairList.removeAll { it.deviceId == device }
        return Result.success(device)
    }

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

    override suspend fun sendControl(
        deviceId: String,
        command: UiControlCommand,
    ): Result<UiControlResult> {
        if (!currentLicense.fleetControlEnabled) {
            return Result.failure(IllegalStateException("Fleet Control requires Bridge Pro"))
        }
        sentControls += deviceId to command
        return Result.success(UiControlResult(ok = true, message = "ok"))
    }

    override suspend fun wakePeer(deviceId: String): Result<Unit> {
        if (!currentLicense.fleetControlEnabled) {
            return Result.failure(IllegalStateException("Wake-on-LAN requires Bridge Pro"))
        }
        wokenPeers += deviceId
        return Result.success(Unit)
    }

    override fun updateLocalTelemetry(
        batteryPercent: Int?,
        batteryCharging: Boolean,
        volume: Int?,
        muted: Boolean,
        screenLocked: Boolean?,
        activeNetwork: String?,
    ) {}

    override suspend fun diagnoseNetwork(): Result<UiNetworkDiagnosis> =
        Result.success(currentDiagnosis)

    override suspend fun activateLicense(key: String): Result<UiLicenseStatus> {
        if (!key.startsWith("BRIDGE-PRO-valid")) {
            return Result.failure(IllegalStateException("invalid license signature"))
        }
        currentLicense = UiLicenseStatus(
            tier = "pro",
            active = true,
            holder = "Studio Owner",
            licenseId = "lic_test_001",
            trialDaysLeft = 0,
            maxDevices = 0,
            fleetControlEnabled = true,
            advancedMidiEnabled = true,
            expired = false,
        )
        return Result.success(currentLicense)
    }

    override suspend fun clearLicense(): Result<UiLicenseStatus> {
        currentLicense = UiLicenseStatus(
            tier = "free",
            active = false,
            trialDaysLeft = 0,
            maxDevices = 2,
            fleetControlEnabled = false,
            advancedMidiEnabled = false,
        )
        return Result.success(currentLicense)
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
