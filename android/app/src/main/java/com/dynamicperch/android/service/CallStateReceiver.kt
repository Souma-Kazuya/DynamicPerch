package com.dynamicperch.android.service

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.telephony.TelephonyManager
import com.dynamicperch.android.model.ActiveCallUi
import com.dynamicperch.android.model.IslandStore

class CallStateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != TelephonyManager.ACTION_PHONE_STATE_CHANGED) return
        BridgeCoordinator.init(context)

        val stateStr = intent.getStringExtra(TelephonyManager.EXTRA_STATE) ?: return
        @Suppress("DEPRECATION")
        val number = intent.getStringExtra(TelephonyManager.EXTRA_INCOMING_NUMBER).orEmpty()
        val label = number.ifBlank { "Incoming Call" }

        when (stateStr) {
            TelephonyManager.EXTRA_STATE_RINGING -> {
                IslandStore.setCall(
                    ActiveCallUi(
                        callerName = label,
                        number = number,
                        isRinging = true,
                        isActive = false,
                    )
                )
                BridgeCoordinator.sendCallState(context, "ringing", label, number)
            }
            TelephonyManager.EXTRA_STATE_OFFHOOK -> {
                val cur = IslandStore.state.value.call
                val caller = cur?.callerName ?: label
                val num = cur?.number ?: number
                IslandStore.setCall(
                    ActiveCallUi(
                        callerName = caller,
                        number = num,
                        isRinging = false,
                        isActive = true,
                    )
                )
                BridgeCoordinator.sendCallState(context, "offhook", caller, num)
            }
            TelephonyManager.EXTRA_STATE_IDLE -> {
                IslandStore.setCall(null)
                BridgeCoordinator.sendCallState(context, "idle", "", "")
                BridgeCoordinator.syncRecentCalls(context)
            }
        }
    }
}
