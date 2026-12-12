//! KDE Connect panel: device battery, Ring/Ping/Clipboard/Files, Quick Share Text & SMS,
//! and collapsed-notch live battery/notification indicators.

use std::process::Command;

use chrono::Local;
use gdk_pixbuf::prelude::PixbufLoaderExt;
use gtk4::gdk;

use crate::config::Rgba;
use crate::events::{AppEvent, EventSender, KdeDevice};
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId, StripIndicator};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

pub struct KdeConnectPanel {
    devices: Vec<KdeDevice>,
    selected: usize,
    input: String,
    sms_mode: bool,
    status: String,
    screen_pb: Option<gdk_pixbuf::Pixbuf>,
}

impl KdeConnectPanel {
    pub fn new() -> Self {
        Self {
            devices: Vec::new(),
            selected: 0,
            input: String::new(),
            sms_mode: false,
            status: String::new(),
            screen_pb: None,
        }
    }

    pub fn poll_screen(tx: &EventSender) {
        let tx = tx.clone();
        std::thread::spawn(move || {
            if let Ok(out) = Command::new("adb").args(["exec-out", "screencap", "-p"]).output() {
                if out.status.success() && !out.stdout.is_empty() {
                    tx.send(AppEvent::KdeScreenShot(out.stdout));
                }
            }
        });
    }

    pub fn poll_once(tx: &EventSender) {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let devs = query_devices();
            tx.send(AppEvent::KdeConnect(devs));
        });
    }

    fn current_device(&self) -> Option<&KdeDevice> {
        self.devices.get(self.selected)
    }

    fn send_input(&mut self, ctx: &mut Ctx) {
        let Some(dev) = self.current_device().cloned() else {
            self.status = "No reachable KDE Connect device".into();
            return;
        };
        let raw = self.input.trim().to_string();
        if raw.is_empty() {
            return;
        }
        if self.sms_mode {
            if let Some((num, msg)) = raw.split_once(':') {
                let num = num.trim().to_string();
                let msg = msg.trim().to_string();
                if !num.is_empty() && !msg.is_empty() {
                    self.status = format!("SMS sent to {num}");
                    let id = dev.id.clone();
                    std::thread::spawn(move || {
                        let _ = Command::new("kdeconnect-cli")
                            .args(["-d", &id, "--send-sms", &msg, "--destination", &num])
                            .spawn();
                    });
                    self.input.clear();
                    ctx.tx.send(AppEvent::StatusToast("SMS sent".into()));
                } else {
                    self.status = "Format: +1234567890: message".into();
                }
            } else {
                self.status = "Use format: number: message".into();
            }
        } else {
            let id = dev.id.clone();
            std::thread::spawn(move || {
                let _ = Command::new("kdeconnect-cli")
                    .args(["-d", &id, "--share-text", &raw])
                    .spawn();
            });
            self.status = format!("Shared text to {}", dev.name);
            self.input.clear();
            ctx.tx.send(AppEvent::StatusToast("Shared to phone".into()));
        }
    }

    fn draw_phone_preview<F: Fn(RectF) -> bool>(&self, p: &mut Painter, r: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        // Outer phone bezel
        p.fill_round(r, 16.0, p.theme.surface);
        p.stroke_round(r, 16.0, p.theme.border, 1.5);

        let screen = r.inset(5.0);
        if let Some(pb) = &self.screen_pb {
            p.draw_pixbuf_round(screen, 12.0, pb);
        } else {
            p.fill_round(screen, 12.0, p.theme.bg);
            // Mini speaker / punch-hole camera pill
            p.fill_round(RectF::new(screen.x + screen.w / 2.0 - 12.0, screen.y + 4.0, 24.0, 4.0), 2.0, p.theme.surface);

            let now_str = Local::now().format("%-I:%M").to_string();
            p.text(
                RectF::new(screen.x + 6.0, screen.y + 14.0, screen.w - 12.0, 22.0),
                &now_str,
                TextStyle { size: 16.0, bold: true, mono: true, color: p.theme.text, align: Align::Center, ..Default::default() },
            );

            if let Some(dev) = self.current_device() {
                let bat = dev.battery.map(|b| format!("{b}%{}", if dev.charging { " ⚡" } else { "" })).unwrap_or_else(|| "Online".into());
                p.text(
                    RectF::new(screen.x + 6.0, screen.y + 38.0, screen.w - 12.0, 14.0),
                    &bat,
                    TextStyle { size: 10.0, bold: true, color: p.theme.accent, align: Align::Center, ..Default::default() },
                );
                p.text(
                    RectF::new(screen.x + 6.0, screen.y + 52.0, screen.w - 12.0, 14.0),
                    &dev.name,
                    TextStyle { size: 9.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
                );

                // Mini notification cards inside phone preview
                if let Some(n) = dev.notifications.first() {
                    let card = RectF::new(screen.x + 5.0, screen.y + 72.0, screen.w - 10.0, 34.0);
                    p.fill_round(card, 6.0, p.theme.surface);
                    p.text(
                        RectF::new(card.x + 4.0, card.y + 4.0, card.w - 8.0, card.h - 8.0),
                        n,
                        TextStyle { size: 8.5, color: p.theme.text, ellipsis: false, ..Default::default() },
                    );
                } else {
                    p.text(
                        RectF::new(screen.x + 6.0, screen.y + 82.0, screen.w - 12.0, 16.0),
                        "No alerts",
                        TextStyle { size: 9.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
                    );
                }
            } else {
                p.text(
                    RectF::new(screen.x + 6.0, screen.y + 56.0, screen.w - 12.0, 16.0),
                    "Offline",
                    TextStyle { size: 10.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
                );
            }
        }

        // Mirror / Snap button at bottom of phone frame
        let btn = RectF::new(screen.x + 6.0, screen.y + screen.h - 24.0, screen.w - 12.0, 20.0);
        p.button(btn, "Mirror", false, hov(btn));
        hits.push(HitRegion { rect: btn, action: Action::KdeMirrorScreen, drag: false });
    }
}

fn query_devices() -> Vec<KdeDevice> {
    let Ok(out) = Command::new("kdeconnect-cli").args(["-a", "--id-name-only"]).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut devs = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((id, name)) = line.split_once(' ') else { continue };
        let id = id.trim().to_string();
        let name = name.trim().to_string();

        let (battery, charging) = query_battery(&id);
        let notifications = query_notifications(&id);
        devs.push(KdeDevice { id, name, battery, charging, notifications });
    }
    devs
}

fn query_battery(id: &str) -> (Option<i32>, bool) {
    let path = format!("/modules/kdeconnect/devices/{id}/battery");
    let charge = Command::new("qdbus6")
        .args(["org.kde.kdeconnect", &path, "org.kde.kdeconnect.device.battery.charge"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<i32>().ok())
        .filter(|&c| c >= 0);

    let charging = Command::new("qdbus6")
        .args(["org.kde.kdeconnect", &path, "org.kde.kdeconnect.device.battery.isCharging"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "true");

    (charge, charging)
}

fn query_notifications(id: &str) -> Vec<String> {
    let Ok(out) = Command::new("kdeconnect-cli")
        .args(["-d", id, "--list-notifications"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && !l.starts_with("Display notifications"))
        .take(3)
        .collect()
}

#[cfg(test)]
pub fn parse_id_name_line(line: &str) -> Option<(String, String)> {
    let (id, name) = line.trim().split_once(' ')?;
    Some((id.trim().to_string(), name.trim().to_string()))
}

impl Panel for KdeConnectPanel {
    fn id(&self) -> PanelId {
        PanelId::KdeConnect
    }

    fn on_open(&mut self, ctx: &mut Ctx) {
        Self::poll_once(ctx.tx);
        Self::poll_screen(ctx.tx);
    }

    fn holds_open(&self) -> bool {
        !self.input.is_empty()
    }

    fn strip_indicator(&self) -> Option<StripIndicator> {
        let dev = self.current_device()?;
        if let Some(notif) = dev.notifications.first() {
            return Some(StripIndicator {
                text: format!("⇄ {notif}"),
                color: Rgba(0xE1, 0x1D, 0x48, 0xFF),
            });
        }
        dev.battery.map(|b| {
            let icon = if dev.charging { "⚡" } else { "⇄" };
            let color = if dev.charging {
                Rgba(0x4A, 0xDE, 0x80, 0xFF)
            } else if b <= 20 {
                Rgba(0xFB, 0xBF, 0x24, 0xFF)
            } else {
                Rgba(0xB8, 0x9C, 0xA5, 0xFF)
            };
            StripIndicator {
                text: format!("{icon} {} {b}%", dev.name),
                color,
            }
        })
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let hov = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));

        // Reserve right column for mini phone screen preview
        let phone_w = 104.0;
        let left_w = (area.w - phone_w - 14.0).max(320.0);
        let phone_r = RectF::new(area.x + left_w + 14.0, area.y, phone_w, area.h - 2.0);
        self.draw_phone_preview(p, phone_r, hits, &hov);

        // Header row: device selector + refresh
        let ref_btn = RectF::new(area.x + left_w - 68.0, area.y, 68.0, 24.0);
        p.button(ref_btn, "Refresh", false, hov(ref_btn));
        hits.push(HitRegion { rect: ref_btn, action: Action::KdeRefresh, drag: false });

        if self.devices.is_empty() {
            p.text(
                RectF::new(area.x, area.y + 44.0, left_w, 24.0),
                "No reachable KDE Connect devices",
                TextStyle { size: 15.0, bold: true, color: p.theme.text, align: Align::Center, ..Default::default() },
            );
            p.text(
                RectF::new(area.x, area.y + 72.0, left_w, 32.0),
                "Open KDE Connect on your phone on the same Wi-Fi and click Refresh.",
                TextStyle { size: 12.0, color: p.theme.muted, align: Align::Center, ellipsis: false, ..Default::default() },
            );
            return;
        }

        let mut dx = area.x;
        for (i, d) in self.devices.iter().take(2).enumerate() {
            let label = match d.battery {
                Some(b) => format!("{}{} {b}%", if d.charging { "⚡ " } else { "" }, d.name),
                None => d.name.clone(),
            };
            let w = (label.len() as f32 * 7.2 + 20.0).clamp(86.0, 175.0);
            if dx + w > area.x + left_w - 74.0 {
                break;
            }
            let dr = RectF::new(dx, area.y, w, 24.0);
            p.button(dr, &label, i == self.selected, hov(dr));
            hits.push(HitRegion { rect: dr, action: Action::KdeSelectDevice(i), drag: false });
            dx += w + 6.0;
        }

        // Quick Action row (Ring, Ping, Clipboard, Files)
        let btn_w = (left_w - 18.0) / 4.0;
        let ay = area.y + 34.0;
        let actions = [
            ("Ring", Action::KdeRing),
            ("Ping", Action::KdePing),
            ("Clip", Action::KdeSendClipboard),
            ("Files", Action::KdeBrowseFiles),
        ];
        for (i, (label, act)) in actions.into_iter().enumerate() {
            let r = RectF::new(area.x + i as f32 * (btn_w + 6.0), ay, btn_w, 30.0);
            p.button(r, label, false, hov(r));
            hits.push(HitRegion { rect: r, action: act, drag: false });
        }

        // Feature 4: Quick Share Text / SMS bar
        let iy = area.y + 74.0;
        let mode_r = RectF::new(area.x, iy, 76.0, 30.0);
        p.button(mode_r, if self.sms_mode { "SMS" } else { "Share" }, self.sms_mode, hov(mode_r));
        hits.push(HitRegion { rect: mode_r, action: Action::KdeToggleSmsMode, drag: false });

        let box_r = RectF::new(area.x + 82.0, iy, left_w - 138.0, 30.0);
        p.fill_round(box_r, 8.0, p.theme.surface);
        p.stroke_round(box_r, 8.0, p.theme.border, 1.0);
        let hint = if self.input.is_empty() {
            if self.sms_mode {
                "number: message..."
            } else {
                "Text or URL to share..."
            }
        } else {
            &self.input
        };
        p.text(
            RectF::new(box_r.x + 10.0, box_r.y, box_r.w - 20.0, box_r.h),
            hint,
            TextStyle { size: 12.0, color: if self.input.is_empty() { p.theme.muted } else { p.theme.text }, ..Default::default() },
        );

        let send_r = RectF::new(area.x + left_w - 50.0, iy, 50.0, 30.0);
        p.button(send_r, "Send", !self.input.is_empty(), hov(send_r));
        hits.push(HitRegion { rect: send_r, action: Action::KdeSendInput, drag: false });

        // Bottom: notifications or status
        let ny = area.y + 114.0;
        if let Some(dev) = self.current_device() {
            if !dev.notifications.is_empty() {
                p.text(
                    RectF::new(area.x, ny, left_w - 60.0, 18.0),
                    "RECENT PHONE NOTIFICATIONS",
                    TextStyle { size: 10.0, bold: true, color: p.theme.accent, ..Default::default() },
                );
                let clr_r = RectF::new(area.x + left_w - 52.0, ny - 1.0, 52.0, 18.0);
                p.button(clr_r, "Clear", false, hov(clr_r));
                hits.push(HitRegion { rect: clr_r, action: Action::KdeClearNotifications, drag: false });
                for (i, n) in dev.notifications.iter().take(2).enumerate() {
                    let row = RectF::new(area.x, ny + 20.0 + i as f32 * 22.0, left_w, 20.0);
                    p.fill_round(row, 6.0, p.theme.surface);
                    p.text(
                        RectF::new(row.x + 8.0, row.y, row.w - 16.0, row.h),
                        n,
                        TextStyle { size: 11.0, color: p.theme.text, ..Default::default() },
                    );
                }
            } else if !self.status.is_empty() {
                p.text(
                    RectF::new(area.x, ny + 10.0, left_w, 22.0),
                    &self.status,
                    TextStyle { size: 12.0, color: p.theme.accent, align: Align::Center, ..Default::default() },
                );
            }
        }
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        match a {
            Action::KdeRefresh => {
                let tx = ctx.tx.clone();
                std::thread::spawn(move || {
                    let _ = Command::new("kdeconnect-cli").arg("--refresh").output();
                    let devs = query_devices();
                    tx.send(AppEvent::KdeConnect(devs));
                });
                self.status = "Refreshing KDE Connect...".into();
                true
            }
            Action::KdeSelectDevice(i) => {
                if *i < self.devices.len() {
                    self.selected = *i;
                }
                true
            }
            Action::KdeRing => {
                if let Some(dev) = self.current_device() {
                    let id = dev.id.clone();
                    let _ = Command::new("kdeconnect-cli").args(["-d", &id, "--ring"]).spawn();
                    self.status = format!("Ringing {}...", dev.name);
                }
                true
            }
            Action::KdePing => {
                if let Some(dev) = self.current_device() {
                    let id = dev.id.clone();
                    let _ = Command::new("kdeconnect-cli").args(["-d", &id, "--ping-msg", "Ping from Dynamic Perch"]).spawn();
                    self.status = format!("Pinged {}", dev.name);
                }
                true
            }
            Action::KdeSendClipboard => {
                if let Some(dev) = self.current_device() {
                    let id = dev.id.clone();
                    let _ = Command::new("kdeconnect-cli").args(["-d", &id, "--send-clipboard"]).spawn();
                    ctx.tx.send(AppEvent::StatusToast("Clipboard sent to phone".into()));
                }
                true
            }
            Action::KdeBrowseFiles => {
                if let Some(dev) = self.current_device() {
                    let id = dev.id.clone();
                    std::thread::spawn(move || {
                        let _ = Command::new("kdeconnect-cli").args(["-d", &id, "--mount"]).output();
                        if let Ok(out) = Command::new("kdeconnect-cli").args(["-d", &id, "--get-mount-point"]).output() {
                            let mp = String::from_utf8_lossy(&out.stdout).trim().to_string();
                            if !mp.is_empty() {
                                let _ = Command::new("xdg-open").arg(mp).spawn();
                            }
                        }
                    });
                    self.status = format!("Opening {} files...", dev.name);
                }
                true
            }
            Action::KdeToggleSmsMode => {
                self.sms_mode = !self.sms_mode;
                true
            }
            Action::KdeSendInput => {
                self.send_input(ctx);
                true
            }
            Action::KdeClearNotifications => {
                if let Some(dev) = self.devices.get_mut(self.selected) {
                    let id = dev.id.clone();
                    dev.notifications.clear();
                    std::thread::spawn(move || {
                        let path = format!("/modules/kdeconnect/devices/{id}/notifications");
                        if let Ok(out) = Command::new("qdbus6")
                            .args(["org.kde.kdeconnect", &path, "org.kde.kdeconnect.device.notifications.activeNotifications"])
                            .output()
                        {
                            for nid in String::from_utf8_lossy(&out.stdout).lines() {
                                let nid = nid.trim();
                                if !nid.is_empty() {
                                    let npath = format!("{path}/{nid}");
                                    let _ = Command::new("qdbus6")
                                        .args(["org.kde.kdeconnect", &npath, "org.kde.kdeconnect.device.notifications.notification.dismiss"])
                                        .output();
                                }
                            }
                        }
                    });
                    self.status = "Cleared phone notifications".into();
                    ctx.tx.send(AppEvent::StatusToast("Notifications cleared".into()));
                }
                true
            }
            Action::KdeMirrorScreen => {
                if Command::new("which").arg("scrcpy").output().is_ok_and(|o| o.status.success()) {
                    let _ = Command::new("scrcpy").spawn();
                    self.status = "Launched scrcpy mirror".into();
                } else {
                    Self::poll_screen(ctx.tx);
                    ctx.tx.send(AppEvent::StatusToast("Install scrcpy for live mirror".into()));
                    self.status = "Install scrcpy + android-tools for live mirror".into();
                }
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, e: &AppEvent, _ctx: &mut Ctx) -> bool {
        match e {
            AppEvent::KdeConnect(devs) => {
                self.devices = devs.clone();
                if self.selected >= self.devices.len() {
                    self.selected = 0;
                }
                true
            }
            AppEvent::KdeScreenShot(bytes) => {
                let loader = gdk_pixbuf::PixbufLoader::new();
                if loader.write(bytes).is_ok() && loader.close().is_ok() {
                    if let Some(pb) = loader.pixbuf() {
                        self.screen_pb = Some(pb);
                        return true;
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn on_key(&mut self, key: gdk::Key, ch: Option<char>, _mods: gdk::ModifierType, ctx: &mut Ctx) -> bool {
        if key == gdk::Key::BackSpace {
            self.input.pop();
            return true;
        }
        if key == gdk::Key::Escape {
            self.input.clear();
            return true;
        }
        if key == gdk::Key::Return || key == gdk::Key::KP_Enter {
            self.send_input(ctx);
            return true;
        }
        if let Some(c) = ch {
            if !c.is_control() {
                self.input.push(c);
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
    fn parses_kdeconnect_id_name_line() {
        assert_eq!(
            parse_id_name_line("a1b2c3d4_5678 Pixel 8 Pro"),
            Some(("a1b2c3d4_5678".into(), "Pixel 8 Pro".into()))
        );
        assert_eq!(parse_id_name_line(""), None);
    }
}
