//! Cross-thread events delivered to the GTK4 main loop.

use std::sync::mpsc::{Receiver, Sender, channel};

#[derive(Debug, Clone)]
pub struct MediaState {
    pub player: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position_sec: f64,
    pub length_sec: f64,
    pub art_url: String,
}

#[derive(Debug, Clone)]
pub struct LyricLine {
    pub sec: f64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: i32,
    pub name: String,
    pub cpu_pct: f32,
    pub mem_mb: f32,
}

#[derive(Debug, Clone)]
pub struct SystemStats {
    pub cpu_pct: f32,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
    pub procs: Vec<ProcessInfo>,
}

#[derive(Debug, Clone)]
pub struct WeatherReport {
    pub place: String,
    pub temp_c: f32,
    pub desc: String,
}

#[derive(Debug, Clone)]
pub struct ControlsState {
    pub volume: f32,
    pub muted: bool,
    pub mic_muted: bool,
    pub brightness: Option<u8>,
    pub wifi_on: Option<bool>,
    pub wifi_ssid: String,
    pub wifi_networks: Vec<String>,
    pub bt_on: Option<bool>,
    pub bt_devices: Vec<(String, String, bool)>, // (mac, name, connected)
    pub night_light: bool,
    pub dnd: bool,
}

#[derive(Debug, Clone)]
pub struct KdeDevice {
    pub id: String,
    pub name: String,
    pub battery: Option<i32>,
    pub charging: bool,
    pub notifications: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct NotifEntry {
    pub id: u64,
    pub app: String,
    pub summary: String,
    pub body: String,
    pub time: String,
}

#[derive(Debug, Clone)]
pub struct WallEntry {
    pub title: String,
    pub full_url: String,
    pub thumb_bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct CalEvent {
    pub date_ymd: String,
    pub time_hm: String,
    pub summary: String,
    pub start_epoch: i64,
    pub feed_idx: usize,
}

#[derive(Debug, Clone)]
pub enum PopupKind {
    Level { icon: String, label: String, frac: f32 },
    Notice { icon: String, title: String, body: String },
}

#[derive(Debug)]
pub enum AppEvent {
    Media(Option<MediaState>),
    MediaArt { url: String, bytes: Vec<u8> },
    Lyrics { key: (String, String), lines: Vec<LyricLine> },
    KdeConnect(Vec<KdeDevice>),
    KdeScreenShot(Vec<u8>),
    Stats(SystemStats),
    Weather(Result<WeatherReport, String>),
    SetWeatherPlace(String),
    Controls(ControlsState),
    ClipboardText(String),
    NotificationNew(NotifEntry),
    WallpapersLoaded { section: String, items: Vec<WallEntry> },
    WallpaperApplied(String),
    CalendarEvents(Vec<CalEvent>),
    ToolResult(String),
    Popup(PopupKind),
    AgentRequest(crate::agent_ipc::PendingAgentRequest),
    UpdateAvailable(crate::updater::ReleaseInfo),
    UpdateInstalled { version: String, relaunch_path: std::path::PathBuf },
    ConfigUpdated(Box<crate::config::Config>),
    OpenSettings,
    OpenSearch,
    TogglePause,
    StatusToast(String),
    #[allow(dead_code)]
    CallSignal(crate::call::CallSignal),
    #[allow(dead_code)]
    CallActionResult {
        seq: u64,
        action: crate::call::CallControlAction,
        device_id: String,
        result: Result<(), crate::phone_bridge::BridgeError>,
    },
}

#[derive(Clone)]
pub struct EventSender {
    tx: Sender<AppEvent>,
}

impl EventSender {
    pub fn new() -> (Self, Receiver<AppEvent>) {
        let (tx, rx) = channel();
        (Self { tx }, rx)
    }

    pub fn send(&self, ev: AppEvent) {
        let _ = self.tx.send(ev);
    }
}
