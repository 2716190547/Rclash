package com.rclash.remote

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import java.io.File
import java.security.MessageDigest
import kotlin.concurrent.thread

// This receiver is private. Only the installer gets the explicit callback token.
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        UpdateInstaller.result(context, intent)
    }
}

internal object UpdateInstaller {
    const val PERMISSION_REQUEST = 4762
    private val main = Handler(Looper.getMainLooper())
    private data class Request(val id: Long, val version: String, val build: Int, val size: Long, val digest: String) {
        var waitingForPermission = false
        @Volatile var session = -1
    }
    @Volatile private var pending: Request? = null

    private fun finish(request: Request, status: Int) {
        if (pending !== request) return
        pending = null
        VpnBridge.installFinished(request.id, status)
    }

    fun cancel(id: Long) {
        pending?.takeIf { it.id == id }?.let { finish(it, PackageInstaller.STATUS_FAILURE_ABORTED) }
    }

    fun request(owner: Activity?, id: Long, version: String, build: Int, size: Long, digest: String) {
        if (owner == null || owner.isFinishing || owner.isDestroyed || pending != null) {
            VpnBridge.installFinished(id, PackageInstaller.STATUS_FAILURE)
            return
        }
        val request = Request(id, version, build, size, digest)
        pending = request
        try {
            if (owner.packageManager.canRequestPackageInstalls()) {
                prepare(owner.applicationContext, request)
            } else {
                request.waitingForPermission = true
                owner.startActivityForResult(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:" + owner.packageName)), PERMISSION_REQUEST)
            }
        } catch (_: Exception) {
            finish(request, PackageInstaller.STATUS_FAILURE)
        }
    }

    fun resume(owner: Activity) {
        val request = pending?.takeIf { it.waitingForPermission } ?: return
        request.waitingForPermission = false
        if (owner.packageManager.canRequestPackageInstalls()) prepare(owner.applicationContext, request)
        else finish(request, PackageInstaller.STATUS_FAILURE_ABORTED)
    }

    @Suppress("DEPRECATION")
    private fun PackageInfo.version() = if (Build.VERSION.SDK_INT >= 28) longVersionCode else versionCode.toLong()

    @Suppress("DEPRECATION")
    private fun PackageInfo.signers() = if (Build.VERSION.SDK_INT >= 28) {
        signingInfo?.apkContentsSigners?.toSet()
    } else signatures?.toSet()

    @Suppress("DEPRECATION")
    private fun prepare(context: Context, request: Request) = thread(name = "Rclash APK") {
        val manager = context.packageManager
        val installer = manager.packageInstaller
        try {
            val file = File(context.filesDir, "data/updates/Rclash.apk")
            require(file.isFile && file.length() == request.size)
            val flags = if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else PackageManager.GET_SIGNATURES
            val current = manager.getPackageInfo(context.packageName, flags)
            val apk = requireNotNull(manager.getPackageArchiveInfo(file.path, flags))
            require(apk.packageName == current.packageName && apk.versionName == request.version)
            require(apk.version() == request.build.toLong() && apk.version() > current.version())
            val signers = current.signers()
            require(!signers.isNullOrEmpty() && apk.signers() == signers)
            val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
                setAppPackageName(context.packageName)
                setSize(request.size)
                if (Build.VERSION.SDK_INT >= 31) setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED)
            }
            request.session = installer.createSession(params)
            installer.openSession(request.session).use { session ->
                // Hash the bytes actually written, even after a permission round trip.
                val sha = MessageDigest.getInstance("SHA-256")
                session.openWrite("base.apk", 0, request.size).use { out ->
                    file.inputStream().use { input ->
                        val buffer = ByteArray(65536)
                        var written = 0L
                        while (true) {
                            val count = input.read(buffer)
                            if (count < 0) break
                            written += count
                            require(written <= request.size)
                            sha.update(buffer, 0, count)
                            out.write(buffer, 0, count)
                        }
                        require(written == request.size)
                    }
                    session.fsync(out)
                }
                require(sha.digest().joinToString("") { "%02x".format(it) }.equals(request.digest, ignoreCase = true))
                require(pending === request)
                val callback = Intent(context, UpdateReceiver::class.java).putExtra("request", request.id)
                // Android 15 requires a mutable result sender so the system can add status and confirmation.
                val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
                val result = PendingIntent.getBroadcast(context, request.session, callback, PendingIntent.FLAG_CANCEL_CURRENT or mutable)
                session.commit(result.intentSender)
            }
        } catch (_: Exception) {
            if (request.session >= 0) runCatching { installer.abandonSession(request.session) }
            main.post { finish(request, PackageInstaller.STATUS_FAILURE) }
        }
    }

    @Suppress("DEPRECATION")
    fun result(context: Context, intent: Intent) {
        val request = pending ?: return
        if (intent.getLongExtra("request", 0) != request.id || request.session < 0 ||
            intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1) != request.session) return
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        if (status != PackageInstaller.STATUS_PENDING_USER_ACTION) {
            finish(request, status)
            return
        }
        try {
            val confirm = requireNotNull(intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT))
            context.startActivity(confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (_: Exception) {
            runCatching { context.packageManager.packageInstaller.abandonSession(request.session) }
            finish(request, PackageInstaller.STATUS_FAILURE)
        }
    }
}
