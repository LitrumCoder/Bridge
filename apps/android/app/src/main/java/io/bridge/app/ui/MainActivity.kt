package io.bridge.app.ui

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.lifecycleScope
import io.bridge.app.BuildConfig
import io.bridge.app.bridge.BridgePreferences
import io.bridge.app.bridge.BridgeRuntime
import io.bridge.app.model.UiUpdateStatus
import io.bridge.app.service.BridgeService
import io.bridge.app.service.ShareStager
import io.bridge.app.ui.theme.BridgeTheme
import io.bridge.app.update.GitHubUpdater
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    private lateinit var prefs: BridgePreferences
    private lateinit var viewModel: BridgeViewModel

    private var pendingSharePaths by mutableStateOf<List<String>>(emptyList())
    private var pendingQrUri by mutableStateOf<String?>(null)

    private val openFilesLauncher = registerForActivityResult(
        ActivityResultContracts.OpenMultipleDocuments(),
    ) { uris ->
        if (uris.isNotEmpty()) {
            stageAndPromptOrSend(uris)
        }
    }

    private val pickDownloadTreeLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocumentTree(),
    ) { uri ->
        if (uri != null) {
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or
                Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            runCatching { contentResolver.takePersistableUriPermission(uri, flags) }
            val text = uri.toString()
            prefs.downloadTreeUri = text
            viewModel.setDownloadTreeUri(text)
        }
    }

    private val notifPermLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { _ -> }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        prefs = BridgePreferences(this)
        BridgeService.start(this)
        requestNotificationPermissionIfNeeded()

        val canInstall = GitHubUpdater.canInstallPackages(this)
        viewModel = ViewModelProvider(
            this,
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T =
                    BridgeViewModel(
                        client = BridgeRuntime.ffiClient,
                        initialSettings = BridgeViewSettings(
                            hideName = prefs.hideName,
                            confirmIncoming = prefs.confirmIncoming,
                            autoSyncClipboardOnOpen = prefs.autoSyncClipboardOnOpen,
                            autoCheckUpdates = prefs.autoCheckUpdates,
                            downloadTreeUri = prefs.downloadTreeUri,
                            themeMode = prefs.themeMode,
                            skippedUpdateVersion = prefs.skippedUpdateVersion,
                            canInstallPackages = canInstall,
                        ),
                    ) as T
            },
        )[BridgeViewModel::class.java]

        lifecycleScope.launch {
            BridgeRuntime.lastRemoteClipboard.collect { text ->
                if (text.isNotEmpty()) viewModel.recordRemoteClipboard(text)
            }
        }

        handleIntent(intent)
        if (prefs.autoCheckUpdates) {
            runUpdateCheck(silentErrors = true, ignoreSkipped = false)
        }

        setContent {
            val appState by viewModel.state.collectAsState()
            BridgeTheme(themeMode = appState.themeMode) {
                BridgeApp(
                    state = appState,
                    pendingSharePaths = pendingSharePaths,
                    pendingQrUri = pendingQrUri,
                    onConsumeQrUri = { pendingQrUri = null },
                    onDismissSharePicker = { pendingSharePaths = emptyList() },
                    onConfirmShareTarget = { peerId ->
                        val paths = pendingSharePaths
                        pendingSharePaths = emptyList()
                        viewModel.sendFiles(peerId, paths)
                    },
                    onPickFilesToSend = { openFilesLauncher.launch(arrayOf("*/*")) },
                    onPickDownloadFolder = { pickDownloadTreeLauncher.launch(null) },
                    onPushClipboardFromSystem = { pushClipboardNow() },
                    onCopyToSystemClipboard = { text -> copyToSystemClipboard(text) },
                    onHideNameChanged = { hide ->
                        prefs.hideName = hide
                        viewModel.setHideName(hide)
                    },
                    onConfirmIncomingChanged = { confirm ->
                        prefs.confirmIncoming = confirm
                        viewModel.setConfirmIncoming(confirm)
                    },
                    onAutoSyncClipboardChanged = { on ->
                        prefs.autoSyncClipboardOnOpen = on
                        viewModel.setAutoSyncClipboardOnOpen(on)
                    },
                    onDeviceNameChanged = { newName ->
                        prefs.deviceName = newName
                        viewModel.showNotice("Device name saved (takes effect on next service start)")
                    },
                    onThemeModeChanged = { mode ->
                        prefs.themeMode = mode
                        viewModel.setThemeMode(mode)
                    },
                    onAutoCheckUpdatesChanged = { enabled ->
                        prefs.autoCheckUpdates = enabled
                        viewModel.setAutoCheckUpdates(enabled)
                    },
                    onCheckForUpdates = { runUpdateCheck(silentErrors = false, ignoreSkipped = true) },
                    onInstallUpdate = { ready -> installReadyUpdate(ready) },
                    onSkipUpdateVersion = { version ->
                        prefs.skippedUpdateVersion = version
                        viewModel.skipUpdateVersion(version)
                    },
                    onOpenInstallPermissionSettings = { openUnknownSourcesSettings() },
                    viewModel = viewModel,
                )
            }
        }
    }

    override fun onResume() {
        super.onResume()
        if (::viewModel.isInitialized) {
            viewModel.setCanInstallPackages(GitHubUpdater.canInstallPackages(this))
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIntent(intent)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && prefs.autoSyncClipboardOnOpen) {
            if (BridgeService.readAndPushClipboard(this)) {
                val current = BridgeRuntime.lastLocalClipboard.value
                if (current.isNotEmpty()) {
                    viewModel.pushClipboardText(current)
                }
            }
        }
    }

    private fun pushClipboardNow() {
        if (BridgeService.readAndPushClipboard(this)) {
            val text = BridgeRuntime.lastLocalClipboard.value
            if (text.isNotEmpty()) viewModel.pushClipboardText(text)
        } else {
            viewModel.showNotice("Clipboard is empty or marked sensitive")
        }
    }

    private fun runUpdateCheck(silentErrors: Boolean, ignoreSkipped: Boolean) {
        lifecycleScope.launch {
            withContext(Dispatchers.IO) {
                GitHubUpdater.checkAndDownload(
                    context = applicationContext,
                    currentVersion = BuildConfig.VERSION_NAME,
                    silentErrors = silentErrors,
                    skippedVersion = prefs.skippedUpdateVersion,
                    ignoreSkipped = ignoreSkipped,
                ) { status ->
                    runOnUiThread { viewModel.setUpdateStatus(status) }
                }
            }
        }
    }

    private fun openUnknownSourcesSettings() {
        runCatching {
            startActivity(GitHubUpdater.buildUnknownSourcesSettingsIntent(packageName))
        }.onFailure { err ->
            viewModel.showNotice(err.message ?: "Cannot open install settings")
        }
    }

    private fun installReadyUpdate(ready: UiUpdateStatus.Ready) {
        val apkFile = File(ready.apkPath)
        if (!apkFile.isFile) {
            viewModel.setUpdateStatus(UiUpdateStatus.Error("Downloaded APK is missing"))
            return
        }
        runCatching {
            val started = GitHubUpdater.launchApkInstall(this, apkFile, ready.sha256)
            viewModel.setCanInstallPackages(GitHubUpdater.canInstallPackages(this))
            if (!started) {
                viewModel.showNotice("Allow installing updates from Bridge, then tap Install again")
            }
        }.onFailure { err ->
            viewModel.setUpdateStatus(UiUpdateStatus.Error(err.message ?: "Cannot launch installer"))
        }
    }

    private fun copyToSystemClipboard(text: String) {
        val cm = getSystemService(ClipboardManager::class.java) ?: return
        cm.setPrimaryClip(ClipData.newPlainText(BridgeService.REMOTE_CLIP_LABEL, text))
        viewModel.showNotice("Copied to Android clipboard")
    }

    private fun handleIntent(intent: Intent?) {
        if (intent == null) return
        when (intent.action) {
            Intent.ACTION_SEND -> {
                val uri = parcelableUri(intent)
                if (uri != null) stageAndPromptOrSend(listOf(uri))
            }

            Intent.ACTION_SEND_MULTIPLE -> {
                val uris = parcelableUriList(intent)
                if (uris.isNotEmpty()) stageAndPromptOrSend(uris)
            }

            Intent.ACTION_VIEW -> {
                val data = intent.dataString
                if (!data.isNullOrBlank() && data.startsWith("bridge://pair")) {
                    pendingQrUri = data
                }
            }
        }
    }

    private fun stageAndPromptOrSend(uris: List<Uri>) {
        lifecycleScope.launch {
            val files = withContext(Dispatchers.IO) {
                ShareStager.stageUris(this@MainActivity, uris)
            }
            if (files.isEmpty()) {
                viewModel.showNotice("Could not read shared files")
                return@launch
            }
            val paths = files.map { it.absolutePath }
            val connectedPeers = viewModel.state.value.peers.filter { it.connected }
            if (connectedPeers.size == 1) {
                viewModel.sendFiles(connectedPeers.first().id, paths)
            } else {
                pendingSharePaths = paths
            }
        }
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                notifPermLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun parcelableUri(intent: Intent): Uri? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            intent.getParcelableExtra(Intent.EXTRA_STREAM)
        }

    @Suppress("DEPRECATION")
    private fun parcelableUriList(intent: Intent): List<Uri> =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
        } else {
            intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
        }
}
