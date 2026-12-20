package com.dynamicperch.android.overlay

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.PixelFormat
import android.os.Build
import android.os.IBinder
import android.provider.Settings
import android.view.Gravity
import android.view.KeyEvent
import android.view.WindowManager
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.CutCornerShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.app.NotificationCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import com.dynamicperch.android.MainActivity
import com.dynamicperch.android.model.ActiveCallUi
import com.dynamicperch.android.model.IslandStore
import com.dynamicperch.android.model.IslandTab
import com.dynamicperch.android.model.IslandUiState
import com.dynamicperch.android.service.BridgeCoordinator
import com.dynamicperch.android.service.CallStateReceiver
import com.dynamicperch.android.service.PhoneActions
import com.dynamicperch.android.ui.PerchPalette
import com.dynamicperch.android.ui.PerchShape
import com.dynamicperch.android.ui.PerchThemePreset
import com.dynamicperch.android.ui.paletteFor
import kotlinx.coroutines.delay
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private class OverlayLifecycleOwner : LifecycleOwner, SavedStateRegistryOwner {
    private val lifecycleRegistry = LifecycleRegistry(this)
    private val savedStateController = SavedStateRegistryController.create(this)
    override val lifecycle: Lifecycle get() = lifecycleRegistry
    override val savedStateRegistry: SavedStateRegistry get() = savedStateController.savedStateRegistry

    fun start() {
        savedStateController.performRestore(null)
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_CREATE)
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_START)
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_RESUME)
    }

    fun destroy() {
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_PAUSE)
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_STOP)
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_DESTROY)
    }
}

class IslandOverlayService : Service() {
    companion object {
        private const val CHANNEL_ID = "dynamic_perch_overlay"
        private const val NOTIF_ID = 4701

        fun start(context: Context) {
            val intent = Intent(context, IslandOverlayService::class.java)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, IslandOverlayService::class.java))
        }
    }

    private var windowManager: WindowManager? = null
    private var composeView: ComposeView? = null
    private var owner: OverlayLifecycleOwner? = null
    private var callReceiver: CallStateReceiver? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        BridgeCoordinator.init(this)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(NOTIF_ID, buildForegroundNotif(), ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        } else {
            startForeground(NOTIF_ID, buildForegroundNotif())
        }

        if (!Settings.canDrawOverlays(this)) {
            stopSelf()
            return
        }

        callReceiver = CallStateReceiver.registerDynamic(this)
        windowManager = getSystemService(WINDOW_SERVICE) as WindowManager
        val lifecycleOwner = OverlayLifecycleOwner().also { it.start() }
        owner = lifecycleOwner

        val view = ComposeView(this).apply {
            setViewTreeLifecycleOwner(lifecycleOwner)
            setViewTreeSavedStateRegistryOwner(lifecycleOwner)
            setContent {
                val ui by IslandStore.state.collectAsState()
                DynamicIslandOverlayContent(ui = ui, context = this@IslandOverlayService)
            }
        }
        composeView = view

        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
                WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.CENTER_HORIZONTAL
            y = 12
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            }
        }

        windowManager?.addView(view, params)
        IslandStore.setOverlayRunning(true)
        PhoneActions.readRecentCalls(this, BridgeCoordinator.deviceId(this)).let {
            if (it.isNotEmpty()) IslandStore.setRecentCalls(it)
        }
    }

    override fun onDestroy() {
        CallStateReceiver.unregisterDynamic(this, callReceiver)
        callReceiver = null
        composeView?.let { v -> runCatching { windowManager?.removeView(v) } }
        composeView = null
        owner?.destroy()
        owner = null
        IslandStore.setOverlayRunning(false)
        super.onDestroy()
    }

    private fun buildForegroundNotif(): Notification {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL_ID, "Dynamic Perch Island", NotificationManager.IMPORTANCE_LOW)
            )
        }
        val pi = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_menu_compass)
            .setContentTitle("Dynamic Perch Active")
            .setContentText("Tap to configure notch themes & PC bridge")
            .setContentIntent(pi)
            .setOngoing(true)
            .build()
    }
}

@Composable
private fun DynamicIslandOverlayContent(ui: IslandUiState, context: Context) {
    val pal = paletteFor(ui.theme)
    var clockStr by remember { mutableStateOf("") }
    var nowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            nowMs = System.currentTimeMillis()
            clockStr = SimpleDateFormat("h:mm a", Locale.getDefault()).format(Date(nowMs))
            delay(1000)
        }
    }

    val shape = when {
        ui.theme == PerchThemePreset.Cyberpunk -> CutCornerShape(10.dp)
        ui.shape == PerchShape.Hanging -> RoundedCornerShape(
            topStart = 8.dp,
            topEnd = 8.dp,
            bottomStart = if (ui.expanded || ui.call != null) 22.dp else 16.dp,
            bottomEnd = if (ui.expanded || ui.call != null) 22.dp else 16.dp,
        )
        else -> RoundedCornerShape(if (ui.expanded || ui.call != null) 24.dp else 18.dp)
    }

    val bgBrush = if (ui.theme == PerchThemePreset.LiquidGlass) {
        Brush.verticalGradient(
            listOf(Color(0x40FFFFFF), pal.bg, pal.bg)
        )
    } else {
        Brush.verticalGradient(listOf(pal.bg, pal.bg))
    }

    val notchWidth by animateDpAsState(
        targetValue = if (ui.expanded || ui.call != null) 344.dp else 216.dp,
        animationSpec = spring(
            dampingRatio = Spring.DampingRatioLowBouncy,
            stiffness = Spring.StiffnessMediumLow,
        ),
        label = "notchWidth",
    )

    Column(
        modifier = Modifier
            .width(notchWidth)
            .animateContentSize(
                animationSpec = spring(
                    dampingRatio = Spring.DampingRatioLowBouncy,
                    stiffness = Spring.StiffnessMediumLow,
                )
            )
            .clip(shape)
            .background(bgBrush)
            .border(1.2.dp, if (ui.call != null) pal.ok.copy(alpha = 0.75f) else pal.border, shape)
            .padding(horizontal = 12.dp, vertical = 7.dp),
    ) {
        val activeCall = ui.call

        // Always render Call Receiver component in the notch whenever a call is incoming or active
        if (activeCall != null) {
            CallReceiverBanner(
                call = activeCall,
                nowMs = nowMs,
                pal = pal,
                context = context,
                onToggleExpand = { IslandStore.setExpanded(!ui.expanded) },
            )
            if (ui.expanded) {
                Spacer(modifier = Modifier.height(8.dp))
            }
        }

        if (activeCall == null && !ui.expanded) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
                modifier = Modifier
                    .width(204.dp)
                    .clickable { IslandStore.setExpanded(true) },
            ) {
                Text(clockStr, color = pal.text, fontSize = 12.sp, fontWeight = FontWeight.Bold)
                val badge = when {
                    ui.media.playing -> "♫ ${ui.media.title}"
                    ui.pcConnected -> "⇄ PC"
                    else -> "●"
                }
                Text(
                    badge,
                    color = pal.accent,
                    fontSize = 11.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.widthIn(max = 108.dp),
                )
            }
        } else if (ui.expanded) {
            // Expanded island tabs + content
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                IslandTab.entries.forEach { tab ->
                    val sel = ui.activeTab == tab
                    PillBtn(
                        label = tab.label,
                        bg = if (sel) pal.accent.copy(alpha = 0.25f) else pal.surface,
                        fg = if (sel) pal.accent else pal.muted,
                    ) { IslandStore.setTab(tab) }
                }
            }
            Spacer(modifier = Modifier.height(8.dp))
            when (ui.activeTab) {
                IslandTab.Media -> ExpandedMedia(ui, pal, context)
                IslandTab.Calls -> ExpandedCalls(ui, pal, context)
                IslandTab.Notifications -> ExpandedNotifs(ui, pal)
                IslandTab.Controls -> ExpandedControls(ui, pal, context)
                IslandTab.Bridge -> ExpandedBridge(ui, pal, context)
            }
            Spacer(modifier = Modifier.height(4.dp))
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                Text(
                    "Collapse ▲",
                    color = pal.muted,
                    fontSize = 10.sp,
                    modifier = Modifier.clickable { IslandStore.setExpanded(false) }.padding(4.dp),
                )
            }
        }

        if (ui.theme == PerchThemePreset.Cyberpunk) {
            Spacer(modifier = Modifier.height(3.dp))
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(2.dp)
                    .background(pal.ok)
            )
        }
    }
}

@Composable
private fun CallReceiverBanner(
    call: ActiveCallUi,
    nowMs: Long,
    pal: PerchPalette,
    context: Context,
    onToggleExpand: () -> Unit,
) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(pal.surface)
            .clickable(onClick = onToggleExpand)
            .padding(horizontal = 8.dp, vertical = 6.dp),
    ) {
        Box(
            modifier = Modifier
                .size(8.dp)
                .clip(CircleShape)
                .background(if (call.isRinging) pal.warn else pal.ok)
        )
        Column(modifier = Modifier.weight(1f)) {
            Text(
                call.callerName.ifBlank { "Incoming Call" },
                color = pal.text,
                fontSize = 12.5.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val sub = if (call.isRinging) {
                if (call.number.isNotBlank() && call.number != call.callerName) {
                    "Incoming · ${call.number}"
                } else {
                    "Incoming Call"
                }
            } else {
                val secs = ((nowMs - (call.connectedAtMs ?: call.startedAtMs)).coerceAtLeast(0L)) / 1000L
                String.format(Locale.US, "Active · %02d:%02d", secs / 60, secs % 60)
            }
            Text(
                sub,
                color = if (call.isRinging) pal.warn else pal.ok,
                fontSize = 10.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (call.isRinging) {
            PillBtn("Accept", pal.ok.copy(alpha = 0.28f), pal.ok) {
                PhoneActions.acceptCall(context)
            }
        }
        PillBtn(if (call.isRinging) "Decline" else "Hang Up", Color(0x40EF4444), Color(0xFFFCA5A5)) {
            PhoneActions.endCall(context)
            if (call.notifKey == "preview-test") {
                IslandStore.setCall(null)
            }
        }
        PillBtn("✕", pal.surface, pal.muted) {
            IslandStore.setCall(null)
            BridgeCoordinator.sendCallState(context, "idle", "", "")
        }
    }
}

@Composable
private fun ExpandedMedia(ui: IslandUiState, pal: PerchPalette, context: Context) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(ui.media.title, color = pal.text, fontSize = 14.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(ui.media.artist, color = pal.muted, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PillBtn("⏮", pal.surface, pal.text) { PhoneActions.sendMediaKey(context, KeyEvent.KEYCODE_MEDIA_PREVIOUS) }
            PillBtn(if (ui.media.playing) "⏸ Pause" else "▶ Play", pal.accent.copy(alpha = 0.28f), pal.accent) {
                PhoneActions.sendMediaKey(context, KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE)
            }
            PillBtn("⏭", pal.surface, pal.text) { PhoneActions.sendMediaKey(context, KeyEvent.KEYCODE_MEDIA_NEXT) }
        }
    }
}

@Composable
private fun ExpandedCalls(ui: IslandUiState, pal: PerchPalette, context: Context) {
    Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text("RECENT CALLS", color = pal.accent, fontSize = 10.sp, fontWeight = FontWeight.Bold)
            Text(
                "Sync",
                color = pal.accent,
                fontSize = 10.sp,
                modifier = Modifier.clickable { BridgeCoordinator.syncRecentCalls(context) },
            )
        }
        if (ui.recentCalls.isEmpty()) {
            Text("Grant Call Log permission to show recent calls for quick dial.", color = pal.muted, fontSize = 11.sp)
        } else {
            ui.recentCalls.take(4).forEach { c ->
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(8.dp))
                        .background(pal.surface)
                        .padding(horizontal = 8.dp, vertical = 5.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("${c.name} (${c.number})", color = pal.text, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    PillBtn("Dial", pal.ok.copy(alpha = 0.25f), pal.ok) {
                        PhoneActions.dialNumber(context, c.number)
                    }
                }
            }
        }
    }
}

@Composable
private fun ExpandedNotifs(ui: IslandUiState, pal: PerchPalette) {
    Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text("NOTIFICATIONS", color = pal.accent, fontSize = 10.sp, fontWeight = FontWeight.Bold)
            Text("Clear", color = pal.warn, fontSize = 10.sp, modifier = Modifier.clickable { IslandStore.clearNotifications() })
        }
        if (ui.notifications.isEmpty()) {
            Text("All caught up", color = pal.muted, fontSize = 11.sp)
        } else {
            ui.notifications.take(3).forEach { n ->
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(8.dp))
                        .background(pal.surface)
                        .padding(horizontal = 8.dp, vertical = 5.dp),
                ) {
                    Text("${n.app} · ${n.title}", color = pal.text, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (n.body.isNotBlank()) {
                        Text(n.body, color = pal.muted, fontSize = 10.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
    }
}

@Composable
private fun ExpandedControls(ui: IslandUiState, pal: PerchPalette, context: Context) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        PillBtn(if (ui.torchOn) "🔦 Torch On" else "🔦 Torch", if (ui.torchOn) pal.accent.copy(alpha = 0.3f) else pal.surface, if (ui.torchOn) pal.accent else pal.text) {
            PhoneActions.toggleTorch(context)
        }
        PillBtn("Wi-Fi", pal.surface, pal.text) {
            context.startActivity(Intent(Settings.ACTION_WIFI_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
        PillBtn("Bluetooth", pal.surface, pal.text) {
            context.startActivity(Intent(Settings.ACTION_BLUETOOTH_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }
}

@Composable
private fun ExpandedBridge(ui: IslandUiState, pal: PerchPalette, context: Context) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(
            if (ui.pcConnected) "PC Connected: ${ui.pcHost}:${ui.pcPort}" else ui.pcStatus,
            color = if (ui.pcConnected) pal.ok else pal.muted,
            fontSize = 11.sp,
            fontWeight = FontWeight.SemiBold,
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PillBtn("Sync Calls to PC", pal.surface, pal.text) {
                BridgeCoordinator.syncRecentCalls(context)
            }
            PillBtn("Open App", pal.accent.copy(alpha = 0.25f), pal.accent) {
                context.startActivity(Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
        }
    }
}

@Composable
private fun PillBtn(label: String, bg: Color, fg: Color, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(10.dp))
            .background(bg)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 5.dp),
    ) {
        Text(label, color = fg, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
    }
}
