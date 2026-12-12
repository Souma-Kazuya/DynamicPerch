//! App & web Search panel scanning XDG `.desktop` entries.

use std::path::PathBuf;
use std::process::Command;

use gtk4::gdk;

use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

#[derive(Clone, Debug)]
struct DesktopApp {
    name: String,
    exec: String,
    comment: String,
}

pub struct SearchPanel {
    query: String,
    apps: Vec<DesktopApp>,
    loaded: bool,
}

impl SearchPanel {
    pub fn new() -> Self {
        Self { query: String::new(), apps: Vec::new(), loaded: false }
    }

    fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let mut dirs = vec![PathBuf::from("/usr/share/applications")];
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".local/share/applications"));
        }
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) != Some("desktop") {
                    continue;
                }
                if let Some(app) = parse_desktop(&path) {
                    self.apps.push(app);
                }
            }
        }
        self.apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        self.apps.dedup_by(|a, b| a.name == b.name);
    }

    fn matches(&self) -> Vec<&DesktopApp> {
        let q = self.query.trim().to_lowercase();
        if q.is_empty() {
            return self.apps.iter().take(6).collect();
        }
        self.apps
            .iter()
            .filter(|a| a.name.to_lowercase().contains(&q) || a.comment.to_lowercase().contains(&q))
            .take(6)
            .collect()
    }
}

fn parse_desktop(path: &PathBuf) -> Option<DesktopApp> {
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
    Some(DesktopApp { name: name?, exec: exec?, comment })
}

fn launch_exec(exec: &str) {
    let _ = Command::new("sh").args(["-c", &format!("nohup {exec} >/dev/null 2>&1 &")]).spawn();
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
            "Type to search Linux apps or press Enter to launch..."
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

        let list_y = area.y + 42.0;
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
                RectF::new(row.x + 10.0, row.y, 200.0, row.h),
                &app.name,
                TextStyle { size: 13.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            p.text(
                RectF::new(row.x + 216.0, row.y, row.w - 226.0, row.h),
                &app.comment,
                TextStyle { size: 11.0, color: p.theme.muted, align: Align::Right, ..Default::default() },
            );
            hits.push(HitRegion { rect: row, action: Action::SearchLaunch(i), drag: false });
        }

        if !self.query.trim().is_empty() {
            let web = RectF::new(area.x, area.y + area.h - 24.0, area.w, 24.0);
            let hov = ctx.hover.is_some_and(|(x, y)| web.contains(x, y));
            p.button(web, &format!("Search the web for \"{}\"", self.query.trim()), false, hov);
            hits.push(HitRegion { rect: web, action: Action::SearchWeb, drag: false });
        }
    }

    fn on_action(&mut self, a: &Action, _ctx: &mut Ctx) -> bool {
        match a {
            Action::SearchLaunch(i) => {
                if let Some(app) = self.matches().get(*i) {
                    launch_exec(&app.exec);
                    self.query.clear();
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

    fn on_key(&mut self, key: gdk::Key, ch: Option<char>, _ctx: &mut Ctx) -> bool {
        if key == gdk::Key::BackSpace {
            self.query.pop();
            return true;
        }
        if key == gdk::Key::Escape {
            self.query.clear();
            return true;
        }
        if key == gdk::Key::Return || key == gdk::Key::KP_Enter {
            if let Some(app) = self.matches().first() {
                launch_exec(&app.exec);
                self.query.clear();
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
