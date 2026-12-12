//! Quick Controls panel: 2 pages + Wi-Fi & Bluetooth subpages + Night Light, DND, Mic mute.

use std::process::Command;

use crate::events::{AppEvent, ControlsState, EventSender};
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Subpage {
    Main,
    Wifi,
    Bluetooth,
}

pub struct ControlsPanel {
    state: ControlsState,
    page: usize,
    subpage: Subpage,
}

impl ControlsPanel {
    pub fn new() -> Self {
        Self {
            state: ControlsState {
                volume: 0.5,
                muted: false,
                mic_muted: false,
                brightness: None,
                wifi_on: None,
                wifi_ssid: String::new(),
                wifi_networks: Vec::new(),
                bt_on: None,
                bt_devices: Vec::new(),
                night_light: false,
                dnd: false,
            },
            page: 0,
            subpage: Subpage::Main,
        }
    }

    fn refresh(tx: &EventSender) {
        let tx = tx.clone();
        std::thread::spawn(move || {
            tx.send(AppEvent::Controls(query_controls()));
        });
    }
}

fn query_controls() -> ControlsState {
    let mut volume = 0.5f32;
    let mut muted = false;
    if let Ok(out) = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            muted = s.contains("[MUTED]");
            if let Some(num) = s.split_whitespace().nth(1).and_then(|v| v.parse::<f32>().ok()) {
                volume = num.clamp(0.0, 1.0);
            }
        }
    }

    let mic_muted = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SOURCE@"])
        .output()
        .ok()
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).contains("[MUTED]"));

    let brightness = Command::new("brightnessctl").args(["-m"]).output().ok().and_then(|o| {
        if !o.status.success() { return None; }
        let s = String::from_utf8_lossy(&o.stdout);
        s.split(',').nth(3)?.trim_end_matches('%').parse::<u8>().ok()
    });

    let wifi_on = Command::new("nmcli").args(["radio", "wifi"]).output().ok().and_then(|o| {
        if !o.status.success() { return None; }
        Some(String::from_utf8_lossy(&o.stdout).trim() == "enabled")
    });

    let wifi_ssid = Command::new("nmcli")
        .args(["-t", "-f", "ACTIVE,SSID", "dev", "wifi"])
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .find_map(|l| l.strip_prefix("yes:").map(|s| s.to_string()))
        })
        .unwrap_or_default();

    let mut wifi_networks: Vec<String> = Command::new("nmcli")
        .args(["-t", "-f", "SSID", "dev", "wifi", "list"])
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    wifi_networks.dedup();
    wifi_networks.truncate(5);

    let bt_on = Command::new("bluetoothctl").args(["show"]).output().ok().and_then(|o| {
        if !o.status.success() { return None; }
        Some(String::from_utf8_lossy(&o.stdout).contains("Powered: yes"))
    });

    let bt_devices: Vec<(String, String, bool)> = Command::new("bluetoothctl")
        .args(["devices", "Paired"])
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter_map(|l| {
                    let rest = l.strip_prefix("Device ")?;
                    let (mac, name) = rest.split_once(' ')?;
                    let conn = Command::new("bluetoothctl")
                        .args(["info", mac])
                        .output()
                        .ok()
                        .is_some_and(|i| String::from_utf8_lossy(&i.stdout).contains("Connected: yes"));
                    Some((mac.to_string(), name.to_string(), conn))
                })
                .take(5)
                .collect()
        })
        .unwrap_or_default();

    let night_light = Command::new("gsettings")
        .args(["get", "org.gnome.settings-daemon.plugins.color", "night-light-enabled"])
        .output()
        .ok()
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "true");

    let dnd = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.notifications", "show-banners"])
        .output()
        .ok()
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "false");

    ControlsState {
        volume,
        muted,
        mic_muted,
        brightness,
        wifi_on,
        wifi_ssid,
        wifi_networks,
        bt_on,
        bt_devices,
        night_light,
        dnd,
    }
}

impl Panel for ControlsPanel {
    fn id(&self) -> PanelId {
        PanelId::Controls
    }

    fn on_open(&mut self, ctx: &mut Ctx) {
        self.subpage = Subpage::Main;
        Self::refresh(ctx.tx);
    }

    fn on_wheel(&mut self, dy: f64) -> bool {
        if self.subpage == Subpage::Main {
            self.page = if dy > 0.0 { 1 } else { 0 };
            return true;
        }
        false
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let hov = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));

        if self.subpage == Subpage::Wifi {
            let back = RectF::new(area.x, area.y, 64.0, 24.0);
            p.button(back, "‹ Back", false, hov(back));
            hits.push(HitRegion { rect: back, action: Action::CtlBack, drag: false });
            p.text(
                RectF::new(area.x + 74.0, area.y, area.w - 74.0, 24.0),
                "Wi-Fi Networks",
                TextStyle { size: 13.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            let mut y = area.y + 32.0;
            for (i, ssid) in self.state.wifi_networks.iter().enumerate() {
                let row = RectF::new(area.x, y, area.w, 28.0);
                let active = *ssid == self.state.wifi_ssid;
                let lbl = if active { format!("✓ {ssid}") } else { ssid.clone() };
                p.button(row, &lbl, active, hov(row));
                hits.push(HitRegion { rect: row, action: Action::CtlConnectWifi(i), drag: false });
                y += 32.0;
            }
            return;
        }

        if self.subpage == Subpage::Bluetooth {
            let back = RectF::new(area.x, area.y, 64.0, 24.0);
            p.button(back, "‹ Back", false, hov(back));
            hits.push(HitRegion { rect: back, action: Action::CtlBack, drag: false });
            p.text(
                RectF::new(area.x + 74.0, area.y, area.w - 74.0, 24.0),
                "Paired Bluetooth Devices",
                TextStyle { size: 13.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            let mut y = area.y + 32.0;
            for (i, (_mac, name, conn)) in self.state.bt_devices.iter().enumerate() {
                let row = RectF::new(area.x, y, area.w, 28.0);
                let label = if *conn { format!("✓ {name} (Connected)") } else { name.clone() };
                p.button(row, &label, *conn, hov(row));
                hits.push(HitRegion { rect: row, action: Action::CtlConnectBt(i), drag: false });
                y += 32.0;
            }
            return;
        }

        // Volume row
        let mute_btn = RectF::new(area.x, area.y + 4.0, 74.0, 30.0);
        p.button(mute_btn, if self.state.muted { "🔇 Muted" } else { "🔊 Vol" }, self.state.muted, hov(mute_btn));
        hits.push(HitRegion { rect: mute_btn, action: Action::CtlToggleMute, drag: false });

        let vbar = RectF::new(area.x + 86.0, area.y + 14.0, area.w - 140.0, 10.0);
        p.progress_bar(vbar, self.state.volume, p.theme.surface, p.theme.accent);
        hits.push(HitRegion { rect: RectF::new(vbar.x, vbar.y - 8.0, vbar.w, 26.0), action: Action::CtlVolume(0.0), drag: true });
        p.text(
            RectF::new(area.x + area.w - 46.0, area.y + 8.0, 46.0, 22.0),
            &format!("{:.0}%", self.state.volume * 100.0),
            TextStyle { size: 12.0, mono: true, color: p.theme.muted, align: Align::Right, ..Default::default() },
        );

        // Brightness row
        let b_pct = self.state.brightness.unwrap_or(80) as f32 / 100.0;
        p.text(
            RectF::new(area.x, area.y + 44.0, 74.0, 24.0),
            "☀ Bright",
            TextStyle { size: 12.0, bold: true, color: p.theme.text, ..Default::default() },
        );
        let bbar = RectF::new(area.x + 86.0, area.y + 51.0, area.w - 140.0, 10.0);
        p.progress_bar(bbar, b_pct, p.theme.surface, p.theme.warn);
        if self.state.brightness.is_some() {
            hits.push(HitRegion { rect: RectF::new(bbar.x, bbar.y - 8.0, bbar.w, 26.0), action: Action::CtlBrightness(0.0), drag: true });
        }
        p.text(
            RectF::new(area.x + area.w - 46.0, area.y + 44.0, 46.0, 22.0),
            &self.state.brightness.map(|b| format!("{b}%")).unwrap_or_else(|| "N/A".into()),
            TextStyle { size: 12.0, mono: true, color: p.theme.muted, align: Align::Right, ..Default::default() },
        );

        // Tiles area (Page 0 or Page 1)
        let tile_w = (area.w - 14.0) / 2.0;
        if self.page == 0 {
            let wifi_r = RectF::new(area.x, area.y + 84.0, tile_w - 34.0, 52.0);
            let wifi_sub = RectF::new(wifi_r.x + wifi_r.w + 4.0, wifi_r.y, 30.0, 52.0);
            let bt_r = RectF::new(area.x + tile_w + 14.0, area.y + 84.0, tile_w - 34.0, 52.0);
            let bt_sub = RectF::new(bt_r.x + bt_r.w + 4.0, bt_r.y, 30.0, 52.0);

            let wifi_label = match self.state.wifi_on {
                Some(true) if !self.state.wifi_ssid.is_empty() => format!("Wi-Fi: {}", self.state.wifi_ssid),
                Some(true) => "Wi-Fi: On".into(),
                Some(false) => "Wi-Fi: Off".into(),
                None => "Wi-Fi: Unavailable".into(),
            };
            let bt_label = match self.state.bt_on {
                Some(true) => "Bluetooth: On",
                Some(false) => "Bluetooth: Off",
                None => "Bluetooth: Unavailable",
            };
            p.button(wifi_r, &wifi_label, self.state.wifi_on == Some(true), hov(wifi_r));
            p.button(wifi_sub, "›", false, hov(wifi_sub));
            p.button(bt_r, bt_label, self.state.bt_on == Some(true), hov(bt_r));
            p.button(bt_sub, "›", false, hov(bt_sub));

            if self.state.wifi_on.is_some() {
                hits.push(HitRegion { rect: wifi_r, action: Action::CtlToggleWifi, drag: false });
                hits.push(HitRegion { rect: wifi_sub, action: Action::CtlWifiSubpage, drag: false });
            }
            if self.state.bt_on.is_some() {
                hits.push(HitRegion { rect: bt_r, action: Action::CtlToggleBt, drag: false });
                hits.push(HitRegion { rect: bt_sub, action: Action::CtlBtSubpage, drag: false });
            }
        } else {
            let w3 = (area.w - 20.0) / 3.0;
            let mic_r = RectF::new(area.x, area.y + 84.0, w3, 52.0);
            let nl_r = RectF::new(area.x + w3 + 10.0, area.y + 84.0, w3, 52.0);
            let dnd_r = RectF::new(area.x + 2.0 * (w3 + 10.0), area.y + 84.0, w3, 52.0);

            p.button(mic_r, if self.state.mic_muted { "Mic: Muted" } else { "Mic: Live" }, self.state.mic_muted, hov(mic_r));
            p.button(nl_r, if self.state.night_light { "Night Light: On" } else { "Night Light: Off" }, self.state.night_light, hov(nl_r));
            p.button(dnd_r, if self.state.dnd { "DND: On" } else { "DND: Off" }, self.state.dnd, hov(dnd_r));

            hits.push(HitRegion { rect: mic_r, action: Action::CtlToggleMicMute, drag: false });
            hits.push(HitRegion { rect: nl_r, action: Action::CtlToggleNightLight, drag: false });
            hits.push(HitRegion { rect: dnd_r, action: Action::CtlToggleDnd, drag: false });
        }

        // Page indicator
        let p0 = RectF::new(area.x + area.w / 2.0 - 44.0, area.y + 150.0, 40.0, 20.0);
        let p1 = RectF::new(area.x + area.w / 2.0 + 4.0, area.y + 150.0, 40.0, 20.0);
        p.button(p0, "1", self.page == 0, hov(p0));
        p.button(p1, "2", self.page == 1, hov(p1));
        hits.push(HitRegion { rect: p0, action: Action::CtlPage(0), drag: false });
        hits.push(HitRegion { rect: p1, action: Action::CtlPage(1), drag: false });
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        match a {
            Action::CtlPage(p) => { self.page = *p; true }
            Action::CtlBack => { self.subpage = Subpage::Main; true }
            Action::CtlWifiSubpage => { self.subpage = Subpage::Wifi; Self::refresh(ctx.tx); true }
            Action::CtlBtSubpage => { self.subpage = Subpage::Bluetooth; Self::refresh(ctx.tx); true }
            Action::CtlConnectWifi(i) => {
                if let Some(ssid) = self.state.wifi_networks.get(*i) {
                    let s = ssid.clone();
                    let _ = Command::new("nmcli").args(["dev", "wifi", "connect", &s]).spawn();
                    ctx.tx.send(AppEvent::StatusToast(format!("Connecting to {s}")));
                }
                true
            }
            Action::CtlConnectBt(i) => {
                if let Some((mac, name, conn)) = self.state.bt_devices.get(*i) {
                    let verb = if *conn { "disconnect" } else { "connect" };
                    let _ = Command::new("bluetoothctl").args([verb, mac]).spawn();
                    ctx.tx.send(AppEvent::StatusToast(format!("{verb} {name}")));
                    Self::refresh(ctx.tx);
                }
                true
            }
            Action::CtlVolume(f) => {
                self.state.volume = f.clamp(0.0, 1.0);
                let val = format!("{:.2}", self.state.volume);
                let _ = Command::new("wpctl").args(["set-volume", "@DEFAULT_AUDIO_SINK@", &val]).spawn();
                true
            }
            Action::CtlToggleMute => {
                self.state.muted = !self.state.muted;
                let _ = Command::new("wpctl").args(["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]).spawn();
                true
            }
            Action::CtlToggleMicMute => {
                self.state.mic_muted = !self.state.mic_muted;
                let _ = Command::new("wpctl").args(["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"]).spawn();
                true
            }
            Action::CtlBrightness(f) => {
                let pct = (f.clamp(0.05, 1.0) * 100.0).round() as u8;
                self.state.brightness = Some(pct);
                let _ = Command::new("brightnessctl").args(["set", &format!("{pct}%")]).spawn();
                true
            }
            Action::CtlToggleWifi => {
                let next = if self.state.wifi_on == Some(true) { "off" } else { "on" };
                let _ = Command::new("nmcli").args(["radio", "wifi", next]).spawn();
                Self::refresh(ctx.tx);
                true
            }
            Action::CtlToggleBt => {
                let next = if self.state.bt_on == Some(true) { "off" } else { "on" };
                let _ = Command::new("bluetoothctl").args(["power", next]).spawn();
                Self::refresh(ctx.tx);
                true
            }
            Action::CtlToggleNightLight => {
                self.state.night_light = !self.state.night_light;
                let val = if self.state.night_light { "true" } else { "false" };
                let _ = Command::new("gsettings")
                    .args(["set", "org.gnome.settings-daemon.plugins.color", "night-light-enabled", val])
                    .spawn();
                let _ = Command::new("kwriteconfig6")
                    .args(["--file", "kwinrc", "--group", "NightColor", "--key", "Active", val])
                    .spawn();
                let _ = Command::new("qdbus6").args(["org.kde.KWin", "/KWin", "reconfigure"]).spawn();
                true
            }
            Action::CtlToggleDnd => {
                self.state.dnd = !self.state.dnd;
                let banners = if self.state.dnd { "false" } else { "true" };
                let _ = Command::new("gsettings")
                    .args(["set", "org.gnome.desktop.notifications", "show-banners", banners])
                    .spawn();
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, e: &AppEvent, _ctx: &mut Ctx) -> bool {
        if let AppEvent::Controls(c) = e {
            self.state = c.clone();
            return true;
        }
        false
    }
}
