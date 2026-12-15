//! Notifications panel listening to `org.freedesktop.Notifications` via `dbus-monitor`.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::Local;

use crate::agent_ipc::{AgentPromptWire, PendingAgentRequest};
use crate::config::Rgba;
use crate::events::{AppEvent, EventSender, NotifEntry, PopupKind};
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId, StripIndicator};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

static LISTENER_STARTED: AtomicBool = AtomicBool::new(false);

pub struct NotificationsPanel {
    items: Vec<NotifEntry>,
}

impl NotificationsPanel {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub fn start_listener(tx: &EventSender) {
        if LISTENER_STARTED.swap(true, Ordering::SeqCst) {
            return;
        }
        let tx = tx.clone();
        std::thread::spawn(move || {
            let Ok(mut child) = Command::new("dbus-monitor")
                .args(["--session", "interface='org.freedesktop.Notifications',member='Notify'"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            else {
                return;
            };
            let Some(stdout) = child.stdout.take() else { return };
            let reader = BufReader::new(stdout);
            let mut in_notify = false;
            let mut strings: Vec<String> = Vec::new();
            let mut next_id = 1u64;

            for line in reader.lines().flatten() {
                let t = line.trim();
                if t.starts_with("method call") && t.contains("member=Notify") {
                    in_notify = true;
                    strings.clear();
                    continue;
                }
                if !in_notify {
                    continue;
                }
                if let Some(rest) = t.strip_prefix("string \"") {
                    let s = rest.strip_suffix('"').unwrap_or(rest).to_string();
                    strings.push(s);
                    // Notify signature: app_name(0), app_icon(1), summary(2), body(3)
                    if strings.len() >= 4 {
                        in_notify = false;
                        let app = strings[0].clone();
                        let summary = strings[2].clone();
                        let body = strings[3].clone();
                        if !summary.is_empty() || !body.is_empty() {
                            let app_name = if app.is_empty() { "System".into() } else { app };
                            let entry = NotifEntry {
                                id: next_id,
                                app: app_name.clone(),
                                summary: summary.clone(),
                                body: body.clone(),
                                time: Local::now().format("%-I:%M %p").to_string(),
                            };
                            next_id += 1;
                            if is_agent_confirmation_notif(&app_name, &summary, &body) {
                                tx.send(AppEvent::AgentRequest(PendingAgentRequest {
                                    prompt: AgentPromptWire {
                                        agent: app_name.clone(),
                                        title: if summary.is_empty() { "Confirmation needed".into() } else { summary },
                                        detail: body,
                                        options: vec!["Focus App".into(), "Dismiss".into()],
                                    },
                                    reply_tx: None,
                                    focus_hint: Some(app_name),
                                }));
                            } else if !is_kde_call_alert_notice(&app_name, &summary, &body) {
                                tx.send(AppEvent::Popup(PopupKind::Notice {
                                    icon: "🔔".into(),
                                    title: format!("{} — {}", entry.app, entry.summary),
                                    body: entry.body.clone(),
                                }));
                            }
                            tx.send(AppEvent::NotificationNew(entry));
                        }
                    }
                } else if t.starts_with("method ") || t.starts_with("signal ") {
                    in_notify = false;
                }
            }
        });
    }
}

impl Panel for NotificationsPanel {
    fn id(&self) -> PanelId {
        PanelId::Notifications
    }

    fn on_open(&mut self, _ctx: &mut Ctx) {}

    fn strip_indicator(&self) -> Option<StripIndicator> {
        if self.items.is_empty() {
            None
        } else {
            Some(StripIndicator {
                text: format!("🔔 {}", self.items.len()),
                color: Rgba(0xE1, 0x1D, 0x48, 0xFF),
            })
        }
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let hov = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));

        p.text(
            RectF::new(area.x, area.y, area.w - 84.0, 22.0),
            &format!("{} notification(s)", self.items.len()),
            TextStyle { size: 12.0, color: p.theme.muted, ..Default::default() },
        );
        let clr = RectF::new(area.x + area.w - 76.0, area.y, 76.0, 22.0);
        p.button(clr, "Clear all", false, hov(clr));
        hits.push(HitRegion { rect: clr, action: Action::NotifClearAll, drag: false });

        if self.items.is_empty() {
            p.text(
                area,
                "No notifications captured yet",
                TextStyle { size: 13.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
            );
            return;
        }

        let mut y = area.y + 30.0;
        for item in self.items.iter().take(4) {
            let row = RectF::new(area.x, y, area.w, 38.0);
            p.fill_round(row, 8.0, p.theme.surface);
            p.text(
                RectF::new(row.x + 10.0, row.y + 3.0, row.w - 110.0, 16.0),
                &format!("{} · {}", item.app, item.summary),
                TextStyle { size: 12.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            p.text(
                RectF::new(row.x + 10.0, row.y + 19.0, row.w - 42.0, 16.0),
                &item.body,
                TextStyle { size: 11.0, color: p.theme.muted, ..Default::default() },
            );
            p.text(
                RectF::new(row.x + row.w - 94.0, row.y + 3.0, 64.0, 16.0),
                &item.time,
                TextStyle { size: 10.0, mono: true, color: p.theme.muted, align: Align::Right, ..Default::default() },
            );
            let dis = RectF::new(row.x + row.w - 26.0, row.y + 8.0, 20.0, 22.0);
            p.text(dis, "✕", TextStyle { size: 11.0, color: p.theme.muted, align: Align::Center, ..Default::default() });
            hits.push(HitRegion { rect: dis, action: Action::NotifDismiss(item.id), drag: false });
            y += 42.0;
        }
    }

    fn on_action(&mut self, a: &Action, _ctx: &mut Ctx) -> bool {
        match a {
            Action::NotifDismiss(id) => {
                self.items.retain(|n| n.id != *id);
                true
            }
            Action::NotifClearAll => {
                self.items.clear();
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, e: &AppEvent, _ctx: &mut Ctx) -> bool {
        if let AppEvent::NotificationNew(entry) = e {
            self.items.insert(0, entry.clone());
            if self.items.len() > 30 {
                self.items.truncate(30);
            }
            return true;
        }
        false
    }
}

pub fn is_agent_confirmation_notif(app: &str, summary: &str, body: &str) -> bool {
    let hay = format!("{app} {summary} {body}").to_lowercase();
    let is_agent = ["claude", "codex", "cursor", "gemini", "antigravity", "grok", "opencode", "copilot"]
        .iter()
        .any(|k| hay.contains(k));
    let needs_action = [
        "permission",
        "approval",
        "approve",
        "confirm",
        "waiting",
        "attention",
        "action required",
        "input",
        "allow",
    ]
    .iter()
    .any(|k| hay.contains(k));
    is_agent && needs_action
}

pub fn is_kde_call_alert_notice(app: &str, summary: &str, body: &str) -> bool {
    let app_l = app.to_lowercase();
    if !app_l.contains("kde connect") && !app_l.contains("kdeconnect") {
        return false;
    }
    let summary_l = summary.trim().to_lowercase();
    let body_l = body.trim().to_lowercase();
    let hay = format!("{summary_l} {body_l}");
    if hay.contains("missed call") {
        return false;
    }
    [
        "incoming call",
        "ongoing call",
        "active call",
        "call in progress",
    ]
    .iter()
    .any(|k| hay.contains(k))
        || matches!(summary_l.as_str(), "ringing" | "dialing" | "in call")
        || matches!(body_l.as_str(), "ringing" | "dialing" | "in call")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_agent_confirmation_notifications() {
        assert!(is_agent_confirmation_notif("Cursor", "Approval required", "Run command?"));
        assert!(is_agent_confirmation_notif("Claude Code", "Waiting for permission", "Bash"));
        assert!(!is_agent_confirmation_notif("Spotify", "Now Playing", "Track"));
    }

    #[test]
    fn suppresses_kde_incoming_and_ongoing_call_notices_but_preserves_missed_calls() {
        assert!(is_kde_call_alert_notice("KDE Connect", "Incoming call from Alice", "+15550100"));
        assert!(is_kde_call_alert_notice("KDE Connect", "Alice", "Incoming call"));
        assert!(is_kde_call_alert_notice("KDE Connect", "Ongoing call", "Alice"));
        assert!(is_kde_call_alert_notice("kdeconnectd", "Call in progress", "00:12"));
        assert!(is_kde_call_alert_notice("KDE Connect", "Alice", "Ringing"));

        assert!(!is_kde_call_alert_notice("KDE Connect", "Missed call from Alice", "12:30 PM"));
        assert!(!is_kde_call_alert_notice("KDE Connect", "Alice", "Missed call"));
        assert!(!is_kde_call_alert_notice("KDE Connect", "Alice", "Hey, are you free?"));
        assert!(!is_kde_call_alert_notice("Signal", "Incoming call from Bob", ""));
    }
}
