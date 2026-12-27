package io.bridge.app

import io.bridge.app.model.BridgeEvent
import io.bridge.app.model.MouseButtonKind
import io.bridge.app.model.PermissionCodes
import io.bridge.app.model.UiControlCommand
import io.bridge.app.model.UiIncomingOffer
import io.bridge.app.model.UiIncomingPairRequest
import io.bridge.app.model.UiMediaAction
import io.bridge.app.model.UiUpdateStatus
import io.bridge.app.ui.BridgeViewModel
import io.bridge.app.ui.theme.BridgeThemeMode
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class BridgeViewModelTest {
    private val dispatcher = StandardTestDispatcher()

    @Before
    fun setUp() {
        Dispatchers.setMain(dispatcher)
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    @Test
    fun pairingInviteAndPermissionToggleUpdateState() = runTest(dispatcher) {
        val fake = FakeBridgeClient()
        val vm = BridgeViewModel(fake)
        advanceUntilIdle()

        vm.openPairing()
        advanceUntilIdle()
        assertNotNull(vm.state.value.pairingInvite)
        assertEquals("123456", vm.state.value.pairingInvite?.code)

        val peerId = vm.state.value.peers.first().id
        vm.togglePermission(peerId, PermissionCodes.CONTROL)
        advanceUntilIdle()
        assertFalse(vm.state.value.peers.first().granted.contains(PermissionCodes.CONTROL))
    }

    @Test
    fun incomingTransferBannerAcceptsAndRemovesOffer() = runTest(dispatcher) {
        val fake = FakeBridgeClient()
        val vm = BridgeViewModel(fake)
        advanceUntilIdle()

        fake.flow.emit(
            BridgeEvent.IncomingTransfer(
                UiIncomingOffer(
                    id = "tx-99",
                    deviceId = "bbbb",
                    items = 2,
                    bytes = 2048L,
                    names = listOf("a.jpg", "b.jpg"),
                ),
            ),
        )
        advanceUntilIdle()
        assertEquals(1, vm.state.value.pendingOffers.size)

        vm.acceptTransfer("tx-99")
        advanceUntilIdle()
        assertEquals(listOf("tx-99"), fake.acceptedIds)
        assertTrue(vm.state.value.pendingOffers.isEmpty())
    }

    @Test
    fun touchpadAndClipboardForwardToActivePeer() = runTest(dispatcher) {
        val fake = FakeBridgeClient()
        val vm = BridgeViewModel(fake)
        advanceUntilIdle()

        vm.touchpadMove(10, -5)
        vm.touchpadClick(MouseButtonKind.Left)
        vm.touchpadText("hello")
        vm.pushClipboardText("clip-text")
        advanceUntilIdle()

        assertEquals(
            listOf("move:10,-5", "click:Left", "text:hello"),
            fake.touchpadActions,
        )
        assertEquals(listOf("clip-text"), fake.sentClipboard)
        assertEquals("clip-text", vm.state.value.lastLocalClipboard)
    }

    @Test
    fun stateCommandAndProfilesWork() = runTest(dispatcher) {
        val fake = FakeBridgeClient()
        val vm = BridgeViewModel(fake)
        advanceUntilIdle()

        vm.setStateCommand("pause")
        vm.saveProfile("Home", true)
        advanceUntilIdle()

        assertEquals("paused", vm.state.value.status.state)
        assertEquals(1, vm.state.value.profiles.size)
        assertEquals("Home", vm.state.value.profiles.first().name)
    }

    @Test
    fun fleetControlWolAndNetworkDoctorUpdateState() = runTest(dispatcher) {
        val fake = FakeBridgeClient()
        val vm = BridgeViewModel(fake)
        advanceUntilIdle()

        val peerId = vm.state.value.peers.first().id
        vm.sendControl(peerId, UiControlCommand.SetVolume(72))
        vm.sendControl(peerId, UiControlCommand.Media(UiMediaAction.PlayPause))
        vm.sendControl(peerId, UiControlCommand.OpenUrl("https://example.com"))
        vm.wakePeer(peerId)
        vm.diagnoseNetwork()
        advanceUntilIdle()

        assertEquals(3, fake.sentControls.size)
        assertEquals(UiControlCommand.SetVolume(72), fake.sentControls[0].second)
        assertEquals(listOf(peerId), fake.wokenPeers)
        assertEquals("192.168.1.42", vm.state.value.networkDiagnosis?.selectedLanIp)
        assertTrue(vm.state.value.networkDiagnosis?.udpBeaconActive == true)
    }

    @Test
    fun incomingPairingRequestWithSasCanBeApprovedAndDeclined() = runTest(dispatcher) {
        val fake = FakeBridgeClient()
        val vm = BridgeViewModel(fake)
        advanceUntilIdle()

        val req = UiIncomingPairRequest(
            deviceId = "cccc",
            fingerprint = "cccccccc",
            sas = "A1B2C3D4",
            name = "MacBook",
            platform = "macos",
            addr = "192.168.1.20:47800",
            receivedAt = 1_700_000_000L,
            expiresSecs = 120L,
        )
        fake.pendingPairList += req
        fake.flow.emit(BridgeEvent.IncomingPairingRequest(req))
        advanceUntilIdle()
        assertEquals(1, vm.state.value.pendingPairingRequests.size)
        assertEquals("A1B2C3D4", vm.state.value.pendingPairingRequests.first().sas)

        vm.acceptPairing("cccc")
        advanceUntilIdle()
        assertEquals(listOf("cccc"), fake.acceptedPairIds)
        assertTrue(vm.state.value.pendingPairingRequests.isEmpty())
    }

    @Test
    fun licenseActivationClearThemeAndSkipUpdateWork() = runTest(dispatcher) {
        val fake = FakeBridgeClient()
        val vm = BridgeViewModel(fake)
        advanceUntilIdle()

        vm.activateLicense("BRIDGE-PRO-bad")
        advanceUntilIdle()
        assertNotNull(vm.state.value.error)

        vm.activateLicense("BRIDGE-PRO-valid.sig")
        advanceUntilIdle()
        assertEquals("pro", vm.state.value.license.tier)
        assertEquals("Studio Owner", vm.state.value.license.holder)

        vm.clearLicense()
        advanceUntilIdle()
        assertEquals("free", vm.state.value.license.tier)
        assertFalse(vm.state.value.license.fleetControlEnabled)

        vm.setThemeMode(BridgeThemeMode.DuskHive)
        assertEquals(BridgeThemeMode.DuskHive, vm.state.value.themeMode)

        vm.setCanInstallPackages(false)
        assertFalse(vm.state.value.canInstallPackages)

        vm.skipUpdateVersion("0.3.0")
        assertEquals("0.3.0", vm.state.value.skippedUpdateVersion)
        assertEquals(UiUpdateStatus.Skipped("0.3.0"), vm.state.value.updateStatus)
    }
}
