//! Main GTK4 + Layer-Shell application, state machine, animation, and event loop.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use chrono::Local;
use gtk4::prelude::*;
use gtk4::{cairo, gdk, gio, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::config::{Config, config_path, load_config, save_config};
use crate::events::{AppEvent, EventSender};
use crate::layout::{RectF, SizeClass, corner_radius, island_size_dip, shoulder_dip};
use crate::panels::{Ctx, Panel, PanelId, make_panel, panel_order};
use crate::ui::hit::{Action, HitRegion, drag_action, hit_test};
use crate::ui::painter::{Align, Painter, TextStyle};

struct IslandState {
    cfg: Config,
    tx: EventSender,
    rx: Receiver<AppEvent>,
    panels: Vec<Box<dyn Panel>>,
    active: usize,
    expanded: bool,
    hover: Option<(f32, f32)>,
    pointer_inside: bool,
    hover_enter_at: Option<Instant>,
    hover_leave_at: Option<Instant>,
    dragging_action: Option<(RectF, Action)>,
    hits: Vec<HitRegion>,
    cur_w: f32,
    cur_h: f32,
    vel_w: f32,
    vel_h: f32,
    target_w: f32,
    target_h: f32,
    last_win_size: (i32, i32),
    last_frame_us: i64,
    toast: Option<(String, Instant)>,
    layer_shell: bool,
}

impl IslandState {
    fn frame_size(&self) -> (i32, i32) {
        let (ew, eh) = island_size_dip(&self.cfg.island, SizeClass::Expanded);
        let top_pad = match self.cfg.island.shape {
            crate::config::Shape::Hanging => 0,
            crate::config::Shape::Floating => self.cfg.island.top_offset.ceil() as i32,
        };
        (ew.ceil().max(1.0) as i32, eh.ceil().max(1.0) as i32 + top_pad)
    }

    fn current_rect(&self) -> RectF {
        let (fw, _) = self.frame_size();
        let y = match self.cfg.island.shape {
            crate::config::Shape::Hanging => 0.0,
            crate::config::Shape::Floating => self.cfg.island.top_offset,
        };
        RectF::new((fw as f32 - self.cur_w) / 2.0, y, self.cur_w, self.cur_h)
    }

    fn target_size(&self) -> (f32, f32) {
        let sc = if self.expanded { SizeClass::Expanded } else { SizeClass::Collapsed };
        island_size_dip(&self.cfg.island, sc)
    }

    fn active_panel_mut(&mut self) -> &mut Box<dyn Panel> {
        &mut self.panels[self.active]
    }

    fn set_expanded(&mut self, open: bool, win: &gtk4::ApplicationWindow) {
        if self.expanded == open {
            return;
        }
        self.expanded = open;
        let (tw, th) = self.target_size();
        self.target_w = tw;
        self.target_h = th;

        if self.layer_shell {
            win.set_keyboard_mode(if open {
                KeyboardMode::OnDemand
            } else {
                KeyboardMode::None
            });
        }

        let cfg = &self.cfg;
        let tx = &self.tx;
        let hover = self.hover;
        let mut ctx = Ctx { cfg, tx, hover };
        if open {
            self.panels[self.active].on_open(&mut ctx);
        } else {
            self.panels[self.active].on_close(&mut ctx);
        }
    }

    fn update_input_region(&self, win: &gtk4::ApplicationWindow) {
        if let Some(surf) = win.surface() {
            let r = self.current_rect();
            let pad = 4;
            let rect = cairo::RectangleInt::new(
                (r.x as i32 - pad).max(0),
                (r.y as i32 - pad).max(0),
                r.w as i32 + pad * 2,
                r.h as i32 + pad * 2,
            );
            let region = cairo::Region::create_rectangle(&rect);
            surf.set_input_region(Some(&region));
        }
    }
}

pub fn run(app: &gtk4::Application) {
    let (cfg, cfg_err) = load_config();
    if let Some(e) = cfg_err {
        eprintln!("pixelperch-linux: {e}");
    }

    let (tx, rx) = EventSender::new();
    let order = panel_order(&cfg.panels);
    let panels: Vec<Box<dyn Panel>> = order.iter().map(|id| make_panel(*id, &cfg)).collect();
    let (cw, ch) = island_size_dip(&cfg.island, SizeClass::Collapsed);

    let win = gtk4::ApplicationWindow::builder()
        .application(app)
        .title("Dynamic Perch")
        .decorated(false)
        .resizable(false)
        .build();
    win.add_css_class("pixelperch-window");

    let provider = gtk4::CssProvider::new();
    provider.load_from_string(
        "window.pixelperch-window, window.pixelperch-window.background { \
         background-color: transparent; background-image: none; box-shadow: none; border: none; }",
    );
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_USER,
        );
    }

    let layer_shell = gtk4_layer_shell::is_supported();
    if layer_shell {
        win.init_layer_shell();
        win.set_layer(Layer::Overlay);
        win.set_anchor(Edge::Top, true);
        win.set_exclusive_zone(-1);
        win.set_keyboard_mode(KeyboardMode::None);
    }

    let state = Rc::new(RefCell::new(IslandState {
        cfg,
        tx,
        rx,
        panels,
        active: 0,
        expanded: false,
        hover: None,
        pointer_inside: false,
        hover_enter_at: None,
        hover_leave_at: None,
        dragging_action: None,
        hits: Vec::new(),
        cur_w: cw,
        cur_h: ch,
        vel_w: 0.0,
        vel_h: 0.0,
        target_w: cw,
        target_h: ch,
        last_win_size: (cw.ceil() as i32, ch.ceil() as i32),
        last_frame_us: 0,
        toast: None,
        layer_shell,
    }));

    let (fw, fh) = state.borrow().frame_size();
    win.set_default_size(fw, fh);

    let area = gtk4::DrawingArea::new();
    area.set_content_width(fw);
    area.set_content_height(fh);
    area.set_focusable(true);
    win.set_child(Some(&area));

    // Drawing callback
    {
        let st = state.clone();
        area.set_draw_func(move |_area, cr, _w, _h| {
            let mut s = st.borrow_mut();
            s.hits.clear();
            let rect = s.current_rect();
            let sc = if s.expanded { SizeClass::Expanded } else { SizeClass::Collapsed };
            let rad = corner_radius(&s.cfg.island, sc);
            let sh = shoulder_dip(&s.cfg.island, sc);
            let shape = s.cfg.island.shape;

            // Clear surface
            cr.set_operator(cairo::Operator::Clear);
            let _ = cr.paint();
            cr.set_operator(cairo::Operator::Over);

            let theme = s.cfg.theme.clone();
            let p = Painter::new(cr, &theme);
            p.draw_island_shell(rect, rad, shape, sh);

            if !s.expanded || s.cur_h < 90.0 {
                // Collapsed pill view: clock + live indicator
                let now = Local::now();
                let time_str = now.format("%-I:%M %p").to_string();
                let date_str = now.format("%a %d").to_string();
                let inner = RectF::new(rect.x + sh + 14.0, rect.y, rect.w - 2.0 * (sh + 14.0), rect.h);

                let ind = s.panels.iter().find_map(|pan| pan.strip_indicator());
                if let Some(ind) = ind {
                    p.text(
                        RectF::new(inner.x, inner.y, inner.w * 0.58, inner.h),
                        &ind.text,
                        TextStyle { size: 12.0, bold: true, color: ind.color, ..Default::default() },
                    );
                    p.text(
                        RectF::new(inner.x + inner.w * 0.6, inner.y, inner.w * 0.4, inner.h),
                        &time_str,
                        TextStyle { size: 13.0, bold: true, mono: true, color: p.theme.text, align: Align::Right, ..Default::default() },
                    );
                } else {
                    p.text(
                        RectF::new(inner.x, inner.y, inner.w * 0.5, inner.h),
                        &time_str,
                        TextStyle { size: 13.0, bold: true, mono: true, color: p.theme.text, ..Default::default() },
                    );
                    p.text(
                        RectF::new(inner.x + inner.w * 0.5, inner.y, inner.w * 0.5, inner.h),
                        &date_str,
                        TextStyle { size: 12.0, color: p.theme.muted, align: Align::Right, ..Default::default() },
                    );
                }
                return;
            }

            // Expanded view: Tab strip + active panel
            let inner = RectF::new(rect.x + sh + 16.0, rect.y + 10.0, rect.w - 2.0 * (sh + 16.0), rect.h - 22.0);
            let tab_h = 30.0;
            let n = s.panels.len().max(1) as f32;
            let gap = 4.0;
            let tab_w = ((inner.w - gap * (n - 1.0)) / n).min(48.0);
            let total_w = n * tab_w + (n - 1.0) * gap;
            let tab_x0 = inner.x + ((inner.w - total_w) / 2.0).max(0.0);

            let mut hits = Vec::new();
            for (i, pan) in s.panels.iter().enumerate() {
                let tr = RectF::new(tab_x0 + i as f32 * (tab_w + gap), inner.y, tab_w, tab_h);
                let active = i == s.active;
                let hov = s.hover.is_some_and(|(x, y)| tr.contains(x, y));
                let bg = if active {
                    theme.accent.with_alpha(0x40)
                } else if hov {
                    theme.surface_hover
                } else {
                    crate::config::Rgba(0, 0, 0, 0)
                };
                if bg.3 > 0 {
                    p.fill_round(tr, 8.0, bg);
                }
                p.text(
                    tr,
                    pan.id().icon(),
                    TextStyle {
                        size: 14.0,
                        bold: active,
                        color: if active { theme.accent } else { theme.muted },
                        align: Align::Center,
                        ..Default::default()
                    },
                );
                hits.push(HitRegion { rect: tr, action: Action::SelectTab(pan.id()), drag: false });
            }

            let content = RectF::new(inner.x, inner.y + tab_h + 12.0, inner.w, inner.h - tab_h - 12.0);
            let mut p = Painter::new(cr, &theme);
            let hover = s.hover;
            let cfg = s.cfg.clone();
            let tx = s.tx.clone();
            let ctx = Ctx { cfg: &cfg, tx: &tx, hover };
            let active_idx = s.active;
            s.panels[active_idx].draw(&mut p, content, &mut hits, &ctx);

            // Optional toast overlay
            if let Some((msg, at)) = &s.toast {
                if at.elapsed() < Duration::from_secs(2) {
                    let tr = RectF::new(rect.x + rect.w / 2.0 - 90.0, rect.y + rect.h - 32.0, 180.0, 22.0);
                    p.fill_round(tr, 8.0, theme.accent);
                    p.text(
                        tr,
                        msg,
                        TextStyle { size: 11.0, bold: true, color: theme.bg, align: Align::Center, ..Default::default() },
                    );
                }
            }

            s.hits = hits;
        });
    }

    // Motion / Hover tracking
    let motion = gtk4::EventControllerMotion::new();
    {
        let st = state.clone();
        let area_c = area.clone();
        motion.connect_enter(move |_, x, y| {
            let mut s = st.borrow_mut();
            s.pointer_inside = true;
            s.hover = Some((x as f32, y as f32));
            s.hover_leave_at = None;
            if !s.expanded && s.hover_enter_at.is_none() {
                s.hover_enter_at = Some(Instant::now());
            }
            area_c.queue_draw();
        });
    }
    {
        let st = state.clone();
        let area_c = area.clone();
        motion.connect_motion(move |_, x, y| {
            let mut s = st.borrow_mut();
            s.hover = Some((x as f32, y as f32));
            if let Some((r, base)) = s.dragging_action.clone() {
                let f = ((x as f32 - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
                let act = drag_action(&base, f);
                let cfg = s.cfg.clone();
                let tx = s.tx.clone();
                let hover = s.hover;
                let mut ctx = Ctx { cfg: &cfg, tx: &tx, hover };
                let idx = s.active;
                s.panels[idx].on_action(&act, &mut ctx);
            }
            area_c.queue_draw();
        });
    }
    {
        let st = state.clone();
        motion.connect_leave(move |_| {
            let mut s = st.borrow_mut();
            s.pointer_inside = false;
            s.hover = None;
            s.hover_enter_at = None;
            s.dragging_action = None;
            if s.expanded {
                s.hover_leave_at = Some(Instant::now());
            }
        });
    }
    area.add_controller(motion);

    // Click & Drag
    let click = gtk4::GestureClick::new();
    click.set_button(1);
    {
        let st = state.clone();
        let area_c = area.clone();
        let win_c = win.clone();
        click.connect_pressed(move |_, _n, x, y| {
            area_c.grab_focus();
            let mut s = st.borrow_mut();
            if !s.expanded {
                s.set_expanded(true, &win_c);
                area_c.queue_draw();
                return;
            }
            let hit = hit_test(&s.hits, x as f32, y as f32).cloned();
            if let Some(h) = hit {
                if h.drag {
                    s.dragging_action = Some((h.rect, h.action.clone()));
                    let f = ((x as f32 - h.rect.x) / h.rect.w.max(1.0)).clamp(0.0, 1.0);
                    let act = drag_action(&h.action, f);
                    let cfg = s.cfg.clone();
                    let tx = s.tx.clone();
                    let hover = s.hover;
                    let mut ctx = Ctx { cfg: &cfg, tx: &tx, hover };
                    let idx = s.active;
                    s.panels[idx].on_action(&act, &mut ctx);
                } else if let Action::SelectTab(id) = h.action {
                    if let Some(pos) = s.panels.iter().position(|p| p.id() == id) {
                        if pos != s.active {
                            let cfg = s.cfg.clone();
                            let tx = s.tx.clone();
                            let hover = s.hover;
                            let mut ctx = Ctx { cfg: &cfg, tx: &tx, hover };
                            let old = s.active;
                            s.panels[old].on_close(&mut ctx);
                            s.active = pos;
                            s.panels[pos].on_open(&mut ctx);
                        }
                    }
                } else {
                    let cfg = s.cfg.clone();
                    let tx = s.tx.clone();
                    let hover = s.hover;
                    let mut ctx = Ctx { cfg: &cfg, tx: &tx, hover };
                    let idx = s.active;
                    s.panels[idx].on_action(&h.action, &mut ctx);
                }
                area_c.queue_draw();
            }
        });
    }
    {
        let st = state.clone();
        click.connect_released(move |_, _n, _x, _y| {
            st.borrow_mut().dragging_action = None;
        });
    }
    area.add_controller(click);

    // Right-click menu (Quit / Reload Config)
    let rclick = gtk4::GestureClick::new();
    rclick.set_button(3);
    {
        let app_c = app.clone();
        let st = state.clone();
        let area_c = area.clone();
        rclick.connect_pressed(move |_, _n, x, y| {
            let menu = gio::Menu::new();
            menu.append(Some("Settings (config.toml)"), Some("app.settings"));
            menu.append(Some("Reload Config"), Some("app.reload"));
            menu.append(Some("Quit Dynamic Perch"), Some("app.quit"));

            let act_settings = gio::SimpleAction::new("settings", None);
            act_settings.connect_activate(|_, _| {
                let p = config_path();
                let _ = std::process::Command::new("xdg-open").arg(p).spawn();
            });
            app_c.add_action(&act_settings);

            let act_quit = gio::SimpleAction::new("quit", None);
            let app_q = app_c.clone();
            act_quit.connect_activate(move |_, _| app_q.quit());
            app_c.add_action(&act_quit);

            let act_reload = gio::SimpleAction::new("reload", None);
            let st_r = st.clone();
            let area_r = area_c.clone();
            act_reload.connect_activate(move |_, _| {
                let (cfg, _) = load_config();
                st_r.borrow_mut().cfg = cfg;
                area_r.queue_draw();
            });
            app_c.add_action(&act_reload);

            let pop = gtk4::PopoverMenu::from_model(Some(&menu));
            pop.set_parent(&area_c);
            pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            pop.popup();
        });
    }
    area.add_controller(rclick);

    // Keyboard input
    let key_ctrl = gtk4::EventControllerKey::new();
    {
        let st = state.clone();
        let area_c = area.clone();
        let win_c = win.clone();
        key_ctrl.connect_key_pressed(move |_, key, _code, _mods| {
            let mut s = st.borrow_mut();
            if key == gdk::Key::Escape && !s.active_panel_mut().holds_open() {
                s.set_expanded(false, &win_c);
                area_c.queue_draw();
                return glib::Propagation::Stop;
            }
            let ch = key.to_unicode();
            let cfg = s.cfg.clone();
            let tx = s.tx.clone();
            let hover = s.hover;
            let mut ctx = Ctx { cfg: &cfg, tx: &tx, hover };
            let idx = s.active;
            if s.panels[idx].on_key(key, ch, &mut ctx) {
                area_c.queue_draw();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    area.add_controller(key_ctrl);

    // Drag & Drop File Shelf
    let drop_target = gtk4::DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
    {
        let st = state.clone();
        let area_c = area.clone();
        let win_c = win.clone();
        drop_target.connect_drop(move |_, val, _x, _y| {
            if let Ok(file) = val.get::<gio::File>() {
                if let Some(path) = file.path() {
                    let mut s = st.borrow_mut();
                    if let Some(pos) = s.panels.iter().position(|p| p.id() == PanelId::Shelf) {
                        s.active = pos;
                        s.set_expanded(true, &win_c);
                        let cfg = s.cfg.clone();
                        let tx = s.tx.clone();
                        let hover = s.hover;
                        let mut ctx = Ctx { cfg: &cfg, tx: &tx, hover };
                        s.panels[pos].on_files_dropped(vec![PathBuf::from(path)], &mut ctx);
                        area_c.queue_draw();
                        return true;
                    }
                }
            }
            false
        });
    }
    area.add_controller(drop_target);

    // VSync-synced frame-clock spring animation + hover/collapse + event drainage
    {
        let st = state.clone();
        let win_c = win.clone();
        area.add_tick_callback(move |area_c, clock| {
            let frame_us = clock.frame_time();
            let mut s = st.borrow_mut();
            let dt = if s.last_frame_us == 0 {
                1.0 / 60.0
            } else {
                ((frame_us - s.last_frame_us) as f32 / 1_000_000.0).clamp(0.001, 0.05)
            };
            s.last_frame_us = frame_us;

            let mut dirty = false;

            // Drain background events
            let mut events = Vec::new();
            while let Ok(ev) = s.rx.try_recv() {
                events.push(ev);
            }
            for ev in events {
                match &ev {
                    AppEvent::StatusToast(msg) => {
                        s.toast = Some((msg.clone(), Instant::now()));
                        dirty = true;
                    }
                    AppEvent::SetWeatherPlace(place) => {
                        s.cfg.weather_place = place.clone();
                        save_config(&s.cfg);
                        s.toast = Some((format!("Location saved: {place}"), Instant::now()));
                        dirty = true;
                    }
                    _ => {}
                }
                let cfg = s.cfg.clone();
                let tx = s.tx.clone();
                let hover = s.hover;
                let mut ctx = Ctx { cfg: &cfg, tx: &tx, hover };
                for pan in &mut s.panels {
                    if pan.on_event(&ev, &mut ctx) {
                        dirty = true;
                    }
                }
            }

            // Hover-to-open
            if !s.expanded {
                if let Some(t) = s.hover_enter_at {
                    if t.elapsed() >= Duration::from_millis(s.cfg.island.hover_delay_ms as u64) {
                        s.hover_enter_at = None;
                        s.set_expanded(true, &win_c);
                        dirty = true;
                    }
                }
            } else if !s.pointer_inside && !s.active_panel_mut().holds_open() {
                if let Some(t) = s.hover_leave_at {
                    if t.elapsed() >= Duration::from_millis(s.cfg.island.collapse_delay_ms as u64) {
                        s.hover_leave_at = None;
                        s.set_expanded(false, &win_c);
                        dirty = true;
                    }
                }
            }

            // Critically damped spring integration (stiffness = 280, damping = 2 * sqrt(280) ≈ 33.5)
            let stiffness = 280.0f32;
            let damping = 32.0f32;
            let dw = s.target_w - s.cur_w;
            let dh = s.target_h - s.cur_h;
            if dw.abs() > 0.25 || dh.abs() > 0.25 || s.vel_w.abs() > 0.5 || s.vel_h.abs() > 0.5 {
                let aw = stiffness * dw - damping * s.vel_w;
                let ah = stiffness * dh - damping * s.vel_h;
                s.vel_w += aw * dt;
                s.vel_h += ah * dt;
                s.cur_w += s.vel_w * dt;
                s.cur_h += s.vel_h * dt;
                dirty = true;
            } else if (s.cur_w - s.target_w).abs() > 0.01 || (s.cur_h - s.target_h).abs() > 0.01 {
                s.cur_w = s.target_w;
                s.cur_h = s.target_h;
                s.vel_w = 0.0;
                s.vel_h = 0.0;
                dirty = true;
            }

            if dirty {
                let ir = (s.cur_w.round() as i32, s.cur_h.round() as i32);
                if ir != s.last_win_size {
                    s.last_win_size = ir;
                    s.update_input_region(&win_c);
                }
                area_c.queue_draw();
            }
            glib::ControlFlow::Continue
        });
    }

    // 1-second background tick for clock, reminders, timer, MPRIS, and KDE Connect
    {
        let st = state.clone();
        let area_c = area.clone();
        let mut kde_ticks = 0u32;
        crate::panels::kdeconnect::KdeConnectPanel::poll_once(&st.borrow().tx);
        glib::timeout_add_local(Duration::from_secs(1), move || {
            let mut s = st.borrow_mut();
            for pan in &mut s.panels {
                pan.tick_1s();
            }
            crate::panels::music::MusicPanel::poll_once(&s.tx);
            kde_ticks = kde_ticks.wrapping_add(1);
            if kde_ticks % 10 == 0 {
                crate::panels::kdeconnect::KdeConnectPanel::poll_once(&s.tx);
            }
            std::mem::drop(s);
            area_c.queue_draw();
            glib::ControlFlow::Continue
        });
    }

    win.present();
    state.borrow().update_input_region(&win);
}
