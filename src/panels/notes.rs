//! Persistent Notes scratchpad (`~/.local/share/pixelperch/notes.txt`).

use gtk4::gdk;

use crate::kept;
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

pub struct NotesPanel {
    text: String,
}

impl NotesPanel {
    pub fn new() -> Self {
        Self { text: kept::load_text("notes.txt") }
    }

    fn save(&self) {
        kept::save_text("notes.txt", &self.text);
    }
}

impl Panel for NotesPanel {
    fn id(&self) -> PanelId {
        PanelId::Notes
    }

    fn on_open(&mut self, _ctx: &mut Ctx) {}

    fn holds_open(&self) -> bool {
        true
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        p.text(
            RectF::new(area.x, area.y, area.w - 70.0, 20.0),
            "Quick Notes (just type — saved automatically)",
            TextStyle { size: 12.0, color: p.theme.muted, ..Default::default() },
        );

        let clear = RectF::new(area.x + area.w - 64.0, area.y - 2.0, 64.0, 24.0);
        let hov = ctx.hover.is_some_and(|(x, y)| clear.contains(x, y));
        p.button(clear, "Clear", false, hov);
        hits.push(HitRegion { rect: clear, action: Action::NotesClear, drag: false });

        let box_r = RectF::new(area.x, area.y + 28.0, area.w, area.h - 30.0);
        p.fill_round(box_r, 12.0, p.theme.surface);
        p.stroke_round(box_r, 12.0, p.theme.border, 1.0);

        let display = if self.text.is_empty() {
            "Start typing a note here...".to_string()
        } else {
            format!("{}|", self.text)
        };
        let color = if self.text.is_empty() { p.theme.muted } else { p.theme.text };
        p.text(
            box_r.inset(12.0),
            &display,
            TextStyle { size: 13.0, color, align: Align::Left, ellipsis: false, ..Default::default() },
        );
    }

    fn on_action(&mut self, a: &Action, _ctx: &mut Ctx) -> bool {
        if matches!(a, Action::NotesClear) {
            self.text.clear();
            self.save();
            return true;
        }
        false
    }

    fn on_key(&mut self, key: gdk::Key, ch: Option<char>, _mods: gdk::ModifierType, _ctx: &mut Ctx) -> bool {
        if key == gdk::Key::BackSpace {
            self.text.pop();
            self.save();
            return true;
        }
        if key == gdk::Key::Return || key == gdk::Key::KP_Enter {
            self.text.push('\n');
            self.save();
            return true;
        }
        if let Some(c) = ch {
            if !c.is_control() {
                self.text.push(c);
                self.save();
                return true;
            }
        }
        false
    }
}
