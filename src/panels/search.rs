//! Search panel: `.desktop` apps, user files, settings, and last 10 opened items (`search.json`).

use std::path::PathBuf;
use std::process::Command;

use gtk4::gdk;
use serde::{Deserialize, Serialize};

use crate::events::AppEvent;
use crate::kept;
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
enum ItemKind {
    App { exec: String },
    File { path: PathBuf },
    Settings,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct SearchItem {
    name: String,
    subtitle: String,
    kind: ItemKind,
}

pub struct SearchPanel {
    query: String,
    catalog: Vec<SearchItem>,
    recent: Vec<SearchItem>,
    loaded: bool,
}

impl SearchPanel {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            catalog: Vec::new(),
            recent: kept::load_json("search.json"),
            loaded: false,
        }
    }

    fn save_recent(&mut self, item: SearchItem) {
        self.recent.retain(|x| x.name != item.name || x.subtitle != item.subtitle);
        self.recent.insert(0, item);
        self.recent.truncate(10);
        kept::save_json("search.json", &self.recent);
    }

    fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.catalog.push(SearchItem {
            name: "Dynamic Perch Settings".into(),
            subtitle: "Configure tabs, appearance, dock & calendars".into(),
            kind: ItemKind::Settings,
        });

        let mut dirs = vec![PathBuf::from("/usr/share/applications")];
        if let Some(home) = std::env::var_os("HOME") {
            let h = PathBuf::from(&home);
            dirs.push(h.join(".local/share/applications"));
            // Index top-level user files from Documents, Downloads, Desktop, Pictures
            for sub in ["Documents", "Downloads", "Desktop", "Pictures"] {
                if let Ok(rd) = std::fs::read_dir(h.join(sub)) {
                    for entry in rd.flatten().take(40) {
                        let p = entry.path();
                        let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                        if fname.starts_with('.') {
                            continue;
                        }
                        self.catalog.push(SearchItem {
                            name: fname.to_string(),
                            subtitle: sub.to_string(),
                            kind: ItemKind::File { path: p },
                        });
                    }
                }
            }
        }
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) != Some("desktop") {
                    continue;
                }
                if let Some(app) = parse_desktop(&path) {
                    self.catalog.push(app);
                }
            }
        }
        self.catalog.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        self.catalog.dedup_by(|a, b| a.name == b.name && a.subtitle == b.subtitle);
    }

    fn matches(&self) -> Vec<SearchItem> {
        let q = self.query.trim().to_lowercase();
        if q.is_empty() {
            if !self.recent.is_empty() {
                return self.recent.iter().take(5).cloned().collect();
            }
            return self.catalog.iter().take(5).cloned().collect();
        }
        self.catalog
            .iter()
            .filter(|a| a.name.to_lowercase().contains(&q) || a.subtitle.to_lowercase().contains(&q))
            .take(5)
            .cloned()
            .collect()
    }

    fn launch_item(&mut self, item: SearchItem, open_folder: bool, ctx: &mut Ctx) {
        self.save_recent(item.clone());
        match item.kind {
            ItemKind::App { exec } => {
                let _ = Command::new("sh").args(["-c", &format!("nohup {exec} >/dev/null 2>&1 &")]).spawn();
            }
            ItemKind::File { path } => {
                let target = if open_folder {
                    path.parent().map(|p| p.to_path_buf()).unwrap_or(path)
                } else {
                    path
                };
                let _ = Command::new("xdg-open").arg(target).spawn();
            }
            ItemKind::Settings => {
                ctx.tx.send(AppEvent::OpenSettings);
            }
        }
        self.query.clear();
    }
}

fn parse_desktop(path: &PathBuf) -> Option<SearchItem> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut name = None;
    let mut exec = None;
    let mut comment = String::new();
    let mut nodisplay = false;

    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "Name" if name.is_none() => name = Some(v.trim().to_string()),
                "Exec" if exec.is_none() => {
                    let clean = v
                        .replace("%u", "")
                        .replace("%U", "")
                        .replace("%f", "")
                        .replace("%F", "")
                        .replace("%i", "")
                        .replace("%c", "")
                        .replace("%k", "");
                    exec = Some(clean.trim().to_string());
                }
                "Comment" if comment.is_empty() => comment = v.trim().to_string(),
                "NoDisplay" | "Hidden" if v.trim().eq_ignore_ascii_case("true") => nodisplay = true,
                _ => {}
            }
        }
    }
    if nodisplay {
        return None;
    }
    Some(SearchItem {
        name: name?,
        subtitle: if comment.is_empty() { "Application".into() } else { comment },
        kind: ItemKind::App { exec: exec? },
    })
}

impl Panel for SearchPanel {
    fn id(&self) -> PanelId {
        PanelId::Search
    }

    fn on_open(&mut self, _ctx: &mut Ctx) {
        self.ensure_loaded();
    }

    fn holds_open(&self) -> bool {
        !self.query.is_empty()
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        self.ensure_loaded();

        let box_r = RectF::new(area.x, area.y, area.w, 34.0);
        p.fill_round(box_r, 10.0, p.theme.surface);
        p.stroke_round(box_r, 10.0, p.theme.accent.with_alpha(0x70), 1.0);
        let prompt = if self.query.is_empty() {
            "Search apps, files & settings (Enter opens · Ctrl+Enter folder)..."
        } else {
            &self.query
        };
        p.text(
            RectF::new(box_r.x + 12.0, box_r.y, box_r.w - 24.0, box_r.h),
            prompt,
            TextStyle {
                size: 13.0,
                color: if self.query.is_empty() { p.theme.muted } else { p.theme.text },
                ..Default::default()
            },
        );

        let list_y = area.y + 40.0;
        let matches = self.matches();
        for (i, app) in matches.iter().enumerate() {
            let row = RectF::new(area.x, list_y + i as f32 * 28.0, area.w, 26.0);
            if row.y + row.h > area.y + area.h - 24.0 {
                break;
            }
            let hov = ctx.hover.is_some_and(|(x, y)| row.contains(x, y));
            if hov || (i == 0 && !self.query.is_empty()) {
                p.fill_round(row, 8.0, if hov { p.theme.surface_hover } else { p.theme.surface });
            }
            p.text(
                RectF::new(row.x + 10.0, row.y, 210.0, row.h),
                &app.name,
                TextStyle { size: 13.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            p.text(
                RectF::new(row.x + 224.0, row.y, row.w - 258.0, row.h),
                &app.subtitle,
                TextStyle { size: 11.0, color: p.theme.muted, align: Align::Right, ..Default::default() },
            );
            if matches!(app.kind, ItemKind::File { .. }) {
                let f_r = RectF::new(row.x + row.w - 28.0, row.y + 2.0, 22.0, 22.0);
                p.text(f_r, "📁", TextStyle { size: 11.0, color: p.theme.muted, align: Align::Center, ..Default::default() });
                hits.push(HitRegion { rect: f_r, action: Action::SearchOpenFolder(i), drag: false });
                hits.push(HitRegion { rect: RectF::new(row.x, row.y, row.w - 30.0, row.h), action: Action::SearchLaunch(i), drag: false });
            } else {
                hits.push(HitRegion { rect: row, action: Action::SearchLaunch(i), drag: false });
            }
        }

        if !self.query.trim().is_empty() {
            let web = RectF::new(area.x, area.y + area.h - 24.0, area.w, 24.0);
            let hov = ctx.hover.is_some_and(|(x, y)| web.contains(x, y));
            p.button(web, &format!("Search the web for \"{}\"", self.query.trim()), false, hov);
            hits.push(HitRegion { rect: web, action: Action::SearchWeb, drag: false });
        }
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        match a {
            Action::SearchLaunch(i) => {
                if let Some(item) = self.matches().get(*i).cloned() {
                    self.launch_item(item, false, ctx);
                    return true;
                }
                false
            }
            Action::SearchOpenFolder(i) => {
                if let Some(item) = self.matches().get(*i).cloned() {
                    self.launch_item(item, true, ctx);
                    return true;
                }
                false
            }
            Action::SearchWeb => {
                let q = self.query.trim().replace(' ', "+");
                let url = format!("https://www.google.com/search?q={q}");
                let _ = Command::new("xdg-open").arg(url).spawn();
                self.query.clear();
                true
            }
            _ => false,
        }
    }

    fn on_key(&mut self, key: gdk::Key, ch: Option<char>, mods: gdk::ModifierType, ctx: &mut Ctx) -> bool {
        if key == gdk::Key::BackSpace {
            self.query.pop();
            return true;
        }
        if key == gdk::Key::Escape {
            self.query.clear();
            return true;
        }
        if key == gdk::Key::Return || key == gdk::Key::KP_Enter {
            if let Some(item) = self.matches().into_iter().next() {
                let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
                self.launch_item(item, ctrl, ctx);
                return true;
            }
            return false;
        }
        if let Some(c) = ch {
            if !c.is_control() {
                self.query.push(c);
                return true;
            }
        }
        false
    }
}
