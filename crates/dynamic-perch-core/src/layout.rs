//! Pure cross-platform island geometry and damped spring physics.

use crate::config::{IslandCfg, MotionPreset, Shape};

/// Float rectangle in DIPs, relative to the island content.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn inset(&self, d: f32) -> RectF {
        RectF {
            x: self.x + d,
            y: self.y + d,
            w: (self.w - 2.0 * d).max(0.0),
            h: (self.h - 2.0 * d).max(0.0),
        }
    }
}

/// Which size the island is showing.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SizeClass {
    Slim,
    Idle,
    Collapsed,
    Peek,
    Level,
    Popup,
    CallPopup,
    CallActive,
    Expanded,
}

#[allow(dead_code)]
impl SizeClass {
    pub const ALL: [SizeClass; 9] = [
        SizeClass::Slim,
        SizeClass::Idle,
        SizeClass::Collapsed,
        SizeClass::Peek,
        SizeClass::Level,
        SizeClass::Popup,
        SizeClass::CallPopup,
        SizeClass::CallActive,
        SizeClass::Expanded,
    ];
}

const PEEK_SIZE: (f32, f32) = (380.0, 96.0);
const LEVEL_SIZE: (f32, f32) = (230.0, 38.0);
const POPUP_SIZE: (f32, f32) = (380.0, 60.0);
const CALL_POPUP_SIZE: (f32, f32) = (430.0, 68.0);
const CALL_ACTIVE_SIZE: (f32, f32) = (330.0, 38.0);
const IDLE_WIDTH: f32 = 160.0;
const IDLE_HEIGHT: f32 = 30.0;
pub const OPEN_WIDTH_MIN: f32 = 520.0;
pub const SLIM_H_MIN: f32 = 2.0;
pub const SLIM_H_MAX: f32 = 12.0;
pub const SHOULDER_DIP: f32 = 12.0;

pub fn shoulder_dip(cfg: &IslandCfg, size: SizeClass) -> f32 {
    match (cfg.shape, size) {
        (Shape::Hanging, SizeClass::Slim) | (Shape::Floating, _) => 0.0,
        (Shape::Hanging, _) => SHOULDER_DIP,
    }
}

pub fn island_size_dip(cfg: &IslandCfg, size: SizeClass) -> (f32, f32) {
    match size {
        SizeClass::Slim => (cfg.slim_w, cfg.slim_h.clamp(SLIM_H_MIN, SLIM_H_MAX)),
        SizeClass::Idle => (
            (IDLE_WIDTH + 2.0 * shoulder_dip(cfg, size)).min(cfg.collapsed_w),
            IDLE_HEIGHT.min(cfg.collapsed_h),
        ),
        SizeClass::Collapsed => (cfg.collapsed_w, cfg.collapsed_h),
        SizeClass::Peek => (
            (PEEK_SIZE.0 + 2.0 * shoulder_dip(cfg, size)).min(cfg.expanded_w),
            PEEK_SIZE.1,
        ),
        SizeClass::Level | SizeClass::Popup => {
            let (w, h) = if size == SizeClass::Level { LEVEL_SIZE } else { POPUP_SIZE };
            ((w + 2.0 * shoulder_dip(cfg, size)).min(cfg.expanded_w), h)
        }
        SizeClass::CallPopup | SizeClass::CallActive => {
            let (w, h) = if size == SizeClass::CallPopup {
                CALL_POPUP_SIZE
            } else {
                CALL_ACTIVE_SIZE
            };
            (
                (w + 2.0 * shoulder_dip(cfg, size)).min(cfg.expanded_w.max(OPEN_WIDTH_MIN)),
                h,
            )
        }
        SizeClass::Expanded => (cfg.expanded_w.max(OPEN_WIDTH_MIN), cfg.expanded_h),
    }
}

pub fn corner_radius(cfg: &IslandCfg, size: SizeClass) -> f32 {
    let (_, h) = island_size_dip(cfg, size);
    let r = match size {
        SizeClass::Slim | SizeClass::Idle | SizeClass::Collapsed | SizeClass::CallActive => {
            cfg.radius_collapsed
        }
        SizeClass::Peek | SizeClass::Level | SizeClass::Popup | SizeClass::CallPopup | SizeClass::Expanded => {
            cfg.radius_expanded
        }
    };
    r.min(h / 2.0)
}

/// Critically-damped 2D spring for smooth notch transitions across desktop platforms.
#[derive(Clone, Debug)]
pub struct Spring2D {
    pub cur_w: f32,
    pub cur_h: f32,
    pub vel_w: f32,
    pub vel_h: f32,
}

impl Spring2D {
    pub fn new(w: f32, h: f32) -> Self {
        Self {
            cur_w: w,
            cur_h: h,
            vel_w: 0.0,
            vel_h: 0.0,
        }
    }

    /// Steps the spring towards `(target_w, target_h)`. Returns `true` if still animating.
    pub fn step(&mut self, target_w: f32, target_h: f32, dt_sec: f32) -> bool {
        self.step_with_motion(target_w, target_h, dt_sec, MotionPreset::Smooth)
    }

    /// Sub-stepped spring integration matching Notchie's `Springs` (height trails width slightly).
    pub fn step_with_motion(
        &mut self,
        target_w: f32,
        target_h: f32,
        dt_sec: f32,
        motion: MotionPreset,
    ) -> bool {
        let (stiff, damp) = motion.spring_params();
        if stiff <= 0.0 {
            let changed = (self.cur_w - target_w).abs() > 0.01 || (self.cur_h - target_h).abs() > 0.01;
            self.cur_w = target_w;
            self.cur_h = target_h;
            self.vel_w = 0.0;
            self.vel_h = 0.0;
            return changed;
        }
        let dt_total = dt_sec.clamp(0.001, 0.07);
        let substeps = (dt_total / 0.006).ceil().max(1.0) as usize;
        let dt = dt_total / substeps as f32;

        let step_1d = |cur: &mut f32, vel: &mut f32, target: f32, k: f32, c: f32| {
            for _ in 0..substeps {
                let accel = (target - *cur) * k - (*vel) * c;
                *vel += accel * dt;
                *cur += (*vel) * dt;
            }
            if (target - *cur).abs() < 0.25 && vel.abs() < 0.5 {
                *cur = target;
                *vel = 0.0;
                false
            } else {
                true
            }
        };
        let mw = step_1d(&mut self.cur_w, &mut self.vel_w, target_w, stiff, damp);
        // Height trails width slightly (0.86x stiffness, 0.9x damping)
        let mh = step_1d(
            &mut self.cur_h,
            &mut self.vel_h,
            target_h,
            stiff * 0.86,
            damp * 0.9,
        );
        mw || mh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_width_respects_minimum() {
        let mut cfg = IslandCfg::default();
        cfg.expanded_w = 300.0;
        let (w, _) = island_size_dip(&cfg, SizeClass::Expanded);
        assert_eq!(w, OPEN_WIDTH_MIN);
    }

    #[test]
    fn floating_shape_has_zero_shoulders() {
        let mut cfg = IslandCfg::default();
        cfg.shape = Shape::Floating;
        assert_eq!(shoulder_dip(&cfg, SizeClass::Expanded), 0.0);
        assert_eq!(shoulder_dip(&cfg, SizeClass::CallPopup), 0.0);
        assert_eq!(shoulder_dip(&cfg, SizeClass::CallActive), 0.0);
        cfg.shape = Shape::Hanging;
        assert_eq!(shoulder_dip(&cfg, SizeClass::Expanded), SHOULDER_DIP);
        assert_eq!(shoulder_dip(&cfg, SizeClass::CallPopup), SHOULDER_DIP);
        assert_eq!(shoulder_dip(&cfg, SizeClass::CallActive), SHOULDER_DIP);
    }

    #[test]
    fn call_sizes_and_clamping() {
        assert_eq!(SizeClass::ALL.len(), 9);
        assert!(SizeClass::ALL.contains(&SizeClass::Peek));
        assert!(SizeClass::ALL.contains(&SizeClass::CallPopup));
        assert!(SizeClass::ALL.contains(&SizeClass::CallActive));

        let mut cfg = IslandCfg::default();
        cfg.shape = Shape::Floating;
        assert_eq!(island_size_dip(&cfg, SizeClass::CallPopup), (430.0, 68.0));
        assert_eq!(island_size_dip(&cfg, SizeClass::CallActive), (330.0, 38.0));

        cfg.shape = Shape::Hanging;
        assert_eq!(
            island_size_dip(&cfg, SizeClass::CallPopup),
            (430.0 + 2.0 * SHOULDER_DIP, 68.0)
        );
        assert_eq!(
            island_size_dip(&cfg, SizeClass::CallActive),
            (330.0 + 2.0 * SHOULDER_DIP, 38.0)
        );

        cfg.expanded_w = 200.0;
        assert_eq!(
            island_size_dip(&cfg, SizeClass::CallPopup),
            (430.0 + 2.0 * SHOULDER_DIP, 68.0)
        );
        assert_eq!(
            island_size_dip(&cfg, SizeClass::CallActive),
            (330.0 + 2.0 * SHOULDER_DIP, 38.0)
        );
        cfg.shape = Shape::Floating;
        assert_eq!(island_size_dip(&cfg, SizeClass::CallPopup), (430.0, 68.0));
        assert_eq!(island_size_dip(&cfg, SizeClass::CallActive), (330.0, 38.0));
    }

    #[test]
    fn call_corner_radii_match_spec_and_clamp() {
        let mut cfg = IslandCfg::default();
        assert_eq!(corner_radius(&cfg, SizeClass::CallPopup), cfg.radius_expanded);
        assert_eq!(corner_radius(&cfg, SizeClass::CallActive), cfg.radius_collapsed);

        cfg.radius_expanded = 60.0;
        cfg.radius_collapsed = 30.0;
        assert_eq!(corner_radius(&cfg, SizeClass::CallPopup), 34.0);
        assert_eq!(corner_radius(&cfg, SizeClass::CallActive), 19.0);
    }

    #[test]
    fn spring_converges_cleanly() {
        let mut s = Spring2D::new(230.0, 32.0);
        for _ in 0..120 {
            s.step(650.0, 290.0, 1.0 / 60.0);
        }
        assert_eq!(s.cur_w, 650.0);
        assert_eq!(s.cur_h, 290.0);
    }
}
