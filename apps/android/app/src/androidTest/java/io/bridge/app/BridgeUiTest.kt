package io.bridge.app

import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.bridge.app.bridge.BridgeClient
import io.bridge.app.model.BridgeEvent
import io.bridge.app.model.MouseButtonKind
import io.bridge.app.model.PermissionCodes
import io.bridge.app.model.QrPreview
import io.bridge.app.model.UiIncomingOffer
import io.bridge.app.model.UiNearby
import io.bridge.app.model.UiPairingInvite
import io.bridge.app.model.UiPeer
import io.bridge.app.model.UiProfile
import io.bridge.app.model.UiStatus
import io.bridge.app.model.UiTransfer
import io.bridge.app.ui.BridgeApp
import io.bridge.app.ui.BridgeViewModel
import io.bridge.app.ui.theme.BridgeTheme
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class BridgeUiTest {
    @get:Rule
    val composeRule = createComposeRule()

    private class UiFakeClient : BridgeClient {
        val flow = MutableSharedFlow<BridgeEvent>(extraBufferCapacity = 16)
        override val events: Flow<BridgeEvent> = flow
        val typedTexts = mutableListOf<String>()
        val accepted = mutableListOf<String>()

        override fun isStarted() = true
        override fun version() = "0.1.0"
        override fun parseQrUri(uri: String): QrPreview? = null
        override fun status() = UiStatus("aaaa", "aaaaaaaa", "Pixel", "0.0.0.0:47800", "connected")
        override fun devices() = listOf(
            UiPeer(
                id = "bbbb",
                fingerprint = "bbbbbbbb",
                name = "Desk",
                platform = "linux",
                connected = true,
                state = "connected",
                granted = setOf(PermissionCodes.INPUT, PermissionCodes.FILES),
                rttUs = 1200L,
                lastSeen = null,
                addrs = listOf("127.0.0.1:47800"),
            ),
        )

        override fun nearby(): List<UiNearby> = emptyList()
        override fun transfers(): List<UiTransfer> = emptyList()
        override fun profiles(): List<UiProfile> = emptyList()
        override suspend fun openPairing() = Result.success(
            UiPairingInvite("777888", "bridge://pair?fp=aaaa&addr=127.0.0.1:47800&s=abcd", 120L),
        )

        override suspend fun closePairing() {}
        override suspend fun pairCode(target: String, code: String) = Result.success("bbbb")
        override suspend fun pairUri(uri: String) = Result.success("bbbb")
        override suspend fun connectManual(deviceId: String, addr: String) = Result.success(Unit)
        override suspend fun unpair(deviceId: String) = Result.success(Unit)
        override suspend fun setPermissions(deviceId: String, granted: Set<Int>) = Result.success(Unit)
        override suspend fun setState(state: String) = Result.success(Unit)
        override fun setHideName(hide: Boolean) {}
        override fun setNetworkFingerprint(identityBytes: ByteArray?) {}
        override suspend fun saveProfile(name: String, autoJoin: Boolean) = Result.success(Unit)
        override suspend fun forgetProfile(name: String) = true
        override suspend fun sendFiles(deviceId: String, paths: List<String>) = Result.success("t1")
        override suspend fun acceptTransfer(id: String): Result<Unit> {
            accepted += id
            return Result.success(Unit)
        }

        override suspend fun declineTransfer(id: String) = Result.success(Unit)
        override suspend fun cancelTransfer(id: String) = Result.success(Unit)
        override fun setConfirmIncoming(confirm: Boolean) {}
        override fun pushClipboardText(text: String) {}
        override fun pushClipboardImage(png: ByteArray) {}
        override fun touchpadMove(deviceId: String, dx: Int, dy: Int) {}
        override fun touchpadButton(deviceId: String, button: MouseButtonKind, down: Boolean) {}
        override fun touchpadClick(deviceId: String, button: MouseButtonKind) {}
        override fun touchpadWheel(deviceId: String, dx: Int, dy: Int) {}
        override fun touchpadKey(deviceId: String, hidUsage: Int, down: Boolean) {}
        override fun touchpadText(deviceId: String, text: String) {
            typedTexts += text
        }

        override fun touchpadReleaseAll(deviceId: String) {}
        override fun shutdown() {}
    }

    @Test
    fun allTabsPairingBannerAndTouchpadTextWork() {
        val fake = UiFakeClient()
        val vm = BridgeViewModel(fake)
        composeRule.setContent {
            BridgeTheme {
                val st by vm.state.collectAsState()
                BridgeApp(
                    state = st,
                    pendingSharePaths = emptyList(),
                    pendingQrUri = null,
                    onConsumeQrUri = {},
                    onDismissSharePicker = {},
                    onConfirmShareTarget = {},
                    onPickFilesToSend = {},
                    onPickDownloadFolder = {},
                    onPushClipboardFromSystem = {},
                    onCopyToSystemClipboard = {},
                    onHideNameChanged = {},
                    onConfirmIncomingChanged = {},
                    onAutoSyncClipboardChanged = {},
                    onDeviceNameChanged = {},
                    viewModel = vm,
                )
            }
        }

        composeRule.onNodeWithTag("show_code_btn").performClick()
        composeRule.onNodeWithTag("pairing_code_value").assertIsDisplayed()
        composeRule.onNodeWithText("Close").performClick()

        fake.flow.tryEmit(
            BridgeEvent.IncomingTransfer(
                UiIncomingOffer("tx-1", "bbbb", 1, 512L, listOf("doc.pdf")),
            ),
        )
        composeRule.onNodeWithTag("incoming_offer_banner").assertIsDisplayed()
        composeRule.onNodeWithTag("accept_offer_btn").performClick()
        composeRule.runOnIdle {
            assertEquals(listOf("tx-1"), fake.accepted)
        }

        composeRule.onNodeWithTag("tab_touchpad").performClick()
        composeRule.onNodeWithTag("touchpad_surface").assertIsDisplayed()
        composeRule.onNodeWithTag("touchpad_text_input").performTextInput("Hello Desk")
        composeRule.onNodeWithTag("touchpad_send_text_btn").performClick()
        composeRule.runOnIdle {
            assertEquals(listOf("Hello Desk"), fake.typedTexts)
        }

        composeRule.onNodeWithTag("tab_files").performClick()
        composeRule.onNodeWithTag("pick_saf_folder_btn").assertIsDisplayed()

        composeRule.onNodeWithTag("tab_clipboard").performClick()
        composeRule.onNodeWithTag("push_system_clip_btn").assertIsDisplayed()

        composeRule.onNodeWithTag("tab_settings").performClick()
        composeRule.onNodeWithText("Network profiles").assertIsDisplayed()
    }
}
