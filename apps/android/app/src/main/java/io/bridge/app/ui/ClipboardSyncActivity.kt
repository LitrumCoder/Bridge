package io.bridge.app.ui

import android.app.Activity
import android.os.Bundle
import android.widget.Toast
import io.bridge.app.R
import io.bridge.app.service.BridgeService

class ClipboardSyncActivity : Activity() {
    private var synced = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && !synced) {
            synced = true
            val ok = BridgeService.readAndPushClipboard(this)
            val msg = if (ok) R.string.clipboard_synced_toast else R.string.clipboard_empty_toast
            Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
            finish()
        }
    }
}
