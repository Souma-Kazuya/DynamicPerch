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
    pub brightness: Option<u8>,
    pub wifi_on: Option<bool>,
    pub bt_on: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct KdeDevice {
    pub id: String,
    pub name: String,
    pub battery: Option<i32>,
    pub charging: bool,
    pub notifications: Vec<String>,
}

#[derive(Debug)]
pub enum AppEvent {
    Media(Option<MediaState>),
    MediaArt { url: String, bytes: Vec<u8> },
    KdeConnect(Vec<KdeDevice>),
    KdeScreenShot(Vec<u8>),
    Stats(SystemStats),
    Weather(Result<WeatherReport, String>),
    SetWeatherPlace(String),
    Controls(ControlsState),
    ClipboardText(String),
    StatusToast(String),
    Redraw,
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
