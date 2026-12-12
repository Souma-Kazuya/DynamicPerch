//! File Shelf panel: drop files onto the island to keep quick-access references.

use std::path::PathBuf;
use std::process::Command;

use crate::kept;
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

pub struct ShelfPanel {
    paths: Vec<PathBuf>,
}

impl ShelfPanel {
    pub fn new() -> Self {
        Self { paths: kept::load_json("shelf.json") }
    }

    fn save(&self) {
        kept::save_json("shelf.json", &self.paths);
    }
}

impl Panel for ShelfPanel {
    fn id(&self) -> PanelId {
        PanelId::Shelf
    }

    fn on_open(&mut self, _ctx: &mut Ctx) {}

    fn on_files_dropped(&mut self, paths: Vec<PathBuf>, _ctx: &mut Ctx) -> bool {
        let mut added = false;
        for p in paths {
            if !self.paths.contains(&p) {
                self.paths.push(p);
                added = true;
            }
        }
        if added {
            self.save();
        }
        added
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        p.text(
            RectF::new(area.x, area.y, area.w - 70.0, 20.0),
            "Drop files onto the island to pin them here",
            TextStyle { size: 12.0, color: p.theme.muted, ..Default::default() },
        );
        let clear = RectF::new(area.x + area.w - 64.0, area.y - 2.0, 64.0, 24.0);
        p.button(clear, "Clear", false, ctx.hover.is_some_and(|(x, y)| clear.contains(x, y)));
        hits.push(HitRegion { rect: clear, action: Action::ShelfClear, drag: false });

        if self.paths.is_empty() {
            let zone = RectF::new(area.x, area.y + 32.0, area.w, area.h - 36.0);
            p.fill_round(zone, 12.0, p.theme.surface);
            p.stroke_round(zone, 12.0, p.theme.border, 1.0);
            p.text(
                zone,
                "Drag & drop any file from Dolphin / Nautilus / Thunar here",
                TextStyle { size: 13.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
            );
            return;
        }

        let mut y = area.y + 30.0;
        for (i, path) in self.paths.iter().take(5).enumerate() {
            let row = RectF::new(area.x, y, area.w, 28.0);
            let hov = ctx.hover.is_some_and(|(x, y)| row.contains(x, y));
            p.fill_round(row, 8.0, if hov { p.theme.surface_hover } else { p.theme.surface });
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
            let full = path.to_string_lossy();
            p.text(
                RectF::new(row.x + 10.0, row.y, 180.0, row.h),
                name,
                TextStyle { size: 12.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            p.text(
                RectF::new(row.x + 196.0, row.y, row.w - 226.0, row.h),
                &full,
                TextStyle { size: 11.0, color: p.theme.muted, ..Default::default() },
            );
            let rm = RectF::new(row.x + row.w - 26.0, row.y + 2.0, 22.0, 24.0);
            p.text(rm, "✕", TextStyle { size: 11.0, color: p.theme.muted, align: Align::Center, ..Default::default() });
            hits.push(HitRegion { rect: RectF::new(row.x, row.y, row.w - 28.0, row.h), action: Action::ShelfOpen(i), drag: false });
            hits.push(HitRegion { rect: rm, action: Action::ShelfRemove(i), drag: false });
            y += 32.0;
        }
    }

    fn on_action(&mut self, a: &Action, _ctx: &mut Ctx) -> bool {
        match a {
            Action::ShelfOpen(i) => {
                if let Some(p) = self.paths.get(*i) {
                    let _ = Command::new("xdg-open").arg(p).spawn();
                }
                true
            }
            Action::ShelfRemove(i) => {
                if *i < self.paths.len() {
                    self.paths.remove(*i);
                    self.save();
                }
                true
            }
            Action::ShelfClear => {
                self.paths.clear();
                self.save();
                true
            }
            _ => false,
        }
    }
}
