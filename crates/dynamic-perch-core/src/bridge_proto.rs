//! Cross-platform Dynamic Perch Companion Bridge protocol (Android <-> Linux / Windows over LAN TCP).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use serde::{Deserialize, Serialize};

pub const COMPANION_PORT: u16 = 47470;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BridgeCallDirection {
    Incoming,
    Outgoing,
    Missed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeRecentCall {
    pub name: String,
    pub number: String,
    pub direction: BridgeCallDirection,
    pub timestamp: i64,
    #[serde(default)]
    pub device_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BridgeEnvelope {
    Hello {
        device_id: String,
        device_name: String,
        platform: String,
        #[serde(default)]
        version: String,
        #[serde(default)]
        battery: Option<i32>,
        #[serde(default)]
        charging: bool,
    },
    CallState {
        device_id: String,
        device_name: String,
        /// "ringing" | "offhook" | "idle" | "missed"
        state: String,
        #[serde(default)]
        caller_name: String,
        #[serde(default)]
        number: String,
        #[serde(default)]
        notif_id: Option<String>,
    },
    CallCommand {
        command_id: String,
        /// "pick_up" | "hang_up" | "dial"
        action: String,
        #[serde(default)]
        number: String,
    },
    CallCommandResult {
        command_id: String,
        ok: bool,
        #[serde(default)]
        error: String,
    },
    RecentCallsSync {
        device_id: String,
        calls: Vec<BridgeRecentCall>,
    },
    RequestRecentCalls,
    NotificationPosted {
        device_id: String,
        id: String,
        app: String,
        title: String,
        body: String,
        #[serde(default)]
        timestamp: i64,
    },
    NotificationClearAll {
        device_id: String,
    },
    MediaSync {
        device_id: String,
        app: String,
        title: String,
        artist: String,
        playing: bool,
        #[serde(default)]
        position_sec: f64,
        #[serde(default)]
        length_sec: f64,
    },
    MediaCommand {
        /// "play_pause" | "next" | "prev"
        action: String,
    },
    ClipboardSync {
        device_id: String,
        text: String,
    },
    RingPhone {
        device_id: String,
    },
    Ping,
    Pong,
}

#[derive(Clone, Debug)]
pub struct ConnectedCompanion {
    pub device_id: String,
    pub device_name: String,
    pub battery: Option<i32>,
    pub charging: bool,
    pub peer_addr: String,
}

struct PeerEntry {
    info: ConnectedCompanion,
    writer: TcpStream,
}

/// Manages connected Android companion clients over LAN TCP (`COMPANION_PORT`).
#[derive(Clone, Default)]
pub struct CompanionHub {
    peers: Arc<Mutex<HashMap<String, PeerEntry>>>,
}

impl CompanionHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn connected_devices(&self) -> Vec<ConnectedCompanion> {
        let Ok(guard) = self.peers.lock() else {
            return Vec::new();
        };
        guard.values().map(|p| p.info.clone()).collect()
    }

    pub fn has_device(&self, device_id: &str) -> bool {
        let Ok(guard) = self.peers.lock() else {
            return false;
        };
        if device_id.is_empty() {
            return !guard.is_empty();
        }
        guard.contains_key(device_id) || guard.len() == 1
    }

    pub fn send_to(&self, device_id: &str, msg: &BridgeEnvelope) -> Result<(), String> {
        let Ok(payload) = serde_json::to_string(msg) else {
            return Err("serialize failed".into());
        };
        let mut guard = self.peers.lock().map_err(|_| "lock poisoned".to_string())?;
        let target_key = if !device_id.is_empty() && guard.contains_key(device_id) {
            Some(device_id.to_string())
        } else {
            guard.keys().next().cloned()
        };
        let Some(key) = target_key else {
            return Err("no companion phone connected".into());
        };
        let Some(entry) = guard.get_mut(&key) else {
            return Err("device disconnected".into());
        };
        if let Err(e) = writeln!(entry.writer, "{payload}") {
            guard.remove(&key);
            return Err(format!("send failed: {e}"));
        }
        let _ = entry.writer.flush();
        Ok(())
    }

    pub fn broadcast(&self, msg: &BridgeEnvelope) {
        let Ok(payload) = serde_json::to_string(msg) else { return };
        let Ok(mut guard) = self.peers.lock() else { return };
        let mut dead = Vec::new();
        for (id, entry) in guard.iter_mut() {
            if writeln!(entry.writer, "{payload}").is_err() || entry.writer.flush().is_err() {
                dead.push(id.clone());
            }
        }
        for id in dead {
            guard.remove(&id);
        }
    }

    pub fn start_listener<F>(self, port: u16, on_message: F)
    where
        F: Fn(&str, BridgeEnvelope) + Send + Sync + 'static,
    {
        let cb = Arc::new(on_message);
        std::thread::spawn(move || {
            let bind_addr = format!("0.0.0.0:{port}");
            let Ok(listener) = TcpListener::bind(&bind_addr) else {
                eprintln!("dynamic-perch: companion bridge could not bind {bind_addr}");
                return;
            };
            for stream in listener.incoming().flatten() {
                let hub = self.clone();
                let cb = cb.clone();
                std::thread::spawn(move || handle_peer(hub, stream, cb));
            }
        });
    }
}

fn handle_peer<F>(hub: CompanionHub, stream: TcpStream, on_message: Arc<F>)
where
    F: Fn(&str, BridgeEnvelope) + Send + Sync + 'static,
{
    let peer_addr = stream
        .peer_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| "unknown".into());
    let Ok(writer) = stream.try_clone() else { return };
    let mut reader = BufReader::new(stream);
    let mut dev_id = format!("companion-{peer_addr}");

    // Register initial provisional peer until Hello arrives
    if let Ok(mut guard) = hub.peers.lock() {
        guard.insert(
            dev_id.clone(),
            PeerEntry {
                info: ConnectedCompanion {
                    device_id: dev_id.clone(),
                    device_name: "Android Phone".into(),
                    battery: None,
                    charging: false,
                    peer_addr: peer_addr.clone(),
                },
                writer,
            },
        );
    }

    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            if let Ok(env) = serde_json::from_str::<BridgeEnvelope>(trimmed) {
                match &env {
                    BridgeEnvelope::Ping => {
                        let _ = hub.send_to(&dev_id, &BridgeEnvelope::Pong);
                    }
                    BridgeEnvelope::Hello {
                        device_id,
                        device_name,
                        battery,
                        charging,
                        ..
                    } => {
                        if let Ok(mut guard) = hub.peers.lock() {
                            if let Some(mut entry) = guard.remove(&dev_id) {
                                if !device_id.is_empty() {
                                    dev_id = device_id.clone();
                                }
                                entry.info.device_id = dev_id.clone();
                                entry.info.device_name = device_name.clone();
                                entry.info.battery = *battery;
                                entry.info.charging = *charging;
                                guard.insert(dev_id.clone(), entry);
                            }
                        }
                        let _ = hub.send_to(
                            &dev_id,
                            &BridgeEnvelope::Hello {
                                device_id: "desktop".into(),
                                device_name: "Dynamic Perch PC".into(),
                                platform: std::env::consts::OS.into(),
                                version: env!("CARGO_PKG_VERSION").into(),
                                battery: None,
                                charging: false,
                            },
                        );
                        let _ = hub.send_to(&dev_id, &BridgeEnvelope::RequestRecentCalls);
                    }
                    _ => {}
                }
                on_message(&dev_id, env);
            }
        }
        line.clear();
    }

    if let Ok(mut guard) = hub.peers.lock() {
        guard.remove(&dev_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_roundtrip_call_state_and_command() {
        let incoming = BridgeEnvelope::CallState {
            device_id: "pixel-9".into(),
            device_name: "Pixel 9".into(),
            state: "ringing".into(),
            caller_name: "Alice".into(),
            number: "+15550199".into(),
            notif_id: Some("n-1".into()),
        };
        let json = serde_json::to_string(&incoming).unwrap();
        assert!(json.contains("\"type\":\"call_state\""));
        let parsed: BridgeEnvelope = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, incoming);

        let cmd = BridgeEnvelope::CallCommand {
            command_id: "cmd-7".into(),
            action: "pick_up".into(),
            number: String::new(),
        };
        let cmd_json = serde_json::to_string(&cmd).unwrap();
        assert_eq!(serde_json::from_str::<BridgeEnvelope>(&cmd_json).unwrap(), cmd);
    }
}
