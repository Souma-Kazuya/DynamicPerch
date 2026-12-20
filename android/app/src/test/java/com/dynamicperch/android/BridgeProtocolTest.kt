package com.dynamicperch.android

import androidx.compose.ui.graphics.Color
import com.dynamicperch.android.bridge.BridgeCodec
import com.dynamicperch.android.bridge.BridgeIncoming
import com.dynamicperch.android.bridge.WireRecentCall
import com.dynamicperch.android.model.IslandStore
import com.dynamicperch.android.ui.PerchThemePreset
import com.dynamicperch.android.ui.paletteFor
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BridgeProtocolTest {
    @Test
    fun encodesAndDecodesWireMessages() {
        val hello = BridgeCodec.encodeHello("px9", "Pixel 9", 84, true)
        assertTrue(hello.contains("\"type\":\"hello\""))
        assertTrue(hello.contains("\"battery\":84"))

        val incoming = BridgeCodec.decode(
            """{"type":"call_command","command_id":"c1","action":"pick_up","number":""}"""
        )
        assertEquals(BridgeIncoming.CallCommand("c1", "pick_up", ""), incoming)

        val calls = BridgeCodec.encodeRecentCalls(
            "px9",
            listOf(WireRecentCall("Alice", "+15550199", "incoming", 1700000000L, "px9"))
        )
        assertTrue(calls.contains("\"type\":\"recent_calls_sync\""))
        assertTrue(calls.contains("Alice"))
    }

    @Test
    fun themesMatchDesktopPalettes() {
        val glass = paletteFor(PerchThemePreset.LiquidGlass)
        val cyber = paletteFor(PerchThemePreset.Cyberpunk)
        assertTrue(glass.bg != cyber.bg)
        assertEquals(Color(0xFFFCEE09), cyber.accent)
        assertEquals(PerchThemePreset.LiquidGlass, glass.preset)
    }

    @Test
    fun callReceiverUpsertMergesCallerInfoAndClearsCleanly() {
        IslandStore.setCall(null)
        IslandStore.upsertCall("", "", isRinging = true, isActive = false, notifKey = "n1")
        assertEquals("Incoming Call", IslandStore.state.value.call?.callerName)

        IslandStore.upsertCall("Alice", "+15550199", isRinging = true, isActive = false)
        val c = IslandStore.state.value.call
        assertNotNull(c)
        assertEquals("Alice", c?.callerName)
        assertEquals("+15550199", c?.number)
        assertEquals("n1", c?.notifKey)

        IslandStore.upsertCall("", "", isRinging = false, isActive = true)
        assertTrue(IslandStore.state.value.call?.isActive == true)
        assertEquals("Alice", IslandStore.state.value.call?.callerName)

        IslandStore.clearCallIfNotifMatches("n1")
        assertNull(IslandStore.state.value.call)
    }
}
