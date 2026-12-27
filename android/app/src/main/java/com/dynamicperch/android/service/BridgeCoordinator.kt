package com.dynamicperch.android.service

import android.content.Context
import android.os.Build
import android.provider.Settings
import com.dynamicperch.android.bridge.BridgeClient
import com.dynamicperch.android.bridge.BridgeCodec
import com.dynamicperch.android.bridge.BridgeIncoming
import com.dynamicperch.android.bridge.DEFAULT_COMPANION_PORT
import com.dynamicperch.android.model.IslandStore

object BridgeCoordinator {
    private const val PREFS = "dynamic_perch_prefs"
    private const val KEY_HOST = "pc_host"
    private const val KEY_PORT = "pc_port"
    private const val KEY_TOKEN = "pc_token"

    private var client: BridgeClient? = null
    private var appCtx: Context? = null

    fun init(context: Context) {
        if (appCtx != null) return
        val ctx = context.applicationContext
        appCtx = ctx
        val sp = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val savedHost = sp.getString(KEY_HOST, "").orEmpty()
        val savedPort = sp.getInt(KEY_PORT, DEFAULT_COMPANION_PORT)
        val savedToken = sp.getString(KEY_TOKEN, "").orEmpty()
        IslandStore.setPcConfig(savedHost, savedPort, savedToken)

        client = BridgeClient(
            onStatus = { connected, status ->
                IslandStore.setPcStatus(connected, status)
                if (connected) {
                    syncRecentCalls(ctx)
                }
            },
            onMessage = { msg -> handleIncoming(ctx, msg) },
        )

        if (savedHost.isNotBlank()) {
            connect(ctx, savedHost, savedPort, savedToken)
        }
    }

    fun deviceId(context: Context): String {
        val raw = runCatching {
            Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID)
        }.getOrNull().orEmpty()
        return raw.ifBlank { Build.MODEL.replace(" ", "_") }
    }

    fun deviceName(): String = "${Build.MANUFACTURER} ${Build.MODEL}".trim()

    fun connect(context: Context, host: String, port: Int, token: String = IslandStore.state.value.pcToken) {
        init(context)
        val ctx = context.applicationContext
        val cleanToken = token.trim()
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString(KEY_HOST, host.trim())
            .putInt(KEY_PORT, port)
            .putString(KEY_TOKEN, cleanToken)
            .apply()
        IslandStore.setPcConfig(host.trim(), port, cleanToken)
        client?.connect(
            host = host,
            port = port,
            deviceId = deviceId(ctx),
            deviceName = deviceName(),
            authToken = cleanToken,
            batteryProvider = { PhoneActions.batteryInfo(ctx) },
        )
    }

    fun disconnect() {
        client?.disconnect()
    }

    fun syncRecentCalls(context: Context) {
        val ctx = context.applicationContext
        val id = deviceId(ctx)
        val list = PhoneActions.readRecentCalls(ctx, id)
        if (list.isNotEmpty()) {
            IslandStore.setRecentCalls(list)
            client?.sendRaw(BridgeCodec.encodeRecentCalls(id, list))
        }
    }

    fun sendCallState(context: Context, state: String, callerName: String, number: String, notifId: String? = null) {
        val ctx = context.applicationContext
        client?.sendRaw(
            BridgeCodec.encodeCallState(
                deviceId = deviceId(ctx),
                deviceName = deviceName(),
                state = state,
                callerName = callerName,
                number = number,
                notifId = notifId,
            )
        )
    }

    fun sendNotification(context: Context, id: String, app: String, title: String, body: String) {
        val ctx = context.applicationContext
        client?.sendRaw(
            BridgeCodec.encodeNotification(
                deviceId = deviceId(ctx),
                id = id,
                app = app,
                title = title,
                body = body,
                timestamp = System.currentTimeMillis() / 1000L,
            )
        )
    }

    fun sendClipboard(context: Context, text: String) {
        val ctx = context.applicationContext
        client?.sendRaw(BridgeCodec.encodeClipboard(deviceId(ctx), text))
    }

    private fun handleIncoming(ctx: Context, msg: BridgeIncoming) {
        when (msg) {
            is BridgeIncoming.CallCommand -> {
                val res = when (msg.action) {
                    "pick_up" -> PhoneActions.acceptCall(ctx)
                    "hang_up" -> PhoneActions.endCall(ctx)
                    "dial" -> PhoneActions.dialNumber(ctx, msg.number)
                    else -> Result.failure(IllegalArgumentException("Unknown action ${msg.action}"))
                }
                client?.sendRaw(
                    BridgeCodec.encodeCommandResult(
                        commandId = msg.commandId,
                        ok = res.isSuccess,
                        error = res.exceptionOrNull()?.message.orEmpty(),
                    )
                )
            }
            is BridgeIncoming.RequestRecentCalls -> syncRecentCalls(ctx)
            is BridgeIncoming.RingPhone -> PhoneActions.ringPhone(ctx)
            is BridgeIncoming.NotificationClearAll -> IslandStore.clearNotifications()
            is BridgeIncoming.ClipboardSync -> {
                if (msg.text.isNotEmpty() && msg.text.length <= 64 * 1024) {
                    PhoneActions.setClipboardText(ctx, msg.text)
                }
            }
            is BridgeIncoming.Hello, is BridgeIncoming.Pong -> Unit
        }
    }
}
