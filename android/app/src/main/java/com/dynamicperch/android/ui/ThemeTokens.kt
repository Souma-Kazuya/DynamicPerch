package com.dynamicperch.android.ui

import androidx.compose.ui.graphics.Color

enum class PerchThemePreset(val label: String) {
    LiquidGlass("Liquid Glass"),
    Cyberpunk("Cyberpunk 2077"),
    Crimson("Crimson"),
    Midnight("Midnight"),
    Forest("Forest"),
    Amber("Amber"),
}

enum class PerchShape(val label: String) {
    Hanging("Hanging Notch"),
    Floating("Floating Pill"),
}

data class PerchPalette(
    val preset: PerchThemePreset,
    val bg: Color,
    val surface: Color,
    val border: Color,
    val text: Color,
    val muted: Color,
    val accent: Color,
    val ok: Color,
    val warn: Color,
)

fun paletteFor(preset: PerchThemePreset): PerchPalette = when (preset) {
    PerchThemePreset.LiquidGlass -> PerchPalette(
        preset = preset,
        bg = Color(0xB8131722),
        surface = Color(0x28FFFFFF),
        border = Color(0x55FFFFFF),
        text = Color(0xFFF8FAFC),
        muted = Color(0xFFC2CCDA),
        accent = Color(0xFF7CC6FF),
        ok = Color(0xFF4ADE80),
        warn = Color(0xFFFBBF24),
    )
    PerchThemePreset.Cyberpunk -> PerchPalette(
        preset = preset,
        bg = Color(0xF20B0A10),
        surface = Color(0xDE191528),
        border = Color(0x99FCEE09),
        text = Color(0xFFF3F6FA),
        muted = Color(0xFF9ED2DB),
        accent = Color(0xFFFCEE09),
        ok = Color(0xFF00F0FF),
        warn = Color(0xFFFF2A6D),
    )
    PerchThemePreset.Crimson -> PerchPalette(
        preset = preset,
        bg = Color(0xEC160B0F),
        surface = Color(0xCC2A141B),
        border = Color(0x40FF6B8A),
        text = Color(0xFFFAF5F7),
        muted = Color(0xFFB89CA5),
        accent = Color(0xFFE11D48),
        ok = Color(0xFF4ADE80),
        warn = Color(0xFFFBBF24),
    )
    PerchThemePreset.Midnight -> PerchPalette(
        preset = preset,
        bg = Color(0xEC111318),
        surface = Color(0xCC222631),
        border = Color(0x28FFFFFF),
        text = Color(0xFFF5F7FA),
        muted = Color(0xFF9AA3B2),
        accent = Color(0xFF6C9EFF),
        ok = Color(0xFF4ADE80),
        warn = Color(0xFFFBBF24),
    )
    PerchThemePreset.Forest -> PerchPalette(
        preset = preset,
        bg = Color(0xEC0B1611),
        surface = Color(0xCC162920),
        border = Color(0x326EE7B7),
        text = Color(0xFFF2FAF6),
        muted = Color(0xFF94B8A6),
        accent = Color(0xFF10B981),
        ok = Color(0xFF4ADE80),
        warn = Color(0xFFFBBF24),
    )
    PerchThemePreset.Amber -> PerchPalette(
        preset = preset,
        bg = Color(0xEC171109),
        surface = Color(0xCC2B2012),
        border = Color(0x32FBBF24),
        text = Color(0xFFFAF6EE),
        muted = Color(0xFFBDA88C),
        accent = Color(0xFFF59E0B),
        ok = Color(0xFF4ADE80),
        warn = Color(0xFFFBBF24),
    )
}
