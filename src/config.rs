//! Configuration: types, theme presets, wallpaper color extraction, and TOML persistence.

use std::path::PathBuf;
use serde::{Deserialize, Deserializer, Serialize};

/// An RGBA colour, written in config as `"#RRGGBB"` or `"#RRGGBBAA"`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub fn parse(s: &str) -> Option<Rgba> {
        let hex = s.strip_prefix('#')?;
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        match hex.len() {
            6 => Some(Rgba(byte(0)?, byte(2)?, byte(4)?, 0xFF)),
            8 => Some(Rgba(byte(0)?, byte(2)?, byte(4)?, byte(6)?)),
            _ => None,
        }
    }

    pub fn rgba_f64(self) -> (f64, f64, f64, f64) {
        (
            self.0 as f64 / 255.0,
            self.1 as f64 / 255.0,
            self.2 as f64 / 255.0,
            self.3 as f64 / 255.0,
        )
    }

    pub fn with_alpha(self, a: u8) -> Rgba {
        Rgba(self.0, self.1, self.2, a)
    }
}

impl<'de> Deserialize<'de> for Rgba {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgba::parse(&s).ok_or_else(|| {
            serde::de::Error::custom(format!("invalid colour {s:?}, expected \"#RRGGBB\" or \"#RRGGBBAA\""))
        })
    }
}

impl Serialize for Rgba {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.3 == 0xFF {
            s.serialize_str(&format!("#{:02X}{:02X}{:02X}", self.0, self.1, self.2))
        } else {
            s.serialize_str(&format!("#{:02X}{:02X}{:02X}{:02X}", self.0, self.1, self.2, self.3))
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Floating,
    #[default]
    Hanging,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Idle {
    #[default]
    Clock,
    Line,
    Pill,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreset {
    #[default]
    LiquidGlass,
    Cyberpunk,
    Crimson,
    Midnight,
    Forest,
    Amber,
    Wallpaper,
    Custom,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockEdge {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockHide {
    #[default]
    Never,
    Maximized,
    Always,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct GeneralCfg {
    pub updates: bool,
    pub auto_install_updates: bool,
    pub synced_lyrics: bool,
    pub calendar_alert_10m: bool,
    pub daily_wallpaper: bool,
    pub screentime_enabled: bool,
    pub clipboard_watcher: bool,
}

impl Default for GeneralCfg {
    fn default() -> Self {
        Self {
            updates: true,
            auto_install_updates: true,
            synced_lyrics: false,
            calendar_alert_10m: true,
            daily_wallpaper: false,
            screentime_enabled: true,
            clipboard_watcher: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct DockCfg {
    pub enabled: bool,
    pub edge: DockEdge,
    pub hide: DockHide,
    pub floating: bool,
    pub show_clock: bool,
    pub pins: Vec<String>,
}

impl Default for DockCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            edge: DockEdge::Bottom,
            hide: DockHide::Never,
            floating: true,
            show_clock: true,
            pins: vec![
                "firefox.desktop".into(),
                "org.kde.dolphin.desktop".into(),
                "org.kde.konsole.desktop".into(),
                "alacritty.desktop".into(),
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct IslandCfg {
    pub shape: Shape,
    pub collapsed_w: f32,
    pub collapsed_h: f32,
    pub expanded_w: f32,
    pub expanded_h: f32,
    pub radius_collapsed: f32,
    pub radius_expanded: f32,
    pub top_offset: f32,
    pub collapse_delay_ms: u32,
    pub hover_delay_ms: u32,
    pub idle: Idle,
    pub slim_w: f32,
    pub slim_h: f32,
    pub solid: bool,
    pub paused: bool,
}

impl Default for IslandCfg {
    fn default() -> Self {
        Self {
            shape: Shape::Hanging,
            collapsed_w: 230.0,
            collapsed_h: 32.0,
            expanded_w: 650.0,
            expanded_h: 290.0,
            radius_collapsed: 16.0,
            radius_expanded: 24.0,
            top_offset: 8.0,
            collapse_delay_ms: 420,
            hover_delay_ms: 140,
            idle: Idle::Clock,
            slim_w: 140.0,
            slim_h: 4.0,
            solid: false,
            paused: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Theme {
    pub preset: ThemePreset,
    pub bg: Rgba,
    pub surface: Rgba,
    pub surface_hover: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub ok: Rgba,
    pub warn: Rgba,
}

impl Theme {
    pub fn from_preset(preset: ThemePreset) -> Self {
        match preset {
            ThemePreset::LiquidGlass | ThemePreset::Custom => Self::default(),
            ThemePreset::Cyberpunk => Self {
                preset,
                bg: Rgba(0x0B, 0x0A, 0x10, 0xF2),
                surface: Rgba(0x19, 0x15, 0x28, 0xDE),
                surface_hover: Rgba(0x2B, 0x21, 0x42, 0xEE),
                border: Rgba(0xFC, 0xEE, 0x09, 0x99),
                text: Rgba(0xF3, 0xF6, 0xFA, 0xFF),
                muted: Rgba(0x9E, 0xD2, 0xDB, 0xFF),
                accent: Rgba(0xFC, 0xEE, 0x09, 0xFF),
                ok: Rgba(0x00, 0xF0, 0xFF, 0xFF),
                warn: Rgba(0xFF, 0x2A, 0x6D, 0xFF),
            },
            ThemePreset::Crimson => Self {
                preset,
                bg: Rgba(0x16, 0x0B, 0x0F, 0xEC),
                surface: Rgba(0x2A, 0x14, 0x1B, 0xCC),
                surface_hover: Rgba(0x3B, 0x1C, 0x26, 0xE6),
                border: Rgba(0xFF, 0x6B, 0x8A, 0x2E),
                text: Rgba(0xFA, 0xF5, 0xF7, 0xFF),
                muted: Rgba(0xB8, 0x9C, 0xA5, 0xFF),
                accent: Rgba(0xE1, 0x1D, 0x48, 0xFF),
                ok: Rgba(0x4A, 0xDE, 0x80, 0xFF),
                warn: Rgba(0xFB, 0xBF, 0x24, 0xFF),
            },
            ThemePreset::Midnight => Self {
                preset,
                bg: Rgba(0x11, 0x13, 0x18, 0xEC),
                surface: Rgba(0x22, 0x26, 0x31, 0xCC),
                surface_hover: Rgba(0x2E, 0x34, 0x44, 0xE6),
                border: Rgba(0xFF, 0xFF, 0xFF, 0x1E),
                text: Rgba(0xF5, 0xF7, 0xFA, 0xFF),
                muted: Rgba(0x9A, 0xA3, 0xB2, 0xFF),
                accent: Rgba(0x6C, 0x9E, 0xFF, 0xFF),
                ok: Rgba(0x4A, 0xDE, 0x80, 0xFF),
                warn: Rgba(0xFB, 0xBF, 0x24, 0xFF),
            },
            ThemePreset::Forest => Self {
                preset,
                bg: Rgba(0x0B, 0x16, 0x11, 0xEC),
                surface: Rgba(0x16, 0x29, 0x20, 0xCC),
                surface_hover: Rgba(0x1F, 0x38, 0x2C, 0xE6),
                border: Rgba(0x6E, 0xE7, 0xB7, 0x28),
                text: Rgba(0xF2, 0xFA, 0xF6, 0xFF),
                muted: Rgba(0x94, 0xB8, 0xA6, 0xFF),
                accent: Rgba(0x10, 0xB9, 0x81, 0xFF),
                ok: Rgba(0x4A, 0xDE, 0x80, 0xFF),
                warn: Rgba(0xFB, 0xBF, 0x24, 0xFF),
            },
            ThemePreset::Amber => Self {
                preset,
                bg: Rgba(0x17, 0x11, 0x09, 0xEC),
                surface: Rgba(0x2B, 0x20, 0x12, 0xCC),
                surface_hover: Rgba(0x3B, 0x2C, 0x19, 0xE6),
                border: Rgba(0xFB, 0xBF, 0x24, 0x28),
                text: Rgba(0xFA, 0xF6, 0xEE, 0xFF),
                muted: Rgba(0xBD, 0xA8, 0x8C, 0xFF),
                accent: Rgba(0xF5, 0x9E, 0x0B, 0xFF),
                ok: Rgba(0x4A, 0xDE, 0x80, 0xFF),
                warn: Rgba(0xFB, 0xBF, 0x24, 0xFF),
            },
            ThemePreset::Wallpaper => extract_wallpaper_theme().unwrap_or_else(|| {
                let mut t = Self::default();
                t.preset = ThemePreset::Wallpaper;
                t
            }),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            preset: ThemePreset::LiquidGlass,
            bg: Rgba(0x13, 0x17, 0x22, 0x9E),
            surface: Rgba(0xFF, 0xFF, 0xFF, 0x1A),
            surface_hover: Rgba(0xFF, 0xFF, 0xFF, 0x2C),
            border: Rgba(0xFF, 0xFF, 0xFF, 0x48),
            text: Rgba(0xF8, 0xFA, 0xFC, 0xFF),
            muted: Rgba(0xC2, 0xCC, 0xDA, 0xFF),
            accent: Rgba(0x7C, 0xC6, 0xFF, 0xFF),
            ok: Rgba(0x4A, 0xDE, 0x80, 0xFF),
            warn: Rgba(0xFB, 0xBF, 0x24, 0xFF),
        }
    }
}

pub fn extract_wallpaper_theme() -> Option<Theme> {
    let path = detect_current_wallpaper()?;
    let pb = gdk_pixbuf::Pixbuf::from_file_at_scale(&path, 32, 32, false).ok()?;
    let pixels = pb.read_pixel_bytes();
    let n_ch = pb.n_channels() as usize;
    if n_ch < 3 || pixels.is_empty() {
        return None;
    }
    let mut sum_r = 0u64;
    let mut sum_g = 0u64;
    let mut sum_b = 0u64;
    let mut count = 0u64;
    let mut best_sat = 0i32;
    let mut best_rgb = (225u8, 29u8, 72u8);

    for chunk in pixels.chunks_exact(n_ch) {
        let (r, g, b) = (chunk[0], chunk[1], chunk[2]);
        sum_r += r as u64;
        sum_g += g as u64;
        sum_b += b as u64;
        count += 1;
        let maxc = r.max(g).max(b) as i32;
        let minc = r.min(g).min(b) as i32;
        let sat = maxc - minc;
        if sat > best_sat && maxc > 70 {
            best_sat = sat;
            best_rgb = (r, g, b);
        }
    }
    if count == 0 {
        return None;
    }
    let avg_r = ((sum_r / count) as f32 * 0.16).clamp(10.0, 32.0) as u8;
    let avg_g = ((sum_g / count) as f32 * 0.16).clamp(10.0, 32.0) as u8;
    let avg_b = ((sum_b / count) as f32 * 0.16).clamp(12.0, 36.0) as u8;
    let (ar, ag, ab) = best_rgb;
    Some(Theme {
        preset: ThemePreset::Wallpaper,
        bg: Rgba(avg_r, avg_g, avg_b, 0xEC),
        surface: Rgba(avg_r.saturating_add(18), avg_g.saturating_add(18), avg_b.saturating_add(20), 0xCC),
        surface_hover: Rgba(avg_r.saturating_add(30), avg_g.saturating_add(30), avg_b.saturating_add(34), 0xE6),
        border: Rgba(ar, ag, ab, 0x45),
        text: Rgba(0xFA, 0xF7, 0xF8, 0xFF),
        muted: Rgba(0xAD, 0xA8, 0xB4, 0xFF),
        accent: Rgba(ar.max(80), ag.max(80), ab.max(80), 0xFF),
        ok: Rgba(0x4A, 0xDE, 0x80, 0xFF),
        warn: Rgba(0xFB, 0xBF, 0x24, 0xFF),
    })
}

fn detect_current_wallpaper() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("HOME") {
        let kde_cfg = PathBuf::from(&home).join(".config/plasma-org.kde.plasma.desktop-appletsrc");
        if let Ok(txt) = std::fs::read_to_string(kde_cfg) {
            for line in txt.lines() {
                if let Some(v) = line.trim().strip_prefix("Image=") {
                    let clean = v.strip_prefix("file://").unwrap_or(v).trim();
                    let p = PathBuf::from(clean);
                    if p.exists() {
                        return Some(p);
                    }
                }
            }
        }
    }
    if let Ok(out) = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.background", "picture-uri-dark"])
        .output()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_string();
        let clean = s.strip_prefix("file://").unwrap_or(&s);
        let p = PathBuf::from(clean);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct AiLink {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct CalendarFeed {
    pub name: String,
    pub url: String,
    pub color: Rgba,
}

pub fn default_panels() -> Vec<String> {
    vec![
        "music",
        "search",
        "ai",
        "calendar",
        "notes",
        "shelf",
        "widgets",
        "wallpapers",
        "tools",
        "taskmgr",
        "screentime",
        "clipboard",
        "notifications",
        "controls",
        "kdeconnect",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

pub fn default_ai_links() -> Vec<AiLink> {
    vec![
        AiLink { name: "ChatGPT".into(), url: "https://chatgpt.com/".into() },
        AiLink { name: "Claude".into(), url: "https://claude.ai/".into() },
        AiLink { name: "Gemini".into(), url: "https://gemini.google.com/".into() },
        AiLink { name: "Perplexity".into(), url: "https://www.perplexity.ai/".into() },
    ]
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct PhoneBridgeCfg {
    pub enabled: bool,
    pub prefer_adb: bool,
    pub pickup_cmd: Option<String>,
    pub hangup_cmd: Option<String>,
    pub dialer_apps: Vec<String>,
}

impl Default for PhoneBridgeCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            prefer_adb: false,
            pickup_cmd: None,
            hangup_cmd: None,
            dialer_apps: vec![
                "Phone".into(),
                "Dialer".into(),
                "Google Phone".into(),
                "Contacts".into(),
                "Call".into(),
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub general: GeneralCfg,
    pub island: IslandCfg,
    pub theme: Theme,
    pub dock: DockCfg,
    pub phone_bridge: PhoneBridgeCfg,
    pub panels: Vec<String>,
    pub ai: Vec<AiLink>,
    pub calendars: Vec<CalendarFeed>,
    pub weather_place: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            general: GeneralCfg::default(),
            island: IslandCfg::default(),
            theme: Theme::default(),
            dock: DockCfg::default(),
            phone_bridge: PhoneBridgeCfg::default(),
            panels: default_panels(),
            ai: default_ai_links(),
            calendars: Vec::new(),
            weather_place: "auto".into(),
        }
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("dynamic-perch").join("config.toml")
}

pub fn save_config(cfg: &Config) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = toml::to_string_pretty(cfg) {
        let tmp = path.with_extension("toml.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

pub fn load_config() -> (Config, Option<String>) {
    let path = config_path();
    if !path.exists() {
        let cfg = Config::default();
        save_config(&cfg);
        return (cfg, None);
    }
    match std::fs::read_to_string(&path) {
        Ok(text) => match toml::from_str::<Config>(&text) {
            Ok(cfg) => (cfg, None),
            Err(e) => (Config::default(), Some(format!("config.toml parse error: {e}"))),
        },
        Err(e) => (Config::default(), Some(format!("failed to read config.toml: {e}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_theme_is_liquid_glass_and_cyberpunk_preset_loads() {
        let def = Theme::default();
        assert_eq!(def.preset, ThemePreset::LiquidGlass);
        assert!(def.bg.3 < 0xD0); // Translucent glass alpha

        let cp = Theme::from_preset(ThemePreset::Cyberpunk);
        assert_eq!(cp.preset, ThemePreset::Cyberpunk);
        assert_eq!(cp.accent, Rgba(0xFC, 0xEE, 0x09, 0xFF));
        assert_eq!(cp.ok, Rgba(0x00, 0xF0, 0xFF, 0xFF));
        assert_eq!(cp.warn, Rgba(0xFF, 0x2A, 0x6D, 0xFF));
    }
}
