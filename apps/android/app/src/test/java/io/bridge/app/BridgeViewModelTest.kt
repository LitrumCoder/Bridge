package io.bridge.app

import io.bridge.app.model.BridgeEvent
import io.bridge.app.model.MouseButtonKind
import io.bridge.app.model.PermissionCodes
import io.bridge.app.model.UiIncomingOffer
import io.bridge.app.ui.BridgeViewModel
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
        vm.togglePermission(peerId, PermissionCodes.MIDI)
        advanceUntilIdle()
        assertFalse(vm.state.value.peers.first().granted.contains(PermissionCodes.MIDI))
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
}
