package io.bridge.app.service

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
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.text.format.Formatter
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import io.bridge.app.R
import io.bridge.app.bridge.BridgePreferences
import io.bridge.app.bridge.BridgeRuntime
import io.bridge.app.model.BridgeEvent
import io.bridge.app.model.UiIncomingOffer
import io.bridge.app.ui.MainActivity
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import java.io.File

class BridgeService : Service() {
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var eventJob: Job? = null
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
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        BridgeRuntime.ensureStarted(this)
        updateServiceNotification()
        return START_STICKY
    }

    override fun onDestroy() {
        eventJob?.cancel()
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
        nm.createNotificationChannel(serviceChannel)
        nm.createNotificationChannel(transferChannel)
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
            }

            override fun onLinkPropertiesChanged(network: Network, linkProperties: LinkProperties) {
                BridgeRuntime.ffiClient.setNetworkFingerprint(
                    NetworkFingerprintHelper.currentIdentity(cm),
                )
            }

            override fun onLost(network: Network) {
                BridgeRuntime.ffiClient.setNetworkFingerprint(
                    NetworkFingerprintHelper.currentIdentity(cm),
                )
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

                    else -> Unit
                }
            }
        }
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
        private const val NOTIF_SERVICE_ID = 1001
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
