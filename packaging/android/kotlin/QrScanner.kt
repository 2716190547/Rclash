package com.rclash.remote

import android.Manifest
import android.app.Dialog
import android.content.pm.PackageManager
import android.view.WindowManager
import com.google.zxing.BarcodeFormat
import com.journeyapps.barcodescanner.CameraPreview
import com.journeyapps.barcodescanner.DecoratedBarcodeView
import com.journeyapps.barcodescanner.DefaultDecoderFactory
import java.util.Locale

internal class QrScanner(private val owner: RclashActivity?, private val id: Long) : CameraPreview.StateListener {
    companion object { const val PERMISSION = 4762 }

    private external fun complete(id: Long, value: ByteArray?, failed: Boolean)

    private var dialog: Dialog? = null
    private var preview: DecoratedBarcodeView? = null

    fun start() {
        if (owner == null || owner.isFinishing || owner.isDestroyed || owner.scanner != null) {
            complete(id, null, true)
            return
        }
        owner.scanner = this
        try {
            if (owner.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                openCamera()
            } else {
                owner.requestPermissions(arrayOf(Manifest.permission.CAMERA), PERMISSION)
            }
        } catch (_: RuntimeException) {
            finish(failed = true)
        }
    }

    fun openCamera() {
        if (owner == null || owner.scanner !== this || preview != null) return
        if (owner.isFinishing || owner.isDestroyed ||
            owner.checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            finish(failed = true)
            return
        }
        try {
            val window = Dialog(owner, android.R.style.Theme_DeviceDefault_NoActionBar_Fullscreen)
            dialog = window
            // ZXing can use a TextureView. Accelerate just this dialog before show().
            window.window?.addFlags(
                WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON or
                    WindowManager.LayoutParams.FLAG_SECURE or
                    WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED
            )
            val view = DecoratedBarcodeView(window.context)
            preview = view
            view.setStatusText(if (Locale.getDefault().language == "zh")
                "将订阅二维码放入框内，识别后自动添加" else "Scan a subscription QR code to add it automatically")
            view.setDecoderFactory(DefaultDecoderFactory(listOf(BarcodeFormat.QR_CODE)))
            view.barcodeView.addStateListener(this)
            view.decodeSingle { result -> finish(result.text) }
            window.setContentView(view)
            window.setOnCancelListener { finish() }
            window.show()
            view.resume()
        } catch (_: RuntimeException) {
            finish(failed = true)
        } catch (_: LinkageError) {
            finish(failed = true)
        }
    }

    fun pause() {
        if (preview != null) finish()
    }

    fun finish(value: String? = null, failed: Boolean = false) {
        if (owner == null || owner.scanner !== this) return
        owner.scanner = null
        preview?.pause()
        dialog?.dismiss()
        complete(id, value?.toByteArray(), failed)
    }

    override fun cameraError(error: Exception) = finish(failed = true)
    override fun previewSized() = Unit
    override fun previewStarted() = Unit
    override fun previewStopped() = Unit
    override fun cameraClosed() = Unit
}
