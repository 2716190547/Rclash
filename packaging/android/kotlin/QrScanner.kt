@file:Suppress("DEPRECATION")

package com.rclash.remote

import android.Manifest
import android.app.AlertDialog
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.hardware.Camera
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.view.SurfaceHolder
import android.view.SurfaceView
import java.util.Locale

class QrScanner(private val owner: RclashActivity?, private val id: Long) : SurfaceHolder.Callback {
    companion object { const val PERMISSION = 4762 }

    private external fun decode(frame: ByteArray, width: Int, height: Int): ByteArray?
    private external fun complete(id: Long, value: ByteArray?, failed: Boolean)

    private val main = Handler(Looper.getMainLooper())
    private var dialog: AlertDialog? = null
    private var worker: Handler? = null
    private var camera: Camera? = null
    @Volatile private var closed = false

    fun start() {
        if (owner == null || owner.isFinishing || owner.isDestroyed || owner.scanner != null) {
            finish(failed = true)
            return
        }
        owner.scanner = this
        try {
            if (owner.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                permissionResult()
            } else {
                owner.requestPermissions(arrayOf(Manifest.permission.CAMERA), PERMISSION)
            }
        } catch (_: Exception) {
            finish(failed = true)
        }
    }

    fun permissionResult() {
        if (owner == null || owner.isFinishing || owner.isDestroyed ||
            owner.checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            finish(failed = true)
            return
        }
        val preview = SurfaceView(owner)
        preview.holder.addCallback(this)
        val title = if (Locale.getDefault().language == "zh") "扫描订阅二维码" else "Scan subscription QR code"
        try {
            dialog = AlertDialog.Builder(owner)
                .setTitle(title)
                .setView(preview)
                .setNegativeButton(android.R.string.cancel) { _, _ -> finish() }
                .setOnCancelListener { finish() }
                .show()
        } catch (_: Exception) {
            finish(failed = true)
        }
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        if (closed || worker != null) return
        val rotation = owner!!.windowManager.defaultDisplay.rotation * 90
        val thread = HandlerThread("SubscriptionQR").apply { start() }
        val handler = Handler(thread.looper)
        worker = handler
        handler.post {
            try {
                val info = Camera.CameraInfo()
                val index = (0 until Camera.getNumberOfCameras()).first {
                    Camera.getCameraInfo(it, info)
                    info.facing == Camera.CameraInfo.CAMERA_FACING_BACK
                }
                val device = Camera.open(index)
                camera = device
                device.setErrorCallback { _, _ -> main.post { finish(failed = true) } }
                val params = device.parameters
                val size = params.supportedPreviewSizes.filter { it.width * it.height <= 1280 * 720 }
                    .minByOrNull { kotlin.math.abs(it.width * it.height - 640 * 480) } ?: error("No preview")
                params.setPreviewSize(size.width, size.height)
                params.previewFormat = ImageFormat.NV21
                if (Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE in params.supportedFocusModes) {
                    params.focusMode = Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE
                }
                device.parameters = params
                device.setDisplayOrientation((info.orientation - rotation + 360) % 360)
                device.setPreviewDisplay(holder)
                device.setPreviewCallbackWithBuffer { frame, source ->
                    if (closed || frame == null) return@setPreviewCallbackWithBuffer
                    val value = decode(frame, size.width, size.height)
                    if (value != null) main.post { finish(value) }
                    else handler.postDelayed({ if (!closed) source.addCallbackBuffer(frame) }, 120)
                }
                device.addCallbackBuffer(ByteArray(size.width * size.height * 3 / 2))
                device.startPreview()
            } catch (_: Exception) {
                main.post { finish(failed = true) }
            }
        }
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) = Unit
    override fun surfaceDestroyed(holder: SurfaceHolder) = finish()

    fun finish(value: ByteArray? = null, failed: Boolean = false) {
        if (closed) return
        closed = true
        if (owner != null && owner.scanner === this) owner.scanner = null
        worker?.post {
            camera?.release()
            camera = null
            Looper.myLooper()?.quit()
        }
        dialog?.dismiss()
        complete(id, value, failed)
    }
}
