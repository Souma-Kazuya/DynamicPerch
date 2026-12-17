//! Cross-thread events for Windows Dynamic Perch.

use std::sync::mpsc::{Receiver, Sender, channel};
use serde::{Deserialize, Serialize};

use dynamic_perch_core::bridge_proto::{BridgeCallDirection, ConnectedCompanion};
use dynamic_perch_core::config::Config;
use dynamic_perch_core::updater::ReleaseInfo;

use crate::agent_ipc::PendingAgentRequest;
use crate::call::{CallControlAction, CallSignal};

#[derive(Debug, Clone, Default)]
pub struct MediaState {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

#[derive(Debug, Clone)]
pub struct WeatherReport {
    pub place: String,
    pub temp_c: f32,
    pub desc: String,
}

#[derive(Debug, Clone)]
pub struct DriveInfo {
    pub mount: String,
    pub used_gb: f64,
    pub total_gb: f64,
}

#[derive(Debug, Clone)]
pub struct ProcEntry {
    pub pid: u32,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReminderItem {
    pub title: String,
    pub date_ymd: String,
    pub time_hm: String,
    pub due_epoch: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentCall {
    pub name: String,
    pub number: String,
    pub direction: BridgeCallDirection,
    pub timestamp: i64,
    pub device_id: String,
}

#[derive(Debug, Clone)]
pub struct SearchApp {
    pub name: String,
    pub path: String,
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
pub enum PopupKind {
    Level { icon: String, label: String, frac: f32 },
    Notice { icon: String, title: String, body: String },
}

#[derive(Debug)]
pub enum WinAppEvent {
    Media(Option<MediaState>),
    Weather(Result<WeatherReport, String>),
    Drives(Vec<DriveInfo>),
    Processes(Vec<ProcEntry>),
    SearchApps(Vec<SearchApp>),
    ClipboardText(String),
    NotificationNew(NotifEntry),
    RecentCallsSynced(Vec<RecentCall>),
    Companions(Vec<ConnectedCompanion>),
    CallSignal(CallSignal),
    CallActionResult {
        seq: u64,
        action: CallControlAction,
        result: Result<(), String>,
    },
    Popup(PopupKind),
    AgentRequest(PendingAgentRequest),
    UpdateAvailable(ReleaseInfo),
    UpdateInstalled { version: String, relaunch_path: std::path::PathBuf },
    ConfigUpdated(Box<Config>),
    OpenSearch,
    TriggerScreenshot,
    TogglePause,
    StatusToast(String),
    Redraw,
}

#[derive(Clone)]
pub struct EventSender {
    tx: Sender<WinAppEvent>,
}

impl EventSender {
    pub fn new() -> (Self, Receiver<WinAppEvent>) {
        let (tx, rx) = channel();
        (Self { tx }, rx)
    }

    pub fn send(&self, ev: WinAppEvent) {
        let _ = self.tx.send(ev);
    }
}
