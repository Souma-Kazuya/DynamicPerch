//! Clipboard history panel: background watcher, search filter, pin, and copy-back.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use gtk4::gdk;
use serde::{Deserialize, Serialize};

use crate::events::{AppEvent, EventSender};
use crate::kept;
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

static WATCHER_STARTED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClipItem {
    pub text: String,
    pub pinned: bool,
}

pub struct ClipboardPanel {
    items: Vec<ClipItem>,
    filter: String,
}

impl ClipboardPanel {
    pub fn new() -> Self {
        Self { items: kept::load_json("clipboard.json"), filter: String::new() }
    }

    fn save(&self) {
        kept::save_json("clipboard.json", &self.items);
    }

    pub fn start_watcher(tx: &EventSender) {
        if WATCHER_STARTED.swap(true, Ordering::SeqCst) {
            return;
        }
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut last = String::new();
            loop {
                if let Ok(out) = Command::new("wl-paste").arg("--no-newline").output() {
                    if out.status.success() {
                        let s = String::from_utf8_lossy(&out.stdout).to_string();
                        let t = s.trim();
                        if !t.is_empty() && t != last {
                            last = t.to_string();
                            tx.send(AppEvent::ClipboardText(last.clone()));
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(1800));
            }
        });
    }

    pub fn push_text(&mut self, text: String) -> bool {
        let t = text.trim();
        if t.is_empty() {
            return false;
        }
        if self.items.first().is_some_and(|x| x.text == t) {
            return false;
        }
        self.items.retain(|x| x.text != t || x.pinned);
        if !self.items.iter().any(|x| x.text == t) {
            self.items.insert(0, ClipItem { text: t.to_string(), pinned: false });
        }
        if self.items.len() > 200 {
            self.items.truncate(200);
        }
        self.save();
        true
    }

    fn filtered_indices(&self) -> Vec<usize> {
        let q = self.filter.trim().to_lowercase();
        self.items
            .iter()
            .enumerate()
            .filter(|(_, item)| q.is_empty() || item.text.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect()
    }
}

pub fn copy_to_clipboard(text: &str) {
    if let Ok(mut child) = Command::new("wl-copy").stdin(Stdio::piped()).spawn() {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
    }
}

impl Panel for ClipboardPanel {
    fn id(&self) -> PanelId {
        PanelId::Clipboard
    }

    fn on_open(&mut self, _ctx: &mut Ctx) {
        if let Ok(out) = Command::new("wl-paste").arg("--no-newline").output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).to_string();
                self.push_text(s);
            }
        }
    }

    fn holds_open(&self) -> bool {
        !self.filter.is_empty()
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let hov = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));

        let search_r = RectF::new(area.x, area.y, area.w - 72.0, 26.0);
        p.fill_round(search_r, 8.0, p.theme.surface);
        p.stroke_round(search_r, 8.0, p.theme.border, 1.0);
        let hint = if self.filter.is_empty() { "Type to filter clipboard history..." } else { &self.filter };
        p.text(
            RectF::new(search_r.x + 10.0, search_r.y, search_r.w - 20.0, search_r.h),
            hint,
            TextStyle { size: 12.0, color: if self.filter.is_empty() { p.theme.muted } else { p.theme.text }, ..Default::default() },
        );

        let clear = RectF::new(area.x + area.w - 64.0, area.y, 64.0, 26.0);
        p.button(clear, "Clear", false, hov(clear));
        hits.push(HitRegion { rect: clear, action: Action::ClipClear, drag: false });

        let indices = self.filtered_indices();
        if indices.is_empty() {
            p.text(
                area,
                "Clipboard history is empty",
                TextStyle { size: 13.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
            );
            return;
        }

        let mut y = area.y + 34.0;
        for idx in indices.into_iter().take(5) {
            let item = &self.items[idx];
            let row = RectF::new(area.x, y, area.w, 28.0);
            p.fill_round(row, 8.0, if hov(row) { p.theme.surface_hover } else { p.theme.surface });
            let preview = item.text.replace('\n', " ");
            p.text(
                RectF::new(row.x + 10.0, row.y, row.w - 42.0, row.h),
                &preview,
                TextStyle { size: 12.0, color: p.theme.text, ..Default::default() },
            );
            let pin = RectF::new(row.x + row.w - 28.0, row.y + 2.0, 24.0, 24.0);
            p.text(
                pin,
                if item.pinned { "★" } else { "☆" },
                TextStyle { size: 13.0, color: if item.pinned { p.theme.accent } else { p.theme.muted }, align: Align::Center, ..Default::default() },
            );
            hits.push(HitRegion { rect: RectF::new(row.x, row.y, row.w - 30.0, row.h), action: Action::ClipCopy(idx), drag: false });
            hits.push(HitRegion { rect: pin, action: Action::ClipPin(idx), drag: false });
            y += 32.0;
        }
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        match a {
            Action::ClipCopy(i) => {
                if let Some(item) = self.items.get(*i) {
                    copy_to_clipboard(&item.text);
                    ctx.tx.send(AppEvent::StatusToast("Copied to clipboard".into()));
                }
                true
            }
            Action::ClipPin(i) => {
                if let Some(item) = self.items.get_mut(*i) {
                    item.pinned = !item.pinned;
                    self.save();
                }
                true
            }
            Action::ClipClear => {
                self.items.retain(|x| x.pinned);
                self.save();
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, e: &AppEvent, _ctx: &mut Ctx) -> bool {
        if let AppEvent::ClipboardText(t) = e {
            return self.push_text(t.clone());
        }
        false
    }

    fn on_key(&mut self, key: gdk::Key, ch: Option<char>, _mods: gdk::ModifierType, _ctx: &mut Ctx) -> bool {
        if key == gdk::Key::BackSpace {
            self.filter.pop();
            return true;
        }
        if key == gdk::Key::Escape {
            self.filter.clear();
            return true;
        }
        if let Some(c) = ch {
            if !c.is_control() {
                self.filter.push(c);
                return true;
            }
        }
        false
    }
}
