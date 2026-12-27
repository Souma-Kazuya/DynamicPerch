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
        #[serde(default)]
        auth_token: String,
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
    auth_token: Arc<std::sync::RwLock<String>>,
}

const MAX_BRIDGE_LINE_BYTES: usize = 256 * 1024;

impl CompanionHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn new_with_token(token: String) -> Self {
        Self {
            peers: Arc::new(Mutex::new(HashMap::new())),
            auth_token: Arc::new(std::sync::RwLock::new(token)),
        }
    }

    pub fn set_auth_token(&self, token: String) {
        if let Ok(mut guard) = self.auth_token.write() {
            *guard = token;
        }
    }

    fn expected_token(&self) -> String {
        self.auth_token
            .read()
            .map(|t| t.clone())
            .unwrap_or_default()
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

fn read_bounded_line<R: BufRead>(reader: &mut R, out: &mut String, max_bytes: usize) -> std::io::Result<usize> {
    out.clear();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let avail = reader.fill_buf()?;
        if avail.is_empty() {
            break;
        }
        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if buf.len() + take > max_bytes {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "frame too large"));
            }
            buf.extend_from_slice(&avail[..take]);
            reader.consume(take);
            break;
        }
        let take = avail.len().min(chunk.len());
        if buf.len() + take > max_bytes {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "frame too large"));
        }
        chunk[..take].copy_from_slice(&avail[..take]);
        buf.extend_from_slice(&chunk[..take]);
        reader.consume(take);
    }
    let len = buf.len();
    *out = String::from_utf8_lossy(&buf).into_owned();
    Ok(len)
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
    let mut authenticated = hub.expected_token().is_empty();
    let mut pending_writer = Some(writer);

    // Only register in `hub.peers` once authenticated so unauthenticated sockets cannot
    // appear as connected companions or intercept `send_to("")` / `broadcast()`.
    if authenticated
        && let Some(w) = pending_writer.take()
        && let Ok(mut guard) = hub.peers.lock()
    {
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
                writer: w,
            },
        );
    }

    let mut line = String::new();
    while read_bounded_line(&mut reader, &mut line, MAX_BRIDGE_LINE_BYTES).unwrap_or(0) > 0 {
        let trimmed = line.trim();
        if !trimmed.is_empty()
            && let Ok(env) = serde_json::from_str::<BridgeEnvelope>(trimmed)
        {
            match &env {
                BridgeEnvelope::Ping => {
                    if authenticated {
                        let _ = hub.send_to(&dev_id, &BridgeEnvelope::Pong);
                    }
                }
                BridgeEnvelope::Hello {
                    device_id,
                    device_name,
                    battery,
                    charging,
                    auth_token,
                    ..
                } => {
                    let expected = hub.expected_token();
                    if !expected.is_empty()
                        && !crate::crypto::constant_time_eq(auth_token.as_bytes(), expected.as_bytes())
                    {
                        break;
                    }
                    authenticated = true;

                    let mut collision = false;
                    if let Ok(mut guard) = hub.peers.lock() {
                        if !device_id.is_empty() && *device_id != dev_id && guard.contains_key(device_id) {
                            collision = true;
                        } else if let Some(w) = pending_writer.take() {
                            if !device_id.is_empty() {
                                dev_id = device_id.clone();
                            }
                            guard.insert(
                                dev_id.clone(),
                                PeerEntry {
                                    info: ConnectedCompanion {
                                        device_id: dev_id.clone(),
                                        device_name: device_name.clone(),
                                        battery: *battery,
                                        charging: *charging,
                                        peer_addr: peer_addr.clone(),
                                    },
                                    writer: w,
                                },
                            );
                        } else if let Some(mut entry) = guard.remove(&dev_id) {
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
                    if collision {
                        break;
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
                            auth_token: String::new(),
                        },
                    );
                    let _ = hub.send_to(&dev_id, &BridgeEnvelope::RequestRecentCalls);
                    on_message(&dev_id, env);
                }
                _ => {
                    if !authenticated {
                        break;
                    }
                    on_message(&dev_id, env);
                }
            }
        }
        line.clear();
    }

    if authenticated && let Ok(mut guard) = hub.peers.lock() {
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

    #[test]
    fn rejects_unauthenticated_peer_and_device_hijack() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hub = CompanionHub::new_with_token("top-secret-token".into());
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));

        let hub_srv = hub.clone();
        let seen_srv = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten().take(3) {
                let h = hub_srv.clone();
                let s = seen_srv.clone();
                std::thread::spawn(move || {
                    handle_peer(h, stream, Arc::new(move |id: &str, env: BridgeEnvelope| {
                        if let BridgeEnvelope::ClipboardSync { text, .. } = env {
                            s.lock().unwrap().push(format!("{id}:{text}"));
                        }
                    }));
                });
            }
        });

        // 1. Pre-auth ClipboardSync must be dropped and not registered
        let mut s1 = TcpStream::connect(addr).unwrap();
        writeln!(s1, "{{\"type\":\"clipboard_sync\",\"device_id\":\"evil\",\"text\":\"pwn\"}}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(40));
        assert!(hub.connected_devices().is_empty());
        assert!(seen.lock().unwrap().is_empty());

        // 2. Wrong auth_token in Hello must be rejected
        let mut s2 = TcpStream::connect(addr).unwrap();
        writeln!(
            s2,
            "{}",
            serde_json::to_string(&BridgeEnvelope::Hello {
                device_id: "phone-1".into(),
                device_name: "Evil".into(),
                platform: "android".into(),
                version: "0.5".into(),
                battery: None,
                charging: false,
                auth_token: "wrong".into(),
            })
            .unwrap()
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(40));
        assert!(hub.connected_devices().is_empty());

        // 3. Valid auth_token registers peer and accepts ClipboardSync
        let mut s3 = TcpStream::connect(addr).unwrap();
        writeln!(
            s3,
            "{}",
            serde_json::to_string(&BridgeEnvelope::Hello {
                device_id: "phone-1".into(),
                device_name: "Pixel".into(),
                platform: "android".into(),
                version: "0.5".into(),
                battery: Some(90),
                charging: false,
                auth_token: "top-secret-token".into(),
            })
            .unwrap()
        )
        .unwrap();
        writeln!(s3, "{{\"type\":\"clipboard_sync\",\"device_id\":\"phone-1\",\"text\":\"hi\"}}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(hub.connected_devices().len(), 1);
        assert_eq!(seen.lock().unwrap().as_slice(), &["phone-1:hi".to_string()]);
    }
}
