package com.dynamicperch.android.bridge

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedReader
import java.io.BufferedWriter
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.net.InetSocketAddress
import java.net.Socket

const val DEFAULT_COMPANION_PORT = 47470

data class WireRecentCall(
    val name: String,
    val number: String,
    val direction: String, // "incoming" | "outgoing" | "missed"
    val timestamp: Long,
    val deviceId: String = "",
)

sealed class BridgeIncoming {
    data class Hello(val deviceName: String, val platform: String) : BridgeIncoming()
    data class CallCommand(val commandId: String, val action: String, val number: String) : BridgeIncoming()
    data object RequestRecentCalls : BridgeIncoming()
    data class RingPhone(val deviceId: String) : BridgeIncoming()
    data class NotificationClearAll(val deviceId: String) : BridgeIncoming()
    data class ClipboardSync(val text: String) : BridgeIncoming()
    data object Pong : BridgeIncoming()
}

object BridgeCodec {
    fun encodeHello(
        deviceId: String,
        deviceName: String,
        battery: Int?,
        charging: Boolean,
        authToken: String = "",
    ): String = JSONObject().apply {
        put("type", "hello")
        put("device_id", deviceId)
        put("device_name", deviceName)
        put("platform", "android")
        put("version", "0.5.0")
        if (battery != null) put("battery", battery) else put("battery", JSONObject.NULL)
        put("charging", charging)
        if (authToken.isNotEmpty()) put("auth_token", authToken)
    }.toString()

    fun encodeCallState(
        deviceId: String,
        deviceName: String,
        state: String,
        callerName: String,
        number: String,
        notifId: String? = null,
    ): String = JSONObject().apply {
        put("type", "call_state")
        put("device_id", deviceId)
        put("device_name", deviceName)
        put("state", state)
        put("caller_name", callerName)
        put("number", number)
        if (notifId != null) put("notif_id", notifId)
    }.toString()

    fun encodeRecentCalls(deviceId: String, calls: List<WireRecentCall>): String {
        val arr = JSONArray()
        for (c in calls) {
            arr.put(
                JSONObject().apply {
                    put("name", c.name)
                    put("number", c.number)
                    put("direction", c.direction)
                    put("timestamp", c.timestamp)
                    put("device_id", if (c.deviceId.isEmpty()) deviceId else c.deviceId)
                }
            )
        }
        return JSONObject().apply {
            put("type", "recent_calls_sync")
            put("device_id", deviceId)
            put("calls", arr)
        }.toString()
    }

    fun encodeNotification(
        deviceId: String,
        id: String,
        app: String,
        title: String,
        body: String,
        timestamp: Long,
    ): String = JSONObject().apply {
        put("type", "notification_posted")
        put("device_id", deviceId)
        put("id", id)
        put("app", app)
        put("title", title)
        put("body", body)
        put("timestamp", timestamp)
    }.toString()

    fun encodeClipboard(deviceId: String, text: String): String = JSONObject().apply {
        put("type", "clipboard_sync")
        put("device_id", deviceId)
        put("text", text)
    }.toString()

    fun encodeCommandResult(commandId: String, ok: Boolean, error: String = ""): String =
        JSONObject().apply {
            put("type", "call_command_result")
            put("command_id", commandId)
            put("ok", ok)
            put("error", error)
        }.toString()

    fun decode(line: String): BridgeIncoming? {
        val trimmed = line.trim()
        if (trimmed.isEmpty()) return null
        val obj = runCatching { JSONObject(trimmed) }.getOrNull() ?: return null
        return when (obj.optString("type")) {
            "hello" -> BridgeIncoming.Hello(
                deviceName = obj.optString("device_name", "Dynamic Perch PC"),
                platform = obj.optString("platform", "desktop"),
            )
            "call_command" -> BridgeIncoming.CallCommand(
                commandId = obj.optString("command_id"),
                action = obj.optString("action"),
                number = obj.optString("number"),
            )
            "request_recent_calls" -> BridgeIncoming.RequestRecentCalls
            "ring_phone" -> BridgeIncoming.RingPhone(obj.optString("device_id"))
            "notification_clear_all" -> BridgeIncoming.NotificationClearAll(obj.optString("device_id"))
            "clipboard_sync" -> BridgeIncoming.ClipboardSync(obj.optString("text"))
            "pong" -> BridgeIncoming.Pong
            else -> null
        }
    }
}

class BridgeClient(
    private val onStatus: (Boolean, String) -> Unit,
    private val onMessage: (BridgeIncoming) -> Unit,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var job: Job? = null
    @Volatile
    private var writer: BufferedWriter? = null

    fun connect(
        host: String,
        port: Int,
        deviceId: String,
        deviceName: String,
        authToken: String = "",
        batteryProvider: () -> Pair<Int?, Boolean>,
    ) {
        disconnect()
        val cleanHost = host.trim()
        if (cleanHost.isEmpty()) {
            onStatus(false, "Enter your PC IP address")
            return
        }
        job = scope.launch {
            while (isActive) {
                var sock: Socket? = null
                try {
                    onStatus(false, "Connecting to $cleanHost:$port...")
                    sock = Socket()
                    sock.connect(InetSocketAddress(cleanHost, port), 4000)
                    val bw = BufferedWriter(OutputStreamWriter(sock.getOutputStream(), Charsets.UTF_8))
                    val br = BufferedReader(InputStreamReader(sock.getInputStream(), Charsets.UTF_8))
                    writer = bw

                    val (bat, chg) = batteryProvider()
                    sendRaw(BridgeCodec.encodeHello(deviceId, deviceName, bat, chg, authToken))
                    onStatus(true, "Connected to $cleanHost:$port")

                    while (isActive) {
                        val line = br.readLine() ?: break
                        BridgeCodec.decode(line)?.let(onMessage)
                    }
                } catch (e: Exception) {
                    onStatus(false, "Offline (${e.message ?: "retrying"})")
                } finally {
                    writer = null
                    runCatching { sock?.close() }
                }
                delay(3000)
            }
        }
    }

    fun sendRaw(jsonLine: String) {
        scope.launch {
            runCatching {
                val w = writer ?: return@launch
                synchronized(w) {
                    w.write(jsonLine)
                    w.newLine()
                    w.flush()
                }
            }
        }
    }

    fun disconnect() {
        job?.cancel()
        job = null
        writer = null
        onStatus(false, "Disconnected")
    }
}
