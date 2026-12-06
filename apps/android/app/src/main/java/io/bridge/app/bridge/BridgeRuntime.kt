package io.bridge.app.bridge

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.io.File

object BridgeRuntime {
    val ffiClient = UniFFIBridgeClient()

    private val _lastRemoteClipboard = MutableStateFlow("")
    val lastRemoteClipboard: StateFlow<String> = _lastRemoteClipboard.asStateFlow()

    private val _lastLocalClipboard = MutableStateFlow("")
    val lastLocalClipboard: StateFlow<String> = _lastLocalClipboard.asStateFlow()

    @Volatile
    var lastExportError: String? = null

    fun ensureStarted(context: Context) {
        if (ffiClient.isStarted()) return
        val prefs = BridgePreferences(context)
        val dataDir = File(context.filesDir, "bridge-data").apply { mkdirs() }
        val incomingDir = File(context.filesDir, "incoming").apply { mkdirs() }
        ffiClient.start(
            name = prefs.deviceName,
            dataDir = dataDir.absolutePath,
            incomingDir = incomingDir.absolutePath,
            confirmIncoming = prefs.confirmIncoming,
            hideName = prefs.hideName,
            enableMdns = true,
        )
    }

    fun recordRemoteClipboard(text: String) {
        _lastRemoteClipboard.value = text
    }

    fun recordLocalClipboard(text: String) {
        _lastLocalClipboard.value = text
    }
}
