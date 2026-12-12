//! Configuration: types, defaults, and XDG TOML loading (`~/.config/pixelperch/config.toml`).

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
}

impl Default for IslandCfg {
    fn default() -> Self {
        Self {
            shape: Shape::Hanging,
            collapsed_w: 230.0,
            collapsed_h: 32.0,
            expanded_w: 620.0,
            expanded_h: 280.0,
            radius_collapsed: 16.0,
            radius_expanded: 24.0,
            top_offset: 8.0,
            collapse_delay_ms: 420,
            hover_delay_ms: 140,
            idle: Idle::Clock,
            slim_w: 140.0,
            slim_h: 4.0,
            solid: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Theme {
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

impl Default for Theme {
    fn default() -> Self {
        Self {
            bg: Rgba(0x16, 0x0B, 0x0F, 0xEC),
            surface: Rgba(0x2A, 0x14, 0x1B, 0xCC),
            surface_hover: Rgba(0x3B, 0x1C, 0x26, 0xE6),
            border: Rgba(0xFF, 0x6B, 0x8A, 0x2E),
            text: Rgba(0xFA, 0xF5, 0xF7, 0xFF),
            muted: Rgba(0xB8, 0x9C, 0xA5, 0xFF),
            accent: Rgba(0xE1, 0x1D, 0x48, 0xFF),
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

pub fn default_panels() -> Vec<String> {
    vec![
        "music",
        "search",
        "ai",
        "calendar",
        "notes",
        "shelf",
        "widgets",
        "tools",
        "taskmgr",
        "clipboard",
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
pub struct Config {
    pub island: IslandCfg,
    pub theme: Theme,
    pub panels: Vec<String>,
    pub ai: Vec<AiLink>,
    pub weather_place: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            island: IslandCfg::default(),
            theme: Theme::default(),
            panels: default_panels(),
            ai: default_ai_links(),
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
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = toml::to_string_pretty(&cfg) {
            let _ = std::fs::write(&path, text);
        }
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
