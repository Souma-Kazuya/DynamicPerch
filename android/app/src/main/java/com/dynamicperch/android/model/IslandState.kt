package com.dynamicperch.android.model

import com.dynamicperch.android.bridge.DEFAULT_COMPANION_PORT
import com.dynamicperch.android.bridge.WireRecentCall
import com.dynamicperch.android.ui.PerchShape
import com.dynamicperch.android.ui.PerchThemePreset
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

enum class IslandTab(val label: String) {
    Media("Media"),
    Calls("Calls"),
    Notifications("Alerts"),
    Controls("Controls"),
    Bridge("PC Link"),
}

data class ActiveCallUi(
    val callerName: String,
    val number: String,
    val isRinging: Boolean,
    val isActive: Boolean,
    val startedAtMs: Long = System.currentTimeMillis(),
    val connectedAtMs: Long? = null,
    val notifKey: String? = null,
)

data class MediaUi(
    val app: String = "",
    val title: String = "Nothing Playing",
    val artist: String = "Play audio on phone",
    val playing: Boolean = false,
)

data class NotifUi(
    val key: String,
    val app: String,
    val title: String,
    val body: String,
    val timeLabel: String,
)

data class IslandUiState(
    val overlayRunning: Boolean = false,
    val expanded: Boolean = false,
    val activeTab: IslandTab = IslandTab.Media,
    val theme: PerchThemePreset = PerchThemePreset.LiquidGlass,
    val shape: PerchShape = PerchShape.Hanging,
    val call: ActiveCallUi? = null,
    val media: MediaUi = MediaUi(),
    val recentCalls: List<WireRecentCall> = emptyList(),
    val notifications: List<NotifUi> = emptyList(),
    val torchOn: Boolean = false,
    val pcHost: String = "",
    val pcPort: Int = DEFAULT_COMPANION_PORT,
    val pcToken: String = "",
    val pcConnected: Boolean = false,
    val pcStatus: String = "Not connected",
)

object IslandStore {
    private val _state = MutableStateFlow(IslandUiState())
    val state: StateFlow<IslandUiState> = _state.asStateFlow()

    fun setOverlayRunning(running: Boolean) = _state.update { it.copy(overlayRunning = running) }
    fun setExpanded(expanded: Boolean) = _state.update { it.copy(expanded = expanded) }
    fun setTab(tab: IslandTab) = _state.update { it.copy(activeTab = tab) }
    fun setTheme(theme: PerchThemePreset) = _state.update { it.copy(theme = theme) }
    fun setShape(shape: PerchShape) = _state.update { it.copy(shape = shape) }

    fun setCall(call: ActiveCallUi?) = _state.update { it.copy(call = call) }

    /** Updates or creates call state while preserving richer caller name / number / start timestamps. */
    fun upsertCall(
        callerName: String,
        number: String,
        isRinging: Boolean,
        isActive: Boolean,
        notifKey: String? = null,
    ) {
        _state.update { cur ->
            val old = cur.call
            val mergedName = when {
                callerName.isNotBlank() && callerName != "Incoming Call" && callerName != "Ongoing Call" -> callerName
                old != null && old.callerName.isNotBlank() -> old.callerName
                number.isNotBlank() -> number
                isRinging -> "Incoming Call"
                else -> "Ongoing Call"
            }
            val mergedNum = number.ifBlank { old?.number.orEmpty() }
            val mergedNotif = notifKey ?: old?.notifKey
            val now = System.currentTimeMillis()
            val connectedAt = when {
                isActive && old?.connectedAtMs != null -> old.connectedAtMs
                isActive -> now
                else -> null
            }
            cur.copy(
                call = ActiveCallUi(
                    callerName = mergedName,
                    number = mergedNum,
                    isRinging = isRinging,
                    isActive = isActive,
                    startedAtMs = old?.startedAtMs ?: now,
                    connectedAtMs = connectedAt,
                    notifKey = mergedNotif,
                )
            )
        }
    }

    fun clearCallIfNotifMatches(notifKey: String) {
        _state.update { cur ->
            if (cur.call?.notifKey == notifKey) cur.copy(call = null) else cur
        }
    }

    fun setMedia(media: MediaUi) = _state.update { it.copy(media = media) }
    fun setRecentCalls(list: List<WireRecentCall>) = _state.update { it.copy(recentCalls = list) }
    fun setTorch(on: Boolean) = _state.update { it.copy(torchOn = on) }
    fun setPcConfig(host: String, port: Int, token: String = _state.value.pcToken) =
        _state.update { it.copy(pcHost = host, pcPort = port, pcToken = token) }
    fun setPcStatus(connected: Boolean, status: String) =
        _state.update { it.copy(pcConnected = connected, pcStatus = status) }

    fun pushNotification(entry: NotifUi) {
        _state.update { cur ->
            val filtered = cur.notifications.filterNot { it.key == entry.key }
            cur.copy(notifications = (listOf(entry) + filtered).take(25))
        }
    }

    fun dismissNotification(key: String) {
        _state.update { cur -> cur.copy(notifications = cur.notifications.filterNot { it.key == key }) }
    }

    fun clearNotifications() {
        _state.update { it.copy(notifications = emptyList()) }
    }
}
