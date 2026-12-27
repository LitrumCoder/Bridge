package io.bridge.app.service

import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.media.AudioManager
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.text.format.Formatter
import android.view.KeyEvent
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import io.bridge.app.R
import io.bridge.app.bridge.BridgePreferences
import io.bridge.app.bridge.BridgeRuntime
import io.bridge.app.model.BridgeEvent
import io.bridge.app.model.UiAndroidControlEvent
import io.bridge.app.model.UiIncomingOffer
import io.bridge.app.model.UiMediaAction
import io.bridge.app.ui.MainActivity
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.io.File
import kotlin.math.roundToInt

class BridgeService : Service() {
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var eventJob: Job? = null
    private var telemetryJob: Job? = null
    private var multicastLock: WifiManager.MulticastLock? = null
    private var networkCallback: ConnectivityManager.NetworkCallback? = null
    private var receiverRegistered = false
    private val mainHandler = Handler(Looper.getMainLooper())

    private val actionReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val id = intent.getStringExtra(EXTRA_TRANSFER_ID) ?: return
            val nm = getSystemService(NotificationManager::class.java)
            nm?.cancel(transferNotifId(id))
            serviceScope.launch {
                when (intent.action) {
                    ACTION_ACCEPT_TRANSFER -> BridgeRuntime.ffiClient.acceptTransfer(id)
                    ACTION_DECLINE_TRANSFER -> BridgeRuntime.ffiClient.declineTransfer(id)
                }
            }
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        createNotificationChannels()
        BridgeRuntime.ensureStarted(this)
        startInForeground()
        acquireMulticastLock()
        registerNetworkMonitor()
        registerTransferReceiver()
        observeNodeEvents()
        startTelemetryReporter()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        BridgeRuntime.ensureStarted(this)
        updateServiceNotification()
        pushLocalTelemetryNow()
        return START_STICKY
    }

    override fun onDestroy() {
        eventJob?.cancel()
        telemetryJob?.cancel()
        if (receiverRegistered) {
            runCatching { unregisterReceiver(actionReceiver) }
            receiverRegistered = false
        }
        networkCallback?.let { cb ->
            val cm = getSystemService(ConnectivityManager::class.java)
            runCatching { cm?.unregisterNetworkCallback(cb) }
        }
        multicastLock?.let { lock ->
            if (lock.isHeld) runCatching { lock.release() }
        }
        serviceScope.cancel()
        super.onDestroy()
    }

    private fun startInForeground() {
        ServiceCompat.startForeground(
            this,
            NOTIF_SERVICE_ID,
            buildServiceNotification(),
            ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE,
        )
    }

    private fun createNotificationChannels() {
        val nm = getSystemService(NotificationManager::class.java) ?: return
        val serviceChannel = NotificationChannel(
            CHANNEL_SERVICE,
            getString(R.string.notif_channel_service),
            NotificationManager.IMPORTANCE_LOW,
        )
        val transferChannel = NotificationChannel(
            CHANNEL_TRANSFERS,
            getString(R.string.notif_channel_transfers),
            NotificationManager.IMPORTANCE_HIGH,
        )
        val controlChannel = NotificationChannel(
            CHANNEL_CONTROL,
            getString(R.string.notif_channel_control),
            NotificationManager.IMPORTANCE_HIGH,
        )
        nm.createNotificationChannel(serviceChannel)
        nm.createNotificationChannel(transferChannel)
        nm.createNotificationChannel(controlChannel)
    }

    private fun buildServiceNotification(): Notification {
        val status = BridgeRuntime.ffiClient.status()
        val connected = BridgeRuntime.ffiClient.devices().count { it.connected }
        val openApp = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return NotificationCompat.Builder(this, CHANNEL_SERVICE)
            .setSmallIcon(R.drawable.ic_bridge_notif)
            .setContentTitle(getString(R.string.notif_service_title))
            .setContentText(getString(R.string.notif_service_body, status.listenAddr.ifBlank { "47800" }, connected))
            .setOngoing(true)
            .setContentIntent(openApp)
            .build()
    }

    private fun updateServiceNotification() {
        val nm = getSystemService(NotificationManager::class.java) ?: return
        nm.notify(NOTIF_SERVICE_ID, buildServiceNotification())
    }

    private fun acquireMulticastLock() {
        val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager ?: return
        val lock = wifi.createMulticastLock("bridge-mdns").apply {
            setReferenceCounted(false)
            runCatching { acquire() }
        }
        multicastLock = lock
    }

    private fun registerNetworkMonitor() {
        val cm = getSystemService(ConnectivityManager::class.java) ?: return
        BridgeRuntime.ffiClient.setNetworkFingerprint(NetworkFingerprintHelper.currentIdentity(cm))
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                BridgeRuntime.ffiClient.setNetworkFingerprint(
                    NetworkFingerprintHelper.currentIdentity(cm),
                )
                pushLocalTelemetryNow()
            }

            override fun onLinkPropertiesChanged(network: Network, linkProperties: LinkProperties) {
                BridgeRuntime.ffiClient.setNetworkFingerprint(
                    NetworkFingerprintHelper.currentIdentity(cm),
                )
                pushLocalTelemetryNow()
            }

            override fun onLost(network: Network) {
                BridgeRuntime.ffiClient.setNetworkFingerprint(
                    NetworkFingerprintHelper.currentIdentity(cm),
                )
                pushLocalTelemetryNow()
            }
        }
        networkCallback = cb
        runCatching { cm.registerDefaultNetworkCallback(cb) }
    }

    private fun registerTransferReceiver() {
        val filter = IntentFilter().apply {
            addAction(ACTION_ACCEPT_TRANSFER)
            addAction(ACTION_DECLINE_TRANSFER)
        }
        ContextCompat.registerReceiver(
            this,
            actionReceiver,
            filter,
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        receiverRegistered = true
    }

    private fun startTelemetryReporter() {
        telemetryJob?.cancel()
        telemetryJob = serviceScope.launch {
            while (isActive) {
                pushLocalTelemetryNow()
                delay(TELEMETRY_INTERVAL_MS)
            }
        }
    }

    private fun pushLocalTelemetryNow() {
        runCatching {
            val batteryIntent = registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
            val level = batteryIntent?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
            val scale = batteryIntent?.getIntExtra(BatteryManager.EXTRA_SCALE, -1) ?: -1
            val batteryPercent = if (level >= 0 && scale > 0) {
                ((level * 100f) / scale.toFloat()).roundToInt().coerceIn(0, 100)
            } else {
                null
            }
            val batteryStatus = batteryIntent?.getIntExtra(BatteryManager.EXTRA_STATUS, -1) ?: -1
            val charging = batteryStatus == BatteryManager.BATTERY_STATUS_CHARGING ||
                batteryStatus == BatteryManager.BATTERY_STATUS_FULL

            val am = getSystemService(AudioManager::class.java)
            val maxVol = am?.getStreamMaxVolume(AudioManager.STREAM_MUSIC) ?: 0
            val curVol = am?.getStreamVolume(AudioManager.STREAM_MUSIC) ?: 0
            val volumePercent = if (maxVol > 0) {
                ((curVol * 100f) / maxVol.toFloat()).roundToInt().coerceIn(0, 100)
            } else {
                null
            }
            val muted = am?.isStreamMute(AudioManager.STREAM_MUSIC) ?: false

            val km = getSystemService(KeyguardManager::class.java)
            val locked = km?.isKeyguardLocked

            val activeNetwork = activeTransportName()

            BridgeRuntime.ffiClient.updateLocalTelemetry(
                batteryPercent = batteryPercent,
                batteryCharging = charging,
                volume = volumePercent,
                muted = muted,
                screenLocked = locked,
                activeNetwork = activeNetwork,
            )
        }
    }

    private fun activeTransportName(): String? {
        val cm = getSystemService(ConnectivityManager::class.java) ?: return null
        val active = cm.activeNetwork ?: return null
        val caps = cm.getNetworkCapabilities(active) ?: return null
        return when {
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "Wi-Fi"
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "Ethernet"
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "Cellular"
            else -> null
        }
    }

    private fun observeNodeEvents() {
        eventJob = serviceScope.launch {
            BridgeRuntime.ffiClient.events.collect { event ->
                when (event) {
                    is BridgeEvent.PeersChanged,
                    is BridgeEvent.StateChanged,
                    is BridgeEvent.Paired,
                    is BridgeEvent.Unpaired,
                    -> updateServiceNotification()

                    is BridgeEvent.ClipboardText -> handleRemoteClipboardText(event.text)
                    is BridgeEvent.IncomingTransfer -> showIncomingOfferNotification(event.offer)
                    is BridgeEvent.TransferUpdated -> {
                        if (!event.transfer.outgoing && event.transfer.state == "done") {
                            exportTransferToSaf(event.transfer.savedPaths)
                        }
                        if (event.transfer.state != "pending" && event.transfer.state != "running") {
                            val nm = getSystemService(NotificationManager::class.java)
                            nm?.cancel(transferNotifId(event.transfer.id))
                        }
                    }

                    is BridgeEvent.ControlCommand -> handleIncomingControl(event.command)

                    else -> Unit
                }
            }
        }
    }

    private fun handleIncomingControl(command: UiAndroidControlEvent) {
        when (command) {
            is UiAndroidControlEvent.SetVolume -> {
                val am = getSystemService(AudioManager::class.java) ?: return
                val max = am.getStreamMaxVolume(AudioManager.STREAM_MUSIC)
                if (max > 0) {
                    val target = ((command.percent.coerceIn(0, 100) / 100f) * max).roundToInt().coerceIn(0, max)
                    runCatching {
                        am.setStreamVolume(AudioManager.STREAM_MUSIC, target, 0)
                    }
                    pushLocalTelemetryNow()
                }
            }

            is UiAndroidControlEvent.SetMute -> {
                val am = getSystemService(AudioManager::class.java) ?: return
                val direction = if (command.muted) {
                    AudioManager.ADJUST_MUTE
                } else {
                    AudioManager.ADJUST_UNMUTE
                }
                runCatching {
                    am.adjustStreamVolume(AudioManager.STREAM_MUSIC, direction, 0)
                }
                pushLocalTelemetryNow()
            }

            is UiAndroidControlEvent.Media -> {
                val am = getSystemService(AudioManager::class.java) ?: return
                val keyCode = when (command.action) {
                    UiMediaAction.PlayPause -> KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE
                    UiMediaAction.Next -> KeyEvent.KEYCODE_MEDIA_NEXT
                    UiMediaAction.Prev -> KeyEvent.KEYCODE_MEDIA_PREVIOUS
                    UiMediaAction.Stop -> KeyEvent.KEYCODE_MEDIA_STOP
                }
                val now = SystemClock.uptimeMillis()
                runCatching {
                    am.dispatchMediaKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_DOWN, keyCode, 0))
                    am.dispatchMediaKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_UP, keyCode, 0))
                }
            }

            is UiAndroidControlEvent.OpenUrl -> handleOpenUrl(command.url)

            UiAndroidControlEvent.Ping -> handlePing()

            UiAndroidControlEvent.LockScreen -> {
                showControlNotification(
                    notifId = NOTIF_LOCK_ID,
                    title = getString(R.string.notif_lock_title),
                    body = getString(R.string.notif_lock_body),
                    intent = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                )
            }
        }
    }

    private fun handleOpenUrl(rawUrl: String) {
        val trimmed = rawUrl.trim()
        if (!BridgeRuntime.ffiClient.isValidOpenUrl(trimmed)) return
        val uri = runCatching { Uri.parse(trimmed) }.getOrNull() ?: return
        val scheme = uri.scheme?.lowercase()
        if (scheme != "http" && scheme != "https" || uri.host.isNullOrBlank()) return

        val viewIntent = Intent(Intent.ACTION_VIEW, uri).apply {
            addCategory(Intent.CATEGORY_BROWSABLE)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        val launched = runCatching {
            startActivity(viewIntent)
            true
        }.getOrDefault(false)
        if (!launched) {
            showControlNotification(
                notifId = NOTIF_URL_ID,
                title = getString(R.string.notif_open_url_title),
                body = getString(R.string.notif_open_url_body, trimmed),
                intent = viewIntent,
            )
        }
    }

    private fun handlePing() {
        runCatching {
            val pattern = longArrayOf(0, 220, 120, 220, 120, 320)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                val vm = getSystemService(VibratorManager::class.java)
                vm?.defaultVibrator?.vibrate(VibrationEffect.createWaveform(pattern, -1))
            } else {
                @Suppress("DEPRECATION")
                val v = getSystemService(Vibrator::class.java)
                v?.vibrate(VibrationEffect.createWaveform(pattern, -1))
            }
        }
        showControlNotification(
            notifId = NOTIF_PING_ID,
            title = getString(R.string.notif_ping_title),
            body = getString(R.string.notif_ping_body),
            intent = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
        )
    }

    private fun showControlNotification(
        notifId: Int,
        title: String,
        body: String,
        intent: Intent,
    ) {
        val nm = getSystemService(NotificationManager::class.java) ?: return
        val pending = PendingIntent.getActivity(
            this,
            notifId,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notif = NotificationCompat.Builder(this, CHANNEL_CONTROL)
            .setSmallIcon(R.drawable.ic_bridge_notif)
            .setContentTitle(title)
            .setContentText(body)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setAutoCancel(true)
            .setContentIntent(pending)
            .build()
        nm.notify(notifId, notif)
    }

    private fun handleRemoteClipboardText(text: String) {
        BridgeRuntime.recordRemoteClipboard(text)
        mainHandler.post {
            val cm = getSystemService(ClipboardManager::class.java) ?: return@post
            val clip = ClipData.newPlainText(REMOTE_CLIP_LABEL, text)
            runCatching { cm.setPrimaryClip(clip) }
        }
    }

    private fun showIncomingOfferNotification(offer: UiIncomingOffer) {
        val nm = getSystemService(NotificationManager::class.java) ?: return
        val sender = BridgeRuntime.ffiClient.devices()
            .firstOrNull { it.id == offer.deviceId }
            ?.let { it.name ?: it.fingerprint }
            ?: offer.deviceId.take(8)
        val sizeStr = Formatter.formatShortFileSize(this, offer.bytes)
        val reqCode = transferNotifId(offer.id)

        val acceptIntent = PendingIntent.getBroadcast(
            this,
            reqCode * 2,
            Intent(ACTION_ACCEPT_TRANSFER).setPackage(packageName).putExtra(EXTRA_TRANSFER_ID, offer.id),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val declineIntent = PendingIntent.getBroadcast(
            this,
            reqCode * 2 + 1,
            Intent(ACTION_DECLINE_TRANSFER).setPackage(packageName).putExtra(EXTRA_TRANSFER_ID, offer.id),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val openApp = PendingIntent.getActivity(
            this,
            reqCode,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

        val notif = NotificationCompat.Builder(this, CHANNEL_TRANSFERS)
            .setSmallIcon(R.drawable.ic_bridge_notif)
            .setContentTitle(getString(R.string.notif_incoming_title, sender))
            .setContentText(getString(R.string.notif_incoming_body, offer.items, sizeStr))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setAutoCancel(true)
            .setContentIntent(openApp)
            .addAction(0, getString(R.string.action_accept), acceptIntent)
            .addAction(0, getString(R.string.action_decline), declineIntent)
            .build()
        nm.notify(reqCode, notif)
    }

    private fun exportTransferToSaf(savedPaths: List<String>) {
        if (savedPaths.isEmpty()) return
        val treeUri = BridgePreferences(this).downloadTreeUri ?: return
        val incomingRoot = File(filesDir, "incoming")
        val res = SafExporter.exportTransferFiles(this, treeUri, incomingRoot, savedPaths)
        BridgeRuntime.lastExportError = res.exceptionOrNull()?.message
    }

    companion object {
        private const val CHANNEL_SERVICE = "bridge_service"
        private const val CHANNEL_TRANSFERS = "bridge_transfers"
        private const val CHANNEL_CONTROL = "bridge_control"
        private const val NOTIF_SERVICE_ID = 1001
        private const val NOTIF_PING_ID = 1002
        private const val NOTIF_LOCK_ID = 1003
        private const val NOTIF_URL_ID = 1004
        private const val TELEMETRY_INTERVAL_MS = 8_000L
        private const val ACTION_ACCEPT_TRANSFER = "io.bridge.app.ACCEPT_TRANSFER"
        private const val ACTION_DECLINE_TRANSFER = "io.bridge.app.DECLINE_TRANSFER"
        private const val EXTRA_TRANSFER_ID = "transfer_id"
        const val REMOTE_CLIP_LABEL = "BridgeRemote"

        fun start(context: Context) {
            val intent = Intent(context, BridgeService::class.java)
            ContextCompat.startForegroundService(context, intent)
        }

        fun readAndPushClipboard(context: Context): Boolean {
            val cm = context.getSystemService(ClipboardManager::class.java) ?: return false
            val clip = cm.primaryClip ?: return false
            if (clip.itemCount == 0) return false
            val desc = clip.description
            if (desc?.label == REMOTE_CLIP_LABEL) return false
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                val sensitive = desc?.extras?.getBoolean(ClipDescription.EXTRA_IS_SENSITIVE, false) == true
                if (sensitive) return false
            }
            val text = clip.getItemAt(0).coerceToText(context)?.toString().orEmpty()
            if (text.isEmpty()) return false
            BridgeRuntime.ensureStarted(context)
            BridgeRuntime.recordLocalClipboard(text)
            BridgeRuntime.ffiClient.pushClipboardText(text)
            return true
        }

        private fun transferNotifId(id: String): Int = 2000 + (id.hashCode() and 0x0FFF)
    }
}
