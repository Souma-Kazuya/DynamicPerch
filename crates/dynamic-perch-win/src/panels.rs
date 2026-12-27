//! Windows panel collection: Music, Search, AI, Calendar+Reminders, Notes, Widgets,
//! Recent Calls & Quick Dial, Tools, Task Manager, Clipboard, Notifications, Controls, Phone Bridge.

#[cfg(not(windows))]
use std::process::Command;
use std::time::Instant;

use chrono::{Datelike, Duration as ChronoDur, Local, NaiveDate, TimeZone};
use dynamic_perch_core::bridge_proto::{BridgeCallDirection, CompanionHub};
use dynamic_perch_core::config::{Config, Rgba, load_json, load_text, save_json};
use dynamic_perch_core::layout::RectF;

use crate::draw::{Align, DrawList, TextStyle};
use crate::events::{
    DriveInfo, EventSender, MediaState, NotifEntry, ProcEntry, RecentCall, ReminderItem,
    SearchApp, WeatherReport, WinAppEvent,
};
use crate::hit::{Action, HitRegion, WinPanelId};

pub struct WinPanelsState {
    pub media: Option<MediaState>,
    pub apps: Vec<SearchApp>,
    pub search_query: String,
    pub cal_year: i32,
    pub cal_month: u32,
    pub cal_selected_day: u32,
    pub cal_input: String,
    pub reminders: Vec<ReminderItem>,
    pub notes: String,
    pub weather_place: String,
    pub weather: Option<Result<WeatherReport, String>>,
    pub drives: Vec<DriveInfo>,
    pub timer_total_sec: u64,
    pub timer_rem_sec: u64,
    pub timer_running: bool,
    pub last_tick: Instant,
    pub calls: Vec<RecentCall>,
    pub dial_input: String,
    pub calls_status: String,
    pub procs: Vec<ProcEntry>,
    pub clipboard: Vec<String>,
    pub notifications: Vec<NotifEntry>,
    pub night_light: bool,
    pub companion_status: String,
    pub companions: Vec<dynamic_perch_core::bridge_proto::ConnectedCompanion>,
    pub hub: CompanionHub,
}

impl WinPanelsState {
    pub fn new(cfg: &Config, hub: CompanionHub) -> Self {
        let now = Local::now();
        Self {
            media: None,
            apps: Vec::new(),
            search_query: String::new(),
            cal_year: now.year(),
            cal_month: now.month(),
            cal_selected_day: now.day(),
            cal_input: String::new(),
            reminders: load_json("reminders.json"),
            notes: load_text("notes.txt"),
            weather_place: cfg.weather_place.clone(),
            weather: None,
            drives: Vec::new(),
            timer_total_sec: 300,
            timer_rem_sec: 300,
            timer_running: false,
            last_tick: Instant::now(),
            calls: load_json("calls.json"),
            dial_input: String::new(),
            calls_status: String::new(),
            procs: Vec::new(),
            clipboard: load_json("clipboard_win.json"),
            notifications: Vec::new(),
            night_light: false,
            companion_status: "Listening on TCP :47470".into(),
            companions: Vec::new(),
            hub,
        }
    }

    pub fn strip_indicator(&self) -> Option<(String, Rgba)> {
        if self.timer_running {
            return Some((
                format!("◷ {:02}:{:02}", self.timer_rem_sec / 60, self.timer_rem_sec % 60),
                Rgba(0xFB, 0xBF, 0x24, 0xFF),
            ));
        }
        if let Some(m) = &self.media {
            if m.playing && !m.title.is_empty() {
                return Some((format!("♫ {}", m.title), Rgba(0x7C, 0xC6, 0xFF, 0xFF)));
            }
        }
        if let Some(c) = self.companions.first() {
            if let Some(b) = c.battery {
                return Some((format!("📱 {b}%"), Rgba(0x4A, 0xDE, 0x80, 0xFF)));
            }
        }
        None
    }

    pub fn tick_1s(&mut self, tx: &EventSender) -> bool {
        let mut dirty = false;
        if self.timer_running && self.last_tick.elapsed().as_secs() >= 1 {
            let el = self.last_tick.elapsed().as_secs();
            self.last_tick = Instant::now();
            if self.timer_rem_sec > el {
                self.timer_rem_sec -= el;
            } else {
                self.timer_rem_sec = 0;
                self.timer_running = false;
                tx.send(WinAppEvent::Popup(crate::events::PopupKind::Notice {
                    icon: "◷".into(),
                    title: "Timer Complete".into(),
                    body: "Countdown finished".into(),
                }));
            }
            dirty = true;
        }
        dirty
    }

    pub fn record_call(&mut self, mut entry: RecentCall) {
        if entry.number.trim().is_empty() && entry.name.trim().is_empty() {
            return;
        }
        if entry.name.is_empty() {
            entry.name = entry.number.clone();
        }
        let dup = self.calls.first().is_some_and(|c| {
            c.number == entry.number && (entry.timestamp - c.timestamp).abs() < 60
        });
        if dup {
            return;
        }
        self.calls.insert(0, entry);
        self.calls.truncate(30);
        save_json("calls.json", &self.calls);
    }

    pub fn filtered_apps(&self) -> Vec<(usize, &SearchApp)> {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.apps
            .iter()
            .enumerate()
            .filter(|(_, a)| q.is_empty() || a.name.to_ascii_lowercase().contains(&q))
            .take(5)
            .collect()
    }

    pub fn draw(
        &self,
        id: WinPanelId,
        dl: &mut DrawList,
        area: RectF,
        hits: &mut Vec<HitRegion>,
        cfg: &Config,
        hover: Option<(f32, f32)>,
    ) {
        let hov = |r: RectF| hover.is_some_and(|(x, y)| r.contains(x, y));
        match id {
            WinPanelId::Music => self.draw_music(dl, area, hits, &hov),
            WinPanelId::Search => self.draw_search(dl, area, hits, &hov),
            WinPanelId::Ai => self.draw_ai(dl, area, hits, cfg, &hov),
            WinPanelId::Calendar => self.draw_calendar(dl, area, hits, &hov),
            WinPanelId::Notes => self.draw_notes(dl, area, hits, &hov),
            WinPanelId::Widgets => self.draw_widgets(dl, area, hits, &hov),
            WinPanelId::Calls => self.draw_calls(dl, area, hits, &hov),
            WinPanelId::Tools => self.draw_tools(dl, area, hits, &hov),
            WinPanelId::TaskMgr => self.draw_taskmgr(dl, area, hits, &hov),
            WinPanelId::Clipboard => self.draw_clipboard(dl, area, hits, &hov),
            WinPanelId::Notifications => self.draw_notifications(dl, area, hits, &hov),
            WinPanelId::Controls => self.draw_controls(dl, area, hits, &hov),
            WinPanelId::Companion => self.draw_companion(dl, area, hits, &hov),
        }
    }

    fn draw_music<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        let art = RectF::new(area.x + 6.0, area.y + 8.0, 96.0, 96.0);
        dl.fill_round(art, 14.0, dl.theme.surface);
        dl.stroke_round(art, 14.0, dl.theme.border, 1.0);
        dl.text(art, "♫", TextStyle { size: 32.0, bold: true, color: dl.theme.accent, align: Align::Center, ..Default::default() });

        let info_x = art.x + art.w + 16.0;
        let info_w = (area.w - (info_x - area.x) - 8.0).max(160.0);
        let (title, artist, playing) = self
            .media
            .as_ref()
            .map(|m| (m.title.as_str(), m.artist.as_str(), m.playing))
            .unwrap_or(("Nothing playing on Windows", "Play media in Spotify, Chrome, or Media Player", false));

        dl.text(RectF::new(info_x, area.y + 12.0, info_w, 22.0), title, TextStyle { size: 15.0, bold: true, color: dl.theme.text, ..Default::default() });
        dl.text(RectF::new(info_x, area.y + 38.0, info_w, 18.0), artist, TextStyle { size: 12.0, color: dl.theme.muted, ..Default::default() });

        let by = area.y + 76.0;
        let bw = 54.0;
        let bh = 32.0;
        let btns = [
            (RectF::new(info_x, by, bw, bh), "⏮", Action::MusicPrev, false),
            (RectF::new(info_x + bw + 8.0, by, bw + 12.0, bh), if playing { "⏸" } else { "▶" }, Action::MusicPlayPause, true),
            (RectF::new(info_x + 2.0 * bw + 28.0, by, bw, bh), "⏭", Action::MusicNext, false),
            (RectF::new(info_x + 3.0 * bw + 36.0, by, bw, bh), "🔇", Action::MusicToggleMute, false),
        ];
        for (r, lbl, act, active) in btns {
            dl.button(r, lbl, active, hov(r));
            hits.push(HitRegion { rect: r, action: act });
        }
    }

    fn draw_search<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        let box_r = RectF::new(area.x, area.y + 2.0, area.w, 30.0);
        dl.fill_round(box_r, 8.0, dl.theme.surface);
        dl.stroke_round(box_r, 8.0, dl.theme.accent.with_alpha(0x70), 1.0);
        let txt = if self.search_query.is_empty() {
            "Type to search Windows apps & programs...".to_string()
        } else {
            self.search_query.clone()
        };
        dl.text(
            box_r.inset(6.0),
            txt,
            TextStyle {
                size: 12.5,
                color: if self.search_query.is_empty() { dl.theme.muted } else { dl.theme.text },
                ..Default::default()
            },
        );

        let matches = self.filtered_apps();
        if matches.is_empty() {
            let web_r = RectF::new(area.x, area.y + 44.0, area.w, 32.0);
            dl.button(web_r, &format!("Search web for \"{}\"", self.search_query.trim()), false, hov(web_r));
            hits.push(HitRegion { rect: web_r, action: Action::SearchWeb });
            return;
        }
        for (row_idx, (real_idx, app)) in matches.into_iter().enumerate() {
            let r = RectF::new(area.x, area.y + 40.0 + row_idx as f32 * 30.0, area.w, 26.0);
            dl.fill_round(r, 6.0, if hov(r) { dl.theme.surface_hover } else { dl.theme.surface });
            dl.text(RectF::new(r.x + 10.0, r.y, r.w - 20.0, r.h), &app.name, TextStyle { size: 12.0, bold: true, color: dl.theme.text, ..Default::default() });
            hits.push(HitRegion { rect: r, action: Action::SearchLaunch(real_idx) });
        }
    }

    fn draw_ai<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, cfg: &Config, hov: &F) {
        let cols = 2usize;
        let cw = (area.w - 10.0) / cols as f32;
        for (i, link) in cfg.ai.iter().take(6).enumerate() {
            let col = i % cols;
            let row = i / cols;
            let r = RectF::new(area.x + col as f32 * (cw + 10.0), area.y + 6.0 + row as f32 * 48.0, cw, 40.0);
            dl.button(r, &format!("✦  {}", link.name), false, hov(r));
            hits.push(HitRegion { rect: r, action: Action::OpenAi(i) });
        }
    }

    fn draw_calendar<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        let left_w = 250.0_f32.min(area.w * 0.45);
        let prev = RectF::new(area.x, area.y, 26.0, 22.0);
        let next = RectF::new(area.x + left_w - 26.0, area.y, 26.0, 22.0);
        dl.button(prev, "‹", false, hov(prev));
        dl.button(next, "›", false, hov(next));
        hits.push(HitRegion { rect: prev, action: Action::CalPrevMonth });
        hits.push(HitRegion { rect: next, action: Action::CalNextMonth });
        dl.text(
            RectF::new(area.x + 28.0, area.y, left_w - 56.0, 22.0),
            format!("{:04}-{:02}", self.cal_year, self.cal_month),
            TextStyle { size: 12.5, bold: true, color: dl.theme.text, align: Align::Center, ..Default::default() },
        );

        let days = days_in_month(self.cal_year, self.cal_month);
        let first_wd = NaiveDate::from_ymd_opt(self.cal_year, self.cal_month, 1)
            .map(|d| d.weekday().num_days_from_sunday())
            .unwrap_or(0);
        let cell_w = left_w / 7.0;
        let cell_h = 22.0;
        for d in 1..=days {
            let slot = first_wd + (d - 1);
            let col = slot % 7;
            let row = slot / 7;
            let r = RectF::new(area.x + col as f32 * cell_w + 1.0, area.y + 28.0 + row as f32 * cell_h, cell_w - 2.0, cell_h - 2.0);
            let sel = d == self.cal_selected_day;
            dl.button(r, &d.to_string(), sel, hov(r));
            hits.push(HitRegion { rect: r, action: Action::CalSelectDay(d) });
        }

        let rx = area.x + left_w + 14.0;
        let rw = (area.w - left_w - 14.0).max(160.0);
        let inp = RectF::new(rx, area.y, rw, 28.0);
        dl.fill_round(inp, 7.0, dl.theme.surface);
        dl.stroke_round(inp, 7.0, dl.theme.accent.with_alpha(0x70), 1.0);
        let txt = if self.cal_input.is_empty() {
            "Reminder: e.g. \"call mum 6pm\"".to_string()
        } else {
            self.cal_input.clone()
        };
        dl.text(inp.inset(5.0), txt, TextStyle { size: 11.5, color: if self.cal_input.is_empty() { dl.theme.muted } else { dl.theme.text }, ..Default::default() });

        for (i, rem) in self.reminders.iter().take(5).enumerate() {
            let row = RectF::new(rx, area.y + 36.0 + i as f32 * 28.0, rw, 24.0);
            dl.fill_round(row, 6.0, dl.theme.surface);
            dl.text(RectF::new(row.x + 8.0, row.y, row.w - 36.0, row.h), format!("{} · {}", rem.time_hm, rem.title), TextStyle { size: 11.0, color: dl.theme.text, ..Default::default() });
            let del = RectF::new(row.x + row.w - 24.0, row.y + 2.0, 20.0, 20.0);
            dl.button(del, "✕", false, hov(del));
            hits.push(HitRegion { rect: del, action: Action::CalDeleteReminder(i) });
        }
    }

    fn draw_notes<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        let clr = RectF::new(area.x + area.w - 64.0, area.y, 64.0, 22.0);
        dl.button(clr, "Clear", false, hov(clr));
        hits.push(HitRegion { rect: clr, action: Action::NotesClear });
        dl.text(RectF::new(area.x, area.y, area.w - 70.0, 22.0), "QUICK NOTES (Auto-saved)", TextStyle { size: 10.5, bold: true, color: dl.theme.accent, ..Default::default() });
        let body = RectF::new(area.x, area.y + 28.0, area.w, area.h - 32.0);
        dl.fill_round(body, 10.0, dl.theme.surface);
        let display = if self.notes.is_empty() {
            "Start typing here... your note is saved automatically."
        } else {
            &self.notes
        };
        dl.text(body.inset(10.0), display, TextStyle { size: 12.0, color: if self.notes.is_empty() { dl.theme.muted } else { dl.theme.text }, ellipsis: false, ..Default::default() });
    }

    fn draw_widgets<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        let w3 = (area.w - 16.0) / 3.0;
        let wx = RectF::new(area.x, area.y + 4.0, w3, area.h - 8.0);
        let dr = RectF::new(area.x + w3 + 8.0, area.y + 4.0, w3, area.h - 8.0);
        let tm = RectF::new(area.x + 2.0 * (w3 + 8.0), area.y + 4.0, w3, area.h - 8.0);

        for box_r in [wx, dr, tm] {
            dl.fill_round(box_r, 10.0, dl.theme.surface);
        }
        dl.text(RectF::new(wx.x + 10.0, wx.y + 8.0, wx.w - 20.0, 16.0), "WEATHER", TextStyle { size: 10.0, bold: true, color: dl.theme.accent, ..Default::default() });
        match &self.weather {
            Some(Ok(w)) => {
                dl.text(RectF::new(wx.x + 10.0, wx.y + 30.0, wx.w - 20.0, 32.0), format!("{:.0}°C", w.temp_c), TextStyle { size: 24.0, bold: true, color: dl.theme.text, ..Default::default() });
                dl.text(RectF::new(wx.x + 10.0, wx.y + 66.0, wx.w - 20.0, 16.0), &w.place, TextStyle { size: 12.0, bold: true, color: dl.theme.text, ..Default::default() });
                dl.text(RectF::new(wx.x + 10.0, wx.y + 84.0, wx.w - 20.0, 16.0), &w.desc, TextStyle { size: 11.0, color: dl.theme.muted, ..Default::default() });
            }
            Some(Err(e)) => dl.text(RectF::new(wx.x + 10.0, wx.y + 40.0, wx.w - 20.0, 40.0), e, TextStyle { size: 11.0, color: dl.theme.warn, ..Default::default() }),
            None => dl.text(RectF::new(wx.x + 10.0, wx.y + 40.0, wx.w - 20.0, 20.0), "Click Refresh", TextStyle { size: 11.5, color: dl.theme.muted, ..Default::default() }),
        }
        let ref_btn = RectF::new(wx.x + 10.0, wx.y + wx.h - 30.0, wx.w - 20.0, 22.0);
        dl.button(ref_btn, "Refresh", false, hov(ref_btn));
        hits.push(HitRegion { rect: ref_btn, action: Action::WidgetRefreshWeather });

        dl.text(RectF::new(dr.x + 10.0, dr.y + 8.0, dr.w - 20.0, 16.0), "DRIVES", TextStyle { size: 10.0, bold: true, color: dl.theme.accent, ..Default::default() });
        for (i, d) in self.drives.iter().take(4).enumerate() {
            let y = dr.y + 30.0 + i as f32 * 30.0;
            dl.text(RectF::new(dr.x + 10.0, y, dr.w - 20.0, 14.0), format!("{}  {:.0}/{:.0}G", d.mount, d.used_gb, d.total_gb), TextStyle { size: 10.5, color: dl.theme.text, ..Default::default() });
            let frac = if d.total_gb > 0.0 { (d.used_gb / d.total_gb) as f32 } else { 0.0 };
            dl.progress_bar(RectF::new(dr.x + 10.0, y + 16.0, dr.w - 20.0, 5.0), frac);
        }

        dl.text(RectF::new(tm.x + 10.0, tm.y + 8.0, tm.w - 20.0, 16.0), "TIMER", TextStyle { size: 10.0, bold: true, color: dl.theme.accent, ..Default::default() });
        dl.text(RectF::new(tm.x + 10.0, tm.y + 30.0, tm.w - 20.0, 34.0), format!("{:02}:{:02}", self.timer_rem_sec / 60, self.timer_rem_sec % 60), TextStyle { size: 24.0, bold: true, mono: true, color: dl.theme.text, align: Align::Center, ..Default::default() });
        for (idx, secs) in [60u64, 300, 900].iter().enumerate() {
            let pw = (tm.w - 28.0) / 3.0;
            let pr = RectF::new(tm.x + 10.0 + idx as f32 * (pw + 4.0), tm.y + 72.0, pw, 22.0);
            dl.button(pr, &format!("{}m", secs / 60), self.timer_total_sec == *secs, hov(pr));
            hits.push(HitRegion { rect: pr, action: Action::WidgetTimerPreset(*secs) });
        }
        let tog = RectF::new(tm.x + 10.0, tm.y + tm.h - 30.0, (tm.w - 24.0) / 2.0, 22.0);
        let rst = RectF::new(tog.x + tog.w + 4.0, tm.y + tm.h - 30.0, tog.w, 22.0);
        dl.button(tog, if self.timer_running { "Pause" } else { "Start" }, self.timer_running, hov(tog));
        dl.button(rst, "Reset", false, hov(rst));
        hits.push(HitRegion { rect: tog, action: Action::WidgetTimerToggle });
        hits.push(HitRegion { rect: rst, action: Action::WidgetTimerReset });
    }

    fn draw_calls<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        let sync_r = RectF::new(area.x + area.w - 134.0, area.y, 70.0, 26.0);
        let clr_r = RectF::new(area.x + area.w - 58.0, area.y, 58.0, 26.0);
        let dial_w = (area.w - 220.0).max(120.0);
        let inp_r = RectF::new(area.x, area.y, dial_w, 26.0);
        let call_r = RectF::new(inp_r.x + dial_w + 6.0, area.y, 68.0, 26.0);

        dl.fill_round(inp_r, 7.0, dl.theme.surface);
        dl.stroke_round(inp_r, 7.0, dl.theme.accent.with_alpha(0x70), 1.0);
        let dtxt = if self.dial_input.is_empty() { "Dial number..." } else { &self.dial_input };
        dl.text(inp_r.inset(5.0), dtxt, TextStyle { size: 11.5, color: if self.dial_input.is_empty() { dl.theme.muted } else { dl.theme.text }, ..Default::default() });
        dl.button(call_r, "Call", true, hov(call_r));
        dl.button(sync_r, "Sync", false, hov(sync_r));
        dl.button(clr_r, "Clear", false, hov(clr_r));
        hits.push(HitRegion { rect: call_r, action: Action::CallsDialInput });
        hits.push(HitRegion { rect: sync_r, action: Action::CallsSync });
        hits.push(HitRegion { rect: clr_r, action: Action::CallsClear });

        if self.calls.is_empty() {
            dl.text(RectF::new(area.x, area.y + 60.0, area.w, 24.0), "No recent calls yet — connect Android Companion or press Sync", TextStyle { size: 12.0, color: dl.theme.muted, align: Align::Center, ..Default::default() });
            return;
        }
        for (i, c) in self.calls.iter().take(5).enumerate() {
            let row = RectF::new(area.x, area.y + 34.0 + i as f32 * 28.0, area.w, 24.0);
            dl.fill_round(row, 6.0, dl.theme.surface);
            let arrow = match c.direction {
                BridgeCallDirection::Incoming => "↙",
                BridgeCallDirection::Outgoing => "↗",
                BridgeCallDirection::Missed => "✕",
            };
            dl.text(RectF::new(row.x + 8.0, row.y, row.w - 130.0, row.h), format!("{arrow} {} ({})", c.name, c.number), TextStyle { size: 11.5, color: dl.theme.text, ..Default::default() });
            let d_btn = RectF::new(row.x + row.w - 90.0, row.y + 2.0, 58.0, 20.0);
            let x_btn = RectF::new(row.x + row.w - 26.0, row.y + 2.0, 22.0, 20.0);
            dl.button(d_btn, "Dial", true, hov(d_btn));
            dl.button(x_btn, "✕", false, hov(x_btn));
            hits.push(HitRegion { rect: d_btn, action: Action::CallsDial(i) });
            hits.push(HitRegion { rect: x_btn, action: Action::CallsRemove(i) });
        }
    }

    fn draw_tools<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        let cap = RectF::new(area.x, area.y + 10.0, area.w, 40.0);
        dl.button(cap, "📷  Capture Fullscreen Screenshot (Ctrl+PrintScreen)", true, hov(cap));
        hits.push(HitRegion { rect: cap, action: Action::ToolScreenshotFull });
        dl.text(RectF::new(area.x, area.y + 62.0, area.w, 24.0), "Saved automatically into %LOCALAPPDATA%\\dynamic-perch\\screenshots", TextStyle { size: 11.5, color: dl.theme.muted, align: Align::Center, ..Default::default() });
    }

    fn draw_taskmgr<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        dl.text(RectF::new(area.x, area.y, area.w, 18.0), "RUNNING WINDOWS PROCESSES", TextStyle { size: 10.5, bold: true, color: dl.theme.accent, ..Default::default() });
        for (i, p) in self.procs.iter().take(6).enumerate() {
            let row = RectF::new(area.x, area.y + 24.0 + i as f32 * 26.0, area.w, 22.0);
            dl.fill_round(row, 6.0, dl.theme.surface);
            dl.text(RectF::new(row.x + 8.0, row.y, row.w - 70.0, row.h), format!("{} (PID {})", p.name, p.pid), TextStyle { size: 11.0, color: dl.theme.text, ..Default::default() });
            let k_btn = RectF::new(row.x + row.w - 50.0, row.y + 1.0, 46.0, 20.0);
            dl.button(k_btn, "End", false, hov(k_btn));
            hits.push(HitRegion { rect: k_btn, action: Action::TaskKill(p.pid) });
        }
    }

    fn draw_clipboard<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        let clr = RectF::new(area.x + area.w - 64.0, area.y, 64.0, 20.0);
        dl.button(clr, "Clear", false, hov(clr));
        hits.push(HitRegion { rect: clr, action: Action::ClipClear });
        dl.text(RectF::new(area.x, area.y, area.w - 70.0, 20.0), "CLIPBOARD HISTORY", TextStyle { size: 10.5, bold: true, color: dl.theme.accent, ..Default::default() });
        for (i, item) in self.clipboard.iter().take(5).enumerate() {
            let row = RectF::new(area.x, area.y + 26.0 + i as f32 * 28.0, area.w, 24.0);
            dl.fill_round(row, 6.0, if hov(row) { dl.theme.surface_hover } else { dl.theme.surface });
            dl.text(RectF::new(row.x + 8.0, row.y, row.w - 16.0, row.h), item.replace('\n', " "), TextStyle { size: 11.5, color: dl.theme.text, ..Default::default() });
            hits.push(HitRegion { rect: row, action: Action::ClipCopy(i) });
        }
    }

    fn draw_notifications<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        let clr = RectF::new(area.x + area.w - 76.0, area.y, 76.0, 20.0);
        dl.button(clr, "Clear All", false, hov(clr));
        hits.push(HitRegion { rect: clr, action: Action::NotifClearAll });
        dl.text(RectF::new(area.x, area.y, area.w - 84.0, 20.0), "NOTIFICATIONS", TextStyle { size: 10.5, bold: true, color: dl.theme.accent, ..Default::default() });
        if self.notifications.is_empty() {
            dl.text(RectF::new(area.x, area.y + 56.0, area.w, 24.0), "All caught up", TextStyle { size: 12.0, color: dl.theme.muted, align: Align::Center, ..Default::default() });
            return;
        }
        for (i, n) in self.notifications.iter().take(4).enumerate() {
            let row = RectF::new(area.x, area.y + 26.0 + i as f32 * 34.0, area.w, 30.0);
            dl.fill_round(row, 7.0, dl.theme.surface);
            dl.text(RectF::new(row.x + 8.0, row.y + 2.0, row.w - 36.0, 14.0), format!("{} · {}", n.app, n.summary), TextStyle { size: 11.0, bold: true, color: dl.theme.text, ..Default::default() });
            dl.text(RectF::new(row.x + 8.0, row.y + 15.0, row.w - 36.0, 12.0), &n.body, TextStyle { size: 10.0, color: dl.theme.muted, ..Default::default() });
            let d = RectF::new(row.x + row.w - 24.0, row.y + 5.0, 20.0, 20.0);
            dl.button(d, "✕", false, hov(d));
            hits.push(HitRegion { rect: d, action: Action::NotifDismiss(n.id) });
        }
    }

    fn draw_controls<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        let bw = (area.w - 18.0) / 4.0;
        let items = [
            ("Vol -", Action::CtlVolDown, false),
            ("Vol +", Action::CtlVolUp, false),
            ("Mute", Action::CtlToggleMute, false),
            ("Night Light", Action::CtlToggleNightLight, self.night_light),
        ];
        for (i, (lbl, act, on)) in items.into_iter().enumerate() {
            let r = RectF::new(area.x + i as f32 * (bw + 6.0), area.y + 14.0, bw, 54.0);
            dl.button(r, lbl, on, hov(r));
            hits.push(HitRegion { rect: r, action: act });
        }
    }

    fn draw_companion<F: Fn(RectF) -> bool>(&self, dl: &mut DrawList, area: RectF, hits: &mut Vec<HitRegion>, hov: &F) {
        dl.text(RectF::new(area.x, area.y, area.w - 84.0, 20.0), &self.companion_status, TextStyle { size: 11.5, bold: true, color: dl.theme.accent, ..Default::default() });
        let ref_b = RectF::new(area.x + area.w - 78.0, area.y, 78.0, 22.0);
        dl.button(ref_b, "Refresh", false, hov(ref_b));
        hits.push(HitRegion { rect: ref_b, action: Action::CompanionRefresh });

        if let Some(c) = self.companions.first() {
            let bat = c.battery.map(|b| format!("{b}%")).unwrap_or_else(|| "Connected".into());
            dl.text(RectF::new(area.x, area.y + 28.0, area.w, 22.0), format!("{} ({bat}) · {}", c.device_name, c.peer_addr), TextStyle { size: 12.5, bold: true, color: dl.theme.text, ..Default::default() });
            let bw = (area.w - 16.0) / 3.0;
            let btns = [
                ("Ring Phone", Action::CompanionRing),
                ("Send Clipboard", Action::CompanionSendClipboard),
                ("Clear Alerts", Action::CompanionClearNotifications),
            ];
            for (i, (lbl, act)) in btns.into_iter().enumerate() {
                let r = RectF::new(area.x + i as f32 * (bw + 8.0), area.y + 62.0, bw, 32.0);
                dl.button(r, lbl, false, hov(r));
                hits.push(HitRegion { rect: r, action: act });
            }
        } else {
            dl.text(
                RectF::new(area.x, area.y + 44.0, area.w, 40.0),
                "Open the Dynamic Perch Android app, enter this PC's LAN IP (port 47470) and the pairing token from config.toml.",
                TextStyle { size: 11.5, color: dl.theme.muted, ellipsis: false, ..Default::default() },
            );
        }
    }
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    let next_m = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let start = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_default();
    let end = NaiveDate::from_ymd_opt(next_m.0, next_m.1, 1).unwrap_or(start);
    (end - start).num_days().max(28) as u32
}

/// Natural-language reminder parser (e.g. "call mum 6pm", "dentist tomorrow 9:30", "tea in 5 min").
pub fn parse_reminder(raw: &str, selected_ymd: &str) -> Option<ReminderItem> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let now = Local::now();
    let low = text.to_ascii_lowercase();
    if let Some(pos) = low.rfind(" in ") {
        let rest = low[pos + 4..].trim();
        let mins: i64 = rest.split_whitespace().next()?.parse().ok()?;
        let due = now + ChronoDur::minutes(mins.max(1));
        return Some(ReminderItem {
            title: text[..pos].trim().to_string(),
            date_ymd: due.format("%Y-%m-%d").to_string(),
            time_hm: due.format("%I:%M %p").to_string(),
            due_epoch: due.timestamp(),
        });
    }
    let base_date = if low.contains("tomorrow") {
        now.date_naive() + ChronoDur::days(1)
    } else {
        NaiveDate::parse_from_str(selected_ymd, "%Y-%m-%d").unwrap_or_else(|_| now.date_naive())
    };
    let (hour, min, title) = parse_trailing_time(text).unwrap_or((9, 0, text.to_string()));
    let naive_dt = base_date.and_hms_opt(hour, min, 0)?;
    let due = Local.from_local_datetime(&naive_dt).single().unwrap_or(now);
    Some(ReminderItem {
        title: if title.is_empty() { text.to_string() } else { title },
        date_ymd: due.format("%Y-%m-%d").to_string(),
        time_hm: due.format("%I:%M %p").to_string(),
        due_epoch: due.timestamp(),
    })
}

fn parse_trailing_time(text: &str) -> Option<(u32, u32, String)> {
    let mut parts: Vec<&str> = text.split_whitespace().collect();
    let last = parts.pop()?.to_ascii_lowercase();
    let is_pm = last.ends_with("pm");
    let is_am = last.ends_with("am");
    let core = last.trim_end_matches("pm").trim_end_matches("am");
    let (mut h, m) = if let Some((hs, ms)) = core.split_once(':') {
        (hs.parse::<u32>().ok()?, ms.parse::<u32>().ok()?)
    } else {
        (core.parse::<u32>().ok()?, 0)
    };
    if is_pm && h < 12 {
        h += 12;
    } else if is_am && h == 12 {
        h = 0;
    }
    if h >= 24 || m >= 60 {
        return None;
    }
    Some((h, m, parts.join(" ")))
}

pub fn query_open_meteo(place: &str) -> Result<WeatherReport, String> {
    let q = if place.trim().is_empty() || place.eq_ignore_ascii_case("auto") {
        "London"
    } else {
        place.trim()
    };
    let geo_url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&format=json",
        q.replace(' ', "+")
    );
    let geo: serde_json::Value = ureq::get(&geo_url).call().map_err(|e| e.to_string())?.into_json().map_err(|e| e.to_string())?;
    let first = geo["results"].get(0).ok_or_else(|| format!("Place not found: {q}"))?;
    let lat = first["latitude"].as_f64().ok_or("Missing lat")?;
    let lon = first["longitude"].as_f64().ok_or("Missing lon")?;
    let name = first["name"].as_str().unwrap_or(q).to_string();

    let wx_url = format!("https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code");
    let wx: serde_json::Value = ureq::get(&wx_url).call().map_err(|e| e.to_string())?.into_json().map_err(|e| e.to_string())?;
    let temp = wx["current"]["temperature_2m"].as_f64().unwrap_or(0.0) as f32;
    let code = wx["current"]["weather_code"].as_u64().unwrap_or(0);
    let desc = match code {
        0 => "Clear",
        1..=3 => "Partly cloudy",
        45 | 48 => "Fog",
        51..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        95..=99 => "Thunderstorm",
        _ => "Cloudy",
    }.to_string();
    Ok(WeatherReport { place: name, temp_c: temp, desc })
}

pub fn clean_dial_number(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_digit() || matches!(c, '+' | '*' | '#')).collect()
}

pub fn open_url_in_browser(url: &str) {
    if !dynamic_perch_core::config::is_safe_http_url(url) {
        return;
    }
    #[cfg(windows)]
    crate::platform_win::shell_open_url(url.trim());
    #[cfg(not(windows))]
    let _ = Command::new("xdg-open").arg(url.trim()).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminder_parser_handles_in_minutes_and_pm() {
        let r1 = parse_reminder("tea in 5 min", "2026-12-17").unwrap();
        assert_eq!(r1.title, "tea");
        let r2 = parse_reminder("call mum 6pm", "2026-12-17").unwrap();
        assert_eq!(r2.title, "call mum");
        assert!(r2.time_hm.contains("06:00 PM"));
    }
}
