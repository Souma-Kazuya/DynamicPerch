//! AI launcher panel: one-click open in default browser via `xdg-open`.

use std::process::Command;

use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

pub struct AiPanel;

impl AiPanel {
    pub fn new() -> Self {
        Self
    }
}

impl Panel for AiPanel {
    fn id(&self) -> PanelId {
        PanelId::Ai
    }

    fn on_open(&mut self, _ctx: &mut Ctx) {}

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        p.text(
            RectF::new(area.x, area.y, area.w, 22.0),
            "Open an AI assistant in your browser",
            TextStyle { size: 12.0, color: p.theme.muted, ..Default::default() },
        );

        let cols = 2usize;
        let gap = 10.0;
        let card_w = (area.w - gap) / cols as f32;
        let card_h = 54.0;
        let start_y = area.y + 30.0;

        for (i, link) in ctx.cfg.ai.iter().take(6).enumerate() {
            let col = i % cols;
            let row = i / cols;
            let r = RectF::new(
                area.x + col as f32 * (card_w + gap),
                start_y + row as f32 * (card_h + gap),
                card_w,
                card_h,
            );
            let hov = ctx.hover.is_some_and(|(x, y)| r.contains(x, y));
            p.fill_round(r, 12.0, if hov { p.theme.surface_hover } else { p.theme.surface });
            p.text(
                RectF::new(r.x + 14.0, r.y + 8.0, r.w - 28.0, 20.0),
                &link.name,
                TextStyle { size: 14.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            p.text(
                RectF::new(r.x + 14.0, r.y + 28.0, r.w - 28.0, 16.0),
                &link.url,
                TextStyle { size: 11.0, color: p.theme.muted, align: Align::Left, ..Default::default() },
            );
            hits.push(HitRegion { rect: r, action: Action::OpenAi(i), drag: false });
        }
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        if let Action::OpenAi(idx) = a {
            if let Some(link) = ctx.cfg.ai.get(*idx) {
                let _ = Command::new("xdg-open").arg(&link.url).spawn();
            }
            return true;
        }
        false
    }
}
