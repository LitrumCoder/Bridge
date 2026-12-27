package io.bridge.app.bridge

import android.content.Context
import android.os.Build
import io.bridge.app.ui.theme.BridgeThemeMode

class BridgePreferences(context: Context) {
    private val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    var deviceName: String
        get() = prefs.getString(KEY_DEVICE_NAME, null)
            ?: Build.MODEL?.takeIf { it.isNotBlank() }
            ?: "Android"
        set(value) {
            prefs.edit().putString(KEY_DEVICE_NAME, value.ifBlank { "Android" }).apply()
        }

    var hideName: Boolean
        get() = prefs.getBoolean(KEY_HIDE_NAME, false)
        set(value) {
            prefs.edit().putBoolean(KEY_HIDE_NAME, value).apply()
        }

    var confirmIncoming: Boolean
        get() = prefs.getBoolean(KEY_CONFIRM_INCOMING, false)
        set(value) {
            prefs.edit().putBoolean(KEY_CONFIRM_INCOMING, value).apply()
        }

    var autoSyncClipboardOnOpen: Boolean
        get() = prefs.getBoolean(KEY_AUTO_CLIPBOARD, true)
        set(value) {
            prefs.edit().putBoolean(KEY_AUTO_CLIPBOARD, value).apply()
        }

    var downloadTreeUri: String?
        get() = prefs.getString(KEY_DOWNLOAD_TREE_URI, null)
        set(value) {
            prefs.edit().putString(KEY_DOWNLOAD_TREE_URI, value).apply()
        }

    var autoCheckUpdates: Boolean
        get() = prefs.getBoolean(KEY_AUTO_CHECK_UPDATES, true)
        set(value) {
            prefs.edit().putBoolean(KEY_AUTO_CHECK_UPDATES, value).apply()
        }

    var skippedUpdateVersion: String?
        get() = prefs.getString(KEY_SKIPPED_UPDATE_VERSION, null)?.takeIf { it.isNotBlank() }
        set(value) {
            if (value.isNullOrBlank()) {
                prefs.edit().remove(KEY_SKIPPED_UPDATE_VERSION).apply()
            } else {
                prefs.edit().putString(KEY_SKIPPED_UPDATE_VERSION, value.trim()).apply()
            }
        }

    var themeMode: BridgeThemeMode
        get() = BridgeThemeMode.fromKey(prefs.getString(KEY_THEME_MODE, BridgeThemeMode.DaySky.key))
        set(value) {
            prefs.edit().putString(KEY_THEME_MODE, value.key).apply()
        }

    companion object {
        private const val PREFS_NAME = "bridge_prefs"
        private const val KEY_DEVICE_NAME = "device_name"
        private const val KEY_HIDE_NAME = "hide_name"
        private const val KEY_CONFIRM_INCOMING = "confirm_incoming"
        private const val KEY_AUTO_CLIPBOARD = "auto_clipboard"
        private const val KEY_DOWNLOAD_TREE_URI = "download_tree_uri"
        private const val KEY_AUTO_CHECK_UPDATES = "auto_check_updates"
        private const val KEY_SKIPPED_UPDATE_VERSION = "skipped_update_version"
        private const val KEY_THEME_MODE = "theme_mode"
    }
}
