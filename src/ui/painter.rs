//! Cairo + PangoCairo drawing toolkit matching PixelPerch's `Painter` abstraction.

use gtk4::cairo;
use gtk4::pango;
use gtk4::prelude::GdkCairoContextExt;
use pangocairo;

use crate::config::{Rgba, Shape, Theme, ThemePreset};
use crate::layout::RectF;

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

pub struct Painter<'a> {
    pub cr: &'a cairo::Context,
    pub theme: &'a Theme,
}

impl<'a> Painter<'a> {
    pub fn new(cr: &'a cairo::Context, theme: &'a Theme) -> Self {
        Self { cr, theme }
    }

    pub fn set_color(&self, c: Rgba) {
        let (r, g, b, a) = c.rgba_f64();
        self.cr.set_source_rgba(r, g, b, a);
    }

    fn round_rect_path(&self, r: RectF, radius: f32) {
        let x = r.x as f64;
        let y = r.y as f64;
        let w = r.w as f64;
        let h = r.h as f64;

        if self.theme.preset == ThemePreset::Cyberpunk {
            let cut = (radius as f64 * 0.75).clamp(2.0, 10.0).min(w / 2.5).min(h / 2.5);
            self.cr.new_sub_path();
            self.cr.move_to(x + cut, y);
            self.cr.line_to(x + w, y);
            self.cr.line_to(x + w, y + h - cut);
            self.cr.line_to(x + w - cut, y + h);
            self.cr.line_to(x, y + h);
            self.cr.line_to(x, y + cut);
            self.cr.close_path();
            return;
        }

        let rad = (radius as f64).min(w / 2.0).min(h / 2.0).max(0.0);
        let deg = std::f64::consts::PI / 180.0;

        self.cr.new_sub_path();
        self.cr.arc(x + w - rad, y + rad, rad, -90.0 * deg, 0.0 * deg);
        self.cr.arc(x + w - rad, y + h - rad, rad, 0.0 * deg, 90.0 * deg);
        self.cr.arc(x + rad, y + h - rad, rad, 90.0 * deg, 180.0 * deg);
        self.cr.arc(x + rad, y + rad, rad, 180.0 * deg, 270.0 * deg);
        self.cr.close_path();
    }

    fn paint_liquid_glass_sheen(&self, r: RectF) {
        let grad = cairo::LinearGradient::new(
            r.x as f64,
            r.y as f64,
            r.x as f64,
            (r.y + r.h) as f64,
        );
        if self.theme.preset == ThemePreset::DynamicGlass {
            // Dynamic Glass: solid black at the screen edge fading into clear glass below
            grad.add_color_stop_rgba(0.0, 0.0, 0.0, 0.0, 0.96);
            grad.add_color_stop_rgba(0.24, 0.0, 0.0, 0.0, 0.85);
            grad.add_color_stop_rgba(0.58, 0.08, 0.11, 0.18, 0.35);
            grad.add_color_stop_rgba(1.0, 0.49, 0.78, 1.0, 0.16);
        } else {
            grad.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.22);
            grad.add_color_stop_rgba(0.35, 1.0, 1.0, 1.0, 0.05);
            grad.add_color_stop_rgba(0.75, 0.49, 0.78, 1.0, 0.03);
            grad.add_color_stop_rgba(1.0, 0.49, 0.78, 1.0, 0.11);
        }
        let _ = self.cr.set_source(&grad);
        let _ = self.cr.fill_preserve();
    }

    fn stroke_glass_border(&self, r: RectF) {
        if self.theme.preset == ThemePreset::DynamicGlass {
            // Directional specular rim: transparent at top edge, bright glass rim toward bottom
            let grad = cairo::LinearGradient::new(
                r.x as f64,
                r.y as f64,
                r.x as f64,
                (r.y + r.h) as f64,
            );
            grad.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.0);
            grad.add_color_stop_rgba(0.34, 1.0, 1.0, 1.0, 0.04);
            grad.add_color_stop_rgba(0.65, 1.0, 1.0, 1.0, 0.22);
            grad.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.52);
            let _ = self.cr.set_source(&grad);
            self.cr.set_line_width(1.25);
            let _ = self.cr.stroke();
        } else {
            self.set_color(self.theme.border);
            self.cr.set_line_width(if self.theme.preset == ThemePreset::LiquidGlass {
                1.25
            } else {
                1.0
            });
            let _ = self.cr.stroke();
        }
    }

    /// Draws the island silhouette: either a floating pill/card or a hanging notch
    /// flush with the top edge (curved shoulders for Glass/Standard, chamfered HUD for Cyberpunk).
    pub fn draw_island_shell(&self, r: RectF, radius: f32, shape: Shape, shoulder: f32) {
        if self.theme.preset == ThemePreset::Cyberpunk {
            let x0 = r.x as f64;
            let y0 = r.y as f64;
            let w = r.w as f64;
            let h = r.h as f64;
            let s = match shape {
                Shape::Hanging if shoulder > 0.5 => shoulder as f64,
                _ => 0.0,
            };
            let cut = (radius as f64 * 0.7).clamp(6.0, 14.0).min((w - 2.0 * s) / 3.0).min(h / 2.0);
            self.cr.new_path();
            if s > 0.5 {
                self.cr.move_to(x0, y0);
                self.cr.line_to(x0 + s, y0 + s * 0.7);
                self.cr.line_to(x0 + s, y0 + h - cut);
                self.cr.line_to(x0 + s + cut, y0 + h);
                self.cr.line_to(x0 + w - s - cut, y0 + h);
                self.cr.line_to(x0 + w - s, y0 + h - cut);
                self.cr.line_to(x0 + w - s, y0 + s * 0.7);
                self.cr.line_to(x0 + w, y0);
                self.cr.close_path();
            } else {
                self.round_rect_path(r, radius);
            }
            self.set_color(self.theme.bg);
            let _ = self.cr.fill_preserve();
            self.set_color(self.theme.border);
            self.cr.set_line_width(1.5);
            let _ = self.cr.stroke();

            // Cyber neon-cyan bottom HUD accent bar
            if h >= 20.0 {
                let bx = x0 + s + cut + 12.0;
                let bw = (w - 2.0 * (s + cut + 12.0)).max(24.0);
                self.cr.new_path();
                self.cr.move_to(bx, y0 + h - 1.0);
                self.cr.line_to(bx + bw, y0 + h - 1.0);
                self.set_color(self.theme.ok);
                self.cr.set_line_width(2.0);
                let _ = self.cr.stroke();
            }
            return;
        }

        match shape {
            Shape::Floating => {
                self.round_rect_path(r, radius);
                self.set_color(self.theme.bg);
                let _ = self.cr.fill_preserve();
                if matches!(self.theme.preset, ThemePreset::LiquidGlass | ThemePreset::DynamicGlass) {
                    self.paint_liquid_glass_sheen(r);
                }
                self.stroke_glass_border(r);
            }
            Shape::Hanging => {
                let s = shoulder as f64;
                if s <= 0.5 {
                    self.round_rect_path(r, radius);
                    self.set_color(self.theme.bg);
                    let _ = self.cr.fill();
                    return;
                }
                let x0 = r.x as f64;
                let y0 = r.y as f64;
                let w = r.w as f64;
                let h = r.h as f64;
                let rad = (radius as f64).min((w - 2.0 * s) / 2.0).min(h).max(0.0);
                let deg = std::f64::consts::PI / 180.0;

                self.cr.new_path();
                self.cr.move_to(x0, y0);
                self.cr.curve_to(x0 + s * 0.55, y0, x0 + s, y0 + s * 0.45, x0 + s, y0 + s);
                self.cr.line_to(x0 + s, y0 + h - rad);
                self.cr.arc_negative(x0 + s + rad, y0 + h - rad, rad, 180.0 * deg, 90.0 * deg);
                self.cr.line_to(x0 + w - s - rad, y0 + h);
                self.cr.arc_negative(x0 + w - s - rad, y0 + h - rad, rad, 90.0 * deg, 0.0 * deg);
                self.cr.line_to(x0 + w - s, y0 + s);
                self.cr.curve_to(x0 + w - s, y0 + s * 0.45, x0 + w - s * 0.55, y0, x0 + w, y0);
                self.cr.close_path();

                self.set_color(self.theme.bg);
                let _ = self.cr.fill_preserve();
                if matches!(self.theme.preset, ThemePreset::LiquidGlass | ThemePreset::DynamicGlass) {
                    self.paint_liquid_glass_sheen(r);
                }
                self.stroke_glass_border(r);
            }
        }
    }

    pub fn fill_round(&self, r: RectF, radius: f32, color: Rgba) {
        self.round_rect_path(r, radius);
        self.set_color(color);
        let _ = self.cr.fill();
    }

    /// Radial ambient glow behind the active panel/media (Notchie `#glow`), clipped to `bounds`.
    pub fn paint_ambient_glow(&self, bounds: RectF, radius: f32, cx: f32, cy: f32, glow_r: f32, color: Rgba) {
        let _ = self.cr.save();
        self.round_rect_path(bounds, radius);
        self.cr.clip();
        let (r, g, b, _) = color.rgba_f64();
        let grad = cairo::RadialGradient::new(cx as f64, cy as f64, 4.0, cx as f64, cy as f64, glow_r as f64);
        grad.add_color_stop_rgba(0.0, r, g, b, 0.28);
        grad.add_color_stop_rgba(0.55, r, g, b, 0.10);
        grad.add_color_stop_rgba(1.0, r, g, b, 0.0);
        let _ = self.cr.set_source(&grad);
        let _ = self.cr.paint();
        let _ = self.cr.restore();
    }

    pub fn draw_pixbuf_round(&self, r: RectF, radius: f32, pb: &gdk_pixbuf::Pixbuf) {
        let pw = pb.width() as f64;
        let ph = pb.height() as f64;
        if pw <= 0.0 || ph <= 0.0 {
            return;
        }
        let scale = (r.w as f64 / pw).max(r.h as f64 / ph);
        let draw_w = pw * scale;
        let draw_h = ph * scale;
        let ox = r.x as f64 + (r.w as f64 - draw_w) / 2.0;
        let oy = r.y as f64 + (r.h as f64 - draw_h) / 2.0;

        let _ = self.cr.save();
        self.round_rect_path(r, radius);
        self.cr.clip();
        self.cr.translate(ox, oy);
        self.cr.scale(scale, scale);
        self.cr.set_source_pixbuf(pb, 0.0, 0.0);
        let _ = self.cr.paint();
        let _ = self.cr.restore();
    }

    pub fn stroke_round(&self, r: RectF, radius: f32, color: Rgba, width: f32) {
        self.round_rect_path(r, radius);
        self.set_color(color);
        self.cr.set_line_width(width as f64);
        let _ = self.cr.stroke();
    }

    pub fn circle(&self, cx: f32, cy: f32, radius: f32, color: Rgba) {
        self.cr.new_sub_path();
        self.cr.arc(cx as f64, cy as f64, radius as f64, 0.0, std::f64::consts::TAU);
        self.set_color(color);
        let _ = self.cr.fill();
    }

    #[allow(dead_code)]
    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Rgba, width: f32) {
        self.cr.new_path();
        self.cr.move_to(x1 as f64, y1 as f64);
        self.cr.line_to(x2 as f64, y2 as f64);
        self.set_color(color);
        self.cr.set_line_width(width as f64);
        self.cr.set_line_cap(cairo::LineCap::Round);
        let _ = self.cr.stroke();
    }

    pub fn progress_bar(&self, r: RectF, frac: f32, track: Rgba, fill: Rgba) {
        let rad = r.h / 2.0;
        self.fill_round(r, rad, track);
        let fw = (r.w * frac.clamp(0.0, 1.0)).max(if frac > 0.01 { r.h } else { 0.0 });
        if fw > 0.0 {
            self.fill_round(RectF::new(r.x, r.y, fw, r.h), rad, fill);
        }
    }

    pub fn text(&self, r: RectF, s: &str, style: TextStyle) {
        if r.w <= 1.0 || r.h <= 1.0 {
            return;
        }
        let layout = pangocairo::functions::create_layout(self.cr);
        let mut desc = pango::FontDescription::new();
        desc.set_family(if style.mono { "monospace" } else { "sans-serif" });
        desc.set_absolute_size((style.size as f64) * pango::SCALE as f64);
        desc.set_weight(if style.bold { pango::Weight::Semibold } else { pango::Weight::Normal });
        layout.set_font_description(Some(&desc));
        layout.set_width((r.w * pango::SCALE as f32) as i32);
        layout.set_alignment(match style.align {
            Align::Left => pango::Alignment::Left,
            Align::Center => pango::Alignment::Center,
            Align::Right => pango::Alignment::Right,
        });
        if style.ellipsis {
            layout.set_ellipsize(pango::EllipsizeMode::End);
        } else {
            layout.set_wrap(pango::WrapMode::WordChar);
        }
        layout.set_text(s);

        let (ink, logical) = layout.pixel_extents();
        let text_h = logical.height() as f64;
        let y_off = if style.ellipsis && style.align == Align::Center && s.chars().count() <= 2 && ink.height() > 0 {
            r.y as f64 + (r.h as f64 - ink.height() as f64) / 2.0 - ink.y() as f64
        } else if style.ellipsis {
            r.y as f64 + ((r.h as f64 - text_h) / 2.0).max(0.0)
        } else {
            r.y as f64
        };

        let _ = self.cr.save();
        self.cr.rectangle(r.x as f64, r.y as f64, r.w as f64, r.h as f64);
        self.cr.clip();
        self.cr.move_to(r.x as f64, y_off);
        self.set_color(style.color);
        pangocairo::functions::show_layout(self.cr, &layout);
        let _ = self.cr.restore();
    }

    pub fn button(&self, r: RectF, label: &str, active: bool, hovered: bool) {
        let bg = if active {
            self.theme.accent.with_alpha(0x40)
        } else if hovered {
            self.theme.surface_hover
        } else {
            self.theme.surface
        };
        let fg = if active { self.theme.accent } else { self.theme.text };
        self.fill_round(r, 8.0, bg);
        if active {
            self.stroke_round(r, 8.0, self.theme.accent.with_alpha(0xB0), 1.0);
        } else if self.theme.preset == ThemePreset::LiquidGlass {
            self.stroke_round(r, 8.0, self.theme.border.with_alpha(0x30), 0.8);
        } else if self.theme.preset == ThemePreset::Cyberpunk {
            self.stroke_round(r, 8.0, self.theme.border.with_alpha(0x45), 0.9);
        }
        let pad_x = if r.w < 52.0 { 2.0 } else { 6.0 };
        self.text(
            RectF::new(r.x + pad_x, r.y, (r.w - pad_x * 2.0).max(1.0), r.h),
            label,
            TextStyle { size: if r.w < 52.0 { 11.0 } else { 12.0 }, bold: active, color: fg, align: Align::Center, ..Default::default() },
        );
    }
}
