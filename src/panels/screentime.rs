//! Screen Time panel: tracks foreground app minutes today and over 7 days (`screentime.json`).

use std::collections::BTreeMap;
use std::process::Command;

use chrono::{Duration, Local};
use serde::{Deserialize, Serialize};

use crate::kept;
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

#[derive(Default, Serialize, Deserialize)]
struct ScreenTimeData {
    days: BTreeMap<String, BTreeMap<String, u64>>,
}

pub struct ScreenTimePanel {
    data: ScreenTimeData,
    seven_day: bool,
    tick_counter: u32,
}

impl ScreenTimePanel {
    pub fn new() -> Self {
        Self {
            data: kept::load_json("screentime.json"),
            seven_day: false,
            tick_counter: 0,
        }
    }

    fn save(&self) {
        kept::save_json("screentime.json", &self.data);
    }

    fn record_sample(&mut self, secs: u64) {
        let Some(app) = detect_active_app() else { return };
        let today = Local::now().format("%Y-%m-%d").to_string();
        let entry = self.data.days.entry(today).or_default();
        *entry.entry(app).or_insert(0) += secs;

        // Keep at most 14 days
        let cutoff = (Local::now().date_naive() - Duration::days(14)).format("%Y-%m-%d").to_string();
        self.data.days.retain(|d, _| d >= &cutoff);
        self.save();
    }

    fn aggregate(&self) -> (u64, Vec<(String, u64)>) {
        let mut totals: BTreeMap<String, u64> = BTreeMap::new();
        let today = Local::now().date_naive();
        let min_day = if self.seven_day {
            (today - Duration::days(6)).format("%Y-%m-%d").to_string()
        } else {
            today.format("%Y-%m-%d").to_string()
        };
        for (day, apps) in &self.data.days {
            if day >= &min_day {
                for (app, sec) in apps {
                    *totals.entry(app.clone()).or_insert(0) += *sec;
                }
            }
        }
        let sum: u64 = totals.values().sum();
        let mut list: Vec<(String, u64)> = totals.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1));
        (sum, list)
    }
}

fn detect_active_app() -> Option<String> {
    // Hyprland
    if let Ok(out) = Command::new("hyprctl").args(["activewindow", "-j"]).output() {
        if out.status.success() {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if let Some(c) = v["class"].as_str().filter(|s| !s.is_empty()) {
                    return Some(c.to_string());
                }
            }
        }
    }
    // KDE KWin via qdbus6 active window or kdotool
    if let Ok(out) = Command::new("kdotool").args(["getactivewindow", "getwindowclassname"]).output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    // X11 fallback via xprop
    if let Ok(out) = Command::new("xprop").args(["-root", "_NET_ACTIVE_WINDOW"]).output() {
        if out.status.success() {
            let line = String::from_utf8_lossy(&out.stdout);
            if let Some(id) = line.split_whitespace().last().filter(|s| s.starts_with("0x") && *s != "0x0") {
                if let Ok(cls) = Command::new("xprop").args(["-id", id, "WM_CLASS"]).output() {
                    let s = String::from_utf8_lossy(&cls.stdout);
                    if let Some(last) = s.split('"').nth(3) {
                        return Some(last.to_string());
                    }
                }
            }
        }
    }
    None
}

fn fmt_dur(secs: u64) -> String {
    let mins = secs / 60;
    if mins >= 60 {
        format!("{}h {}m", mins / 60, mins % 60)
    } else if mins > 0 {
        format!("{mins}m")
    } else {
        format!("{secs}s")
    }
}

impl Panel for ScreenTimePanel {
    fn id(&self) -> PanelId {
        PanelId::ScreenTime
    }

    fn on_open(&mut self, _ctx: &mut Ctx) {}

    fn tick_1s(&mut self) -> bool {
        self.tick_counter += 1;
        if self.tick_counter % 5 == 0 {
            self.record_sample(5);
            return true;
        }
        false
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let hov = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));
        let (total, list) = self.aggregate();

        p.text(
            RectF::new(area.x, area.y, area.w - 160.0, 24.0),
            &format!("{} total: {}", if self.seven_day { "7-day" } else { "Today" }, fmt_dur(total)),
            TextStyle { size: 13.0, bold: true, color: p.theme.text, ..Default::default() },
        );

        let range_btn = RectF::new(area.x + area.w - 144.0, area.y, 76.0, 24.0);
        let clear_btn = RectF::new(area.x + area.w - 62.0, area.y, 62.0, 24.0);
        p.button(range_btn, if self.seven_day { "7 Days" } else { "Today" }, self.seven_day, hov(range_btn));
        p.button(clear_btn, "Clear", false, hov(clear_btn));
        hits.push(HitRegion { rect: range_btn, action: Action::ScreenTimeRange, drag: false });
        hits.push(HitRegion { rect: clear_btn, action: Action::ScreenTimeClear, drag: false });

        if list.is_empty() {
            p.text(
                area,
                "No app usage recorded yet (active window sampled every 5s)",
                TextStyle { size: 12.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
            );
            return;
        }

        let max_sec = list.first().map(|x| x.1).unwrap_or(1).max(1) as f32;
        let mut y = area.y + 34.0;
        for (app, secs) in list.iter().take(5) {
            let row = RectF::new(area.x, y, area.w, 28.0);
            p.fill_round(row, 8.0, p.theme.surface);
            p.text(
                RectF::new(row.x + 10.0, row.y, 140.0, row.h),
                app,
                TextStyle { size: 12.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            let bar = RectF::new(row.x + 156.0, row.y + 10.0, row.w - 230.0, 8.0);
            p.progress_bar(bar, *secs as f32 / max_sec, p.theme.bg, p.theme.accent);
            p.text(
                RectF::new(row.x + row.w - 68.0, row.y, 58.0, row.h),
                &fmt_dur(*secs),
                TextStyle { size: 11.0, mono: true, color: p.theme.muted, align: Align::Right, ..Default::default() },
            );
            y += 32.0;
        }
    }

    fn on_action(&mut self, a: &Action, _ctx: &mut Ctx) -> bool {
        match a {
            Action::ScreenTimeRange => {
                self.seven_day = !self.seven_day;
                true
            }
            Action::ScreenTimeClear => {
                self.data.days.clear();
                self.save();
                true
            }
            _ => false,
        }
    }
}
