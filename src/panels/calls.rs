//! Recent Calls & Quick Dial panel (`calls.json`) with KDE Connect & ADB dial support.

use std::process::Command;

use chrono::{Local, TimeZone};
use gtk4::gdk;
use serde::{Deserialize, Serialize};

use crate::call::{CallSignal, EndReason, HfpCallState};
use crate::events::{AppEvent, EventSender};
use crate::kept;
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CallDirection {
    Incoming,
    Outgoing,
    Missed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentCall {
    pub name: String,
    pub number: String,
    pub direction: CallDirection,
    pub timestamp: i64,
    pub device_id: String,
}

pub struct CallsPanel {
    calls: Vec<RecentCall>,
    dial_input: String,
    status: String,
}

impl CallsPanel {
    pub fn new() -> Self {
        Self {
            calls: kept::load_json("calls.json"),
            dial_input: String::new(),
            status: String::new(),
        }
    }

    fn save(&self) {
        #[cfg(not(test))]
        kept::save_json("calls.json", &self.calls);
    }

    fn record_signal_call(&mut self, device_id: &str, contact_name: &str, number: &str, direction: CallDirection) {
        let caller = if !contact_name.is_empty() {
            contact_name.to_string()
        } else if !number.is_empty() {
            number.to_string()
        } else if direction == CallDirection::Outgoing {
            "Outgoing call".into()
        } else {
            "Incoming call".into()
        };
        let num = if !number.is_empty() {
            number.to_string()
        } else {
            caller.clone()
        };
        self.record_call(RecentCall {
            name: caller,
            number: num,
            direction,
            timestamp: Local::now().timestamp(),
            device_id: device_id.to_string(),
        });
    }

    pub fn record_call(&mut self, mut entry: RecentCall) {
        if entry.number.trim().is_empty() && entry.name.trim().is_empty() {
            return;
        }
        // Avoid duplicate consecutive entries within 60 seconds for the same caller/number
        let dominated = self.calls.first().is_some_and(|c| {
            c.number == entry.number
                && c.name == entry.name
                && (entry.timestamp - c.timestamp).abs() < 60
        });
        if dominated {
            if let Some(first) = self.calls.first_mut() {
                if first.direction == CallDirection::Missed && entry.direction == CallDirection::Incoming {
                    first.direction = CallDirection::Incoming;
                    self.save();
                }
            }
            return;
        }
        if entry.name.is_empty() {
            entry.name = entry.number.clone();
        }
        self.calls.insert(0, entry);
        self.calls.truncate(30);
        self.save();
    }

    fn dial(&mut self, number: &str, name: &str, device_id: &str, tx: &EventSender) {
        let cleaned = clean_dial_number(number);
        if cleaned.is_empty() {
            self.status = "Enter a phone number to dial".into();
            return;
        }
        let dev = if device_id.is_empty() {
            first_reachable_kde_device().unwrap_or_default()
        } else {
            device_id.to_string()
        };

        self.record_call(RecentCall {
            name: if name.is_empty() { cleaned.clone() } else { name.to_string() },
            number: cleaned.clone(),
            direction: CallDirection::Outgoing,
            timestamp: Local::now().timestamp(),
            device_id: dev.clone(),
        });

        let num_c = cleaned.clone();
        let dev_c = dev.clone();
        let tx_c = tx.clone();
        std::thread::spawn(move || {
            let msg = dispatch_dial(&num_c, &dev_c);
            tx_c.send(AppEvent::StatusToast(msg));
        });

        self.status = format!("Dialing {cleaned}...");
    }

    fn sync_phone_log(&mut self, tx: &EventSender) {
        self.status = "Syncing recent calls from phone...".into();
        let hub = crate::phone_bridge::global_companion_hub();
        let _ = hub.send_to("", &dynamic_perch_core::bridge_proto::BridgeEnvelope::RequestRecentCalls);
        let tx = tx.clone();
        std::thread::spawn(move || {
            let list = query_adb_call_log();
            if !list.is_empty() {
                tx.send(AppEvent::RecentCallsSynced(list));
            }
        });
    }
}

pub fn clean_dial_number(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '+' | '*' | '#'))
        .collect()
}

fn first_reachable_kde_device() -> Option<String> {
    let out = Command::new("kdeconnect-cli").args(["-a", "--id-only"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.trim().to_string())
        .find(|l| !l.is_empty())
}

fn dispatch_dial(number: &str, device_id: &str) -> String {
    // 0. Prefer Dynamic Perch Android Companion Bridge when connected
    let hub = crate::phone_bridge::global_companion_hub();
    if hub.has_device(device_id) {
        if hub
            .send_to(
                device_id,
                &dynamic_perch_core::bridge_proto::BridgeEnvelope::CallCommand {
                    command_id: format!("dial-{}", Local::now().timestamp()),
                    action: "dial".into(),
                    number: number.to_string(),
                },
            )
            .is_ok()
        {
            return format!("Dialing {number} via Companion App");
        }
    }
    let tel_uri = format!("tel:{number}");
    // 1. Prefer ADB direct CALL intent when USB/Wi-Fi ADB is connected
    if let Ok(out) = Command::new("adb")
        .args(["shell", "am", "start", "-a", "android.intent.action.CALL", "-d", &tel_uri])
        .output()
    {
        if out.status.success() {
            return format!("Calling {number} via phone");
        }
    }
    // 2. Fall back to KDE Connect tel: share (opens dialer on paired phone)
    if !device_id.is_empty() {
        if let Ok(out) = Command::new("kdeconnect-cli")
            .args(["-d", device_id, "--share", &tel_uri])
            .output()
        {
            if out.status.success() {
                return format!("Sent {number} to phone dialer");
            }
        }
    }
    "No reachable phone (pair KDE Connect or ADB)".into()
}

fn query_adb_call_log() -> Vec<RecentCall> {
    let Ok(out) = Command::new("adb")
        .args([
            "shell",
            "content",
            "query",
            "--uri",
            "content://call_log/calls",
            "--projection",
            "name:number:type:date",
        ])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_adb_call_log(&String::from_utf8_lossy(&out.stdout))
}

pub fn parse_adb_call_log(raw: &str) -> Vec<RecentCall> {
    let mut out = Vec::new();
    for line in raw.lines() {
        if !line.contains("number=") {
            continue;
        }
        let name = extract_col(line, "name").unwrap_or_default();
        let number = extract_col(line, "number").unwrap_or_default();
        if number.is_empty() || number == "NULL" {
            continue;
        }
        let ctype = extract_col(line, "type").unwrap_or_else(|| "1".into());
        let direction = match ctype.as_str() {
            "2" => CallDirection::Outgoing,
            "3" => CallDirection::Missed,
            _ => CallDirection::Incoming,
        };
        let date_ms: i64 = extract_col(line, "date").and_then(|s| s.parse().ok()).unwrap_or(0);
        let timestamp = if date_ms > 1_000_000_000_000 {
            date_ms / 1000
        } else {
            Local::now().timestamp()
        };
        let display_name = if name.is_empty() || name == "NULL" {
            number.clone()
        } else {
            name
        };
        out.push(RecentCall {
            name: display_name,
            number,
            direction,
            timestamp,
            device_id: String::new(),
        });
        if out.len() >= 20 {
            break;
        }
    }
    out
}

fn extract_col(line: &str, key: &str) -> Option<String> {
    let pat = format!("{key}=");
    let start = line.find(&pat)? + pat.len();
    let rest = &line[start..];
    let end = rest.find(", ").unwrap_or(rest.len());
    Some(rest[..end].trim().to_string())
}

impl Panel for CallsPanel {
    fn id(&self) -> PanelId {
        PanelId::Calls
    }

    fn on_open(&mut self, ctx: &mut Ctx) {
        if self.calls.is_empty() {
            self.sync_phone_log(ctx.tx);
        }
    }

    fn holds_open(&self) -> bool {
        !self.dial_input.is_empty()
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let hov = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));

        // Top quick-dial input + Dial + Sync + Clear
        let input_r = RectF::new(area.x, area.y, area.w - 196.0, 28.0);
        p.fill_round(input_r, 8.0, p.theme.surface);
        p.stroke_round(input_r, 8.0, p.theme.border, 1.0);
        let hint = if self.dial_input.is_empty() {
            "Enter number to quick dial via KDE Connect..."
        } else {
            &self.dial_input
        };
        p.text(
            RectF::new(input_r.x + 10.0, input_r.y, input_r.w - 20.0, input_r.h),
            hint,
            TextStyle {
                size: 12.0,
                mono: !self.dial_input.is_empty(),
                color: if self.dial_input.is_empty() { p.theme.muted } else { p.theme.text },
                ..Default::default()
            },
        );

        let dial_btn = RectF::new(area.x + area.w - 188.0, area.y, 60.0, 28.0);
        let sync_btn = RectF::new(area.x + area.w - 122.0, area.y, 60.0, 28.0);
        let clr_btn = RectF::new(area.x + area.w - 56.0, area.y, 56.0, 28.0);
        p.button(dial_btn, "Dial", !self.dial_input.is_empty(), hov(dial_btn));
        p.button(sync_btn, "Sync", false, hov(sync_btn));
        p.button(clr_btn, "Clear", false, hov(clr_btn));
        hits.push(HitRegion { rect: dial_btn, action: Action::CallsDialInput, drag: false });
        hits.push(HitRegion { rect: sync_btn, action: Action::CallsSync, drag: false });
        hits.push(HitRegion { rect: clr_btn, action: Action::CallsClear, drag: false });

        if self.calls.is_empty() {
            p.text(
                area,
                "No recent calls yet — incoming calls or Sync will appear here",
                TextStyle { size: 12.5, color: p.theme.muted, align: Align::Center, ..Default::default() },
            );
            return;
        }

        let mut y = area.y + 36.0;
        for (i, call) in self.calls.iter().take(4).enumerate() {
            let row = RectF::new(area.x, y, area.w, 32.0);
            p.fill_round(row, 8.0, if hov(row) { p.theme.surface_hover } else { p.theme.surface });

            let (dir_icon, dir_col) = match call.direction {
                CallDirection::Incoming => ("↙", p.theme.ok),
                CallDirection::Outgoing => ("↗", p.theme.accent),
                CallDirection::Missed => ("✕", p.theme.warn),
            };
            p.text(
                RectF::new(row.x + 8.0, row.y, 20.0, row.h),
                dir_icon,
                TextStyle { size: 13.0, bold: true, color: dir_col, align: Align::Center, ..Default::default() },
            );
            p.text(
                RectF::new(row.x + 32.0, row.y + 2.0, 190.0, 16.0),
                &call.name,
                TextStyle { size: 12.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            p.text(
                RectF::new(row.x + 32.0, row.y + 17.0, 190.0, 14.0),
                &call.number,
                TextStyle { size: 10.5, mono: true, color: p.theme.muted, ..Default::default() },
            );

            let ts = Local
                .timestamp_opt(call.timestamp, 0)
                .single()
                .map(|d| d.format("%b %d · %-I:%M %p").to_string())
                .unwrap_or_default();
            p.text(
                RectF::new(row.x + 226.0, row.y, row.w - 322.0, row.h),
                &ts,
                TextStyle { size: 10.5, color: p.theme.muted, align: Align::Right, ..Default::default() },
            );

            let call_btn = RectF::new(row.x + row.w - 88.0, row.y + 4.0, 56.0, 24.0);
            p.button(call_btn, "Call", true, hov(call_btn));
            hits.push(HitRegion { rect: call_btn, action: Action::CallsDial(i), drag: false });

            let rm_btn = RectF::new(row.x + row.w - 26.0, row.y + 4.0, 22.0, 24.0);
            p.text(rm_btn, "✕", TextStyle { size: 11.0, color: p.theme.muted, align: Align::Center, ..Default::default() },);
            hits.push(HitRegion { rect: rm_btn, action: Action::CallsRemove(i), drag: false });

            y += 36.0;
        }

        if !self.status.is_empty() {
            p.text(
                RectF::new(area.x, area.y + area.h - 18.0, area.w, 18.0),
                &self.status,
                TextStyle { size: 11.0, color: p.theme.accent, align: Align::Center, ..Default::default() },
            );
        }
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        match a {
            Action::CallsDial(i) => {
                if let Some(c) = self.calls.get(*i).cloned() {
                    let target = if c.number.is_empty() { &c.name } else { &c.number };
                    self.dial(target, &c.name, &c.device_id, ctx.tx);
                }
                true
            }
            Action::CallsDialInput => {
                let num = self.dial_input.trim().to_string();
                self.dial(&num, "", "", ctx.tx);
                if !num.is_empty() {
                    self.dial_input.clear();
                }
                true
            }
            Action::CallsSync => {
                self.sync_phone_log(ctx.tx);
                true
            }
            Action::CallsRemove(i) => {
                if *i < self.calls.len() {
                    self.calls.remove(*i);
                    self.save();
                }
                true
            }
            Action::CallsClear => {
                self.calls.clear();
                self.save();
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, e: &AppEvent, _ctx: &mut Ctx) -> bool {
        match e {
            AppEvent::CallSignal(sig) => match sig {
                CallSignal::Incoming {
                    device_id,
                    contact_name,
                    number,
                    ..
                } => {
                    self.record_signal_call(device_id, contact_name, number, CallDirection::Incoming);
                    true
                }
                CallSignal::HfpCallState {
                    device_id,
                    state,
                    caller_name,
                    number,
                    ..
                } => match state {
                    HfpCallState::Incoming | HfpCallState::Waiting => {
                        self.record_signal_call(device_id, caller_name, number, CallDirection::Incoming);
                        true
                    }
                    HfpCallState::Dialing => {
                        self.record_signal_call(device_id, caller_name, number, CallDirection::Outgoing);
                        true
                    }
                    _ => false,
                },
                CallSignal::Ended { reason: EndReason::Missed, .. } => {
                    if let Some(first) = self.calls.first_mut() {
                        if first.direction == CallDirection::Incoming {
                            first.direction = CallDirection::Missed;
                            self.save();
                            return true;
                        }
                    }
                    false
                }
                _ => false,
            },
            AppEvent::RecentCallsSynced(list) => {
                if list.is_empty() {
                    self.status = "No ADB call log available (calls still logged live)".into();
                } else {
                    for c in list.iter().rev() {
                        self.record_call(c.clone());
                    }
                    self.status = format!("Synced {} recent call(s)", list.len());
                }
                true
            }
            _ => false,
        }
    }

    fn on_key(&mut self, key: gdk::Key, ch: Option<char>, _mods: gdk::ModifierType, ctx: &mut Ctx) -> bool {
        if key == gdk::Key::BackSpace {
            self.dial_input.pop();
            return true;
        }
        if key == gdk::Key::Escape {
            self.dial_input.clear();
            return true;
        }
        if key == gdk::Key::Return || key == gdk::Key::KP_Enter {
            let num = self.dial_input.trim().to_string();
            if !num.is_empty() {
                self.dial(&num, "", "", ctx.tx);
                self.dial_input.clear();
                return true;
            }
            return false;
        }
        if let Some(c) = ch {
            if c.is_ascii_digit() || matches!(c, '+' | '*' | '#' | ' ' | '-') {
                self.dial_input.push(c);
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_dial_number_and_parses_adb_call_log() {
        assert_eq!(clean_dial_number("+91 98765-43210"), "+919876543210");
        let raw = "Row: 0 name=Alice, number=+15551234567, type=3, date=1734200000000\n\
                   Row: 1 name=NULL, number=12345, type=2, date=1734200001000";
        let parsed = parse_adb_call_log(raw);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "Alice");
        assert_eq!(parsed[0].direction, CallDirection::Missed);
        assert_eq!(parsed[1].name, "12345");
        assert_eq!(parsed[1].direction, CallDirection::Outgoing);
    }

    #[test]
    fn records_bluetooth_hfp_incoming_and_dialing_calls() {
        let mut panel = CallsPanel {
            calls: Vec::new(),
            dial_input: String::new(),
            status: String::new(),
        };
        let (tx, _rx) = crate::events::EventSender::new();
        let cfg = crate::config::Config::default();
        let call_state = crate::call::CallState::Idle;
        let mut ctx = crate::panels::Ctx {
            cfg: &cfg,
            tx: &tx,
            hover: None,
            call: &call_state,
        };

        panel.on_event(
            &AppEvent::CallSignal(CallSignal::HfpCallState {
                bus: crate::call::HfpBusKind::PipeWireSession,
                call_path: "/org/pipewire/Telephony/ag1/call1".into(),
                device_id: "7C:F0:E5:F7:49:28".into(),
                device_name: "OnePlus Nord CE5".into(),
                state: crate::call::HfpCallState::Incoming,
                caller_name: "Alice".into(),
                number: "+15550101".into(),
            }),
            &mut ctx,
        );
        assert_eq!(panel.calls.len(), 1);
        assert_eq!(panel.calls[0].name, "Alice");
        assert_eq!(panel.calls[0].number, "+15550101");
        assert_eq!(panel.calls[0].direction, CallDirection::Incoming);

        panel.on_event(
            &AppEvent::CallSignal(CallSignal::HfpCallState {
                bus: crate::call::HfpBusKind::PipeWireSession,
                call_path: "/org/pipewire/Telephony/ag1/call2".into(),
                device_id: "7C:F0:E5:F7:49:28".into(),
                device_name: "OnePlus Nord CE5".into(),
                state: crate::call::HfpCallState::Dialing,
                caller_name: "".into(),
                number: "+15550999".into(),
            }),
            &mut ctx,
        );
        assert_eq!(panel.calls.len(), 2);
        assert_eq!(panel.calls[0].direction, CallDirection::Outgoing);
        assert_eq!(panel.calls[0].number, "+15550999");
    }
}
