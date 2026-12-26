package com.rclash.remote

import android.app.Activity
import android.content.Intent
import com.google.zxing.client.android.Intents
import com.journeyapps.barcodescanner.ScanOptions
import java.util.Locale

// Keep only the request id across host recreation. The URL never goes into saved state.
internal object QrScanner {
    const val REQUEST = 4763
    private var pending = 0L

    private external fun complete(id: Long, value: ByteArray?, failed: Boolean)

    fun start(owner: RclashActivity?, id: Long) {
        if (owner == null || owner.isFinishing || owner.isDestroyed || pending != 0L) {
            complete(id, null, true)
            return
        }
        pending = id
        try {
            val prompt = if (Locale.getDefault().language == "zh")
                "将订阅二维码放入框内，识别后确认添加" else "Frame the subscription QR code to review the link"
            val intent = ScanOptions()
                .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                .setOrientationLocked(false)
                .setBeepEnabled(false)
                .setBarcodeImageEnabled(false)
                .setPrompt(prompt)
                .addExtra(Intents.Scan.SHOW_MISSING_CAMERA_PERMISSION_DIALOG, false)
                .createScanIntent(owner)
            owner.startActivityForResult(intent, REQUEST)
        } catch (_: Exception) {
            finish(null, true)
        }
    }

    fun result(code: Int, data: Intent?) {
        val value = if (code == Activity.RESULT_OK) data?.getStringExtra(Intents.Scan.RESULT) else null
        finish(value, data?.getBooleanExtra(Intents.Scan.MISSING_CAMERA_PERMISSION, false) == true)
    }

    fun finish(value: String?, failed: Boolean) {
        val id = pending
        if (id == 0L) return
        pending = 0
        complete(id, value?.toByteArray(), failed)
    }
}
