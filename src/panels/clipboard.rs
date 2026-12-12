//! Clipboard history panel using `wl-paste` / `wl-copy` (Wayland).

use std::process::{Command, Stdio};
use std::io::Write;

use serde::{Deserialize, Serialize};

use crate::events::AppEvent;
use crate::kept;
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClipItem {
    pub text: String,
    pub pinned: bool,
}

pub struct ClipboardPanel {
    items: Vec<ClipItem>,
}

impl ClipboardPanel {
    pub fn new() -> Self {
        Self { items: kept::load_json("clipboard.json") }
    }

    fn save(&self) {
        kept::save_json("clipboard.json", &self.items);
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
        if self.items.len() > 25 {
            self.items.truncate(25);
        }
        self.save();
        true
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

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        p.text(
            RectF::new(area.x, area.y, area.w - 70.0, 20.0),
            "Click an item to copy it back to clipboard",
            TextStyle { size: 12.0, color: p.theme.muted, ..Default::default() },
        );
        let clear = RectF::new(area.x + area.w - 64.0, area.y - 2.0, 64.0, 24.0);
        p.button(clear, "Clear", false, ctx.hover.is_some_and(|(x, y)| clear.contains(x, y)));
        hits.push(HitRegion { rect: clear, action: Action::ClipClear, drag: false });

        if self.items.is_empty() {
            p.text(
                area,
                "Clipboard history is empty",
                TextStyle { size: 13.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
            );
            return;
        }

        let mut y = area.y + 28.0;
        for (i, item) in self.items.iter().take(5).enumerate() {
            let row = RectF::new(area.x, y, area.w, 28.0);
            let hov = ctx.hover.is_some_and(|(x, y)| row.contains(x, y));
            p.fill_round(row, 8.0, if hov { p.theme.surface_hover } else { p.theme.surface });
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
            hits.push(HitRegion { rect: RectF::new(row.x, row.y, row.w - 30.0, row.h), action: Action::ClipCopy(i), drag: false });
            hits.push(HitRegion { rect: pin, action: Action::ClipPin(i), drag: false });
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
}
