package com.rclash.remote

import android.app.*
import android.content.ComponentCallbacks2
import android.content.Intent
import android.net.VpnService
import android.os.*
import dev.rune.RuneActivity
import java.lang.ref.WeakReference

private const val VPN_REQUEST = 4761
private const val CHANNEL = "rclash.vpn"

class RclashActivity : RuneActivity() {
    internal var scanner: QrScanner? = null
    private val handler = Handler(Looper.getMainLooper())
    private var hiddenTrimReceived = false
    private val releaseWindowMemory = Runnable {
        // A foreground VPN service may outlive the window. Don't depend on
        // the system notifying this Activity of the hidden UI transition.
        if (!hiddenTrimReceived) runeView.onTrimMemory(ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN)
        VpnBridge.purgeIdleHeap()
    }

    override fun onStart() {
        handler.removeCallbacks(releaseWindowMemory)
        hiddenTrimReceived = false
        super.onStart()
    }

    override fun onStop() {
        super.onStop()
        if (!isChangingConfigurations && !isFinishing) {
            handler.postDelayed(releaseWindowMemory, 1000L)
        }
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level >= ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN) hiddenTrimReceived = true
    }

    override fun onPause() {
        scanner?.pause()
        super.onPause()
    }

    override fun onDestroy() {
        handler.removeCallbacks(releaseWindowMemory)
        scanner?.finish()
        super.onDestroy()
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        if (requestCode == QrScanner.PERMISSION) scanner?.openCamera()
        else super.onRequestPermissionsResult(requestCode, permissions, grantResults)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        VpnBridge.attach(this)
    }

    @Deprecated("Rune host dispatches activity results here")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode == VPN_REQUEST) {
            VpnBridge.grant(this, resultCode == RESULT_OK)
        } else if (requestCode == UpdateInstaller.PERMISSION_REQUEST) {
            UpdateInstaller.resume(this)
        } else super.onActivityResult(requestCode, resultCode, data)
    }
}

object VpnBridge {
    private val main = Handler(Looper.getMainLooper())
    private var activity = WeakReference<RclashActivity>(null)
    private var pending = 0L
    @Volatile var service: RclashVpn? = null

    private external fun register(sdk: Int)
    external fun purgeIdleHeap()
    external fun ready(id: Long, fd: Int): Boolean
    external fun revoked(id: Long)
    external fun installFinished(id: Long, status: Int)

    fun installUpdate(id: Long, version: String, build: Int, size: Long, digest: String): Boolean = main.post {
        UpdateInstaller.request(activity.get(), id, version, build, size, digest)
    }

    fun cancelInstall(id: Long): Boolean = main.post { UpdateInstaller.cancel(id) }

    fun resolveSubscription(host: String, encrypted: Boolean): String =
        SubscriptionDns.resolve(host, encrypted)

    fun scanQr(id: Long): Boolean = main.post {
        QrScanner(activity.get(), id).start()
    }

    fun attach(owner: RclashActivity) {
        activity = WeakReference(owner)
        register(Build.VERSION.SDK_INT)
    }

    fun request(id: Long): Boolean = main.post {
        val owner = activity.get()
        if (owner == null || owner.isFinishing || owner.isDestroyed || pending != 0L) {
            ready(id, -1)
            return@post
        }
        pending = id
        try {
            val intent = VpnService.prepare(owner)
            if (intent == null) grant(owner, true)
            else owner.startActivityForResult(intent, VPN_REQUEST)
        } catch (_: Exception) {
            grant(owner, false)
        }
    }

    fun grant(owner: Activity, granted: Boolean) {
        val id = pending
        pending = 0
        if (id == 0L) return
        if (granted) {
            try {
                owner.startForegroundService(Intent(owner, RclashVpn::class.java).putExtra("id", id))
                return
            } catch (_: Exception) { /* report the failed request below */ }
        }
        ready(id, -1)
    }

    fun protectSocket(fd: Int): Boolean = service?.protect(fd) ?: false
    fun active(id: Long): Boolean = service?.generation == id
    fun finish(id: Long): Boolean = main.post {
        if (pending == id) pending = 0
        service?.takeIf { it.generation == id }?.shutdown()
    }
}

class RclashVpn : VpnService() {
    @Volatile var generation = 0L
        private set

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val id = intent?.getLongExtra("id", 0) ?: 0
        if (generation != 0L) return START_NOT_STICKY
        if (id == 0L) {
            stopSelf(startId)
            return START_NOT_STICKY
        }
        try {
            val manager = getSystemService(NotificationManager::class.java)
            manager.createNotificationChannel(NotificationChannel(CHANNEL, "Rclash VPN", NotificationManager.IMPORTANCE_LOW))
            val open = PendingIntent.getActivity(this, 0, Intent(this, RclashActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
            startForeground(1, Notification.Builder(this, CHANNEL)
                .setSmallIcon(applicationInfo.icon).setContentTitle("Rclash VPN")
                .setContentText("点按管理本机连接").setContentIntent(open).setOngoing(true).build())
            generation = id
            VpnBridge.service = this
            // IPv4 only. Android blocks unconfigured families by default.
            val tun = Builder().setSession("Rclash").setMtu(1500)
                .addAddress("172.19.0.1", 30).addDnsServer("172.19.0.2")
                .addRoute("0.0.0.0", 0).addDisallowedApplication(packageName)
                .setConfigureIntent(open).establish() ?: error("VPN unavailable")
            if (!VpnBridge.ready(id, tun.detachFd())) shutdown()
        } catch (_: Exception) {
            VpnBridge.ready(id, -1)
            shutdown()
        }
        return START_NOT_STICKY
    }

    fun shutdown() {
        if (VpnBridge.service === this) VpnBridge.service = null
        generation = 0
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onRevoke() {
        Handler(Looper.getMainLooper()).post { stopSelf() }
    }

    override fun onDestroy() {
        if (VpnBridge.service === this) VpnBridge.service = null
        if (generation != 0L) VpnBridge.revoked(generation)
        super.onDestroy()
    }
}
