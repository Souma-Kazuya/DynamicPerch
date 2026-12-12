//! Widgets panel: Open-Meteo Weather, Disk Drives (`/proc/mounts` + `statvfs`), and Timer.

use std::ffi::CString;
use std::process::Command;
use std::time::Instant;

use gtk4::gdk;

use crate::events::{AppEvent, EventSender, WeatherReport};
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

struct DriveInfo {
    mount: String,
    used_gb: f64,
    total_gb: f64,
}

pub struct WidgetsPanel {
    place: String,
    editing_place: bool,
    place_input: String,
    weather: Option<Result<WeatherReport, String>>,
    drives: Vec<DriveInfo>,
    timer_total_sec: u64,
    timer_rem_sec: u64,
    timer_running: bool,
    last_tick: Instant,
}

impl WidgetsPanel {
    pub fn new(place: &str) -> Self {
        Self {
            place: place.to_string(),
            editing_place: false,
            place_input: place.to_string(),
            weather: None,
            drives: Vec::new(),
            timer_total_sec: 300,
            timer_rem_sec: 300,
            timer_running: false,
            last_tick: Instant::now(),
        }
    }

    fn fetch_weather(&self, tx: &EventSender) {
        let place = resolve_location(&self.place);
        let tx = tx.clone();
        std::thread::spawn(move || {
            let res = query_open_meteo(&place);
            tx.send(AppEvent::Weather(res));
        });
    }

    pub fn tick_timer(&mut self) -> bool {
        if !self.timer_running {
            return false;
        }
        let elapsed = self.last_tick.elapsed().as_secs();
        if elapsed >= 1 {
            self.last_tick = Instant::now();
            if self.timer_rem_sec > elapsed {
                self.timer_rem_sec -= elapsed;
            } else {
                self.timer_rem_sec = 0;
                self.timer_running = false;
                let _ = Command::new("notify-send").args(["Dynamic Perch Timer", "Time is up!"]).spawn();
            }
            return true;
        }
        false
    }

    pub fn timer_label(&self) -> Option<String> {
        if self.timer_running {
            Some(format!("{:02}:{:02}", self.timer_rem_sec / 60, self.timer_rem_sec % 60))
        } else {
            None
        }
    }
}

pub fn city_from_tz_name(tz: &str) -> Option<String> {
    let tz = tz.trim();
    if tz.is_empty() || tz.eq_ignore_ascii_case("UTC") || tz.eq_ignore_ascii_case("GMT") {
        return None;
    }
    let city = tz.rsplit('/').next()?.trim();
    if city.is_empty() || city.eq_ignore_ascii_case("UTC") || city.eq_ignore_ascii_case("GMT") {
        return None;
    }
    Some(city.replace('_', " "))
}

pub fn detect_city_from_timezone() -> Option<String> {
    if let Ok(link) = std::fs::read_link("/etc/localtime") {
        let s = link.to_string_lossy();
        if let Some((_, tz)) = s.split_once("zoneinfo/") {
            if let Some(city) = city_from_tz_name(tz) {
                return Some(city);
            }
        }
    }
    if let Ok(tz) = std::fs::read_to_string("/etc/timezone") {
        if let Some(city) = city_from_tz_name(&tz) {
            return Some(city);
        }
    }
    if let Ok(out) = Command::new("timedatectl").args(["show", "-p", "Timezone", "--value"]).output() {
        if out.status.success() {
            let tz = String::from_utf8_lossy(&out.stdout);
            if let Some(city) = city_from_tz_name(&tz) {
                return Some(city);
            }
        }
    }
    None
}

pub fn resolve_location(place: &str) -> String {
    let p = place.trim();
    if p.is_empty() || p.eq_ignore_ascii_case("auto") {
        detect_city_from_timezone().unwrap_or_else(|| "London".into())
    } else {
        p.to_string()
    }
}

fn query_open_meteo(place: &str) -> Result<WeatherReport, String> {
    let geo_url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&format=json",
        place.trim().replace(' ', "+")
    );
    let geo: serde_json::Value = ureq::get(&geo_url)
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    let first = geo["results"].get(0).ok_or_else(|| format!("Place not found: {place}"))?;
    let lat = first["latitude"].as_f64().ok_or("Missing lat")?;
    let lon = first["longitude"].as_f64().ok_or("Missing lon")?;
    let name = first["name"].as_str().unwrap_or(place).to_string();

    let wx_url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code"
    );
    let wx: serde_json::Value = ureq::get(&wx_url)
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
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
    }
    .to_string();
    Ok(WeatherReport { place: name, temp_c: temp, desc })
}

fn read_drives() -> Vec<DriveInfo> {
    let mut out = Vec::new();
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    let mut seen_devs = Vec::new();
    for line in mounts.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let dev = parts[0];
        let mount = parts[1];
        if !dev.starts_with("/dev/") || seen_devs.contains(&dev.to_string()) {
            continue;
        }
        if mount.starts_with("/snap") || mount.starts_with("/boot") {
            continue;
        }
        seen_devs.push(dev.to_string());
        if let Ok(c_path) = CString::new(mount) {
            unsafe {
                let mut st: libc::statvfs = std::mem::zeroed();
                if libc::statvfs(c_path.as_ptr(), &mut st) == 0 && st.f_blocks > 0 {
                    let bsize = st.f_frsize as f64;
                    let total = (st.f_blocks as f64 * bsize) / 1_073_741_824.0;
                    let avail = (st.f_bavail as f64 * bsize) / 1_073_741_824.0;
                    out.push(DriveInfo {
                        mount: mount.to_string(),
                        used_gb: (total - avail).max(0.0),
                        total_gb: total,
                    });
                }
            }
        }
        if out.len() >= 3 {
            break;
        }
    }
    out
}

impl Panel for WidgetsPanel {
    fn id(&self) -> PanelId {
        PanelId::Widgets
    }

    fn on_open(&mut self, ctx: &mut Ctx) {
        self.drives = read_drives();
        if self.weather.is_none() {
            self.fetch_weather(ctx.tx);
        }
    }

    fn tick_1s(&mut self) -> bool {
        self.tick_timer()
    }

    fn holds_open(&self) -> bool {
        self.editing_place
    }

    fn strip_indicator(&self) -> Option<crate::panels::StripIndicator> {
        self.timer_label().map(|t| crate::panels::StripIndicator {
            text: format!("◷ {t}"),
            color: crate::config::Rgba(0xFB, 0xBF, 0x24, 0xFF),
        })
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let col_w = (area.w - 20.0) / 3.0;
        let hov = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));

        // 1. Weather Card
        let w_card = RectF::new(area.x, area.y + 4.0, col_w, area.h - 8.0);
        p.fill_round(w_card, 12.0, p.theme.surface);
        p.text(
            RectF::new(w_card.x + 12.0, w_card.y + 10.0, col_w - 64.0, 18.0),
            "WEATHER",
            TextStyle { size: 10.0, bold: true, color: p.theme.accent, ..Default::default() },
        );
        let loc_btn = RectF::new(w_card.x + col_w - 60.0, w_card.y + 8.0, 48.0, 20.0);
        p.button(loc_btn, if self.editing_place { "Cancel" } else { "City" }, self.editing_place, hov(loc_btn));
        hits.push(HitRegion { rect: loc_btn, action: Action::WidgetEditLocation, drag: false });

        if self.editing_place {
            let box_r = RectF::new(w_card.x + 12.0, w_card.y + 40.0, col_w - 24.0, 30.0);
            p.fill_round(box_r, 8.0, p.theme.bg);
            p.stroke_round(box_r, 8.0, p.theme.accent, 1.0);
            let txt = if self.place_input.is_empty() { "Enter city..." } else { &self.place_input };
            p.text(
                RectF::new(box_r.x + 8.0, box_r.y, box_r.w - 16.0, box_r.h),
                txt,
                TextStyle {
                    size: 12.0,
                    color: if self.place_input.is_empty() { p.theme.muted } else { p.theme.text },
                    ..Default::default()
                },
            );
            p.text(
                RectF::new(w_card.x + 12.0, w_card.y + 76.0, col_w - 24.0, 32.0),
                "Press Enter to save location",
                TextStyle { size: 11.0, color: p.theme.muted, ellipsis: false, ..Default::default() },
            );
        } else {
            match &self.weather {
            Some(Ok(w)) => {
                p.text(
                    RectF::new(w_card.x + 12.0, w_card.y + 36.0, col_w - 24.0, 36.0),
                    &format!("{:.0}°C", w.temp_c),
                    TextStyle { size: 28.0, bold: true, color: p.theme.text, ..Default::default() },
                );
                p.text(
                    RectF::new(w_card.x + 12.0, w_card.y + 76.0, col_w - 24.0, 20.0),
                    &w.place,
                    TextStyle { size: 13.0, bold: true, color: p.theme.text, ..Default::default() },
                );
                p.text(
                    RectF::new(w_card.x + 12.0, w_card.y + 96.0, col_w - 24.0, 18.0),
                    &w.desc,
                    TextStyle { size: 12.0, color: p.theme.muted, ..Default::default() },
                );
            }
            Some(Err(e)) => {
                p.text(
                    RectF::new(w_card.x + 12.0, w_card.y + 40.0, col_w - 24.0, 60.0),
                    e,
                    TextStyle { size: 11.0, color: p.theme.warn, ellipsis: false, ..Default::default() },
                );
            }
            None => {
                p.text(
                    RectF::new(w_card.x + 12.0, w_card.y + 48.0, col_w - 24.0, 20.0),
                    "Loading...",
                    TextStyle { size: 12.0, color: p.theme.muted, ..Default::default() },
                );
            }
        }
        }
        let ref_btn = RectF::new(w_card.x + 12.0, w_card.y + w_card.h - 34.0, col_w - 24.0, 24.0);
        p.button(ref_btn, "Refresh", false, hov(ref_btn));
        hits.push(HitRegion { rect: ref_btn, action: Action::WidgetRefreshWeather, drag: false });

        // 2. Drives Card
        let d_card = RectF::new(area.x + col_w + 10.0, area.y + 4.0, col_w, area.h - 8.0);
        p.fill_round(d_card, 12.0, p.theme.surface);
        p.text(
            RectF::new(d_card.x + 12.0, d_card.y + 10.0, col_w - 24.0, 18.0),
            "DRIVES",
            TextStyle { size: 10.0, bold: true, color: p.theme.accent, ..Default::default() },
        );
        let mut dy = d_card.y + 34.0;
        for d in &self.drives {
            p.text(
                RectF::new(d_card.x + 12.0, dy, 70.0, 16.0),
                &d.mount,
                TextStyle { size: 12.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            p.text(
                RectF::new(d_card.x + 80.0, dy, col_w - 92.0, 16.0),
                &format!("{:.0}/{:.0}G", d.used_gb, d.total_gb),
                TextStyle { size: 11.0, mono: true, color: p.theme.muted, align: Align::Right, ..Default::default() },
            );
            let frac = if d.total_gb > 0.0 { (d.used_gb / d.total_gb) as f32 } else { 0.0 };
            p.progress_bar(
                RectF::new(d_card.x + 12.0, dy + 20.0, col_w - 24.0, 6.0),
                frac,
                p.theme.bg,
                if frac > 0.9 { p.theme.warn } else { p.theme.accent },
            );
            dy += 38.0;
        }

        // 3. Timer Card
        let t_card = RectF::new(area.x + 2.0 * (col_w + 10.0), area.y + 4.0, col_w, area.h - 8.0);
        p.fill_round(t_card, 12.0, p.theme.surface);
        p.text(
            RectF::new(t_card.x + 12.0, t_card.y + 10.0, col_w - 24.0, 18.0),
            "TIMER",
            TextStyle { size: 10.0, bold: true, color: p.theme.accent, ..Default::default() },
        );
        let time_str = format!("{:02}:{:02}", self.timer_rem_sec / 60, self.timer_rem_sec % 60);
        p.text(
            RectF::new(t_card.x + 12.0, t_card.y + 36.0, col_w - 24.0, 36.0),
            &time_str,
            TextStyle { size: 28.0, bold: true, mono: true, color: p.theme.text, align: Align::Center, ..Default::default() },
        );

        let presets = [(60u64, "1m"), (300, "5m"), (900, "15m"), (1500, "25m")];
        let pw = (col_w - 36.0) / 4.0;
        for (i, (secs, label)) in presets.iter().enumerate() {
            let pr = RectF::new(t_card.x + 12.0 + i as f32 * (pw + 4.0), t_card.y + 78.0, pw, 22.0);
            p.button(pr, label, self.timer_total_sec == *secs, hov(pr));
            hits.push(HitRegion { rect: pr, action: Action::WidgetTimerPreset(*secs), drag: false });
        }

        let start = RectF::new(t_card.x + 12.0, t_card.y + t_card.h - 34.0, (col_w - 28.0) * 0.6, 24.0);
        let reset = RectF::new(start.x + start.w + 4.0, start.y, (col_w - 28.0) * 0.4, 24.0);
        p.button(start, if self.timer_running { "Pause" } else { "Start" }, self.timer_running, hov(start));
        p.button(reset, "Reset", false, hov(reset));
        hits.push(HitRegion { rect: start, action: Action::WidgetTimerToggle, drag: false });
        hits.push(HitRegion { rect: reset, action: Action::WidgetTimerReset, drag: false });
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        match a {
            Action::WidgetRefreshWeather => {
                self.weather = None;
                self.fetch_weather(ctx.tx);
                true
            }
            Action::WidgetEditLocation => {
                self.editing_place = !self.editing_place;
                if self.editing_place {
                    self.place_input = self.place.clone();
                }
                true
            }
            Action::WidgetTimerToggle => {
                self.timer_running = !self.timer_running;
                self.last_tick = Instant::now();
                true
            }
            Action::WidgetTimerReset => {
                self.timer_running = false;
                self.timer_rem_sec = self.timer_total_sec;
                true
            }
            Action::WidgetTimerPreset(s) => {
                self.timer_running = false;
                self.timer_total_sec = *s;
                self.timer_rem_sec = *s;
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, e: &AppEvent, _ctx: &mut Ctx) -> bool {
        if let AppEvent::Weather(res) = e {
            self.weather = Some(res.clone());
            return true;
        }
        false
    }

    fn on_key(&mut self, key: gdk::Key, ch: Option<char>, _mods: gdk::ModifierType, ctx: &mut Ctx) -> bool {
        if !self.editing_place {
            return false;
        }
        if key == gdk::Key::Escape {
            self.editing_place = false;
            return true;
        }
        if key == gdk::Key::BackSpace {
            self.place_input.pop();
            return true;
        }
        if key == gdk::Key::Return || key == gdk::Key::KP_Enter {
            let trimmed = self.place_input.trim().to_string();
            if !trimmed.is_empty() {
                self.place = trimmed.clone();
                self.editing_place = false;
                self.weather = None;
                ctx.tx.send(AppEvent::SetWeatherPlace(trimmed));
                self.fetch_weather(ctx.tx);
            }
            return true;
        }
        if let Some(c) = ch {
            if !c.is_control() {
                self.place_input.push(c);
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
    fn extracts_city_from_iana_timezone() {
        assert_eq!(city_from_tz_name("Asia/Kolkata"), Some("Kolkata".into()));
        assert_eq!(city_from_tz_name("America/New_York"), Some("New York".into()));
        assert_eq!(city_from_tz_name("America/Argentina/Buenos_Aires"), Some("Buenos Aires".into()));
        assert_eq!(city_from_tz_name("UTC"), None);
    }
}
