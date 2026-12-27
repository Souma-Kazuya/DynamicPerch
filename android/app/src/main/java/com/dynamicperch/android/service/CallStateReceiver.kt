package com.dynamicperch.android.service

import android.Manifest
import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.telephony.TelephonyManager
import androidx.core.content.ContextCompat
import com.dynamicperch.android.model.IslandStore

class CallStateReceiver : BroadcastReceiver() {
    companion object {
        fun registerDynamic(context: Context): CallStateReceiver {
            val receiver = CallStateReceiver()
            val filter = IntentFilter(TelephonyManager.ACTION_PHONE_STATE_CHANGED)
            ContextCompat.registerReceiver(
                context,
                receiver,
                filter,
                "android.permission.MODIFY_PHONE_STATE",
                null,
                ContextCompat.RECEIVER_EXPORTED,
            )
            syncCurrentState(context)
            return receiver
        }

        fun unregisterDynamic(context: Context, receiver: CallStateReceiver?) {
            receiver ?: return
            runCatching { context.unregisterReceiver(receiver) }
        }

        @SuppressLint("MissingPermission")
        fun syncCurrentState(context: Context) {
            if (ContextCompat.checkSelfPermission(context, Manifest.permission.READ_PHONE_STATE)
                != PackageManager.PERMISSION_GRANTED
            ) {
                return
            }
            val tm = context.getSystemService(Context.TELEPHONY_SERVICE) as? TelephonyManager ?: return
            @Suppress("DEPRECATION")
            when (tm.callState) {
                TelephonyManager.CALL_STATE_RINGING -> {
                    IslandStore.upsertCall("Incoming Call", "", isRinging = true, isActive = false)
                }
                TelephonyManager.CALL_STATE_OFFHOOK -> {
                    IslandStore.upsertCall("Ongoing Call", "", isRinging = false, isActive = true)
                }
                TelephonyManager.CALL_STATE_IDLE -> {
                    // Only clear if not displaying a synthetic/VoIP call from notification listener
                    if (IslandStore.state.value.call?.notifKey == null) {
                        IslandStore.setCall(null)
                    }
                }
            }
        }
    }

    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != TelephonyManager.ACTION_PHONE_STATE_CHANGED) return
        BridgeCoordinator.init(context)

        val stateStr = intent.getStringExtra(TelephonyManager.EXTRA_STATE) ?: return
        @Suppress("DEPRECATION")
        val number = intent.getStringExtra(TelephonyManager.EXTRA_INCOMING_NUMBER).orEmpty()
        val label = number.ifBlank { "" }

        when (stateStr) {
            TelephonyManager.EXTRA_STATE_RINGING -> {
                IslandStore.upsertCall(
                    callerName = label,
                    number = number,
                    isRinging = true,
                    isActive = false,
                )
                val uiCall = IslandStore.state.value.call
                BridgeCoordinator.sendCallState(
                    context,
                    "ringing",
                    uiCall?.callerName ?: "Incoming Call",
                    uiCall?.number ?: number,
                )
            }
            TelephonyManager.EXTRA_STATE_OFFHOOK -> {
                IslandStore.upsertCall(
                    callerName = label,
                    number = number,
                    isRinging = false,
                    isActive = true,
                )
                val uiCall = IslandStore.state.value.call
                BridgeCoordinator.sendCallState(
                    context,
                    "offhook",
                    uiCall?.callerName ?: "Ongoing Call",
                    uiCall?.number ?: number,
                )
            }
            TelephonyManager.EXTRA_STATE_IDLE -> {
                IslandStore.setCall(null)
                BridgeCoordinator.sendCallState(context, "idle", "", "")
                BridgeCoordinator.syncRecentCalls(context)
            }
        }
    }
}
