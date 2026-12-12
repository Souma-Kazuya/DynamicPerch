//! Tools panel: Linux screenshot capture (`spectacle` / `grim` + `slurp`).

use std::process::Command;

use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

pub struct ToolsPanel {
    last_status: String,
}

impl ToolsPanel {
    pub fn new() -> Self {
        Self { last_status: "Choose a tool below".into() }
    }
}

fn take_screenshot(region: bool) -> String {
    // Prefer KDE Spectacle if present, otherwise grim + slurp on wlroots
    if Command::new("which").arg("spectacle").output().is_ok_and(|o| o.status.success()) {
        let flag = if region { "-r" } else { "-f" };
        let _ = Command::new("spectacle").args([flag, "-b", "-c"]).spawn();
        return if region { "Spectacle region capture launched".into() } else { "Spectacle fullscreen capture saved".into() };
    }
    let out = format!(
        "{}/Pictures/pixelperch-{}.png",
        std::env::var("HOME").unwrap_or_else(|_| ".".into()),
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    if region {
        let cmd = format!("grim -g \"$(slurp)\" \"{out}\" && wl-copy < \"{out}\"");
        let _ = Command::new("sh").args(["-c", &cmd]).spawn();
    } else {
        let cmd = format!("grim \"{out}\" && wl-copy < \"{out}\"");
        let _ = Command::new("sh").args(["-c", &cmd]).spawn();
    }
    format!("Saved screenshot to {out}")
}

impl Panel for ToolsPanel {
    fn id(&self) -> PanelId {
        PanelId::Tools
    }

    fn on_open(&mut self, _ctx: &mut Ctx) {}

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let card_w = (area.w - 14.0) / 2.0;
        let r1 = RectF::new(area.x, area.y + 12.0, card_w, 86.0);
        let r2 = RectF::new(area.x + card_w + 14.0, area.y + 12.0, card_w, 86.0);

        let h1 = ctx.hover.is_some_and(|(x, y)| r1.contains(x, y));
        let h2 = ctx.hover.is_some_and(|(x, y)| r2.contains(x, y));

        p.fill_round(r1, 12.0, if h1 { p.theme.surface_hover } else { p.theme.surface });
        p.text(
            RectF::new(r1.x, r1.y + 16.0, r1.w, 24.0),
            "✂  Region Screenshot",
            TextStyle { size: 14.0, bold: true, color: p.theme.text, align: Align::Center, ..Default::default() },
        );
        p.text(
            RectF::new(r1.x, r1.y + 44.0, r1.w, 20.0),
            "Select an area (Spectacle / slurp)",
            TextStyle { size: 11.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
        );

        p.fill_round(r2, 12.0, if h2 { p.theme.surface_hover } else { p.theme.surface });
        p.text(
            RectF::new(r2.x, r2.y + 16.0, r2.w, 24.0),
            "▣  Fullscreen Screenshot",
            TextStyle { size: 14.0, bold: true, color: p.theme.text, align: Align::Center, ..Default::default() },
        );
        p.text(
            RectF::new(r2.x, r2.y + 44.0, r2.w, 20.0),
            "Capture entire display to clipboard",
            TextStyle { size: 11.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
        );

        hits.push(HitRegion { rect: r1, action: Action::ToolScreenshotRegion, drag: false });
        hits.push(HitRegion { rect: r2, action: Action::ToolScreenshotFull, drag: false });

        p.text(
            RectF::new(area.x, area.y + 116.0, area.w, 24.0),
            &self.last_status,
            TextStyle { size: 12.0, color: p.theme.accent, align: Align::Center, ..Default::default() },
        );
    }

    fn on_action(&mut self, a: &Action, _ctx: &mut Ctx) -> bool {
        match a {
            Action::ToolScreenshotRegion => {
                self.last_status = take_screenshot(true);
                true
            }
            Action::ToolScreenshotFull => {
                self.last_status = take_screenshot(false);
                true
            }
            _ => false,
        }
    }
}
