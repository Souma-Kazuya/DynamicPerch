//! Main GTK4 + Layer-Shell application, state machine, popups, drag-out, and event loop.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use chrono::Local;
use gtk4::prelude::*;
use gtk4::{cairo, gdk, gio, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::agent_ipc::{AgentReplyWire, PendingAgentRequest, is_approved_choice, to_notice};
use crate::config::{Config, Idle, Theme, ThemePreset, load_config, save_config};
use crate::dock::DockHandle;
use crate::events::{AppEvent, EventSender, PopupKind};
use crate::layout::{RectF, SizeClass, corner_radius, island_size_dip, shoulder_dip};
use crate::panels::{Ctx, Panel, PanelId, make_panel, panel_order};
use crate::settings_win::open_settings_window;
use crate::ui::hit::{Action, HitRegion, drag_action, hit_test};
use crate::ui::painter::{Align, Painter, TextStyle};

struct IslandState {
    app: gtk4::Application,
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
    active_popup: Option<(PopupKind, Instant)>,
    pending_drop: Option<Vec<PathBuf>>,
    agent_queue: VecDeque<PendingAgentRequest>,
    update_offer: Option<(String, String)>,
    dock: DockHandle,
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

    fn desired_size_class(&self) -> SizeClass {
        if self.cfg.island.paused {
            return SizeClass::Slim;
        }
        if self.expanded || self.pending_drop.is_some() || !self.agent_queue.is_empty() {
            return SizeClass::Expanded;
        }
        if let Some((kind, _)) = &self.active_popup {
            return match kind {
                PopupKind::Level { .. } => SizeClass::Level,
                PopupKind::Notice { .. } => SizeClass::Popup,
            };
        }
        let has_ind = self.panels.iter().any(|p| p.strip_indicator().is_some());
        if has_ind {
            SizeClass::Collapsed
        } else {
            match self.cfg.island.idle {
                Idle::Line => SizeClass::Slim,
                Idle::Clock | Idle::Pill => SizeClass::Collapsed,
            }
        }
    }

    fn sync_target(&mut self) {
        let sc = self.desired_size_class();
        let (tw, th) = island_size_dip(&self.cfg.island, sc);
        self.target_w = tw;
        self.target_h = th;
    }

    fn current_rect(&self) -> RectF {
        let (fw, _) = self.frame_size();
        let y = match self.cfg.island.shape {
            crate::config::Shape::Hanging => 0.0,
            crate::config::Shape::Floating => self.cfg.island.top_offset,
        };
        RectF::new((fw as f32 - self.cur_w) / 2.0, y, self.cur_w, self.cur_h)
    }

    fn active_panel_mut(&mut self) -> &mut Box<dyn Panel> {
        &mut self.panels[self.active]
    }

    fn set_expanded(&mut self, open: bool, win: &gtk4::ApplicationWindow) {
        if self.expanded == open {
            return;
        }
        self.expanded = open;
        if open {
            self.active_popup = None;
        } else {
            self.pending_drop = None;
        }
        self.sync_target();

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

    fn rebuild_panels(&mut self) {
        let current_id = self.panels.get(self.active).map(|p| p.id());
        let order = panel_order(&self.cfg.panels);
        self.panels = order.iter().map(|id| make_panel(*id, &self.cfg, &self.tx)).collect();
        self.active = current_id
            .and_then(|id| self.panels.iter().position(|p| p.id() == id))
            .unwrap_or(0);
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

fn focus_app_window(app_hint: &str) {
    let hint = app_hint.to_string();
    std::thread::spawn(move || {
        // KDE KWin (kdotool), Hyprland (hyprctl), or X11 (wmctrl)
        let _ = std::process::Command::new("sh")
            .args([
                "-c",
                &format!(
                    "kdotool search --name \"{0}\" windowactivate 2>/dev/null || \
                     hyprctl dispatch focuswindow \"title:{0}\" 2>/dev/null || \
                     wmctrl -a \"{0}\" 2>/dev/null",
                    hint.replace('"', "")
                ),
            ])
            .spawn();
    });
}

fn check_updates(tx: EventSender) {
    std::thread::spawn(move || {
        let url = "https://api.github.com/repos/Souma-Kazuya/DynamicPerch/releases/latest";
        let Ok(resp) = ureq::get(url).set("User-Agent", "DynamicPerch").call() else { return };
        let Ok(json) = resp.into_json::<serde_json::Value>() else { return };
        let tag = json["tag_name"].as_str().unwrap_or("").trim_start_matches('v');
        let html = json["html_url"].as_str().unwrap_or("https://github.com/Souma-Kazuya/DynamicPerch/releases").to_string();
        if !tag.is_empty() && tag != env!("CARGO_PKG_VERSION") {
            tx.send(AppEvent::UpdateAvailable { version: tag.to_string(), url: html });
        }
    });
}

pub fn run(app: &gtk4::Application, args: &[String]) {
    let (cfg, cfg_err) = load_config();
    if let Some(e) = cfg_err {
        eprintln!("dynamic-perch: {e}");
    }

    let (tx, rx) = EventSender::new();
    let order = panel_order(&cfg.panels);
    let panels: Vec<Box<dyn Panel>> = order.iter().map(|id| make_panel(*id, &cfg, &tx)).collect();
    let (cw, ch) = island_size_dip(&cfg.island, SizeClass::Collapsed);
    let dock = DockHandle::new(app, cfg.clone(), tx.clone());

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
        gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_USER);
    }

    let layer_shell = gtk4_layer_shell::is_supported();
    if layer_shell {
        win.init_layer_shell();
        win.set_layer(Layer::Overlay);
        win.set_anchor(Edge::Top, true);
        win.set_exclusive_zone(-1);
        win.set_keyboard_mode(KeyboardMode::None);
    }

    // Start background services
    crate::agent_ipc::start_server(tx.clone());
    crate::panels::notifications::NotificationsPanel::start_listener(&tx);
    if cfg.general.clipboard_watcher {
        crate::panels::clipboard::ClipboardPanel::start_watcher(&tx);
    }
    if cfg.general.updates {
        check_updates(tx.clone());
    }

    let state = Rc::new(RefCell::new(IslandState {
        app: app.clone(),
        cfg,
        tx: tx.clone(),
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
        active_popup: None,
        pending_drop: None,
        agent_queue: VecDeque::new(),
        update_offer: None,
        dock,
        layer_shell,
    }));

    if args.iter().any(|a| a == "--settings") {
        tx.send(AppEvent::OpenSettings);
    }
    if args.iter().any(|a| a == "--search") {
        tx.send(AppEvent::OpenSearch);
    }
    if args.iter().any(|a| a == "--screenshot") {
        crate::panels::tools::take_screenshot(true);
    }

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
            let sc = s.desired_size_class();
            let rad = corner_radius(&s.cfg.island, sc);
            let sh = shoulder_dip(&s.cfg.island, sc);
            let shape = s.cfg.island.shape;

            cr.set_operator(cairo::Operator::Clear);
            let _ = cr.paint();
            cr.set_operator(cairo::Operator::Over);

            let theme = s.cfg.theme.clone();
            let p = Painter::new(cr, &theme);
            p.draw_island_shell(rect, rad, shape, sh);

            // Slim thin-line mode
            if sc == SizeClass::Slim && !s.expanded {
                return;
            }

            // Popup state (Volume / Brightness / Notification / Reminder)
            if !s.expanded {
                if let Some((popup, _)) = &s.active_popup {
                    let inner = RectF::new(rect.x + sh + 16.0, rect.y + 6.0, rect.w - 2.0 * (sh + 16.0), rect.h - 12.0);
                    match popup {
                        PopupKind::Level { icon, label, frac } => {
                            p.text(
                                RectF::new(inner.x, inner.y, 26.0, inner.h),
                                icon,
                                TextStyle { size: 14.0, color: theme.accent, align: Align::Center, ..Default::default() },
                            );
                            p.text(
                                RectF::new(inner.x + 28.0, inner.y, 56.0, inner.h),
                                label,
                                TextStyle { size: 12.0, bold: true, color: theme.text, ..Default::default() },
                            );
                            p.progress_bar(
                                RectF::new(inner.x + 88.0, inner.y + (inner.h - 8.0) / 2.0, inner.w - 92.0, 8.0),
                                *frac,
                                theme.surface,
                                theme.accent,
                            );
                        }
                        PopupKind::Notice { icon, title, body } => {
                            p.text(
                                RectF::new(inner.x, inner.y, 28.0, inner.h),
                                icon,
                                TextStyle { size: 18.0, color: theme.accent, align: Align::Center, ..Default::default() },
                            );
                            p.text(
                                RectF::new(inner.x + 34.0, inner.y + 4.0, inner.w - 38.0, 20.0),
                                title,
                                TextStyle { size: 13.0, bold: true, color: theme.text, ..Default::default() },
                            );
                            p.text(
                                RectF::new(inner.x + 34.0, inner.y + 24.0, inner.w - 38.0, 18.0),
                                body,
                                TextStyle { size: 11.5, color: theme.muted, ..Default::default() },
                            );
                        }
                    }
                    return;
                }
            }

            if !s.expanded || s.cur_h < 90.0 {
                if s.cfg.island.idle == Idle::Pill && s.panels.iter().all(|pan| pan.strip_indicator().is_none()) {
                    return;
                }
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

            let inner = RectF::new(rect.x + sh + 16.0, rect.y + 10.0, rect.w - 2.0 * (sh + 16.0), rect.h - 22.0);
            let mut hits = Vec::new();

            // CLI Agent Confirmation overlay (highest priority when queued)
            if let Some(req) = s.agent_queue.front() {
                let hov = |r: RectF| s.hover.is_some_and(|(x, y)| r.contains(x, y));
                let q_badge = if s.agent_queue.len() > 1 {
                    format!("✦ {}  (1 of {})", req.prompt.agent.to_uppercase(), s.agent_queue.len())
                } else {
                    format!("✦ {} — CONFIRMATION REQUIRED", req.prompt.agent.to_uppercase())
                };
                p.text(
                    RectF::new(inner.x, inner.y + 4.0, inner.w, 18.0),
                    &q_badge,
                    TextStyle { size: 11.0, bold: true, color: theme.accent, ..Default::default() },
                );
                p.text(
                    RectF::new(inner.x, inner.y + 26.0, inner.w, 40.0),
                    &req.prompt.title,
                    TextStyle { size: 16.0, bold: true, color: theme.text, ellipsis: false, ..Default::default() },
                );

                let detail_r = RectF::new(inner.x, inner.y + 72.0, inner.w, 84.0);
                p.fill_round(detail_r, 10.0, theme.surface);
                p.stroke_round(detail_r, 10.0, theme.accent.with_alpha(0x70), 1.0);
                let detail_txt = if req.prompt.detail.is_empty() {
                    "No extra details provided."
                } else {
                    &req.prompt.detail
                };
                p.text(
                    detail_r.inset(12.0),
                    detail_txt,
                    TextStyle { size: 12.5, mono: true, color: theme.text, ellipsis: false, ..Default::default() },
                );

                let n = req.prompt.options.len().max(1) as f32;
                let gap = 10.0;
                let bw = ((inner.w - gap * (n - 1.0)) / n).min(180.0);
                let total_bw = n * bw + (n - 1.0) * gap;
                let bx0 = inner.x + (inner.w - total_bw) / 2.0;
                let by = inner.y + inner.h - 60.0;
                for (i, opt) in req.prompt.options.iter().enumerate() {
                    let br = RectF::new(bx0 + i as f32 * (bw + gap), by, bw, 34.0);
                    p.button(br, opt, i == 0, hov(br));
                    hits.push(HitRegion { rect: br, action: Action::AgentChoice(i), drag: false });
                }

                p.text(
                    RectF::new(inner.x, inner.y + inner.h - 20.0, inner.w, 16.0),
                    "Enter / Y = Approve  ·  Esc / N = Deny",
                    TextStyle { size: 10.5, color: theme.muted, align: Align::Center, ..Default::default() },
                );
                s.hits = hits;
                return;
            }

            // Drop choice overlay ("Keep on shelf" vs "Convert" vs "Send to Phone")
            if let Some(paths) = &s.pending_drop {
                let hov = |r: RectF| s.hover.is_some_and(|(x, y)| r.contains(x, y));
                p.text(
                    RectF::new(inner.x, inner.y + 20.0, inner.w, 24.0),
                    &format!("Dropped {} file(s) — choose an action:", paths.len()),
                    TextStyle { size: 15.0, bold: true, color: theme.text, align: Align::Center, ..Default::default() },
                );
                let bw = (inner.w - 24.0) / 3.0;
                let by = inner.y + 70.0;
                let r1 = RectF::new(inner.x, by, bw, 74.0);
                let r2 = RectF::new(inner.x + bw + 12.0, by, bw, 74.0);
                let r3 = RectF::new(inner.x + 2.0 * (bw + 12.0), by, bw, 74.0);
                p.button(r1, "▤ Keep on Shelf", true, hov(r1));
                p.button(r2, "✂ Convert", false, hov(r2));
                p.button(r3, "⇄ Send to Phone", false, hov(r3));
                hits.push(HitRegion { rect: r1, action: Action::DropKeepShelf, drag: false });
                hits.push(HitRegion { rect: r2, action: Action::DropConvert, drag: false });
                hits.push(HitRegion { rect: r3, action: Action::DropSendPhone, drag: false });

                let cancel = RectF::new(inner.x + inner.w / 2.0 - 44.0, by + 96.0, 88.0, 28.0);
                p.button(cancel, "Cancel", false, hov(cancel));
                hits.push(HitRegion { rect: cancel, action: Action::DropCancel, drag: false });
                s.hits = hits;
                return;
            }

            // Expanded view: Tab strip + active panel
            let tab_h = 30.0;
            let update_w = if s.update_offer.is_some() { 64.0 } else { 0.0 };
            let n = s.panels.len().max(1) as f32;
            let gap = 3.0;
            let avail_w = inner.w - update_w;
            let tab_w = ((avail_w - gap * (n - 1.0)) / n).min(44.0);
            let total_w = n * tab_w + (n - 1.0) * gap;
            let tab_x0 = inner.x + ((avail_w - total_w) / 2.0).max(0.0);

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
                        size: 13.5,
                        bold: active,
                        color: if active { theme.accent } else { theme.muted },
                        align: Align::Center,
                        ..Default::default()
                    },
                );
                hits.push(HitRegion { rect: tr, action: Action::SelectTab(pan.id()), drag: false });
            }

            if let Some((ver, _)) = &s.update_offer {
                let ur = RectF::new(inner.x + inner.w - 60.0, inner.y + 3.0, 60.0, 24.0);
                let hov = s.hover.is_some_and(|(x, y)| ur.contains(x, y));
                p.button(ur, &format!("↑ v{ver}"), true, hov);
                hits.push(HitRegion { rect: ur, action: Action::OpenUpdate, drag: false });
            }

            let content = RectF::new(inner.x, inner.y + tab_h + 12.0, inner.w, inner.h - tab_h - 12.0);
            let mut p = Painter::new(cr, &theme);
            let hover = s.hover;
            let cfg = s.cfg.clone();
            let tx = s.tx.clone();
            let ctx = Ctx { cfg: &cfg, tx: &tx, hover };
            let active_idx = s.active;
            s.panels[active_idx].draw(&mut p, content, &mut hits, &ctx);

            if let Some((msg, at)) = &s.toast {
                if at.elapsed() < Duration::from_secs(2) {
                    let tr = RectF::new(rect.x + rect.w / 2.0 - 110.0, rect.y + rect.h - 32.0, 220.0, 22.0);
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
            if !s.expanded && !s.cfg.island.paused && s.hover_enter_at.is_none() {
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

    // Scroll wheel (Quick Controls page flip)
    let scroll = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::VERTICAL);
    {
        let st = state.clone();
        let area_c = area.clone();
        scroll.connect_scroll(move |_, _dx, dy| {
            let mut s = st.borrow_mut();
            if s.expanded && s.active_panel_mut().on_wheel(dy) {
                area_c.queue_draw();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    area.add_controller(scroll);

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
                s.cfg.island.paused = false;
                s.set_expanded(true, &win_c);
                area_c.queue_draw();
                return;
            }
            let hit = hit_test(&s.hits, x as f32, y as f32).cloned();
            if let Some(h) = hit {
                match h.action {
                    Action::OpenUpdate => {
                        if let Some((_, url)) = &s.update_offer {
                            let _ = std::process::Command::new("xdg-open").arg(url).spawn();
                        }
                    }
                    Action::AgentChoice(idx) => {
                        if let Some(req) = s.agent_queue.pop_front() {
                            let choice = req.prompt.options.get(idx).cloned().unwrap_or_else(|| "Cancel".into());
                            let approved = is_approved_choice(idx, &choice);
                            if approved {
                                if let Some(hint) = &req.focus_hint {
                                    focus_app_window(hint);
                                }
                            }
                            if let Some(rtx) = req.reply_tx {
                                let _ = rtx.send(AgentReplyWire { approved, choice, index: idx });
                            }
                            if s.agent_queue.is_empty() {
                                s.set_expanded(false, &win_c);
                            }
                        }
                    }
                    Action::DropKeepShelf => {
                        if let Some(paths) = s.pending_drop.take() {
                            if let Some(pos) = s.panels.iter().position(|p| p.id() == PanelId::Shelf) {
                                s.active = pos;
                                let cfg = s.cfg.clone();
                                let tx = s.tx.clone();
                                let hover = s.hover;
                                let mut ctx = Ctx { cfg: &cfg, tx: &tx, hover };
                                s.panels[pos].on_files_dropped(paths, &mut ctx);
                            }
                        }
                    }
                    Action::DropConvert => {
                        if let Some(paths) = s.pending_drop.take() {
                            if let Some(pos) = s.panels.iter().position(|p| p.id() == PanelId::Tools) {
                                s.active = pos;
                                let cfg = s.cfg.clone();
                                let tx = s.tx.clone();
                                let hover = s.hover;
                                let mut ctx = Ctx { cfg: &cfg, tx: &tx, hover };
                                s.panels[pos].on_files_dropped(paths, &mut ctx);
                            }
                        }
                    }
                    Action::DropSendPhone => {
                        if let Some(paths) = s.pending_drop.take() {
                            for p in paths {
                                let _ = std::process::Command::new("kdeconnect-cli").arg("--share").arg(p).spawn();
                            }
                            s.toast = Some(("Sent to KDE Connect".into(), Instant::now()));
                            s.set_expanded(false, &win_c);
                        }
                    }
                    Action::DropCancel => {
                        s.pending_drop = None;
                        s.set_expanded(false, &win_c);
                    }
                    Action::SelectTab(id) => {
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
                    }
                    _ if h.drag => {
                        s.dragging_action = Some((h.rect, h.action.clone()));
                        let f = ((x as f32 - h.rect.x) / h.rect.w.max(1.0)).clamp(0.0, 1.0);
                        let act = drag_action(&h.action, f);
                        let cfg = s.cfg.clone();
                        let tx = s.tx.clone();
                        let hover = s.hover;
                        let mut ctx = Ctx { cfg: &cfg, tx: &tx, hover };
                        let idx = s.active;
                        s.panels[idx].on_action(&act, &mut ctx);
                    }
                    _ => {
                        let cfg = s.cfg.clone();
                        let tx = s.tx.clone();
                        let hover = s.hover;
                        let mut ctx = Ctx { cfg: &cfg, tx: &tx, hover };
                        let idx = s.active;
                        s.panels[idx].on_action(&h.action, &mut ctx);
                    }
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

    // Right-click menu
    let rclick = gtk4::GestureClick::new();
    rclick.set_button(3);
    {
        let app_c = app.clone();
        let st = state.clone();
        let area_c = area.clone();
        rclick.connect_pressed(move |_, _n, x, y| {
            let menu = gio::Menu::new();
            menu.append(Some("Settings"), Some("app.settings"));
            menu.append(Some("Pause / Resume Notch"), Some("app.pause"));
            menu.append(Some("Reload Config"), Some("app.reload"));
            menu.append(Some("Quit Dynamic Perch"), Some("app.quit"));

            let act_settings = gio::SimpleAction::new("settings", None);
            let st_s = st.clone();
            act_settings.connect_activate(move |_, _| {
                st_s.borrow().tx.send(AppEvent::OpenSettings);
            });
            app_c.add_action(&act_settings);

            let act_pause = gio::SimpleAction::new("pause", None);
            let st_p = st.clone();
            act_pause.connect_activate(move |_, _| {
                st_p.borrow().tx.send(AppEvent::TogglePause);
            });
            app_c.add_action(&act_pause);

            let act_quit = gio::SimpleAction::new("quit", None);
            let app_q = app_c.clone();
            act_quit.connect_activate(move |_, _| app_q.quit());
            app_c.add_action(&act_quit);

            let act_reload = gio::SimpleAction::new("reload", None);
            let st_r = st.clone();
            let area_r = area_c.clone();
            act_reload.connect_activate(move |_, _| {
                let (cfg, _) = load_config();
                st_r.borrow().tx.send(AppEvent::ConfigUpdated(Box::new(cfg)));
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
        key_ctrl.connect_key_pressed(move |_, key, _code, mods| {
            let mut s = st.borrow_mut();
            if !s.agent_queue.is_empty() {
                let pick = if key == gdk::Key::Return || key == gdk::Key::KP_Enter || key == gdk::Key::y || key == gdk::Key::Y {
                    Some(0usize)
                } else if key == gdk::Key::Escape || key == gdk::Key::n || key == gdk::Key::N {
                    let len = s.agent_queue.front().map(|r| r.prompt.options.len()).unwrap_or(2);
                    Some(len.saturating_sub(1))
                } else {
                    None
                };
                if let Some(idx) = pick {
                    if let Some(req) = s.agent_queue.pop_front() {
                        let choice = req.prompt.options.get(idx).cloned().unwrap_or_else(|| "Cancel".into());
                        let approved = is_approved_choice(idx, &choice);
                        if approved {
                            if let Some(hint) = &req.focus_hint {
                                focus_app_window(hint);
                            }
                        }
                        if let Some(rtx) = req.reply_tx {
                            let _ = rtx.send(AgentReplyWire { approved, choice, index: idx });
                        }
                        if s.agent_queue.is_empty() {
                            s.set_expanded(false, &win_c);
                        }
                        area_c.queue_draw();
                        return glib::Propagation::Stop;
                    }
                }
            }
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
            if s.panels[idx].on_key(key, ch, mods, &mut ctx) {
                area_c.queue_draw();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    area.add_controller(key_ctrl);

    // Drag & Drop onto the notch -> Drop choice ("Keep on shelf" / "Convert" / "Send to Phone")
    let drop_target = gtk4::DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
    {
        let st = state.clone();
        let area_c = area.clone();
        let win_c = win.clone();
        drop_target.connect_drop(move |_, val, _x, _y| {
            if let Ok(file) = val.get::<gio::File>() {
                if let Some(path) = file.path() {
                    let mut s = st.borrow_mut();
                    s.pending_drop = Some(vec![PathBuf::from(path)]);
                    s.set_expanded(true, &win_c);
                    area_c.queue_draw();
                    return true;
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

            // Expire popup after 2.8 seconds
            if let Some((_, at)) = &s.active_popup {
                if at.elapsed() >= Duration::from_millis(2800) {
                    s.active_popup = None;
                    s.sync_target();
                    dirty = true;
                }
            }

            // Drain background events
            let mut events = Vec::new();
            while let Ok(ev) = s.rx.try_recv() {
                events.push(ev);
            }
            for ev in events {
                if let AppEvent::AgentRequest(req) = ev {
                    if req.prompt.options.is_empty() {
                        if !s.expanded && !s.cfg.island.paused {
                            s.active_popup = Some((to_notice(&req.prompt), Instant::now()));
                            s.sync_target();
                            dirty = true;
                        }
                    } else {
                        s.cfg.island.paused = false;
                        s.agent_queue.push_back(req);
                        s.set_expanded(true, &win_c);
                        s.sync_target();
                        dirty = true;
                    }
                    continue;
                }
                match &ev {
                    AppEvent::StatusToast(msg) => {
                        s.toast = Some((msg.clone(), Instant::now()));
                        dirty = true;
                    }
                    AppEvent::Popup(kind) => {
                        if !s.expanded && !s.cfg.island.paused {
                            s.active_popup = Some((kind.clone(), Instant::now()));
                            s.sync_target();
                            dirty = true;
                        }
                    }
                    AppEvent::SetWeatherPlace(place) => {
                        s.cfg.weather_place = place.clone();
                        save_config(&s.cfg);
                        s.toast = Some((format!("Location saved: {place}"), Instant::now()));
                        dirty = true;
                    }
                    AppEvent::UpdateAvailable { version, url } => {
                        s.update_offer = Some((version.clone(), url.clone()));
                        dirty = true;
                    }
                    AppEvent::WallpaperApplied(_) => {
                        if s.cfg.theme.preset == ThemePreset::Wallpaper {
                            s.cfg.theme = Theme::from_preset(ThemePreset::Wallpaper);
                            save_config(&s.cfg);
                            dirty = true;
                        }
                    }
                    AppEvent::ConfigUpdated(new_cfg) => {
                        s.cfg = *new_cfg.clone();
                        s.rebuild_panels();
                        s.dock.update_config(s.cfg.clone());
                        s.sync_target();
                        dirty = true;
                    }
                    AppEvent::OpenSettings => {
                        open_settings_window(&s.app, s.cfg.clone(), s.tx.clone());
                    }
                    AppEvent::OpenSearch => {
                        if let Some(pos) = s.panels.iter().position(|p| p.id() == PanelId::Search) {
                            s.active = pos;
                            s.set_expanded(true, &win_c);
                            dirty = true;
                        }
                    }
                    AppEvent::TogglePause => {
                        s.cfg.island.paused = !s.cfg.island.paused;
                        if s.cfg.island.paused {
                            s.set_expanded(false, &win_c);
                        }
                        s.sync_target();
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
            if !s.expanded && !s.cfg.island.paused {
                if let Some(t) = s.hover_enter_at {
                    if t.elapsed() >= Duration::from_millis(s.cfg.island.hover_delay_ms as u64) {
                        s.hover_enter_at = None;
                        s.set_expanded(true, &win_c);
                        dirty = true;
                    }
                }
            } else if s.expanded && !s.pointer_inside && !s.active_panel_mut().holds_open() && s.pending_drop.is_none() && s.agent_queue.is_empty() {
                if let Some(t) = s.hover_leave_at {
                    if t.elapsed() >= Duration::from_millis(s.cfg.island.collapse_delay_ms as u64) {
                        s.hover_leave_at = None;
                        s.set_expanded(false, &win_c);
                        dirty = true;
                    }
                }
            }

            // Critically damped spring integration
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

    // 1-second background tick for clock, reminders, timer, screen time, MPRIS, KDE Connect, and Level popups
    {
        let st = state.clone();
        let area_c = area.clone();
        let mut ticks = 0u32;
        let last_vol = std::sync::Arc::new(std::sync::Mutex::new(None::<(f32, bool)>));
        let last_caps = std::sync::Arc::new(std::sync::Mutex::new(None::<bool>));
        crate::panels::kdeconnect::KdeConnectPanel::poll_once(&st.borrow().tx);
        glib::timeout_add_local(Duration::from_secs(1), move || {
            let mut s = st.borrow_mut();
            let tx = s.tx.clone();
            let st_enabled = s.cfg.general.screentime_enabled;
            for pan in &mut s.panels {
                if pan.id() == PanelId::ScreenTime && !st_enabled {
                    continue;
                }
                pan.tick_1s();
            }
            crate::panels::music::MusicPanel::poll_once(&tx);

            // Check Caps Lock & Volume changes for Level popups
            let lv = last_vol.clone();
            let lc = last_caps.clone();
            let tx_p = tx.clone();
            std::thread::spawn(move || {
                if let Ok(out) = std::process::Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output() {
                    if out.status.success() {
                        let txt = String::from_utf8_lossy(&out.stdout);
                        let muted = txt.contains("[MUTED]");
                        if let Some(v) = txt.split_whitespace().nth(1).and_then(|x| x.parse::<f32>().ok()) {
                            let cur = (v.clamp(0.0, 1.0), muted);
                            if let Ok(mut prev) = lv.lock() {
                                if let Some(p) = *prev {
                                    if (p.0 - cur.0).abs() > 0.01 || p.1 != cur.1 {
                                        tx_p.send(AppEvent::Popup(PopupKind::Level {
                                            icon: if cur.1 { "🔇".into() } else { "🔊".into() },
                                            label: if cur.1 { "Muted".into() } else { format!("{:.0}%", cur.0 * 100.0) },
                                            frac: cur.0,
                                        }));
                                    }
                                }
                                *prev = Some(cur);
                            }
                        }
                    }
                }
                if let Ok(entries) = std::fs::read_dir("/sys/class/leds") {
                    for e in entries.flatten() {
                        let name = e.file_name().to_string_lossy().to_string();
                        if name.contains("capslock") {
                            if let Ok(b) = std::fs::read_to_string(e.path().join("brightness")) {
                                let on = b.trim() == "1";
                                if let Ok(mut prev) = lc.lock() {
                                    if prev.is_some_and(|p| p != on) {
                                        tx_p.send(AppEvent::Popup(PopupKind::Level {
                                            icon: "⇪".into(),
                                            label: if on { "Caps On".into() } else { "Caps Off".into() },
                                            frac: if on { 1.0 } else { 0.0 },
                                        }));
                                    }
                                    *prev = Some(on);
                                }
                            }
                            break;
                        }
                    }
                }
            });

            ticks = ticks.wrapping_add(1);
            if ticks % 10 == 0 {
                crate::panels::kdeconnect::KdeConnectPanel::poll_once(&tx);
            }
            if ticks % 600 == 0 && s.cfg.general.updates {
                check_updates(tx.clone());
            }
            s.sync_target();
            std::mem::drop(s);
            area_c.queue_draw();
            glib::ControlFlow::Continue
        });
    }

    win.present();
    state.borrow().update_input_region(&win);
}
