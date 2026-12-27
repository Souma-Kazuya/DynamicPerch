package com.dynamicperch.android

import android.Manifest
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.dynamicperch.android.bridge.DEFAULT_COMPANION_PORT
import com.dynamicperch.android.model.IslandStore
import com.dynamicperch.android.overlay.IslandOverlayService
import com.dynamicperch.android.service.BridgeCoordinator
import com.dynamicperch.android.ui.PerchPalette
import com.dynamicperch.android.ui.PerchShape
import com.dynamicperch.android.ui.PerchThemePreset
import com.dynamicperch.android.ui.paletteFor

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        BridgeCoordinator.init(this)
        setContent {
            DynamicPerchDashboard(activity = this)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DynamicPerchDashboard(activity: ComponentActivity) {
    val ui by IslandStore.state.collectAsState()
    val pal = paletteFor(ui.theme)
    var hostInput by remember(ui.pcHost) { mutableStateOf(ui.pcHost) }
    var portInput by remember(ui.pcPort) { mutableStateOf(ui.pcPort.toString()) }
    var tokenInput by remember(ui.pcToken) { mutableStateOf(ui.pcToken) }

    val permsLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) {
        BridgeCoordinator.syncRecentCalls(activity)
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(Color(0xFF0A0D14))
            .verticalScroll(rememberScrollState())
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text("Dynamic Perch", color = Color(0xFFF8FAFC), fontSize = 26.sp, fontWeight = FontWeight.Bold)
        Text(
            "Phone Dynamic Island overlay + PC Companion Bridge for Windows & Linux",
            color = Color(0xFF94A3B8),
            fontSize = 13.sp,
        )

        // Overlay Toggle & Permissions
        SectionCard("DYNAMIC ISLAND OVERLAY", pal) {
            Text(
                if (ui.overlayRunning) "Overlay Active at Top Cutout" else "Overlay Stopped",
                color = if (ui.overlayRunning) pal.ok else pal.muted,
                fontWeight = FontWeight.SemiBold,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(
                    onClick = {
                        if (!Settings.canDrawOverlays(activity)) {
                            activity.startActivity(
                                Intent(
                                    Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                                    Uri.parse("package:${activity.packageName}"),
                                )
                            )
                        } else if (ui.overlayRunning) {
                            IslandOverlayService.stop(activity)
                        } else {
                            IslandOverlayService.start(activity)
                        }
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = pal.accent, contentColor = Color.Black),
                ) {
                    Text(if (ui.overlayRunning) "Stop Island Overlay" else "Start Island Overlay")
                }
                OutlinedButton(
                    onClick = {
                        activity.startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
                    }
                ) {
                    Text("Notif Access", color = pal.text)
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedButton(
                    onClick = {
                        val perms = buildList {
                            add(Manifest.permission.READ_PHONE_STATE)
                            add(Manifest.permission.ANSWER_PHONE_CALLS)
                            add(Manifest.permission.READ_CALL_LOG)
                            add(Manifest.permission.CALL_PHONE)
                            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                                add(Manifest.permission.POST_NOTIFICATIONS)
                            }
                        }.toTypedArray()
                        permsLauncher.launch(perms)
                    }
                ) {
                    Text("Grant Call Permissions", color = pal.text)
                }
                OutlinedButton(
                    onClick = {
                        if (ui.call == null) {
                            IslandStore.upsertCall(
                                callerName = "Test Caller",
                                number = "+15550199",
                                isRinging = true,
                                isActive = false,
                                notifKey = "preview-test",
                            )
                            BridgeCoordinator.sendCallState(activity, "ringing", "Test Caller", "+15550199", "preview-test")
                        } else {
                            IslandStore.setCall(null)
                            BridgeCoordinator.sendCallState(activity, "idle", "", "", "preview-test")
                        }
                    }
                ) {
                    Text(if (ui.call == null) "Test Call Notch" else "Clear Call", color = pal.accent)
                }
            }
        }

        // Theme & Shape
        SectionCard("APPEARANCE & ARCHITECTURE", pal) {
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                PerchThemePreset.entries.forEach { preset ->
                    val sel = ui.theme == preset
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(10.dp))
                            .background(if (sel) pal.accent.copy(alpha = 0.25f) else pal.surface)
                            .border(1.dp, if (sel) pal.accent else pal.border, RoundedCornerShape(10.dp))
                            .clickable { IslandStore.setTheme(preset) }
                            .padding(horizontal = 12.dp, vertical = 8.dp),
                    ) {
                        Text(preset.label, color = if (sel) pal.accent else pal.text, fontSize = 12.sp)
                    }
                }
            }
            Spacer(modifier = Modifier.height(6.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                PerchShape.entries.forEach { shape ->
                    val sel = ui.shape == shape
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(10.dp))
                            .background(if (sel) pal.accent.copy(alpha = 0.25f) else pal.surface)
                            .clickable { IslandStore.setShape(shape) }
                            .padding(horizontal = 12.dp, vertical = 8.dp),
                    ) {
                        Text(shape.label, color = if (sel) pal.accent else pal.text, fontSize = 12.sp)
                    }
                }
            }
        }

        // PC Companion Bridge
        SectionCard("PC COMPANION BRIDGE (LINUX & WINDOWS)", pal) {
            Text(ui.pcStatus, color = if (ui.pcConnected) pal.ok else pal.warn, fontSize = 12.sp)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                OutlinedTextField(
                    value = hostInput,
                    onValueChange = { hostInput = it },
                    label = { Text("PC LAN IP (e.g. 192.168.1.50)") },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                OutlinedTextField(
                    value = portInput,
                    onValueChange = { portInput = it.filter(Char::isDigit) },
                    label = { Text("Port") },
                    singleLine = true,
                    modifier = Modifier.weight(0.45f),
                )
            }
            OutlinedTextField(
                value = tokenInput,
                onValueChange = { tokenInput = it },
                label = { Text("Pairing Token (from PC config.toml)") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(
                    onClick = {
                        val p = portInput.toIntOrNull() ?: DEFAULT_COMPANION_PORT
                        BridgeCoordinator.connect(activity, hostInput, p, tokenInput)
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = pal.ok, contentColor = Color.Black),
                ) {
                    Text("Connect to PC")
                }
                OutlinedButton(onClick = { BridgeCoordinator.syncRecentCalls(activity) }) {
                    Text("Sync Calls", color = pal.text)
                }
            }
        }
    }
}

@Composable
private fun SectionCard(title: String, pal: PerchPalette, content: @Composable () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(Color(0xFF141824))
            .border(1.dp, pal.border, RoundedCornerShape(16.dp))
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Text(title, color = pal.accent, fontSize = 11.sp, fontWeight = FontWeight.Bold)
        content()
    }
}
