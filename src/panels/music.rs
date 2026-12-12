//! Music panel backed by MPRIS2 (`playerctl`).

use std::io::Read;
use std::process::Command;

use gdk_pixbuf::prelude::PixbufLoaderExt;

use crate::events::{AppEvent, EventSender, MediaState};
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId, StripIndicator};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

pub struct MusicPanel {
    state: Option<MediaState>,
    art_url: String,
    art_pending_url: String,
    art_pixbuf: Option<gdk_pixbuf::Pixbuf>,
}

impl MusicPanel {
    pub fn new() -> Self {
        Self {
            state: None,
            art_url: String::new(),
            art_pending_url: String::new(),
            art_pixbuf: None,
        }
    }

    pub fn poll_once(tx: &EventSender) {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let state = query_mpris();
            tx.send(AppEvent::Media(state));
        });
    }

    fn fetch_art(&mut self, url: &str, tx: &EventSender) {
        if url.is_empty() || url == self.art_url || url == self.art_pending_url {
            return;
        }
        self.art_pending_url = url.to_string();
        let url_owned = url.to_string();
        let tx = tx.clone();
        std::thread::spawn(move || {
            if let Some(bytes) = load_art_bytes(&url_owned) {
                tx.send(AppEvent::MediaArt { url: url_owned, bytes });
            }
        });
    }
}

fn load_art_bytes(url: &str) -> Option<Vec<u8>> {
    if let Some(path) = url.strip_prefix("file://") {
        let decoded = percent_decode(path);
        return std::fs::read(decoded).ok();
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        let resp = ureq::get(url).call().ok()?;
        let mut buf = Vec::new();
        resp.into_reader().take(8 * 1024 * 1024).read_to_end(&mut buf).ok()?;
        return Some(buf);
    }
    None
}

fn percent_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn query_mpris() -> Option<MediaState> {
    let out = Command::new("playerctl")
        .args([
            "metadata",
            "--format",
            "{{playerName}}\t{{status}}\t{{title}}\t{{artist}}\t{{position}}\t{{mpris:length}}\t{{mpris:artUrl}}",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&out.stdout);
    let parts: Vec<&str> = line.trim().split('\t').collect();
    if parts.len() < 4 {
        return None;
    }
    let pos_us: f64 = parts.get(4).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let len_us: f64 = parts.get(5).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let art_url = parts.get(6).map(|s| s.trim().to_string()).unwrap_or_default();
    Some(MediaState {
        player: parts[0].to_string(),
        playing: parts[1] == "Playing",
        title: if parts[2].is_empty() { "Unknown Track".into() } else { parts[2].to_string() },
        artist: parts[3].to_string(),
        position_sec: pos_us / 1_000_000.0,
        length_sec: (len_us / 1_000_000.0).max(0.0),
        art_url,
    })
}

fn fmt_time(sec: f64) -> String {
    let s = sec.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl Panel for MusicPanel {
    fn id(&self) -> PanelId {
        PanelId::Music
    }

    fn on_open(&mut self, ctx: &mut Ctx) {
        Self::poll_once(ctx.tx);
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let hovered = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));

        if let Some(m) = &self.state {
            // Album art or fallback badge
            let art = RectF::new(area.x, area.y + 8.0, 88.0, 88.0);
            if let Some(pb) = &self.art_pixbuf {
                p.draw_pixbuf_round(art, 14.0, pb);
                p.stroke_round(art, 14.0, p.theme.border, 1.0);
            } else {
                p.fill_round(art, 14.0, p.theme.surface);
                p.stroke_round(art, 14.0, p.theme.accent.with_alpha(0x60), 1.0);
                p.text(
                    art,
                    if m.playing { "♫" } else { "♪" },
                    TextStyle { size: 32.0, color: p.theme.accent, align: Align::Center, ..Default::default() },
                );
            }

            let info_x = art.x + art.w + 16.0;
            let info_w = (area.w - (info_x - area.x)).max(120.0);

            p.text(
                RectF::new(info_x, area.y + 10.0, info_w, 16.0),
                &m.player.to_uppercase(),
                TextStyle { size: 10.0, bold: true, color: p.theme.accent, ..Default::default() },
            );
            p.text(
                RectF::new(info_x, area.y + 28.0, info_w, 24.0),
                &m.title,
                TextStyle { size: 16.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            p.text(
                RectF::new(info_x, area.y + 52.0, info_w, 20.0),
                if m.artist.is_empty() { "Unknown artist" } else { &m.artist },
                TextStyle { size: 13.0, color: p.theme.muted, ..Default::default() },
            );

            // Seek bar
            let frac = if m.length_sec > 0.5 { (m.position_sec / m.length_sec) as f32 } else { 0.0 };
            let bar = RectF::new(info_x, area.y + 86.0, info_w, 8.0);
            p.progress_bar(bar, frac, p.theme.surface, p.theme.accent);
            hits.push(HitRegion {
                rect: RectF::new(bar.x, bar.y - 6.0, bar.w, 20.0),
                action: Action::MusicSeek(0.0),
                drag: true,
            });

            p.text(
                RectF::new(info_x, area.y + 98.0, 60.0, 16.0),
                &fmt_time(m.position_sec),
                TextStyle { size: 11.0, mono: true, color: p.theme.muted, ..Default::default() },
            );
            p.text(
                RectF::new(info_x + info_w - 60.0, area.y + 98.0, 60.0, 16.0),
                &fmt_time(m.length_sec),
                TextStyle { size: 11.0, mono: true, color: p.theme.muted, align: Align::Right, ..Default::default() },
            );

            // Transport controls
            let cy = area.y + 132.0;
            let cx = area.x + area.w / 2.0;
            let prev = RectF::new(cx - 88.0, cy, 44.0, 36.0);
            let play = RectF::new(cx - 28.0, cy - 2.0, 56.0, 40.0);
            let next = RectF::new(cx + 44.0, cy, 44.0, 36.0);

            p.button(prev, "⏮", false, hovered(prev));
            p.button(play, if m.playing { "⏸" } else { "▶" }, true, hovered(play));
            p.button(next, "⏭", false, hovered(next));

            hits.push(HitRegion { rect: prev, action: Action::MusicPrev, drag: false });
            hits.push(HitRegion { rect: play, action: Action::MusicPlayPause, drag: false });
            hits.push(HitRegion { rect: next, action: Action::MusicNext, drag: false });
        } else {
            p.text(
                RectF::new(area.x, area.y + 44.0, area.w, 26.0),
                "Nothing is playing right now",
                TextStyle { size: 15.0, bold: true, color: p.theme.text, align: Align::Center, ..Default::default() },
            );
            p.text(
                RectF::new(area.x, area.y + 74.0, area.w, 22.0),
                "Start any MPRIS2 player (Spotify, Firefox, VLC, MPV) to control it here.",
                TextStyle { size: 12.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
            );
        }
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        let cmd = match a {
            Action::MusicPrev => Some(vec!["previous"]),
            Action::MusicPlayPause => Some(vec!["play-pause"]),
            Action::MusicNext => Some(vec!["next"]),
            Action::MusicSeek(f) => {
                if let Some(m) = &self.state {
                    let target = (m.length_sec * (*f as f64)).max(0.0);
                    let s = format!("{target:.1}");
                    let _ = Command::new("playerctl").args(["position", &s]).spawn();
                    Self::poll_once(ctx.tx);
                }
                None
            }
            _ => None,
        };
        if let Some(args) = cmd {
            let _ = Command::new("playerctl").args(args).spawn();
            let tx = ctx.tx.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(120));
                Self::poll_once(&tx);
            });
            return true;
        }
        false
    }

    fn on_event(&mut self, e: &AppEvent, ctx: &mut Ctx) -> bool {
        match e {
            AppEvent::Media(m) => {
                if let Some(media) = m {
                    if media.art_url.is_empty() {
                        self.art_url.clear();
                        self.art_pixbuf = None;
                    } else if media.art_url != self.art_url {
                        self.fetch_art(&media.art_url, ctx.tx);
                    }
                } else {
                    self.art_url.clear();
                    self.art_pixbuf = None;
                }
                self.state = m.clone();
                true
            }
            AppEvent::MediaArt { url, bytes } => {
                let loader = gdk_pixbuf::PixbufLoader::new();
                if loader.write(bytes).is_ok() && loader.close().is_ok() {
                    if let Some(pb) = loader.pixbuf() {
                        self.art_url = url.clone();
                        self.art_pixbuf = Some(pb);
                        return true;
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn strip_indicator(&self) -> Option<StripIndicator> {
        self.state.as_ref().filter(|m| m.playing).map(|m| StripIndicator {
            text: format!("♪ {}", m.title),
            color: crate::config::Rgba(0x6C, 0x9E, 0xFF, 0xFF),
        })
    }
}
