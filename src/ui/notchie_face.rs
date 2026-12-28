//! Procedural Notchie mascot face (ported from TwinDesk Notchie's `ui/face.js`).
//! Renders a notched-head silhouette (Notchie, Cat, Bunny, or Eyes-only) with
//! smooth cursor-tracking gaze, blinking, poke reactions, and music-beat bounce.

use std::time::Instant;

use gtk4::cairo::Context;
use dynamic_perch_core::config::{FaceStyle, Rgba};
use dynamic_perch_core::layout::RectF;

/// Runtime animation state for the Notchie face.
#[derive(Debug, Clone)]
pub struct NotchieFaceState {
    pub look_x: f32,
    pub look_y: f32,
    pub target_x: f32,
    pub target_y: f32,
    pub blink: f32,       // 0.0 = open, 1.0 = closed
    pub happy: f32,       // 0.0 = neutral, 1.0 = happy/poked
    pub bounce_phase: f32,
    pub dancing: bool,
    pub asleep: bool,
    next_blink_at: Instant,
    blink_end_at: Option<Instant>,
    happy_until: Option<Instant>,
}

impl Default for NotchieFaceState {
    fn default() -> Self {
        Self::new()
    }
}

impl NotchieFaceState {
    pub fn new() -> Self {
        Self {
            look_x: 0.0,
            look_y: 0.0,
            target_x: 0.0,
            target_y: 0.0,
            blink: 0.0,
            happy: 0.0,
            bounce_phase: 0.0,
            dancing: false,
            asleep: false,
            next_blink_at: Instant::now() + std::time::Duration::from_secs(3),
            blink_end_at: None,
            happy_until: None,
        }
    }

    /// Sets the normalized gaze direction `(-1..1, -1..1)` toward the pointer.
    pub fn look_at(&mut self, dx: f32, dy: f32) {
        self.target_x = dx.clamp(-1.0, 1.0);
        self.target_y = dy.clamp(-1.0, 1.0);
    }

    /// Triggers a happy/poke reaction for 1.4 seconds.
    pub fn poke(&mut self) {
        self.happy_until = Some(Instant::now() + std::time::Duration::from_millis(1400));
        self.happy = 1.0;
    }

    /// Advances gaze, blink, happy decay, and music bounce. Returns `true` if redraw is needed.
    pub fn step(&mut self, dt_sec: f32, dancing: bool, asleep: bool) -> bool {
        self.dancing = dancing;
        self.asleep = asleep;
        let now = Instant::now();
        let dt = dt_sec.clamp(0.001, 0.05);
        let mut active = false;

        // Smooth gaze interpolation
        let k = (dt * 12.0).min(1.0);
        if (self.target_x - self.look_x).abs() > 0.01 || (self.target_y - self.look_y).abs() > 0.01 {
            self.look_x += (self.target_x - self.look_x) * k;
            self.look_y += (self.target_y - self.look_y) * k;
            active = true;
        } else {
            self.look_x = self.target_x;
            self.look_y = self.target_y;
        }

        // Blinking
        if !asleep {
            if let Some(end) = self.blink_end_at {
                if now >= end {
                    self.blink_end_at = None;
                    self.blink = 0.0;
                    self.next_blink_at = now + std::time::Duration::from_millis(3200);
                    active = true;
                } else {
                    self.blink = 1.0;
                    active = true;
                }
            } else if now >= self.next_blink_at {
                self.blink_end_at = Some(now + std::time::Duration::from_millis(130));
                self.blink = 1.0;
                active = true;
            }
        } else if self.blink > 0.0 {
            self.blink = 0.0;
        }

        // Happy / poke decay
        if let Some(until) = self.happy_until {
            if now >= until {
                self.happy_until = None;
                self.happy = 0.0;
            } else {
                self.happy = 1.0;
            }
            active = true;
        }

        // Music bounce
        if dancing && !asleep {
            self.bounce_phase = (self.bounce_phase + dt * 6.5) % std::f32::consts::TAU;
            active = true;
        } else if self.bounce_phase != 0.0 {
            self.bounce_phase = 0.0;
            active = true;
        }

        active
    }

    /// Draws the Notchie face centered inside `bounds`.
    pub fn draw(&self, cr: &Context, bounds: RectF, style: FaceStyle, fg: Rgba, accent: Rgba) {
        if style == FaceStyle::None || bounds.w < 8.0 || bounds.h < 8.0 {
            return;
        }
        let s = bounds.w.min(bounds.h);
        let cx = (bounds.x + bounds.w * 0.5) as f64;
        let bounce_y = if self.dancing && !self.asleep {
            (self.bounce_phase.sin() * s * 0.07) as f64
        } else {
            0.0
        };
        let cy = (bounds.y + bounds.h * 0.5) as f64 + bounce_y;
        let r = (s * 0.42) as f64;

        let (fr, fg_c, fb, fa) = fg.rgba_f64();
        let (ar, ag, ab, aa) = accent.rgba_f64();

        cr.save().ok();

        if style != FaceStyle::Eyes {
            // Draw soft body silhouette with ears/notch
            cr.set_source_rgba(fr, fg_c, fb, fa * 0.14);
            self.trace_body(cr, cx, cy, r, style);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(ar, ag, ab, aa * 0.65);
            cr.set_line_width((s as f64 * 0.07).max(1.1));
            let _ = cr.stroke();
        }

        // Eyes
        let eye_dx = r * 0.36;
        let gaze_x = self.look_x as f64 * r * 0.16;
        let gaze_y = self.look_y as f64 * r * 0.12;
        let eye_y = cy - r * 0.05 + gaze_y;

        cr.set_source_rgba(fr, fg_c, fb, fa);
        for side in [-1.0_f64, 1.0_f64] {
            let ex = cx + side * eye_dx + gaze_x;
            if self.asleep {
                // Closed sleeping arc
                cr.set_line_width((s as f64 * 0.075).max(1.2));
                cr.new_path();
                cr.arc(ex, eye_y, r * 0.14, 0.2, std::f64::consts::PI - 0.2);
                let _ = cr.stroke();
            } else if self.happy > 0.5 {
                // Happy ^ ^ eyes
                cr.set_line_width((s as f64 * 0.08).max(1.3));
                cr.new_path();
                cr.move_to(ex - r * 0.14, eye_y + r * 0.04);
                cr.curve_to(ex - r * 0.05, eye_y - r * 0.14, ex + r * 0.05, eye_y - r * 0.14, ex + r * 0.14, eye_y + r * 0.04);
                let _ = cr.stroke();
            } else if self.blink > 0.5 {
                // Blink line
                cr.set_line_width((s as f64 * 0.075).max(1.2));
                cr.new_path();
                cr.move_to(ex - r * 0.13, eye_y);
                cr.line_to(ex + r * 0.13, eye_y);
                let _ = cr.stroke();
            } else {
                // Open rounded pill eyes
                let ew = r * 0.11;
                let eh = r * 0.17;
                cr.save().ok();
                cr.translate(ex, eye_y);
                cr.scale(1.0, eh / ew);
                cr.new_path();
                cr.arc(0.0, 0.0, ew, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
                cr.restore().ok();
            }
        }

        // Small smile when happy or dancing
        if !self.asleep && (self.happy > 0.5 || self.dancing) && style != FaceStyle::Eyes {
            cr.set_source_rgba(ar, ag, ab, aa);
            cr.set_line_width((s as f64 * 0.065).max(1.1));
            cr.new_path();
            cr.arc(cx + gaze_x * 0.5, cy + r * 0.22, r * 0.16, 0.25, std::f64::consts::PI - 0.25);
            let _ = cr.stroke();
        }

        cr.restore().ok();
    }

    fn trace_body(&self, cr: &Context, cx: f64, cy: f64, r: f64, style: FaceStyle) {
        cr.new_path();
        match style {
            FaceStyle::Cat => {
                // Head with pointed cat ears
                cr.move_to(cx - r * 0.9, cy);
                cr.line_to(cx - r * 0.78, cy - r * 0.95);
                cr.line_to(cx - r * 0.25, cy - r * 0.62);
                cr.line_to(cx + r * 0.25, cy - r * 0.62);
                cr.line_to(cx + r * 0.78, cy - r * 0.95);
                cr.line_to(cx + r * 0.9, cy);
                cr.curve_to(cx + r * 0.9, cy + r * 0.82, cx + r * 0.45, cy + r * 0.88, cx, cy + r * 0.88);
                cr.curve_to(cx - r * 0.45, cy + r * 0.88, cx - r * 0.9, cy + r * 0.82, cx - r * 0.9, cy);
                cr.close_path();
            }
            FaceStyle::Bunny => {
                // Head with tall bunny ears
                cr.move_to(cx - r * 0.82, cy + r * 0.05);
                cr.curve_to(cx - r * 0.82, cy - r * 0.45, cx - r * 0.68, cy - r * 1.12, cx - r * 0.42, cy - r * 1.12);
                cr.curve_to(cx - r * 0.18, cy - r * 1.12, cx - r * 0.16, cy - r * 0.62, cx - r * 0.16, cy - r * 0.62);
                cr.line_to(cx + r * 0.16, cy - r * 0.62);
                cr.curve_to(cx + r * 0.16, cy - r * 0.62, cx + r * 0.18, cy - r * 1.12, cx + r * 0.42, cy - r * 1.12);
                cr.curve_to(cx + r * 0.68, cy - r * 1.12, cx + r * 0.82, cy - r * 0.45, cx + r * 0.82, cy + r * 0.05);
                cr.curve_to(cx + r * 0.82, cy + r * 0.82, cx + r * 0.42, cy + r * 0.88, cx, cy + r * 0.88);
                cr.curve_to(cx - r * 0.42, cy + r * 0.88, cx - r * 0.82, cy + r * 0.82, cx - r * 0.82, cy + r * 0.05);
                cr.close_path();
            }
            FaceStyle::Notchie | FaceStyle::Eyes | FaceStyle::None => {
                // Classic Notchie notched-head silhouette
                cr.move_to(cx - r * 0.92, cy);
                cr.curve_to(cx - r * 0.92, cy - r * 0.68, cx - r * 0.56, cy - r * 0.82, cx - r * 0.34, cy - r * 0.78);
                cr.curve_to(cx - r * 0.22, cy - r * 0.76, cx - r * 0.18, cy - r * 0.56, cx, cy - r * 0.56);
                cr.curve_to(cx + r * 0.18, cy - r * 0.56, cx + r * 0.22, cy - r * 0.76, cx + r * 0.34, cy - r * 0.78);
                cr.curve_to(cx + r * 0.56, cy - r * 0.82, cx + r * 0.92, cy - r * 0.68, cx + r * 0.92, cy);
                cr.curve_to(cx + r * 0.92, cy + r * 0.76, cx + r * 0.48, cy + r * 0.86, cx, cy + r * 0.86);
                cr.curve_to(cx - r * 0.48, cy + r * 0.86, cx - r * 0.92, cy + r * 0.76, cx - r * 0.92, cy);
                cr.close_path();
            }
        }
    }
}
