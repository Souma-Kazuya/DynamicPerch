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
    fun setMedia(media: MediaUi) = _state.update { it.copy(media = media) }
    fun setRecentCalls(list: List<WireRecentCall>) = _state.update { it.copy(recentCalls = list) }
    fun setTorch(on: Boolean) = _state.update { it.copy(torchOn = on) }
    fun setPcConfig(host: String, port: Int) = _state.update { it.copy(pcHost = host, pcPort = port) }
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
