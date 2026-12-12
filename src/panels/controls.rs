//! Quick Controls panel: Volume (wpctl/pactl), Brightness (brightnessctl), Wi-Fi (nmcli), Bluetooth (bluetoothctl).

use std::process::Command;

use crate::events::{AppEvent, ControlsState, EventSender};
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

pub struct ControlsPanel {
    state: ControlsState,
}

impl ControlsPanel {
    pub fn new() -> Self {
        Self {
            state: ControlsState {
                volume: 0.5,
                muted: false,
                brightness: None,
                wifi_on: None,
                bt_on: None,
            },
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
    let mut vol = 0.5f32;
    let mut muted = false;
    if let Ok(out) = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            muted = s.contains("[MUTED]");
            if let Some(num) = s.split_whitespace().nth(1).and_then(|v| v.parse::<f32>().ok()) {
                vol = num.clamp(0.0, 1.0);
            }
        }
    }

    let brightness = Command::new("brightnessctl").args(["-m"]).output().ok().and_then(|o| {
        if !o.status.success() { return None; }
        let s = String::from_utf8_lossy(&o.stdout);
        s.split(',').nth(3)?.trim_end_matches('%').parse::<u8>().ok()
    });

    let wifi_on = Command::new("nmcli").args(["radio", "wifi"]).output().ok().and_then(|o| {
        if !o.status.success() { return None; }
        Some(String::from_utf8_lossy(&o.stdout).trim() == "enabled")
    });

    let bt_on = Command::new("bluetoothctl").args(["show"]).output().ok().and_then(|o| {
        if !o.status.success() { return None; }
        Some(String::from_utf8_lossy(&o.stdout).contains("Powered: yes"))
    });

    ControlsState { volume: vol, muted, brightness, wifi_on, bt_on }
}

impl Panel for ControlsPanel {
    fn id(&self) -> PanelId {
        PanelId::Controls
    }

    fn on_open(&mut self, ctx: &mut Ctx) {
        Self::refresh(ctx.tx);
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let hov = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));

        // Volume row
        let mute_btn = RectF::new(area.x, area.y + 8.0, 74.0, 32.0);
        p.button(mute_btn, if self.state.muted { "🔇 Muted" } else { "🔊 Vol" }, self.state.muted, hov(mute_btn));
        hits.push(HitRegion { rect: mute_btn, action: Action::CtlToggleMute, drag: false });

        let vbar = RectF::new(area.x + 86.0, area.y + 19.0, area.w - 140.0, 10.0);
        p.progress_bar(vbar, self.state.volume, p.theme.surface, p.theme.accent);
        hits.push(HitRegion { rect: RectF::new(vbar.x, vbar.y - 8.0, vbar.w, 26.0), action: Action::CtlVolume(0.0), drag: true });
        p.text(
            RectF::new(area.x + area.w - 46.0, area.y + 12.0, 46.0, 22.0),
            &format!("{:.0}%", self.state.volume * 100.0),
            TextStyle { size: 12.0, mono: true, color: p.theme.muted, align: Align::Right, ..Default::default() },
        );

        // Brightness row
        let b_pct = self.state.brightness.unwrap_or(80) as f32 / 100.0;
        p.text(
            RectF::new(area.x, area.y + 54.0, 74.0, 24.0),
            "☀ Bright",
            TextStyle { size: 12.0, bold: true, color: p.theme.text, ..Default::default() },
        );
        let bbar = RectF::new(area.x + 86.0, area.y + 61.0, area.w - 140.0, 10.0);
        p.progress_bar(bbar, b_pct, p.theme.surface, p.theme.warn);
        if self.state.brightness.is_some() {
            hits.push(HitRegion { rect: RectF::new(bbar.x, bbar.y - 8.0, bbar.w, 26.0), action: Action::CtlBrightness(0.0), drag: true });
        }
        p.text(
            RectF::new(area.x + area.w - 46.0, area.y + 54.0, 46.0, 22.0),
            &self.state.brightness.map(|b| format!("{b}%")).unwrap_or_else(|| "N/A".into()),
            TextStyle { size: 12.0, mono: true, color: p.theme.muted, align: Align::Right, ..Default::default() },
        );

        // Quick toggle tiles
        let tile_w = (area.w - 14.0) / 2.0;
        let wifi_r = RectF::new(area.x, area.y + 102.0, tile_w, 56.0);
        let bt_r = RectF::new(area.x + tile_w + 14.0, area.y + 102.0, tile_w, 56.0);

        let wifi_label = match self.state.wifi_on {
            Some(true) => "Wi-Fi: On",
            Some(false) => "Wi-Fi: Off",
            None => "Wi-Fi: Unavailable",
        };
        let bt_label = match self.state.bt_on {
            Some(true) => "Bluetooth: On",
            Some(false) => "Bluetooth: Off",
            None => "Bluetooth: Unavailable",
        };

        p.button(wifi_r, wifi_label, self.state.wifi_on == Some(true), hov(wifi_r));
        p.button(bt_r, bt_label, self.state.bt_on == Some(true), hov(bt_r));
        if self.state.wifi_on.is_some() {
            hits.push(HitRegion { rect: wifi_r, action: Action::CtlToggleWifi, drag: false });
        }
        if self.state.bt_on.is_some() {
            hits.push(HitRegion { rect: bt_r, action: Action::CtlToggleBt, drag: false });
        }
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        match a {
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
