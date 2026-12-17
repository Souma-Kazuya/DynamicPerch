//! Platform-independent vector & text draw list rendered by GDI+ on Windows.

use dynamic_perch_core::config::{Rgba, Shape, Theme, ThemePreset};
use dynamic_perch_core::layout::RectF;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct TextStyle {
    pub size: f32,
    pub bold: bool,
    pub color: Rgba,
    pub align: Align,
    pub ellipsis: bool,
    pub mono: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: 13.0,
            bold: false,
            color: Rgba(0xFF, 0xFF, 0xFF, 0xFF),
            align: Align::Left,
            ellipsis: true,
            mono: false,
        }
    }
}

#[derive(Clone, Debug)]
pub enum DrawCmd {
    IslandShell {
        rect: RectF,
        radius: f32,
        shape: Shape,
        shoulder: f32,
        theme: Theme,
    },
    FillRound {
        rect: RectF,
        radius: f32,
        color: Rgba,
        cyber: bool,
    },
    StrokeRound {
        rect: RectF,
        radius: f32,
        color: Rgba,
        width: f32,
        cyber: bool,
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color: Rgba,
        width: f32,
    },
    Text {
        rect: RectF,
        text: String,
        style: TextStyle,
    },
}

pub struct DrawList {
    pub theme: Theme,
    pub cmds: Vec<DrawCmd>,
}

impl DrawList {
    pub fn new(theme: Theme) -> Self {
        Self {
            theme,
            cmds: Vec::with_capacity(64),
        }
    }

    pub fn draw_island_shell(&mut self, rect: RectF, radius: f32, shape: Shape, shoulder: f32) {
        self.cmds.push(DrawCmd::IslandShell {
            rect,
            radius,
            shape,
            shoulder,
            theme: self.theme.clone(),
        });
    }

    pub fn fill_round(&mut self, rect: RectF, radius: f32, color: Rgba) {
        self.cmds.push(DrawCmd::FillRound {
            rect,
            radius,
            color,
            cyber: self.theme.preset == ThemePreset::Cyberpunk,
        });
    }

    pub fn stroke_round(&mut self, rect: RectF, radius: f32, color: Rgba, width: f32) {
        self.cmds.push(DrawCmd::StrokeRound {
            rect,
            radius,
            color,
            width,
            cyber: self.theme.preset == ThemePreset::Cyberpunk,
        });
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, color: Rgba, width: f32) {
        self.cmds.push(DrawCmd::Line {
            x1,
            y1,
            x2,
            y2,
            color,
            width,
        });
    }

    pub fn text(&mut self, rect: RectF, text: impl Into<String>, style: TextStyle) {
        self.cmds.push(DrawCmd::Text {
            rect,
            text: text.into(),
            style,
        });
    }

    pub fn button(&mut self, rect: RectF, label: &str, active: bool, hovered: bool) {
        let bg = if active {
            self.theme.accent.with_alpha(0x40)
        } else if hovered {
            self.theme.surface_hover
        } else {
            self.theme.surface
        };
        let border = if active {
            self.theme.accent.with_alpha(0xAA)
        } else {
            self.theme.border
        };
        self.fill_round(rect, 7.0, bg);
        self.stroke_round(rect, 7.0, border, 1.0);
        self.text(
            rect.inset(2.0),
            label,
            TextStyle {
                size: 11.5,
                bold: active,
                color: if active {
                    self.theme.accent
                } else {
                    self.theme.text
                },
                align: Align::Center,
                ..Default::default()
            },
        );
    }

    pub fn progress_bar(&mut self, rect: RectF, frac: f32) {
        self.fill_round(rect, rect.h / 2.0, self.theme.surface);
        let fill_w = (rect.w * frac.clamp(0.0, 1.0)).max(if frac > 0.0 { 4.0 } else { 0.0 });
        if fill_w > 0.0 {
            self.fill_round(
                RectF::new(rect.x, rect.y, fill_w, rect.h),
                rect.h / 2.0,
                self.theme.accent,
            );
        }
    }
}
