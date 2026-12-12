//! Wallpapers panel: Calm, Nature, Space, and Bing Daily wallpapers for Linux DEs.

use std::io::Read;
use std::path::PathBuf;
use std::process::Command;

use gdk_pixbuf::prelude::PixbufLoaderExt;

use crate::events::{AppEvent, EventSender, WallEntry};
use crate::kept;
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

const SECTIONS: [&str; 4] = ["Calm", "Nature", "Space", "Daily"];

struct WallThumb {
    entry: WallEntry,
    pb: Option<gdk_pixbuf::Pixbuf>,
}

pub struct WallpapersPanel {
    section_idx: usize,
    items: Vec<WallThumb>,
    loading: bool,
    daily_auto: bool,
    status: String,
}

impl WallpapersPanel {
    pub fn new() -> Self {
        Self {
            section_idx: 0,
            items: Vec::new(),
            loading: false,
            daily_auto: false,
            status: String::new(),
        }
    }

    fn fetch_section(&mut self, tx: &EventSender) {
        let sec = SECTIONS[self.section_idx].to_string();
        self.loading = true;
        self.items.clear();
        let tx = tx.clone();
        std::thread::spawn(move || {
            let items = load_section(&sec);
            tx.send(AppEvent::WallpapersLoaded { section: sec, items });
        });
    }
}

fn load_section(sec: &str) -> Vec<WallEntry> {
    let mut entries = Vec::new();
    if sec == "Daily" {
        if let Ok(resp) = ureq::get("https://www.bing.com/HPImageArchive.aspx?format=js&idx=0&n=6&mkt=en-US").call() {
            if let Ok(json) = resp.into_json::<serde_json::Value>() {
                if let Some(arr) = json["images"].as_array() {
                    for img in arr.iter().take(6) {
                        let base = img["urlbase"].as_str().unwrap_or("");
                        if base.is_empty() {
                            continue;
                        }
                        let thumb_url = format!("https://www.bing.com{base}_400x240.jpg");
                        let full_url = format!("https://www.bing.com{base}_1920x1080.jpg");
                        let title = img["title"].as_str().unwrap_or("Bing Daily").to_string();
                        let thumb_bytes = fetch_bytes(&thumb_url).unwrap_or_default();
                        entries.push(WallEntry { title, thumb_url, full_url, thumb_bytes });
                    }
                }
            }
        }
        return entries;
    }

    let query = match sec {
        "Calm" => "minimal+calm+landscape",
        "Nature" => "nature+mountain+forest",
        "Space" => "space+nebula+galaxy",
        _ => "landscape",
    };
    let url = format!("https://wallhaven.cc/api/v1/search?q={query}&purity=100&sorting=toplist&page=1");
    if let Ok(resp) = ureq::get(&url).call() {
        if let Ok(json) = resp.into_json::<serde_json::Value>() {
            if let Some(arr) = json["data"].as_array() {
                for item in arr.iter().take(6) {
                    let thumb_url = item["thumbs"]["small"].as_str().unwrap_or("").to_string();
                    let full_url = item["path"].as_str().unwrap_or("").to_string();
                    if thumb_url.is_empty() || full_url.is_empty() {
                        continue;
                    }
                    let id = item["id"].as_str().unwrap_or("wallpaper");
                    let thumb_bytes = fetch_bytes(&thumb_url).unwrap_or_default();
                    entries.push(WallEntry {
                        title: format!("{sec} #{id}"),
                        thumb_url,
                        full_url,
                        thumb_bytes,
                    });
                }
            }
        }
    }
    entries
}

fn fetch_bytes(url: &str) -> Option<Vec<u8>> {
    let resp = ureq::get(url).call().ok()?;
    let mut buf = Vec::new();
    resp.into_reader().take(12 * 1024 * 1024).read_to_end(&mut buf).ok()?;
    Some(buf)
}

pub fn apply_wallpaper_file(path: &PathBuf) {
    let s = path.to_string_lossy().to_string();
    let _ = Command::new("plasma-apply-wallpaperimage").arg(&s).spawn();
    let uri = format!("file://{s}");
    let _ = Command::new("gsettings")
        .args(["set", "org.gnome.desktop.background", "picture-uri-dark", &uri])
        .spawn();
    let _ = Command::new("gsettings")
        .args(["set", "org.gnome.desktop.background", "picture-uri", &uri])
        .spawn();
    let _ = Command::new("swww").args(["img", &s]).spawn();
}

impl Panel for WallpapersPanel {
    fn id(&self) -> PanelId {
        PanelId::Wallpapers
    }

    fn on_open(&mut self, ctx: &mut Ctx) {
        self.daily_auto = ctx.cfg.general.daily_wallpaper;
        if self.items.is_empty() && !self.loading {
            self.fetch_section(ctx.tx);
        }
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let hov = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));

        // Section pills
        let mut sx = area.x;
        for (i, sec) in SECTIONS.iter().enumerate() {
            let r = RectF::new(sx, area.y, 68.0, 24.0);
            p.button(r, sec, i == self.section_idx, hov(r));
            hits.push(HitRegion { rect: r, action: Action::WallSection(i), drag: false });
            sx += 74.0;
        }

        let daily_r = RectF::new(area.x + area.w - 110.0, area.y, 110.0, 24.0);
        p.button(daily_r, if self.daily_auto { "Daily: On" } else { "Daily: Off" }, self.daily_auto, hov(daily_r));
        hits.push(HitRegion { rect: daily_r, action: Action::WallToggleDaily, drag: false });

        if self.loading {
            p.text(
                area,
                "Fetching wallpapers...",
                TextStyle { size: 13.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
            );
            return;
        }

        if self.items.is_empty() {
            p.text(
                area,
                "No wallpapers loaded (check connection)",
                TextStyle { size: 13.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
            );
            return;
        }

        // 3x2 Thumbnail grid
        let cols = 3usize;
        let gap = 10.0;
        let cw = (area.w - gap * 2.0) / 3.0;
        let ch = 76.0;
        let gy = area.y + 32.0;

        for (i, item) in self.items.iter().take(6).enumerate() {
            let col = i % cols;
            let row = i / cols;
            let r = RectF::new(area.x + col as f32 * (cw + gap), gy + row as f32 * (ch + gap), cw, ch);
            if let Some(pb) = &item.pb {
                p.draw_pixbuf_round(r, 10.0, pb);
            } else {
                p.fill_round(r, 10.0, p.theme.surface);
            }
            if hov(r) {
                p.stroke_round(r, 10.0, p.theme.accent, 2.0);
                p.fill_round(RectF::new(r.x + 6.0, r.y + r.h - 22.0, r.w - 12.0, 18.0), 6.0, p.theme.bg);
                p.text(
                    RectF::new(r.x + 8.0, r.y + r.h - 22.0, r.w - 16.0, 18.0),
                    "Apply",
                    TextStyle { size: 10.0, bold: true, color: p.theme.text, align: Align::Center, ..Default::default() },
                );
            } else {
                p.stroke_round(r, 10.0, p.theme.border, 1.0);
            }
            hits.push(HitRegion { rect: r, action: Action::WallApply(i), drag: false });
        }

        if !self.status.is_empty() {
            p.text(
                RectF::new(area.x, area.y + area.h - 18.0, area.w, 18.0),
                &self.status,
                TextStyle { size: 11.0, color: p.theme.accent, align: Align::Center, ..Default::default() },
            );
        }
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        match a {
            Action::WallSection(i) => {
                if *i < SECTIONS.len() {
                    self.section_idx = *i;
                    self.fetch_section(ctx.tx);
                }
                true
            }
            Action::WallToggleDaily => {
                self.daily_auto = !self.daily_auto;
                let mut cfg = ctx.cfg.clone();
                cfg.general.daily_wallpaper = self.daily_auto;
                crate::config::save_config(&cfg);
                ctx.tx.send(AppEvent::ConfigUpdated(Box::new(cfg)));
                true
            }
            Action::WallApply(i) => {
                if let Some(item) = self.items.get(*i) {
                    let url = item.entry.full_url.clone();
                    let title = item.entry.title.clone();
                    let tx = ctx.tx.clone();
                    self.status = format!("Downloading {title}...");
                    std::thread::spawn(move || {
                        if let Some(bytes) = fetch_bytes(&url) {
                            let dir = kept::data_dir().join("wallpapers");
                            let _ = std::fs::create_dir_all(&dir);
                            let ext = if url.ends_with(".png") { "png" } else { "jpg" };
                            let path = dir.join(format!("wall-{}.{ext}", chrono::Local::now().timestamp()));
                            if std::fs::write(&path, bytes).is_ok() {
                                apply_wallpaper_file(&path);
                                tx.send(AppEvent::WallpaperApplied(title));
                            }
                        }
                    });
                }
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, e: &AppEvent, _ctx: &mut Ctx) -> bool {
        match e {
            AppEvent::WallpapersLoaded { section, items } => {
                if section == SECTIONS[self.section_idx] {
                    self.loading = false;
                    self.items = items
                        .iter()
                        .map(|entry| {
                            let loader = gdk_pixbuf::PixbufLoader::new();
                            let pb = if !entry.thumb_bytes.is_empty()
                                && loader.write(&entry.thumb_bytes).is_ok()
                                && loader.close().is_ok()
                            {
                                loader.pixbuf()
                            } else {
                                None
                            };
                            WallThumb { entry: entry.clone(), pb }
                        })
                        .collect();
                    return true;
                }
                false
            }
            AppEvent::WallpaperApplied(title) => {
                self.status = format!("Applied: {title}");
                true
            }
            _ => false,
        }
    }
}
