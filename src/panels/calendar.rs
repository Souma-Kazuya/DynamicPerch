//! Calendar & Reminders panel with natural-language parsing, day dots, and `.ics` feed sync.

use std::collections::HashSet;
use std::process::Command;

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Weekday};
use gtk4::gdk;
use serde::{Deserialize, Serialize};

use crate::events::{AppEvent, CalEvent, EventSender, PopupKind};
use crate::kept;
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reminder {
    pub text: String,
    pub due_epoch: i64,
    pub fired: bool,
}

pub struct CalendarPanel {
    year: i32,
    month: u32,
    selected_day: u32,
    input: String,
    reminders: Vec<Reminder>,
    events: Vec<CalEvent>,
    alerted_events: HashSet<String>,
    feed_tick: u32,
    tx: Option<EventSender>,
    alert_10m: bool,
}

impl CalendarPanel {
    pub fn new(tx: EventSender, alert_10m: bool) -> Self {
        let now = Local::now();
        let reminders = kept::load_json("reminders.json");
        Self {
            year: now.year(),
            month: now.month(),
            selected_day: now.day(),
            input: String::new(),
            reminders,
            events: Vec::new(),
            alerted_events: HashSet::new(),
            feed_tick: 0,
            tx: Some(tx),
            alert_10m,
        }
    }

    fn save(&self) {
        kept::save_json("reminders.json", &self.reminders);
    }

    pub fn fetch_feeds(feeds: &[crate::config::CalendarFeed], tx: &EventSender) {
        if feeds.is_empty() {
            return;
        }
        let feeds = feeds.to_vec();
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut all = Vec::new();
            for (idx, f) in feeds.iter().enumerate() {
                if let Ok(resp) = ureq::get(&f.url).call() {
                    if let Ok(body) = resp.into_string() {
                        all.extend(parse_ics(&body, idx));
                    }
                }
            }
            tx.send(AppEvent::CalendarEvents(all));
        });
    }

    pub fn check_due(&mut self, alert_10m: bool, tx: &EventSender) -> bool {
        let now = Local::now().timestamp();
        let mut changed = false;
        for r in &mut self.reminders {
            if !r.fired && r.due_epoch <= now {
                r.fired = true;
                changed = true;
                let _ = Command::new("notify-send").args(["Dynamic Perch Reminder", &r.text]).spawn();
                tx.send(AppEvent::Popup(PopupKind::Notice {
                    icon: "◫".into(),
                    title: "Reminder".into(),
                    body: r.text.clone(),
                }));
            }
        }
        // Clean up fired reminders older than 7 days
        self.reminders.retain(|r| !r.fired || (now - r.due_epoch) < 7 * 86400);
        if changed {
            self.save();
        }
        if alert_10m {
            for ev in &self.events {
                let diff = ev.start_epoch - now;
                if diff > 0 && diff <= 600 {
                    let key = format!("{}:{}", ev.start_epoch, ev.summary);
                    if self.alerted_events.insert(key) {
                        tx.send(AppEvent::Popup(PopupKind::Notice {
                            icon: "◫".into(),
                            title: format!("Event in {} min", (diff / 60).max(1)),
                            body: ev.summary.clone(),
                        }));
                    }
                }
            }
        }
        changed
    }
}

fn parse_ics(body: &str, feed_idx: usize) -> Vec<CalEvent> {
    let mut out = Vec::new();
    let mut in_ev = false;
    let mut summary = String::new();
    let mut dtstart = String::new();
    for line in body.lines() {
        let l = line.trim();
        if l == "BEGIN:VEVENT" {
            in_ev = true;
            summary.clear();
            dtstart.clear();
        } else if l == "END:VEVENT" {
            in_ev = false;
            if let Some((ymd, hm, epoch)) = parse_ics_dt(&dtstart) {
                if !summary.is_empty() {
                    out.push(CalEvent { date_ymd: ymd, time_hm: hm, summary: summary.clone(), start_epoch: epoch, feed_idx });
                }
            }
        } else if in_ev {
            if let Some(v) = l.strip_prefix("SUMMARY:") {
                summary = v.to_string();
            } else if l.starts_with("DTSTART") {
                if let Some((_, v)) = l.split_once(':') {
                    dtstart = v.trim().to_string();
                }
            }
        }
    }
    out
}

fn parse_ics_dt(s: &str) -> Option<(String, String, i64)> {
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 8 {
        return None;
    }
    let y: i32 = digits[0..4].parse().ok()?;
    let m: u32 = digits[4..6].parse().ok()?;
    let d: u32 = digits[6..8].parse().ok()?;
    let hh: u32 = digits.get(8..10).and_then(|x| x.parse().ok()).unwrap_or(9);
    let mm: u32 = digits.get(10..12).and_then(|x| x.parse().ok()).unwrap_or(0);
    let date = NaiveDate::from_ymd_opt(y, m, d)?;
    let time = NaiveTime::from_hms_opt(hh, mm, 0)?;
    let dt = date.and_time(time);
    let local = Local.from_local_datetime(&dt).single()?;
    Some((
        date.format("%Y-%m-%d").to_string(),
        local.format("%-I:%M %p").to_string(),
        local.timestamp(),
    ))
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    };
    next.unwrap().signed_duration_since(NaiveDate::from_ymd_opt(year, month, 1).unwrap()).num_days() as u32
}

fn parse_weekday(tok: &str) -> Option<Weekday> {
    match tok.to_lowercase().as_str() {
        "monday" | "mon" => Some(Weekday::Mon),
        "tuesday" | "tue" => Some(Weekday::Tue),
        "wednesday" | "wed" => Some(Weekday::Wed),
        "thursday" | "thu" => Some(Weekday::Thu),
        "friday" | "fri" => Some(Weekday::Fri),
        "saturday" | "sat" => Some(Weekday::Sat),
        "sunday" | "sun" => Some(Weekday::Sun),
        _ => None,
    }
}

pub fn parse_reminder(raw: &str, selected: NaiveDate) -> Option<(String, i64, String)> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_lowercase();
    let now = Local::now();

    if let Some(idx) = lower.rfind(" in ") {
        let tail = lower[idx + 4..].trim();
        let num_str: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(mins) = num_str.parse::<i64>() {
            let mins = mins.max(1);
            let due = now + Duration::minutes(mins);
            let label = s[..idx].trim();
            return Some((
                if label.is_empty() { s.to_string() } else { label.to_string() },
                due.timestamp(),
                format!("in {mins} minute(s) ({})", due.format("%-I:%M %p")),
            ));
        }
    }

    let tokens: Vec<&str> = s.split_whitespace().collect();
    if let Some(last) = tokens.last() {
        if let Some(t) = parse_time_token(last) {
            let mut date = selected;
            let mut day_desc = if date == now.date_naive() {
                "today".to_string()
            } else {
                date.format("%b %d").to_string()
            };
            if lower.contains("tomorrow") {
                date = now.date_naive() + Duration::days(1);
                day_desc = "tomorrow".into();
            } else if let Some(wd) = tokens.iter().find_map(|tok| parse_weekday(tok)) {
                let mut d = now.date_naive() + Duration::days(1);
                while d.weekday() != wd {
                    d += Duration::days(1);
                }
                date = d;
                day_desc = format!("next {}", d.format("%A"));
            }
            let dt = date.and_time(t);
            let local_dt = Local.from_local_datetime(&dt).single().unwrap_or(now);
            let text = tokens[..tokens.len() - 1].join(" ");
            return Some((
                if text.is_empty() { s.to_string() } else { text },
                local_dt.timestamp(),
                format!("{day_desc} at {}", local_dt.format("%-I:%M %p")),
            ));
        }
    }

    let due = now + Duration::hours(1);
    Some((s.to_string(), due.timestamp(), format!("in 1 hour ({})", due.format("%-I:%M %p"))))
}

fn parse_time_token(tok: &str) -> Option<NaiveTime> {
    let t = tok.to_lowercase();
    let (core, pm, am) = if let Some(c) = t.strip_suffix("pm") {
        (c, true, false)
    } else if let Some(c) = t.strip_suffix("am") {
        (c, false, true)
    } else {
        (t.as_str(), false, false)
    };
    let (h_str, m_str) = core.split_once(':').unwrap_or((core, "0"));
    let mut h: u32 = h_str.parse().ok()?;
    let m: u32 = m_str.parse().ok()?;
    if pm && h < 12 {
        h += 12;
    } else if am && h == 12 {
        h = 0;
    }
    NaiveTime::from_hms_opt(h, m, 0)
}

impl Panel for CalendarPanel {
    fn id(&self) -> PanelId {
        PanelId::Calendar
    }

    fn on_open(&mut self, ctx: &mut Ctx) {
        self.tx = Some(ctx.tx.clone());
        self.alert_10m = ctx.cfg.general.calendar_alert_10m;
        if self.events.is_empty() && !ctx.cfg.calendars.is_empty() {
            Self::fetch_feeds(&ctx.cfg.calendars, ctx.tx);
        }
    }

    fn tick_1s(&mut self) -> bool {
        self.feed_tick = self.feed_tick.wrapping_add(1);
        if let Some(tx) = self.tx.clone() {
            return self.check_due(self.alert_10m, &tx);
        }
        false
    }

    fn holds_open(&self) -> bool {
        !self.input.is_empty()
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let cal_w = 240.0;
        let first = NaiveDate::from_ymd_opt(self.year, self.month, 1).unwrap();
        let month_name = first.format("%B %Y").to_string();

        let prev = RectF::new(area.x, area.y, 24.0, 22.0);
        let next = RectF::new(area.x + cal_w - 24.0, area.y, 24.0, 22.0);
        p.button(prev, "‹", false, ctx.hover.is_some_and(|(x, y)| prev.contains(x, y)));
        p.button(next, "›", false, ctx.hover.is_some_and(|(x, y)| next.contains(x, y)));
        hits.push(HitRegion { rect: prev, action: Action::CalPrevMonth, drag: false });
        hits.push(HitRegion { rect: next, action: Action::CalNextMonth, drag: false });

        p.text(
            RectF::new(area.x + 28.0, area.y, cal_w - 56.0, 22.0),
            &month_name,
            TextStyle { size: 13.0, bold: true, color: p.theme.text, align: Align::Center, ..Default::default() },
        );

        let dows = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
        let cell_w = cal_w / 7.0;
        for (i, d) in dows.iter().enumerate() {
            p.text(
                RectF::new(area.x + i as f32 * cell_w, area.y + 26.0, cell_w, 16.0),
                d,
                TextStyle { size: 10.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
            );
        }

        let start_col = first.weekday().num_days_from_monday() as usize;
        let total = days_in_month(self.year, self.month);
        let today = Local::now().date_naive();

        for day in 1..=total {
            let slot = start_col + (day - 1) as usize;
            let col = slot % 7;
            let row = slot / 7;
            let r = RectF::new(area.x + col as f32 * cell_w, area.y + 44.0 + row as f32 * 24.0, cell_w, 22.0);
            let is_today = today.year() == self.year && today.month() == self.month && today.day() == day;
            let is_sel = self.selected_day == day;
            if is_sel {
                p.fill_round(r.inset(2.0), 6.0, p.theme.accent.with_alpha(0x55));
            } else if is_today {
                p.stroke_round(r.inset(2.0), 6.0, p.theme.accent, 1.0);
            }
            p.text(
                r,
                &day.to_string(),
                TextStyle {
                    size: 11.0,
                    bold: is_today || is_sel,
                    color: if is_sel { p.theme.text } else { p.theme.muted },
                    align: Align::Center,
                    ..Default::default()
                },
            );

            // Dot if this day has any reminder or event
            let ymd = format!("{:04}-{:02}-{:02}", self.year, self.month, day);
            let has_rem = self.reminders.iter().any(|rem| {
                !rem.fired && Local.timestamp_opt(rem.due_epoch, 0).single().is_some_and(|dt| dt.format("%Y-%m-%d").to_string() == ymd)
            });
            let has_ev = self.events.iter().any(|ev| ev.date_ymd == ymd);
            if has_rem || has_ev {
                p.circle(r.x + r.w / 2.0, r.y + r.h - 2.0, 2.0, p.theme.accent);
            }

            hits.push(HitRegion { rect: r, action: Action::CalSelectDay(day), drag: false });
        }

        // Right side: Understood preview + input + reminders & events
        let rx = area.x + cal_w + 18.0;
        let rw = (area.w - cal_w - 18.0).max(160.0);
        let sel = NaiveDate::from_ymd_opt(self.year, self.month, self.selected_day).unwrap_or_else(|| Local::now().date_naive());
        let understood = parse_reminder(&self.input, sel)
            .map(|(_, _, desc)| format!("Understood: {desc}"))
            .unwrap_or_else(|| "e.g. \"call mum 6pm\", \"tea in 5 min\"".into());
        p.text(
            RectF::new(rx, area.y, rw, 16.0),
            &understood,
            TextStyle { size: 10.5, color: if self.input.is_empty() { p.theme.muted } else { p.theme.accent }, ..Default::default() },
        );

        let input_r = RectF::new(rx, area.y + 18.0, rw, 28.0);
        p.fill_round(input_r, 8.0, p.theme.surface);
        p.stroke_round(input_r, 8.0, p.theme.border, 1.0);
        let hint = if self.input.is_empty() { "Type reminder + Enter..." } else { &self.input };
        p.text(
            RectF::new(input_r.x + 10.0, input_r.y, input_r.w - 20.0, input_r.h),
            hint,
            TextStyle { size: 12.0, color: if self.input.is_empty() { p.theme.muted } else { p.theme.text }, ..Default::default() },
        );

        let mut ry = area.y + 52.0;
        let sel_ymd = sel.format("%Y-%m-%d").to_string();
        for ev in self.events.iter().filter(|e| e.date_ymd == sel_ymd).take(2) {
            let row = RectF::new(rx, ry, rw, 24.0);
            let col = ctx.cfg.calendars.get(ev.feed_idx).map(|f| f.color).unwrap_or(p.theme.accent);
            p.fill_round(row, 6.0, col.with_alpha(0x30));
            p.text(
                RectF::new(row.x + 8.0, row.y, rw - 72.0, row.h),
                &ev.summary,
                TextStyle { size: 11.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            p.text(
                RectF::new(row.x + rw - 66.0, row.y, 58.0, row.h),
                &ev.time_hm,
                TextStyle { size: 10.5, mono: true, color: col, align: Align::Right, ..Default::default() },
            );
            ry += 28.0;
        }

        let active: Vec<(usize, &Reminder)> = self.reminders.iter().enumerate().filter(|(_, r)| !r.fired).take(4).collect();
        if active.is_empty() && ry == area.y + 52.0 {
            p.text(
                RectF::new(rx, ry + 12.0, rw, 20.0),
                "No upcoming reminders",
                TextStyle { size: 12.0, color: p.theme.muted, ..Default::default() },
            );
        } else {
            for (idx, rem) in active {
                if ry + 26.0 > area.y + area.h {
                    break;
                }
                let row = RectF::new(rx, ry, rw, 24.0);
                p.fill_round(row, 8.0, p.theme.surface);
                let dt = Local.timestamp_opt(rem.due_epoch, 0).single().map(|d| d.format("%-I:%M %p").to_string()).unwrap_or_default();
                p.text(
                    RectF::new(row.x + 8.0, row.y, rw - 82.0, row.h),
                    &rem.text,
                    TextStyle { size: 12.0, color: p.theme.text, ..Default::default() },
                );
                p.text(
                    RectF::new(row.x + rw - 78.0, row.y, 56.0, row.h),
                    &dt,
                    TextStyle { size: 10.5, mono: true, color: p.theme.accent, align: Align::Right, ..Default::default() },
                );
                let del = RectF::new(row.x + rw - 20.0, row.y + 2.0, 18.0, 20.0);
                p.text(del, "✕", TextStyle { size: 11.0, color: p.theme.muted, align: Align::Center, ..Default::default() });
                hits.push(HitRegion { rect: del, action: Action::CalDeleteReminder(idx), drag: false });
                ry += 28.0;
            }
        }
    }

    fn on_action(&mut self, a: &Action, _ctx: &mut Ctx) -> bool {
        match a {
            Action::CalPrevMonth => {
                if self.month == 1 { self.year -= 1; self.month = 12; } else { self.month -= 1; }
                self.selected_day = self.selected_day.min(days_in_month(self.year, self.month));
                true
            }
            Action::CalNextMonth => {
                if self.month == 12 { self.year += 1; self.month = 1; } else { self.month += 1; }
                self.selected_day = self.selected_day.min(days_in_month(self.year, self.month));
                true
            }
            Action::CalSelectDay(d) => {
                self.selected_day = *d;
                true
            }
            Action::CalDeleteReminder(idx) => {
                if *idx < self.reminders.len() {
                    self.reminders.remove(*idx);
                    self.save();
                }
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, e: &AppEvent, ctx: &mut Ctx) -> bool {
        match e {
            AppEvent::CalendarEvents(evs) => {
                self.events = evs.clone();
                true
            }
            AppEvent::ConfigUpdated(cfg) => {
                self.tx = Some(ctx.tx.clone());
                self.alert_10m = cfg.general.calendar_alert_10m;
                Self::fetch_feeds(&cfg.calendars, ctx.tx);
                false
            }
            _ => false,
        }
    }

    fn on_key(&mut self, key: gdk::Key, ch: Option<char>, _mods: gdk::ModifierType, _ctx: &mut Ctx) -> bool {
        if key == gdk::Key::BackSpace {
            self.input.pop();
            return true;
        }
        if key == gdk::Key::Return || key == gdk::Key::KP_Enter {
            let sel = NaiveDate::from_ymd_opt(self.year, self.month, self.selected_day).unwrap_or_else(|| Local::now().date_naive());
            if let Some((text, due_epoch, _)) = parse_reminder(&self.input, sel) {
                self.reminders.push(Reminder { text, due_epoch, fired: false });
                self.save();
                self.input.clear();
                return true;
            }
            return false;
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
