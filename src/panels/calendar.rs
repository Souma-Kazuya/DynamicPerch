//! Calendar & Reminders panel with natural-language time parsing.

use std::process::Command;

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone};
use gtk4::gdk;
use serde::{Deserialize, Serialize};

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
}

impl CalendarPanel {
    pub fn new() -> Self {
        let now = Local::now();
        let reminders = kept::load_json("reminders.json");
        Self {
            year: now.year(),
            month: now.month(),
            selected_day: now.day(),
            input: String::new(),
            reminders,
        }
    }

    fn save(&self) {
        kept::save_json("reminders.json", &self.reminders);
    }

    pub fn check_due_reminders(&mut self) -> bool {
        let now = Local::now().timestamp();
        let mut changed = false;
        for r in &mut self.reminders {
            if !r.fired && r.due_epoch <= now {
                r.fired = true;
                changed = true;
                let _ = Command::new("notify-send")
                    .args(["Dynamic Perch Reminder", &r.text])
                    .spawn();
            }
        }
        if changed {
            self.save();
        }
        changed
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    };
    next.unwrap().signed_duration_since(NaiveDate::from_ymd_opt(year, month, 1).unwrap()).num_days() as u32
}

/// Simple natural-language reminder parser:
/// - "tea in 5 min" / "in 10m"
/// - "call mum 6pm" / "9:30am" / "18:00"
pub fn parse_reminder(raw: &str, selected: NaiveDate) -> Option<(String, i64)> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_lowercase();
    let now = Local::now();

    // "in N min" / "in N m"
    if let Some(idx) = lower.rfind(" in ") {
        let tail = lower[idx + 4..].trim();
        let num_str: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(mins) = num_str.parse::<i64>() {
            let due = now + Duration::minutes(mins.max(1));
            let label = s[..idx].trim();
            return Some((if label.is_empty() { s.to_string() } else { label.to_string() }, due.timestamp()));
        }
    }

    // Trailing time token like "6pm", "9:30am", "18:00"
    let tokens: Vec<&str> = s.split_whitespace().collect();
    if let Some(last) = tokens.last() {
        if let Some(t) = parse_time_token(last) {
            let mut date = selected;
            if lower.contains("tomorrow") {
                date = now.date_naive() + Duration::days(1);
            }
            let dt = date.and_time(t);
            let local_dt = Local.from_local_datetime(&dt).single().unwrap_or(now);
            let text = tokens[..tokens.len() - 1].join(" ");
            return Some((if text.is_empty() { s.to_string() } else { text }, local_dt.timestamp()));
        }
    }

    // Fallback: 1 hour from now
    Some((s.to_string(), (now + Duration::hours(1)).timestamp()))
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

    fn on_open(&mut self, _ctx: &mut Ctx) {}

    fn holds_open(&self) -> bool {
        !self.input.is_empty()
    }

    fn tick_1s(&mut self) -> bool {
        self.check_due_reminders()
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let cal_w = 240.0;
        let first = NaiveDate::from_ymd_opt(self.year, self.month, 1).unwrap();
        let month_name = first.format("%B %Y").to_string();

        // Month header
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
            hits.push(HitRegion { rect: r, action: Action::CalSelectDay(day), drag: false });
        }

        // Right side: Reminders
        let rx = area.x + cal_w + 18.0;
        let rw = (area.w - cal_w - 18.0).max(160.0);
        let input_r = RectF::new(rx, area.y, rw, 30.0);
        p.fill_round(input_r, 8.0, p.theme.surface);
        p.stroke_round(input_r, 8.0, p.theme.border, 1.0);
        let hint = if self.input.is_empty() { "Add: \"tea in 5 min\" + Enter" } else { &self.input };
        p.text(
            RectF::new(input_r.x + 10.0, input_r.y, input_r.w - 20.0, input_r.h),
            hint,
            TextStyle { size: 12.0, color: if self.input.is_empty() { p.theme.muted } else { p.theme.text }, ..Default::default() },
        );

        let mut ry = area.y + 38.0;
        let active: Vec<(usize, &Reminder)> = self.reminders.iter().enumerate().filter(|(_, r)| !r.fired).take(5).collect();
        if active.is_empty() {
            p.text(
                RectF::new(rx, ry + 12.0, rw, 20.0),
                "No upcoming reminders",
                TextStyle { size: 12.0, color: p.theme.muted, ..Default::default() },
            );
        } else {
            for (idx, rem) in active {
                let row = RectF::new(rx, ry, rw, 26.0);
                p.fill_round(row, 8.0, p.theme.surface);
                let dt = Local.timestamp_opt(rem.due_epoch, 0).single().map(|d| d.format("%-I:%M %p").to_string()).unwrap_or_default();
                p.text(
                    RectF::new(row.x + 8.0, row.y, rw - 66.0, row.h),
                    &rem.text,
                    TextStyle { size: 12.0, color: p.theme.text, ..Default::default() },
                );
                p.text(
                    RectF::new(row.x + rw - 62.0, row.y, 40.0, row.h),
                    &dt,
                    TextStyle { size: 11.0, mono: true, color: p.theme.accent, align: Align::Right, ..Default::default() },
                );
                let del = RectF::new(row.x + rw - 20.0, row.y + 3.0, 18.0, 20.0);
                p.text(del, "✕", TextStyle { size: 11.0, color: p.theme.muted, align: Align::Center, ..Default::default() });
                hits.push(HitRegion { rect: del, action: Action::CalDeleteReminder(idx), drag: false });
                ry += 30.0;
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

    fn on_key(&mut self, key: gdk::Key, ch: Option<char>, _ctx: &mut Ctx) -> bool {
        if key == gdk::Key::BackSpace {
            self.input.pop();
            return true;
        }
        if key == gdk::Key::Return || key == gdk::Key::KP_Enter {
            let sel = NaiveDate::from_ymd_opt(self.year, self.month, self.selected_day).unwrap_or_else(|| Local::now().date_naive());
            if let Some((text, due_epoch)) = parse_reminder(&self.input, sel) {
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
