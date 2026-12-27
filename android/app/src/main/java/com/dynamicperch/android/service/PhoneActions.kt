package com.dynamicperch.android.service

import android.Manifest
import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.hardware.camera2.CameraManager
import android.media.AudioManager
import android.media.RingtoneManager
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.provider.CallLog
import android.telecom.TelecomManager
import android.view.KeyEvent
import androidx.core.content.ContextCompat
import com.dynamicperch.android.bridge.WireRecentCall
import com.dynamicperch.android.model.IslandStore

object PhoneActions {
    @SuppressLint("MissingPermission")
    fun acceptCall(context: Context): Result<Unit> = runCatching {
        val tm = context.getSystemService(Context.TELECOM_SERVICE) as TelecomManager
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.ANSWER_PHONE_CALLS)
            != PackageManager.PERMISSION_GRANTED
        ) {
            error("ANSWER_PHONE_CALLS permission not granted")
        }
        @Suppress("DEPRECATION")
        tm.acceptRingingCall()
    }

    @SuppressLint("MissingPermission")
    fun endCall(context: Context): Result<Unit> = runCatching {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) {
            error("Ending calls requires Android 9+")
        }
        val tm = context.getSystemService(Context.TELECOM_SERVICE) as TelecomManager
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.ANSWER_PHONE_CALLS)
            != PackageManager.PERMISSION_GRANTED
        ) {
            error("ANSWER_PHONE_CALLS permission not granted")
        }
        @Suppress("DEPRECATION")
        tm.endCall()
    }

    @SuppressLint("MissingPermission")
    fun dialNumber(context: Context, number: String): Result<Unit> = runCatching {
        val clean = number.filter { it.isDigit() || it in setOf('+', '*', '#') }.take(24)
        if (clean.isEmpty()) error("Empty phone number")
        val hasUssdChars = clean.contains('*') || clean.contains('#')
        val hasCallPerm = ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.CALL_PHONE,
        ) == PackageManager.PERMISSION_GRANTED
        // Never silently auto-execute MMI/USSD codes via ACTION_CALL; fall back to ACTION_DIAL.
        val action = if (hasCallPerm && !hasUssdChars) Intent.ACTION_CALL else Intent.ACTION_DIAL
        val intent = Intent(action, Uri.parse("tel:${Uri.encode(clean)}")).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(intent)
    }

    @SuppressLint("MissingPermission")
    fun readRecentCalls(context: Context, deviceId: String, limit: Int = 20): List<WireRecentCall> {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.READ_CALL_LOG)
            != PackageManager.PERMISSION_GRANTED
        ) {
            return emptyList()
        }
        val out = mutableListOf<WireRecentCall>()
        val projection = arrayOf(
            CallLog.Calls.CACHED_NAME,
            CallLog.Calls.NUMBER,
            CallLog.Calls.TYPE,
            CallLog.Calls.DATE,
        )
        runCatching {
            context.contentResolver.query(
                CallLog.Calls.CONTENT_URI,
                projection,
                null,
                null,
                "${CallLog.Calls.DATE} DESC",
            )?.use { c ->
                val idxName = c.getColumnIndex(CallLog.Calls.CACHED_NAME)
                val idxNum = c.getColumnIndex(CallLog.Calls.NUMBER)
                val idxType = c.getColumnIndex(CallLog.Calls.TYPE)
                val idxDate = c.getColumnIndex(CallLog.Calls.DATE)
                while (c.moveToNext() && out.size < limit) {
                    val number = if (idxNum >= 0) c.getString(idxNum).orEmpty() else ""
                    if (number.isBlank()) continue
                    val rawName = if (idxName >= 0) c.getString(idxName).orEmpty() else ""
                    val type = if (idxType >= 0) c.getInt(idxType) else CallLog.Calls.INCOMING_TYPE
                    val dateMs = if (idxDate >= 0) c.getLong(idxDate) else System.currentTimeMillis()
                    val dir = when (type) {
                        CallLog.Calls.OUTGOING_TYPE -> "outgoing"
                        CallLog.Calls.MISSED_TYPE -> "missed"
                        else -> "incoming"
                    }
                    out += WireRecentCall(
                        name = rawName.ifBlank { number },
                        number = number,
                        direction = dir,
                        timestamp = dateMs / 1000L,
                        deviceId = deviceId,
                    )
                }
            }
        }
        return out
    }

    fun ringPhone(context: Context) {
        runCatching {
            val uri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE)
            val rt = RingtoneManager.getRingtone(context, uri)
            rt?.play()
        }
    }

    fun toggleTorch(context: Context) {
        runCatching {
            val cm = context.getSystemService(Context.CAMERA_SERVICE) as CameraManager
            val id = cm.cameraIdList.firstOrNull() ?: return
            val next = !IslandStore.state.value.torchOn
            cm.setTorchMode(id, next)
            IslandStore.setTorch(next)
        }
    }

    fun sendMediaKey(context: Context, keyCode: Int) {
        val am = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
        am.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, keyCode))
        am.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_UP, keyCode))
    }

    fun setClipboardText(context: Context, text: String) {
        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("Dynamic Perch", text))
    }

    fun batteryInfo(context: Context): Pair<Int?, Boolean> {
        val bm = context.getSystemService(Context.BATTERY_SERVICE) as BatteryManager
        val pct = bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY).takeIf { it in 0..100 }
        val chg = bm.isCharging
        return pct to chg
    }
}
