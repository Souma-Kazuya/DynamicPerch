//! Cross-platform configuration, themes (Liquid Glass, Cyberpunk 2077, etc.), and atomic persistence.

use std::path::PathBuf;
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};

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

    pub fn rgba_f32(self) -> (f32, f32, f32, f32) {
        (
            self.0 as f32 / 255.0,
            self.1 as f32 / 255.0,
            self.2 as f32 / 255.0,
            self.3 as f32 / 255.0,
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
    DynamicGlass,
    Cyberpunk,
    Crimson,
    Midnight,
    Forest,
    Amber,
    Custom,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MotionPreset {
    Bouncy,
    #[default]
    Smooth,
    Quick,
    None,
}

impl MotionPreset {
    /// Returns `(stiffness, damping)` matching Notchie's spring table.
    pub fn spring_params(self) -> (f32, f32) {
        match self {
            MotionPreset::Bouncy => (300.0, 22.0),
            MotionPreset::Smooth => (230.0, 29.0),
            MotionPreset::Quick => (720.0, 50.0),
            MotionPreset::None => (0.0, 0.0),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum FaceStyle {
    None,
    #[default]
    Notchie,
    Cat,
    Bunny,
    Eyes,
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
    pub screentime_enabled: bool,
    pub clipboard_watcher: bool,
    pub gemini_api_key: String,
}

impl Default for GeneralCfg {
    fn default() -> Self {
        Self {
            updates: true,
            auto_install_updates: true,
            synced_lyrics: false,
            calendar_alert_10m: true,
            screentime_enabled: true,
            clipboard_watcher: true,
            gemini_api_key: String::new(),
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
    pub motion: MotionPreset,
    pub face: FaceStyle,
    pub tab_colors: bool,
    pub peek_enabled: bool,
    pub auto_tuck: bool,
    pub privacy_mode: bool,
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
            motion: MotionPreset::Smooth,
            face: FaceStyle::Notchie,
            tab_colors: true,
            peek_enabled: true,
            auto_tuck: false,
            privacy_mode: false,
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
            ThemePreset::DynamicGlass => Self {
                preset,
                bg: Rgba(0x00, 0x00, 0x00, 0xF5),
                surface: Rgba(0xFF, 0xFF, 0xFF, 0x16),
                surface_hover: Rgba(0xFF, 0xFF, 0xFF, 0x28),
                border: Rgba(0xFF, 0xFF, 0xFF, 0x44),
                text: Rgba(0xF8, 0xFA, 0xFC, 0xFF),
                muted: Rgba(0xB8, 0xC2, 0xD4, 0xFF),
                accent: Rgba(0x7C, 0xC4, 0xFF, 0xFF),
                ok: Rgba(0x4A, 0xDE, 0x80, 0xFF),
                warn: Rgba(0xFB, 0xBF, 0x24, 0xFF),
            },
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
        "calls",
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
    pub companion_port: u16,
    pub companion_token: String,
    pub allow_remote_clipboard: bool,
    pub pickup_cmd: Option<String>,
    pub hangup_cmd: Option<String>,
    pub dialer_apps: Vec<String>,
}

impl Default for PhoneBridgeCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            prefer_adb: false,
            companion_port: crate::bridge_proto::COMPANION_PORT,
            companion_token: String::new(),
            allow_remote_clipboard: true,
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
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("AppData").join("Roaming")))
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("dynamic-perch").join("config.toml")
}

pub fn data_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("AppData").join("Local")))
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("dynamic-perch");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn load_json<T: DeserializeOwned + Default>(name: &str) -> T {
    let path = data_dir().join(name);
    let Ok(bytes) = std::fs::read(&path) else {
        return T::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save_json<T: Serialize>(name: &str, value: &T) {
    let dir = data_dir();
    let path = dir.join(name);
    let tmp = dir.join(format!("{name}.tmp"));
    if let Ok(bytes) = serde_json::to_vec_pretty(value)
        && std::fs::write(&tmp, bytes).is_ok()
    {
        let _ = std::fs::rename(&tmp, &path);
    }
}

pub fn load_text(name: &str) -> String {
    let path = data_dir().join(name);
    std::fs::read_to_string(path).unwrap_or_default()
}

pub fn save_text(name: &str, text: &str) {
    let dir = data_dir();
    let path = dir.join(name);
    let tmp = dir.join(format!("{name}.tmp"));
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

pub fn save_config(cfg: &Config) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }
    if let Ok(text) = toml::to_string_pretty(cfg) {
        let tmp = path.with_extension("toml.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
            }
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

pub fn load_config() -> (Config, Option<String>) {
    let path = config_path();
    if !path.exists() {
        let mut cfg = Config::default();
        cfg.phone_bridge.companion_token = crate::crypto::generate_hex_token(16);
        save_config(&cfg);
        return (cfg, None);
    }
    match std::fs::read_to_string(&path) {
        Ok(text) => match toml::from_str::<Config>(&text) {
            Ok(mut cfg) => {
                if cfg.phone_bridge.companion_token.trim().is_empty() {
                    cfg.phone_bridge.companion_token = crate::crypto::generate_hex_token(16);
                    save_config(&cfg);
                }
                (cfg, None)
            }
            Err(e) => {
                let mut cfg = Config::default();
                cfg.phone_bridge.companion_token = crate::crypto::generate_hex_token(16);
                (cfg, Some(format!("config.toml parse error: {e}")))
            }
        },
        Err(e) => {
            let mut cfg = Config::default();
            cfg.phone_bridge.companion_token = crate::crypto::generate_hex_token(16);
            (cfg, Some(format!("failed to read config.toml: {e}")))
        }
    }
}

/// Validates that a URL uses `http://` or `https://` and contains no control characters.
pub fn is_safe_http_url(url: &str) -> bool {
    let trimmed = url.trim();
    (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
        && !trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Strips NUL and newline characters before passing untrusted values via environment variables.
pub fn sanitize_env_value(s: &str) -> String {
    s.chars().filter(|&c| c != '\0' && c != '\r' && c != '\n').collect()
}

/// Parses a freedesktop `.desktop` `Exec=` line into `(program, args)` without invoking a shell.
/// Substitutes `%f`/`%u`/`%F`/`%U` with `file_arg` when supplied (or appends it if no placeholder is present).
pub fn parse_desktop_exec(exec: &str, file_arg: Option<&std::path::Path>) -> Option<(String, Vec<String>)> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut in_quotes = false;
    let mut chars = exec.chars().peekable();

    while let Some(c) = chars.next() {
        if in_quotes {
            match c {
                '"' => in_quotes = false,
                '\\' => {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                }
                _ => cur.push(c),
            }
        } else {
            match c {
                '"' => {
                    in_quotes = true;
                    in_token = true;
                }
                '\\' => {
                    in_token = true;
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                }
                c if c.is_whitespace() => {
                    if in_token {
                        tokens.push(std::mem::take(&mut cur));
                        in_token = false;
                    }
                }
                _ => {
                    in_token = true;
                    cur.push(c);
                }
            }
        }
    }
    if in_token {
        tokens.push(cur);
    }

    let mut iter = tokens.into_iter();
    let prog = iter.next().filter(|s| !s.is_empty())?;
    let mut args = Vec::new();
    let mut placed_file = false;

    for tok in iter {
        match tok.as_str() {
            "%f" | "%F" | "%u" | "%U" => {
                if let Some(p) = file_arg {
                    args.push(p.to_string_lossy().into_owned());
                    placed_file = true;
                }
            }
            "%i" | "%c" | "%k" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
            _ => {
                let cleaned = tok
                    .replace("%f", "")
                    .replace("%F", "")
                    .replace("%u", "")
                    .replace("%U", "")
                    .replace("%i", "")
                    .replace("%c", "")
                    .replace("%k", "");
                if !cleaned.is_empty() {
                    args.push(cleaned);
                }
            }
        }
    }

    if let Some(p) = file_arg
        && !placed_file
    {
        args.push(p.to_string_lossy().into_owned());
    }

    Some((prog, args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_theme_is_liquid_glass_and_cyberpunk_preset_loads() {
        let def = Theme::default();
        assert_eq!(def.preset, ThemePreset::LiquidGlass);
        assert!(def.bg.3 < 0xD0);

        let cp = Theme::from_preset(ThemePreset::Cyberpunk);
        assert_eq!(cp.preset, ThemePreset::Cyberpunk);
        assert_eq!(cp.accent, Rgba(0xFC, 0xEE, 0x09, 0xFF));
        assert_eq!(cp.ok, Rgba(0x00, 0xF0, 0xFF, 0xFF));
        assert_eq!(cp.warn, Rgba(0xFF, 0x2A, 0x6D, 0xFF));
    }

    #[test]
    fn rgba_roundtrip() {
        let c = Rgba::parse("#E11D48").unwrap();
        assert_eq!(c, Rgba(0xE1, 0x1D, 0x48, 0xFF));
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(json, "\"#E11D48\"");
        let c2 = Rgba::parse("#1317229E").unwrap();
        assert_eq!(serde_json::to_string(&c2).unwrap(), "\"#1317229E\"");
    }

    #[test]
    fn parses_desktop_exec_safely_without_shell() {
        let (prog, args) = parse_desktop_exec("\"/usr/bin/my app\" --flag %u", Some(std::path::Path::new("/tmp/$(id).txt"))).unwrap();
        assert_eq!(prog, "/usr/bin/my app");
        assert_eq!(args, vec!["--flag", "/tmp/$(id).txt"]);

        let (prog2, args2) = parse_desktop_exec("firefox --new-window %F", None).unwrap();
        assert_eq!(prog2, "firefox");
        assert_eq!(args2, vec!["--new-window"]);
        assert!(is_safe_http_url("https://example.com/path"));
        assert!(!is_safe_http_url("file:///etc/passwd"));
        assert!(!is_safe_http_url("javascript:alert(1)"));
    }
}
