//! Music panel backed by MPRIS2 (`playerctl`), `wpctl` volume, and LRCLIB synced lyrics.

use std::io::Read;
use std::process::Command;

use gdk_pixbuf::prelude::PixbufLoaderExt;

use crate::events::{AppEvent, EventSender, LyricLine, MediaState};
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId, StripIndicator};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

pub struct MusicPanel {
    state: Option<MediaState>,
    art_url: String,
    art_pending_url: String,
    art_pixbuf: Option<gdk_pixbuf::Pixbuf>,
    volume: f32,
    muted: bool,
    lyrics_on: bool,
    lyrics_key: (String, String),
    lyrics: Vec<LyricLine>,
}

impl MusicPanel {
    pub fn new() -> Self {
        Self {
            state: None,
            art_url: String::new(),
            art_pending_url: String::new(),
            art_pixbuf: None,
            volume: 0.5,
            muted: false,
            lyrics_on: false,
            lyrics_key: (String::new(), String::new()),
            lyrics: Vec::new(),
        }
    }

    pub fn poll_once(tx: &EventSender) {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let state = query_mpris();
            tx.send(AppEvent::Media(state));
        });
    }

    fn poll_volume(&mut self) {
        if let Ok(out) = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout);
                self.muted = s.contains("[MUTED]");
                if let Some(v) = s.split_whitespace().nth(1).and_then(|x| x.parse::<f32>().ok()) {
                    self.volume = v.clamp(0.0, 1.0);
                }
            }
        }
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

    fn fetch_lyrics(&mut self, title: &str, artist: &str, tx: &EventSender) {
        let key = (title.to_string(), artist.to_string());
        if key == self.lyrics_key || title.is_empty() {
            return;
        }
        self.lyrics_key = key.clone();
        self.lyrics.clear();
        let tx = tx.clone();
        std::thread::spawn(move || {
            let lines = query_lrclib(&key.0, &key.1);
            tx.send(AppEvent::Lyrics { key, lines });
        });
    }

    fn current_lyric(&self, pos_sec: f64) -> Option<&str> {
        self.lyrics
            .iter()
            .rev()
            .find(|l| l.sec <= pos_sec + 0.3)
            .map(|l| l.text.as_str())
    }
}

fn query_lrclib(title: &str, artist: &str) -> Vec<LyricLine> {
    let url = format!(
        "https://lrclib.net/api/get?track_name={}&artist_name={}",
        url_encode(title),
        url_encode(artist)
    );
    let Ok(resp) = ureq::get(&url).call() else { return Vec::new() };
    let Ok(json) = resp.into_json::<serde_json::Value>() else { return Vec::new() };
    let synced = json["syncedLyrics"].as_str().unwrap_or("");
    parse_lrc(synced)
}

fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for line in lrc.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix('[') else { continue };
        let Some((ts, txt)) = rest.split_once(']') else { continue };
        let Some((m_s, s_s)) = ts.split_once(':') else { continue };
        let Ok(m) = m_s.parse::<f64>() else { continue };
        let Ok(s) = s_s.parse::<f64>() else { continue };
        let t = txt.trim();
        if !t.is_empty() {
            out.push(LyricLine { sec: m * 60.0 + s, text: t.to_string() });
        }
    }
    out
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn load_art_bytes(url: &str) -> Option<Vec<u8>> {
    if let Some(path) = url.strip_prefix("file://") {
        return std::fs::read(percent_decode(path)).ok();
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
            "-a",
            "metadata",
            "--format",
            "{{playerName}}\t{{status}}\t{{title}}\t{{artist}}\t{{position}}\t{{mpris:length}}\t{{mpris:artUrl}}",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut best: Option<MediaState> = None;
    for line in stdout.lines() {
        let parts: Vec<&str> = line.trim().split('\t').collect();
        if parts.len() < 4 {
            continue;
        }
        let pos_us: f64 = parts.get(4).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let len_us: f64 = parts.get(5).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let art_url = parts.get(6).map(|s| s.trim().to_string()).unwrap_or_default();
        let candidate = MediaState {
            player: parts[0].to_string(),
            playing: parts[1] == "Playing",
            title: if parts[2].is_empty() { "Unknown Track".into() } else { parts[2].to_string() },
            artist: parts[3].to_string(),
            position_sec: pos_us / 1_000_000.0,
            length_sec: (len_us / 1_000_000.0).max(0.0),
            art_url,
        };
        if candidate.playing {
            return Some(candidate);
        }
        if best.is_none() {
            best = Some(candidate);
        }
    }
    best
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
        self.lyrics_on = ctx.cfg.general.synced_lyrics;
        self.poll_volume();
        Self::poll_once(ctx.tx);
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let hovered = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));

        if let Some(m) = &self.state {
            let art = RectF::new(area.x, area.y + 6.0, 88.0, 88.0);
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
                RectF::new(info_x, area.y + 6.0, info_w - 66.0, 16.0),
                &m.player.to_uppercase(),
                TextStyle { size: 10.0, bold: true, color: p.theme.accent, ..Default::default() },
            );
            let lyr_btn = RectF::new(info_x + info_w - 60.0, area.y + 2.0, 60.0, 20.0);
            p.button(lyr_btn, "Lyrics", self.lyrics_on, hovered(lyr_btn));
            hits.push(HitRegion { rect: lyr_btn, action: Action::MusicToggleLyrics, drag: false });

            p.text(
                RectF::new(info_x, area.y + 24.0, info_w, 24.0),
                &m.title,
                TextStyle { size: 16.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            p.text(
                RectF::new(info_x, area.y + 48.0, info_w, 20.0),
                if m.artist.is_empty() { "Unknown artist" } else { &m.artist },
                TextStyle { size: 13.0, color: p.theme.muted, ..Default::default() },
            );

            // Synced lyric line (if enabled)
            if self.lyrics_on {
                let line = self.current_lyric(m.position_sec).unwrap_or("Searching synced lyrics...");
                p.text(
                    RectF::new(info_x, area.y + 68.0, info_w, 16.0),
                    line,
                    TextStyle { size: 11.0, bold: true, color: p.theme.accent, ..Default::default() },
                );
            }

            // Seek bar
            let frac = if m.length_sec > 0.5 { (m.position_sec / m.length_sec) as f32 } else { 0.0 };
            let bar = RectF::new(info_x, area.y + 88.0, info_w, 8.0);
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

            // Bottom row: Transport controls (left) + Volume bar (right)
            let cy = area.y + 132.0;
            let prev = RectF::new(area.x + 8.0, cy, 42.0, 34.0);
            let play = RectF::new(area.x + 56.0, cy - 2.0, 52.0, 38.0);
            let next = RectF::new(area.x + 114.0, cy, 42.0, 34.0);

            p.button(prev, "⏮", false, hovered(prev));
            p.button(play, if m.playing { "⏸" } else { "▶" }, true, hovered(play));
            p.button(next, "⏭", false, hovered(next));

            hits.push(HitRegion { rect: prev, action: Action::MusicPrev, drag: false });
            hits.push(HitRegion { rect: play, action: Action::MusicPlayPause, drag: false });
            hits.push(HitRegion { rect: next, action: Action::MusicNext, drag: false });

            // Inline volume control
            let vx = area.x + 190.0;
            let mute_r = RectF::new(vx, cy + 4.0, 32.0, 26.0);
            p.button(mute_r, if self.muted { "🔇" } else { "🔊" }, self.muted, hovered(mute_r));
            hits.push(HitRegion { rect: mute_r, action: Action::MusicToggleMute, drag: false });

            let vbar = RectF::new(vx + 40.0, cy + 13.0, area.w - (vx - area.x) - 88.0, 8.0);
            p.progress_bar(vbar, self.volume, p.theme.surface, p.theme.accent);
            hits.push(HitRegion { rect: RectF::new(vbar.x, vbar.y - 8.0, vbar.w, 24.0), action: Action::MusicVolume(0.0), drag: true });
            p.text(
                RectF::new(area.x + area.w - 44.0, cy + 7.0, 44.0, 20.0),
                &format!("{:.0}%", self.volume * 100.0),
                TextStyle { size: 11.0, mono: true, color: p.theme.muted, align: Align::Right, ..Default::default() },
            );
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
        match a {
            Action::MusicPrev | Action::MusicPlayPause | Action::MusicNext => {
                let arg = match a {
                    Action::MusicPrev => "previous",
                    Action::MusicPlayPause => "play-pause",
                    _ => "next",
                };
                let mut cmd = Command::new("playerctl");
                if let Some(m) = &self.state {
                    if !m.player.is_empty() {
                        cmd.args(["-p", &m.player]);
                    }
                }
                let _ = cmd.arg(arg).spawn();
                let tx = ctx.tx.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    Self::poll_once(&tx);
                });
                true
            }
            Action::MusicSeek(f) => {
                if let Some(m) = &self.state {
                    let target = (m.length_sec * (*f as f64)).max(0.0);
                    let mut cmd = Command::new("playerctl");
                    if !m.player.is_empty() {
                        cmd.args(["-p", &m.player]);
                    }
                    let _ = cmd.args(["position", &format!("{target:.1}")]).spawn();
                    Self::poll_once(ctx.tx);
                }
                true
            }
            Action::MusicVolume(f) => {
                self.volume = f.clamp(0.0, 1.0);
                let _ = Command::new("wpctl")
                    .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{:.2}", self.volume)])
                    .spawn();
                true
            }
            Action::MusicToggleMute => {
                self.muted = !self.muted;
                let _ = Command::new("wpctl").args(["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]).spawn();
                true
            }
            Action::MusicToggleLyrics => {
                self.lyrics_on = !self.lyrics_on;
                if self.lyrics_on {
                    if let Some(m) = &self.state.clone() {
                        self.fetch_lyrics(&m.title, &m.artist, ctx.tx);
                    }
                }
                true
            }
            _ => false,
        }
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
                    if self.lyrics_on {
                        self.fetch_lyrics(&media.title, &media.artist, ctx.tx);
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
            AppEvent::Lyrics { key, lines } => {
                if *key == self.lyrics_key {
                    self.lyrics = lines.clone();
                    return true;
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
