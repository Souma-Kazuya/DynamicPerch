//! Main GTK4 + Layer-Shell application, state machine, popups, drag-out, and event loop.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use chrono::Local;
use gtk4::prelude::*;
use gtk4::{cairo, gdk, gio, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::agent_ipc::{AgentReplyWire, PendingAgentRequest, is_approved_choice, to_notice};
use crate::call::{CallControlAction, CallInfo, CallSignal, CallState, CallTracker, CallTransition};
use crate::config::{Config, Idle, PhoneBridgeCfg, Rgba, load_config, save_config};
use crate::dock::DockHandle;
use crate::events::{AppEvent, EventSender, PopupKind};
use crate::layout::{RectF, SizeClass, corner_radius, island_size_dip, shoulder_dip};
use crate::panels::{Ctx, Panel, PanelId, make_panel, panel_order};
use crate::phone_bridge::{CompositePhoneBridge, PhoneBridge};
use crate::settings_win::open_settings_window;
use crate::ui::hit::{Action, HitRegion, drag_action, hit_test};
use crate::ui::notchie_face::NotchieFaceState;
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
    update_offer: Option<crate::updater::ReleaseInfo>,
    dock: DockHandle,
    layer_shell: bool,
    call_tracker: CallTracker,
    phone_bridge: Arc<CompositePhoneBridge>,
    reconcile_in_flight: Arc<AtomicBool>,
    notchie_face: NotchieFaceState,
    pressing: bool,
    press_scale: f32,
    tab_anim_at: Option<Instant>,
    tab_slide_dir: f32,
    peeking: bool,
    peek_page: usize,
    hover_progress: f32,
    battery_status: Option<(u8, bool)>,
    last_idle_draw: Instant,
}

struct ResetBoolOnDrop(Arc<AtomicBool>);

impl Drop for ResetBoolOnDrop {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_desired_size_class(
    expanded: bool,
    has_pending_drop: bool,
    has_agent_queue: bool,
    call: &CallState,
    paused: bool,
    active_popup: Option<&PopupKind>,
    has_strip_indicator: bool,
    idle: Idle,
) -> SizeClass {
    if expanded || has_pending_drop || has_agent_queue {
        return SizeClass::Expanded;
    }
    if call.is_incoming() {
        return SizeClass::CallPopup;
    }
    if call.is_active() {
        return SizeClass::CallActive;
    }
    if paused {
        return SizeClass::Slim;
    }
    if let Some(kind) = active_popup {
        return match kind {
            PopupKind::Level { .. } => SizeClass::Level,
            PopupKind::Notice { .. } => SizeClass::Popup,
        };
    }
    if has_strip_indicator {
        SizeClass::Collapsed
    } else {
        match idle {
            Idle::Line => SizeClass::Slim,
            Idle::Clock | Idle::Pill => SizeClass::Collapsed,
        }
    }
}

fn should_accept_transient_popup(expanded: bool, paused: bool, call: &CallState) -> bool {
    !expanded && !paused && call.is_idle()
}

fn should_show_call_dismiss(info: &CallInfo, bridge_cfg: &PhoneBridgeCfg) -> bool {
    let hangup_cmd_unset = bridge_cfg
        .hangup_cmd
        .as_ref()
        .is_none_or(|s| s.trim().is_empty());
    info.last_error.is_some()
        || (info.notif_public_id.is_none()
            && info.hangup_action.is_none()
            && info.hfp_call_path.is_none()
            && !info.adb_tracked
            && hangup_cmd_unset)
}

fn format_call_duration(connected_at: Option<Instant>, now: Instant) -> String {
    let secs = connected_at
        .map(|t| now.saturating_duration_since(t).as_secs())
        .unwrap_or(0);
    format!("{:02}:{:02}", secs / 60, secs % 60)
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
        let has_ind = self.panels.iter().any(|p| p.strip_indicator().is_some());
        let base = compute_desired_size_class(
            self.expanded,
            self.pending_drop.is_some(),
            !self.agent_queue.is_empty(),
            self.call_tracker.state(),
            self.cfg.island.paused,
            self.active_popup.as_ref().map(|(k, _)| k),
            has_ind,
            self.cfg.island.idle,
        );
        if base == SizeClass::Collapsed && self.peeking {
            return SizeClass::Peek;
        }
        if base == SizeClass::Collapsed && self.cfg.island.auto_tuck && !self.pointer_inside {
            return SizeClass::Slim;
        }
        base
    }

    fn apply_call_signal(&mut self, sig: CallSignal) -> CallTransition {
        let tr = self.call_tracker.apply(sig);
        if tr.entered_incoming() || tr.entered_active() {
            self.active_popup = None;
            self.peeking = false;
            self.expanded = false;
            self.hover_enter_at = None;
            self.hover_progress = 0.0;
        }
        if let Some(msg) = tr.toast() {
            self.toast = Some((msg.to_string(), Instant::now()));
        }
        if tr.reconcile_now() {
            self.spawn_reconcile();
        }
        if tr.is_changed() {
            self.sync_target();
        }
        tr
    }

    fn spawn_reconcile(&mut self) {
        let Some(info) = self.call_tracker.state().info().cloned() else {
            return;
        };
        if self.reconcile_in_flight.swap(true, Ordering::SeqCst) {
            return;
        }
        let flag = self.reconcile_in_flight.clone();
        let bridge = self.phone_bridge.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _guard = ResetBoolOnDrop(flag);
            if let Some(sig) = bridge.reconcile(&info) {
                tx.send(AppEvent::CallSignal(sig));
            }
        });
    }

    fn handle_call_action(&mut self, action: &Action) -> bool {
        match action {
            Action::CallDismiss => self.apply_call_signal(CallSignal::LocalDismiss).is_changed(),
            Action::CallPickUp | Action::CallHangUp => {
                let ctrl = match action {
                    Action::CallPickUp => CallControlAction::PickUp,
                    Action::CallHangUp => CallControlAction::HangUp,
                    _ => return false,
                };
                let Some(info) = self.call_tracker.state().info().cloned() else {
                    return false;
                };
                if info.pending_action.is_some() {
                    return false;
                }
                if ctrl == CallControlAction::PickUp && !self.call_tracker.state().is_incoming() {
                    return false;
                }
                let seq = info.seq;
                let device_id = info.device_id.clone();
                self.apply_call_signal(CallSignal::ActionDispatched { seq, action: ctrl });

                let bridge = self.phone_bridge.clone();
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let result = match ctrl {
                        CallControlAction::PickUp => bridge.pick_up(&info),
                        CallControlAction::HangUp => bridge.hang_up(&info),
                    };
                    tx.send(AppEvent::CallActionResult {
                        seq,
                        action: ctrl,
                        device_id,
                        result,
                    });
                });
                true
            }
            _ => false,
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
            self.peeking = false;
            self.active_popup = None;
            self.tab_anim_at = Some(Instant::now());
            self.tab_slide_dir = 0.0;
        } else {
            self.pending_drop = None;
            self.tab_anim_at = None;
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
        let call = self.call_tracker.state();
        let mut ctx = Ctx { cfg, tx, hover, call };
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
        self.update_input_region_for(win, self.cur_w, self.cur_h);
    }

    fn update_input_region_for(&self, win: &gtk4::ApplicationWindow, w: f32, h: f32) {
        if let Some(surf) = win.surface() {
            let (fw, _) = self.frame_size();
            let x = (fw as f32 - w) / 2.0;
            let y = match self.cfg.island.shape {
                crate::config::Shape::Hanging => 0.0,
                crate::config::Shape::Floating => self.cfg.island.top_offset,
            };
            let pad = 4;
            let rect = cairo::RectangleInt::new(
                (x as i32 - pad).max(0),
                (y as i32 - pad).max(0),
                w as i32 + pad * 2,
                h as i32 + pad * 2,
            );
            let region = cairo::Region::create_rectangle(&rect);
            surf.set_input_region(Some(&region));
        }
    }
}

fn tab_accent(id: PanelId) -> crate::config::Rgba {
    use crate::config::Rgba;
    match id {
        PanelId::Music => Rgba(0xFF, 0x8F, 0xB1, 0xFF),
        PanelId::Search => Rgba(0x7C, 0xC4, 0xFF, 0xFF),
        PanelId::Ai => Rgba(0xC3, 0xA6, 0xFF, 0xFF),
        PanelId::Calendar => Rgba(0xFF, 0xA2, 0x7A, 0xFF),
        PanelId::Notes => Rgba(0xFF, 0xE2, 0x8A, 0xFF),
        PanelId::Shelf => Rgba(0xFF, 0xD1, 0x66, 0xFF),
        PanelId::Widgets => Rgba(0xFF, 0xA2, 0x7A, 0xFF),
        PanelId::Calls => Rgba(0x5F, 0xD9, 0x8A, 0xFF),
        PanelId::Tools => Rgba(0xA9, 0xC1, 0xFF, 0xFF),
        PanelId::TaskMgr => Rgba(0xFF, 0x8A, 0x80, 0xFF),
        PanelId::ScreenTime => Rgba(0x8F, 0xB4, 0xFF, 0xFF),
        PanelId::Clipboard => Rgba(0x6F, 0xE0, 0xD2, 0xFF),
        PanelId::Notifications => Rgba(0xFF, 0x9D, 0x8A, 0xFF),
        PanelId::Controls => Rgba(0x8C, 0xE9, 0x9A, 0xFF),
        PanelId::KdeConnect => Rgba(0x8C, 0xE9, 0x9A, 0xFF),
    }
}

fn read_linux_battery() -> Option<(u8, bool)> {
    let entries = std::fs::read_dir("/sys/class/power_supply").ok()?;
    for e in entries.flatten() {
        let p = e.path();
        let kind = std::fs::read_to_string(p.join("type")).unwrap_or_default();
        if kind.trim() != "Battery" {
            continue;
        }
        let cap = std::fs::read_to_string(p.join("capacity"))
            .ok()
            .and_then(|s| s.trim().parse::<u8>().ok())?;
        let status = std::fs::read_to_string(p.join("status")).unwrap_or_default();
        let charging = matches!(status.trim(), "Charging" | "Full");
        return Some((cap, charging));
    }
    None
}

fn focus_app_window(app_hint: &str) {
    let hint: String = app_hint
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    if hint.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        // KDE KWin (kdotool), Hyprland (hyprctl), or X11 (wmctrl) — invoked directly without a shell
        if std::process::Command::new("kdotool")
            .args(["search", "--name", &hint, "windowactivate"])
            .status()
            .is_ok_and(|s| s.success())
        {
            return;
        }
        let hypr_target = format!("title:{hint}");
        if std::process::Command::new("hyprctl")
            .args(["dispatch", "focuswindow", &hypr_target])
            .status()
            .is_ok_and(|s| s.success())
        {
            return;
        }
        let _ = std::process::Command::new("wmctrl").args(["-a", &hint]).status();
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
    let phone_bridge = Arc::new(CompositePhoneBridge::new(cfg.phone_bridge.clone()));
    if cfg.phone_bridge.enabled {
        crate::phone_bridge::start_call_monitor(tx.clone(), phone_bridge.clone());
    }
    crate::agent_ipc::start_server(tx.clone());
    crate::panels::notifications::NotificationsPanel::start_listener(&tx);
    if cfg.general.clipboard_watcher {
        crate::panels::clipboard::ClipboardPanel::start_watcher(&tx);
    }
    if cfg.general.updates {
        crate::updater::check_for_update(tx.clone(), cfg.general.auto_install_updates);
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
        call_tracker: CallTracker::new(),
        phone_bridge,
        reconcile_in_flight: Arc::new(AtomicBool::new(false)),
        notchie_face: NotchieFaceState::new(),
        pressing: false,
        press_scale: 1.0,
        tab_anim_at: None,
        tab_slide_dir: 0.0,
        peeking: false,
        peek_page: 0,
        hover_progress: 0.0,
        battery_status: read_linux_battery(),
        last_idle_draw: Instant::now(),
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
            let (_, ch_dip) = island_size_dip(&s.cfg.island, SizeClass::Collapsed);
            let (_, eh_dip) = island_size_dip(&s.cfg.island, SizeClass::Expanded);
            let rad = if sc == SizeClass::Slim && !s.expanded {
                corner_radius(&s.cfg.island, sc)
            } else {
                let open_t = ((s.cur_h - ch_dip) / (eh_dip - ch_dip).max(1.0)).clamp(0.0, 1.0);
                let r_col = corner_radius(&s.cfg.island, SizeClass::Collapsed);
                let r_exp = corner_radius(&s.cfg.island, SizeClass::Expanded);
                (r_col + (r_exp - r_col) * open_t).min(s.cur_h / 2.0)
            };
            let sh = shoulder_dip(&s.cfg.island, sc);
            let shape = s.cfg.island.shape;

            cr.set_operator(cairo::Operator::Clear);
            let _ = cr.paint();
            cr.set_operator(cairo::Operator::Over);

            let mut scaled = false;
            if (s.press_scale - 1.0).abs() > 0.001 {
                scaled = true;
                let _ = cr.save();
                let ax = (rect.x + rect.w * 0.5) as f64;
                let ay = if shape == crate::config::Shape::Hanging {
                    rect.y as f64
                } else {
                    (rect.y + rect.h * 0.5) as f64
                };
                cr.translate(ax, ay);
                cr.scale(s.press_scale as f64, s.press_scale as f64);
                cr.translate(-ax, -ay);
            }

            let mut theme = s.cfg.theme.clone();
            if s.expanded && s.cfg.island.tab_colors {
                if let Some(pan) = s.panels.get(s.active) {
                    theme.accent = tab_accent(pan.id());
                }
            }
            let p = Painter::new(cr, &theme);
            p.draw_island_shell(rect, rad, shape, sh);

            if s.expanded
                && !s.cfg.island.privacy_mode
                && matches!(theme.preset, crate::config::ThemePreset::LiquidGlass | crate::config::ThemePreset::DynamicGlass)
            {
                if let Some(pan) = s.panels.get(s.active) {
                    if pan.id() == PanelId::Music {
                        p.paint_ambient_glow(rect, rad, rect.x + rect.w * 0.25, rect.y + rect.h * 0.52, rect.w * 0.45, theme.accent);
                    }
                }
            }

            // Slim thin-line mode + Edge wake progress bar (Notchie `#bar`)
            if sc == SizeClass::Slim && !s.expanded {
                if s.hover_progress > 0.01 {
                    let bw = (rect.w - 16.0).max(24.0);
                    let br = RectF::new(rect.x + (rect.w - bw) * 0.5, rect.y + (rect.h - 3.0).max(1.0) * 0.5, bw, 3.0_f32.min(rect.h));
                    p.progress_bar(br, s.hover_progress, theme.surface, theme.accent);
                }
                if scaled {
                    let _ = cr.restore();
                }
                return;
            }

            // Interactive Call UI (checked before collapsed idle/clock so clock never bleeds through)
            if !s.call_tracker.state().is_idle() && (!s.expanded || s.cur_h < 90.0) {
                let mut hits = Vec::new();
                let hov = |r: RectF| s.hover.is_some_and(|(x, y)| r.contains(x, y));
                match s.call_tracker.state() {
                    CallState::Incoming(info) => {
                        draw_call_popup(&p, rect, sh, info, &s.cfg.phone_bridge, &mut hits, &hov);
                    }
                    CallState::Active(info) => {
                        draw_call_active_pill(&p, rect, sh, info, &s.cfg.phone_bridge, &mut hits, &hov);
                    }
                    CallState::Idle => {}
                }
                s.hits = hits;
                if scaled {
                    let _ = cr.restore();
                }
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
                            let disp_title = if s.cfg.island.privacy_mode { "Private Notification" } else { title.as_str() };
                            let disp_body = if s.cfg.island.privacy_mode { "Hidden in Privacy Mode" } else { body.as_str() };
                            p.text(
                                RectF::new(inner.x, inner.y, 28.0, inner.h),
                                icon,
                                TextStyle { size: 18.0, color: theme.accent, align: Align::Center, ..Default::default() },
                            );
                            p.text(
                                RectF::new(inner.x + 34.0, inner.y + 4.0, inner.w - 38.0, 20.0),
                                disp_title,
                                TextStyle { size: 13.0, bold: true, color: theme.text, ..Default::default() },
                            );
                            p.text(
                                RectF::new(inner.x + 34.0, inner.y + 24.0, inner.w - 38.0, 18.0),
                                disp_body,
                                TextStyle { size: 11.5, color: theme.muted, ..Default::default() },
                            );
                        }
                    }
                    return;
                }
            }

            if !s.expanded && (s.peeking || sc == SizeClass::Peek) && s.cur_h >= 64.0 {
                let inner = RectF::new(rect.x + sh + 16.0, rect.y + 10.0, rect.w - 2.0 * (sh + 16.0), rect.h - 22.0);
                let page = s.peek_page % 3;
                let now = Local::now();
                let face_style = s.cfg.island.face;
                let has_face = face_style != crate::config::FaceStyle::None;
                if has_face {
                    let fr = RectF::new(inner.x + inner.w - 34.0, inner.y + 6.0, 32.0, 32.0);
                    s.notchie_face.draw(cr, fr, face_style, theme.text, theme.accent);
                }
                let text_w = if has_face { inner.w - 42.0 } else { inner.w };
                match page {
                    0 => {
                        let time_str = now.format("%-I:%M %p").to_string();
                        let date_str = now.format("%A, %b %d").to_string();
                        p.text(
                            RectF::new(inner.x, inner.y + 2.0, text_w, 28.0),
                            &time_str,
                            TextStyle { size: 22.0, bold: true, mono: true, color: theme.text, ..Default::default() },
                        );
                        p.text(
                            RectF::new(inner.x, inner.y + 32.0, text_w, 18.0),
                            if s.cfg.island.privacy_mode { "Privacy Mode Active · Click to open" } else { &date_str },
                            TextStyle { size: 12.0, color: theme.muted, ..Default::default() },
                        );
                    }
                    1 => {
                        let music_ind = s.panels.iter().find(|pan| pan.id() == PanelId::Music).and_then(|pan| pan.strip_indicator());
                        let title = if s.cfg.island.privacy_mode {
                            "Media Hidden (Privacy Mode)".to_string()
                        } else if let Some(ind) = music_ind {
                            ind.text
                        } else {
                            "Nothing Playing".to_string()
                        };
                        p.text(
                            RectF::new(inner.x, inner.y + 4.0, text_w, 22.0),
                            &title,
                            TextStyle { size: 14.0, bold: true, color: theme.text, ..Default::default() },
                        );
                        p.text(
                            RectF::new(inner.x, inner.y + 28.0, text_w, 18.0),
                            "Scroll to switch glance · Click to open tray",
                            TextStyle { size: 11.5, color: theme.muted, ..Default::default() },
                        );
                    }
                    _ => {
                        let bat = s.battery_status
                            .map(|(c, ch)| format!("Battery {c}%{}", if ch { " (Charging)" } else { "" }))
                            .unwrap_or_else(|| "AC Power".to_string());
                        p.text(
                            RectF::new(inner.x, inner.y + 4.0, text_w, 22.0),
                            &bat,
                            TextStyle { size: 14.0, bold: true, color: theme.accent, ..Default::default() },
                        );
                        p.text(
                            RectF::new(inner.x, inner.y + 28.0, text_w, 18.0),
                            "Scroll to switch glance · Click to open tray",
                            TextStyle { size: 11.5, color: theme.muted, ..Default::default() },
                        );
                    }
                }
                // Dot indicators (#g-dots)
                let dots_w = 3.0 * 12.0;
                let dx0 = rect.x + (rect.w - dots_w) * 0.5;
                let dy = rect.y + rect.h - 11.0;
                for i in 0..3 {
                    let on = i == page;
                    let dw = if on { 14.0 } else { 5.0 };
                    let dr = RectF::new(dx0 + i as f32 * 12.0 - if on { 4.0 } else { 0.0 }, dy, dw, 4.0);
                    p.fill_round(dr, 2.0, if on { theme.accent } else { theme.muted.with_alpha(0x55) });
                }
                if scaled {
                    let _ = cr.restore();
                }
                return;
            }

            if !s.expanded || s.cur_h < 90.0 {
                let face_style = s.cfg.island.face;
                let has_face = face_style != crate::config::FaceStyle::None;
                let ind = s.panels.iter().find_map(|pan| pan.strip_indicator());
                let music_playing = s.panels.iter().any(|pan| pan.id() == PanelId::Music && pan.strip_indicator().is_some());
                if s.cfg.island.idle == Idle::Pill && ind.is_none() {
                    if has_face {
                        let fs = (rect.h - 8.0).clamp(14.0, 22.0);
                        let fr = RectF::new(rect.x + (rect.w - fs) * 0.5, rect.y + (rect.h - fs) * 0.5, fs, fs);
                        s.notchie_face.draw(cr, fr, face_style, theme.text, theme.accent);
                    }
                    if scaled {
                        let _ = cr.restore();
                    }
                    return;
                }
                let now = Local::now();
                let time_str = now.format("%-I:%M %p").to_string();
                let date_str = now.format("%a %d").to_string();
                let inner = RectF::new(rect.x + sh + 14.0, rect.y, rect.w - 2.0 * (sh + 14.0), rect.h);
                let face_w = if has_face { (rect.h - 8.0).clamp(14.0, 22.0) } else { 0.0 };

                if let Some(ind) = ind {
                    let text_x = if has_face {
                        let fr = RectF::new(inner.x, inner.y + (inner.h - face_w) * 0.5, face_w, face_w);
                        s.notchie_face.draw(cr, fr, face_style, theme.text, theme.accent);
                        inner.x + face_w + 6.0
                    } else {
                        inner.x
                    };
                    let ind_txt = if s.cfg.island.privacy_mode { "Active" } else { ind.text.as_str() };
                    let eq_w = if music_playing { 16.0 } else { 0.0 };
                    let rem_w = (inner.x + inner.w * 0.62 - text_x - eq_w).max(20.0);
                    p.text(
                        RectF::new(text_x, inner.y, rem_w, inner.h),
                        ind_txt,
                        TextStyle { size: 12.0, bold: true, color: ind.color, ..Default::default() },
                    );
                    if music_playing {
                        // Mini 3-bar animated equalizer (Notchie `#bars`)
                        let bx0 = text_x + rem_w + 2.0;
                        let ph = s.notchie_face.bounce_phase;
                        for b in 0..3 {
                            let h = 4.0 + ((ph + b as f32 * 1.9).sin().abs() * 8.0);
                            let br = RectF::new(bx0 + b as f32 * 4.5, inner.y + (inner.h - h) * 0.5, 2.5, h);
                            p.fill_round(br, 1.2, theme.accent);
                        }
                    }
                    p.text(
                        RectF::new(inner.x + inner.w * 0.6, inner.y, inner.w * 0.4, inner.h),
                        &time_str,
                        TextStyle { size: 13.0, bold: true, mono: true, color: p.theme.text, align: Align::Right, ..Default::default() },
                    );
                } else {
                    p.text(
                        RectF::new(inner.x, inner.y, inner.w * 0.42, inner.h),
                        &time_str,
                        TextStyle { size: 13.0, bold: true, mono: true, color: p.theme.text, ..Default::default() },
                    );
                    if has_face {
                        let fr = RectF::new(inner.x + (inner.w - face_w) * 0.5, inner.y + (inner.h - face_w) * 0.5, face_w, face_w);
                        s.notchie_face.draw(cr, fr, face_style, theme.text, theme.accent);
                    }
                    p.text(
                        RectF::new(inner.x + inner.w * 0.58, inner.y, inner.w * 0.42, inner.h),
                        &date_str,
                        TextStyle { size: 12.0, color: p.theme.muted, align: Align::Right, ..Default::default() },
                    );
                }
                if scaled {
                    let _ = cr.restore();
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

            // Expanded view: optional persistent call banner + Tab strip + active panel
            let call_bar_offset = if !s.call_tracker.state().is_idle() {
                let hov = |r: RectF| s.hover.is_some_and(|(x, y)| r.contains(x, y));
                draw_expanded_call_banner(
                    &p,
                    RectF::new(inner.x, inner.y, inner.w, 34.0),
                    s.call_tracker.state(),
                    &s.cfg.phone_bridge,
                    &mut hits,
                    &hov,
                );
                38.0
            } else {
                0.0
            };

            let tab_y = inner.y + call_bar_offset;
            let tab_h = 30.0;
            let update_w = if s.update_offer.is_some() { 64.0 } else { 0.0 };
            let n = s.panels.len().max(1) as f32;
            let gap = 3.0;
            let avail_w = inner.w - update_w;
            let tab_w = ((avail_w - gap * (n - 1.0)) / n).min(44.0);
            let total_w = n * tab_w + (n - 1.0) * gap;
            let tab_x0 = inner.x + ((avail_w - total_w) / 2.0).max(0.0);

            for (i, pan) in s.panels.iter().enumerate() {
                let tr = RectF::new(tab_x0 + i as f32 * (tab_w + gap), tab_y, tab_w, tab_h);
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

            if let Some(info) = &s.update_offer {
                let ur = RectF::new(inner.x + inner.w - 60.0, tab_y + 3.0, 60.0, 24.0);
                let hov = s.hover.is_some_and(|(x, y)| ur.contains(x, y));
                p.button(ur, &format!("↑ v{}", info.version), true, hov);
                hits.push(HitRegion { rect: ur, action: Action::OpenUpdate, drag: false });
            }

            let content = RectF::new(
                inner.x,
                tab_y + tab_h + 12.0,
                inner.w,
                (inner.h - call_bar_offset - tab_h - 12.0).max(40.0),
            );
            let (tab_ease, tab_dx, tab_dy) = if s.cfg.island.motion == crate::config::MotionPreset::None {
                (1.0_f64, 0.0_f64, 0.0_f64)
            } else if let Some(at) = s.tab_anim_at {
                let ms = at.elapsed().as_secs_f64() * 1000.0;
                let t = ((ms - 40.0) / 220.0).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - t).powi(3);
                let dx = s.tab_slide_dir as f64 * 14.0 * (1.0 - ease);
                let dy = if s.tab_slide_dir == 0.0 { 6.0 * (1.0 - ease) } else { 0.0 };
                (ease, dx, dy)
            } else {
                (1.0_f64, 0.0_f64, 0.0_f64)
            };

            let content_clip = tab_ease < 0.999;
            if content_clip {
                let _ = cr.save();
                cr.rectangle(content.x as f64, content.y as f64, content.w as f64, content.h as f64);
                cr.clip();
                cr.translate(tab_dx, tab_dy);
            }
            let mut p = Painter::new(cr, &theme);
            {
                let st_mut = &mut *s;
                let ctx = Ctx {
                    cfg: &st_mut.cfg,
                    tx: &st_mut.tx,
                    hover: st_mut.hover,
                    call: st_mut.call_tracker.state(),
                };
                let active_idx = st_mut.active;
                st_mut.panels[active_idx].draw(&mut p, content, &mut hits, &ctx);
            }
            if content_clip {
                let _ = cr.restore();
            }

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
            if scaled {
                let _ = cr.restore();
            }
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
            if !s.call_tracker.state().is_idle()
                || hit_test(&s.hits, x as f32, y as f32).is_some()
            {
                s.hover_enter_at = None;
            } else if !s.expanded && !s.peeking && !s.cfg.island.paused && s.hover_enter_at.is_none() {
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
            let r = s.current_rect();
            let dx = ((x as f32 - (r.x + r.w * 0.5)) / (r.w * 0.5).max(30.0)).clamp(-1.0, 1.0);
            let dy = ((y as f32 - (r.y + r.h * 0.5)) / (r.h * 0.5).max(20.0)).clamp(-1.0, 1.0);
            s.notchie_face.look_at(dx, dy);
            if !s.call_tracker.state().is_idle()
                || hit_test(&s.hits, x as f32, y as f32).is_some()
            {
                s.hover_enter_at = None;
            } else if !s.expanded
                && !s.peeking
                && !s.cfg.island.paused
                && s.pointer_inside
                && s.hover_enter_at.is_none()
            {
                s.hover_enter_at = Some(Instant::now());
            }
            if let Some((r, base)) = s.dragging_action.clone() {
                let f = ((x as f32 - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
                let act = drag_action(&base, f);
                let st_mut = &mut *s;
                let mut ctx = Ctx {
                    cfg: &st_mut.cfg,
                    tx: &st_mut.tx,
                    hover: st_mut.hover,
                    call: st_mut.call_tracker.state(),
                };
                let idx = st_mut.active;
                st_mut.panels[idx].on_action(&act, &mut ctx);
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
            s.pressing = false;
            s.notchie_face.look_at(0.0, 0.0);
            s.hover_enter_at = None;
            s.hover_progress = 0.0;
            s.dragging_action = None;
            if s.peeking && !s.expanded {
                s.peeking = false;
                s.sync_target();
            }
            if s.expanded {
                s.hover_leave_at = Some(Instant::now());
            }
        });
    }
    area.add_controller(motion);

    // Scroll wheel (Quick Controls page flip, or system volume on collapsed notch like Notchie)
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
            if !s.expanded && s.peeking && dy.abs() > 0.01 {
                if dy > 0.0 {
                    s.peek_page = (s.peek_page + 1) % 3;
                } else {
                    s.peek_page = (s.peek_page + 2) % 3;
                }
                area_c.queue_draw();
                return glib::Propagation::Stop;
            }
            if !s.expanded && dy.abs() > 0.01 {
                let delta = if dy < 0.0 { "5%+" } else { "5%-" };
                let _ = std::process::Command::new("wpctl")
                    .args(["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", delta])
                    .spawn();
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
            s.pressing = true;
            let hit = hit_test(&s.hits, x as f32, y as f32).cloned();
            if let Some(h) = hit {
                if s.handle_call_action(&h.action) {
                    area_c.queue_draw();
                    return;
                }
                if !s.expanded {
                    if s.peeking {
                        s.set_expanded(true, &win_c);
                    } else if s.cfg.island.face != crate::config::FaceStyle::None {
                        s.notchie_face.poke();
                    }
                    area_c.queue_draw();
                    return;
                }
                match h.action {
                    Action::OpenUpdate => {
                        if let Some(info) = s.update_offer.take() {
                            s.toast = Some((format!("Updating to v{}...", info.version), Instant::now()));
                            crate::updater::install_update(info, s.tx.clone());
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
                                let st_mut = &mut *s;
                                let mut ctx = Ctx {
                                    cfg: &st_mut.cfg,
                                    tx: &st_mut.tx,
                                    hover: st_mut.hover,
                                    call: st_mut.call_tracker.state(),
                                };
                                st_mut.panels[pos].on_files_dropped(paths, &mut ctx);
                            }
                        }
                    }
                    Action::DropConvert => {
                        if let Some(paths) = s.pending_drop.take() {
                            if let Some(pos) = s.panels.iter().position(|p| p.id() == PanelId::Tools) {
                                s.active = pos;
                                let st_mut = &mut *s;
                                let mut ctx = Ctx {
                                    cfg: &st_mut.cfg,
                                    tx: &st_mut.tx,
                                    hover: st_mut.hover,
                                    call: st_mut.call_tracker.state(),
                                };
                                st_mut.panels[pos].on_files_dropped(paths, &mut ctx);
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
                                let st_mut = &mut *s;
                                let mut ctx = Ctx {
                                    cfg: &st_mut.cfg,
                                    tx: &st_mut.tx,
                                    hover: st_mut.hover,
                                    call: st_mut.call_tracker.state(),
                                };
                                let old = st_mut.active;
                                st_mut.panels[old].on_close(&mut ctx);
                                st_mut.active = pos;
                                st_mut.panels[pos].on_open(&mut ctx);
                                st_mut.tab_anim_at = Some(Instant::now());
                                st_mut.tab_slide_dir = if pos > old { 1.0 } else { -1.0 };
                            }
                        }
                    }
                    _ if h.drag => {
                        s.dragging_action = Some((h.rect, h.action.clone()));
                        let f = ((x as f32 - h.rect.x) / h.rect.w.max(1.0)).clamp(0.0, 1.0);
                        let act = drag_action(&h.action, f);
                        let st_mut = &mut *s;
                        let mut ctx = Ctx {
                            cfg: &st_mut.cfg,
                            tx: &st_mut.tx,
                            hover: st_mut.hover,
                            call: st_mut.call_tracker.state(),
                        };
                        let idx = st_mut.active;
                        st_mut.panels[idx].on_action(&act, &mut ctx);
                    }
                    _ => {
                        let st_mut = &mut *s;
                        let mut ctx = Ctx {
                            cfg: &st_mut.cfg,
                            tx: &st_mut.tx,
                            hover: st_mut.hover,
                            call: st_mut.call_tracker.state(),
                        };
                        let idx = st_mut.active;
                        st_mut.panels[idx].on_action(&h.action, &mut ctx);
                    }
                }
                area_c.queue_draw();
                return;
            }
            if !s.expanded {
                if s.call_tracker.state().is_incoming() {
                    return;
                }
                s.cfg.island.paused = false;
                s.set_expanded(true, &win_c);
                area_c.queue_draw();
            }
        });
    }
    {
        let st = state.clone();
        click.connect_released(move |_, _n, _x, _y| {
            let mut s = st.borrow_mut();
            s.dragging_action = None;
            s.pressing = false;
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
            menu.append(Some("Privacy Mode"), Some("app.privacy"));
            menu.append(Some("Pause / Resume Notch"), Some("app.pause"));
            menu.append(Some("Reload Config"), Some("app.reload"));
            menu.append(Some("Quit Dynamic Perch"), Some("app.quit"));

            let act_settings = gio::SimpleAction::new("settings", None);
            let st_s = st.clone();
            act_settings.connect_activate(move |_, _| {
                st_s.borrow().tx.send(AppEvent::OpenSettings);
            });
            app_c.add_action(&act_settings);

            let act_privacy = gio::SimpleAction::new("privacy", None);
            let st_priv = st.clone();
            act_privacy.connect_activate(move |_, _| {
                st_priv.borrow().tx.send(AppEvent::TogglePrivacy);
            });
            app_c.add_action(&act_privacy);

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
            let st_mut = &mut *s;
            let mut ctx = Ctx {
                cfg: &st_mut.cfg,
                tx: &st_mut.tx,
                hover: st_mut.hover,
                call: st_mut.call_tracker.state(),
            };
            let idx = st_mut.active;
            if st_mut.panels[idx].on_key(key, ch, mods, &mut ctx) {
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
                        if should_accept_transient_popup(
                            s.expanded,
                            s.cfg.island.paused,
                            s.call_tracker.state(),
                        ) {
                            s.active_popup = Some((to_notice(&req.prompt), Instant::now()));
                            s.sync_target();
                            dirty = true;
                        }
                    } else {
                        if s.agent_queue.len() < 32 {
                            s.cfg.island.paused = false;
                            s.agent_queue.push_back(req);
                            s.set_expanded(true, &win_c);
                            s.sync_target();
                            dirty = true;
                        }
                    }
                    continue;
                }
                match &ev {
                    AppEvent::StatusToast(msg) => {
                        s.toast = Some((msg.clone(), Instant::now()));
                        dirty = true;
                    }
                    AppEvent::Popup(kind) => {
                        if should_accept_transient_popup(
                            s.expanded,
                            s.cfg.island.paused,
                            s.call_tracker.state(),
                        ) {
                            s.active_popup = Some((kind.clone(), Instant::now()));
                            s.sync_target();
                            dirty = true;
                        }
                    }
                    AppEvent::CallSignal(sig) => {
                        if s.apply_call_signal(sig.clone()).is_changed() {
                            dirty = true;
                        }
                    }
                    AppEvent::CallActionResult {
                        seq,
                        action,
                        device_id,
                        result,
                    } => {
                        if s.apply_call_signal(CallSignal::ActionResult {
                            seq: *seq,
                            action: *action,
                            device_id: device_id.clone(),
                            result: result.clone(),
                        })
                        .is_changed()
                        {
                            dirty = true;
                        }
                    }
                    AppEvent::SetWeatherPlace(place) => {
                        s.cfg.weather_place = place.clone();
                        save_config(&s.cfg);
                        s.toast = Some((format!("Location saved: {place}"), Instant::now()));
                        dirty = true;
                    }
                    AppEvent::UpdateAvailable(info) => {
                        s.update_offer = Some(info.clone());
                        dirty = true;
                    }
                    AppEvent::UpdateInstalled { version, relaunch_path } => {
                        let _ = std::process::Command::new("notify-send")
                            .args(["Dynamic Perch", &format!("Updated to v{version} — restarting")])
                            .spawn();
                        crate::updater::spawn_clean_relaunch(relaunch_path);
                        s.app.quit();
                    }
                    AppEvent::ConfigUpdated(new_cfg) => {
                        s.cfg = *new_cfg.clone();
                        crate::phone_bridge::global_companion_hub()
                            .set_auth_token(s.cfg.phone_bridge.companion_token.clone());
                        s.phone_bridge.update_config(s.cfg.phone_bridge.clone());
                        if s.cfg.phone_bridge.enabled {
                            crate::phone_bridge::start_call_monitor(s.tx.clone(), s.phone_bridge.clone());
                        }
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
                            s.peeking = false;
                            s.set_expanded(false, &win_c);
                        }
                        s.sync_target();
                        dirty = true;
                    }
                    AppEvent::BatteryStatus(b) => {
                        s.battery_status = *b;
                    }
                    AppEvent::TogglePrivacy => {
                        s.cfg.island.privacy_mode = !s.cfg.island.privacy_mode;
                        crate::config::save_config(&s.cfg);
                        s.toast = Some((
                            if s.cfg.island.privacy_mode { "Privacy Mode ON".into() } else { "Privacy Mode OFF".into() },
                            Instant::now(),
                        ));
                        dirty = true;
                    }
                    _ => {}
                }
                let st_mut = &mut *s;
                let mut ctx = Ctx {
                    cfg: &st_mut.cfg,
                    tx: &st_mut.tx,
                    hover: st_mut.hover,
                    call: st_mut.call_tracker.state(),
                };
                for pan in &mut st_mut.panels {
                    if pan.on_event(&ev, &mut ctx) {
                        dirty = true;
                    }
                }
            }

            // Hover-to-open (suppressed while a call is incoming or active so the call stays on the notch)
            if !s.call_tracker.state().is_idle()
                || s.hover.is_some_and(|(hx, hy)| hit_test(&s.hits, hx, hy).is_some())
            {
                s.hover_enter_at = None;
                s.hover_progress = 0.0;
            }
            if !s.expanded && !s.cfg.island.paused && s.call_tracker.state().is_idle() {
                if let Some(t) = s.hover_enter_at {
                    let delay_ms = s.cfg.island.hover_delay_ms.max(40) as f32;
                    let prog = (t.elapsed().as_secs_f32() * 1000.0 / delay_ms).clamp(0.0, 1.0);
                    if (s.hover_progress - prog).abs() > 0.02 {
                        s.hover_progress = prog;
                        dirty = true;
                    }
                    if t.elapsed() >= Duration::from_millis(s.cfg.island.hover_delay_ms as u64) {
                        s.hover_enter_at = None;
                        s.hover_progress = 0.0;
                        if s.cfg.island.peek_enabled {
                            if !s.peeking {
                                s.peeking = true;
                                s.sync_target();
                            }
                        } else {
                            s.set_expanded(true, &win_c);
                        }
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

            // Sub-stepped spring integration (Notchie MotionPreset)
            let mut sp = dynamic_perch_core::layout::Spring2D {
                cur_w: s.cur_w,
                cur_h: s.cur_h,
                vel_w: s.vel_w,
                vel_h: s.vel_h,
            };
            let spring_moving = sp.step_with_motion(s.target_w, s.target_h, dt, s.cfg.island.motion);
            if spring_moving {
                s.cur_w = sp.cur_w;
                s.cur_h = sp.cur_h;
                s.vel_w = sp.vel_w;
                s.vel_h = sp.vel_h;
                dirty = true;
            }

            // Expand input region once before growing; shrink once only when spring settles
            let target_ir = (s.target_w.round() as i32, s.target_h.round() as i32);
            if target_ir.0 > s.last_win_size.0 || target_ir.1 > s.last_win_size.1 {
                s.last_win_size = target_ir;
                s.update_input_region_for(&win_c, s.target_w, s.target_h);
            } else if !spring_moving {
                let cur_ir = (s.cur_w.round() as i32, s.cur_h.round() as i32);
                if cur_ir != s.last_win_size {
                    s.last_win_size = cur_ir;
                    s.update_input_region_for(&win_c, s.cur_w, s.cur_h);
                }
            }

            // Press-scale tactile feedback (Notchie #wrap.press -> 0.955)
            let target_scale = if s.pressing { 0.955_f32 } else { 1.0_f32 };
            let mut press_moving = false;
            if s.cfg.island.motion == crate::config::MotionPreset::None {
                if (s.press_scale - target_scale).abs() > 0.001 {
                    s.press_scale = target_scale;
                    dirty = true;
                }
            } else if (s.press_scale - target_scale).abs() > 0.002 {
                s.press_scale += (target_scale - s.press_scale) * (dt * 16.0).min(1.0);
                press_moving = true;
                dirty = true;
            } else if s.press_scale != target_scale {
                s.press_scale = target_scale;
                dirty = true;
            }

            // Staggered tab / expand cross-fade & slide
            let mut tab_moving = false;
            if let Some(at) = s.tab_anim_at {
                if at.elapsed() < Duration::from_millis(260) {
                    tab_moving = true;
                    dirty = true;
                } else {
                    s.tab_anim_at = None;
                    dirty = true;
                }
            }

            let on_battery = s.battery_status.is_some_and(|(_, ch)| !ch);
            let active_transition = spring_moving || press_moving || tab_moving;
            if s.cfg.island.face != crate::config::FaceStyle::None && !s.expanded {
                let dancing = s.panels.iter().any(|pan| pan.id() == PanelId::Music && pan.strip_indicator().is_some());
                let asleep = s.cfg.island.paused;
                let face_step = s.notchie_face.step(dt, dancing, asleep);
                if face_step {
                    if active_transition || !on_battery || s.last_idle_draw.elapsed() >= Duration::from_millis(50) {
                        s.last_idle_draw = Instant::now();
                        dirty = true;
                    }
                }
            }

            if dirty {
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
        let last_bat = std::sync::Arc::new(std::sync::Mutex::new(None::<(u8, bool)>));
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
            let lb = last_bat.clone();
            let tx_p = tx.clone();
            std::thread::spawn(move || {
                if let Some(cur_b) = read_linux_battery() {
                    tx_p.send(AppEvent::BatteryStatus(Some(cur_b)));
                    if let Ok(mut prev) = lb.lock() {
                        if let Some(p) = *prev {
                            if p.1 != cur_b.1 {
                                tx_p.send(AppEvent::Popup(PopupKind::Notice {
                                    icon: if cur_b.1 { "⚡".into() } else { "🔋".into() },
                                    title: if cur_b.1 { "Charger Connected".into() } else { "On Battery".into() },
                                    body: format!("Battery at {}%", cur_b.0),
                                }));
                            } else if !cur_b.1 && p.0 > 15 && cur_b.0 <= 15 {
                                tx_p.send(AppEvent::Popup(PopupKind::Notice {
                                    icon: "🪫".into(),
                                    title: "Low Battery".into(),
                                    body: format!("{}% remaining", cur_b.0),
                                }));
                            }
                        }
                        *prev = Some(cur_b);
                    }
                }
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
            s.apply_call_signal(CallSignal::TickTimeoutCheck(Instant::now()));
            if !s.call_tracker.state().is_idle() && ticks % 2 == 0 {
                s.spawn_reconcile();
            }
            if ticks % 10 == 0 {
                crate::panels::kdeconnect::KdeConnectPanel::poll_once(&tx);
            }
            if ticks % 600 == 0 && s.cfg.general.updates {
                crate::updater::check_for_update(tx.clone(), s.cfg.general.auto_install_updates);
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

fn draw_call_pill_button<F: Fn(RectF) -> bool>(
    p: &Painter,
    r: RectF,
    label: &str,
    bg: Rgba,
    bg_hover: Rgba,
    border: Rgba,
    fg: Rgba,
    hov: &F,
) {
    p.fill_round(r, 8.0, if hov(r) { bg_hover } else { bg });
    p.stroke_round(r, 8.0, border, 1.0);
    p.text(
        r,
        label,
        TextStyle {
            size: 11.5,
            bold: true,
            color: fg,
            align: Align::Center,
            ..Default::default()
        },
    );
}

fn draw_call_popup<F: Fn(RectF) -> bool>(
    p: &Painter,
    rect: RectF,
    sh: f32,
    info: &CallInfo,
    bridge_cfg: &PhoneBridgeCfg,
    hits: &mut Vec<HitRegion>,
    hov: &F,
) {
    let inner = RectF::new(
        rect.x + sh + 14.0,
        rect.y + 8.0,
        (rect.w - 2.0 * (sh + 14.0)).max(80.0),
        (rect.h - 16.0).max(32.0),
    );
    let show_dismiss = should_show_call_dismiss(info, bridge_cfg);
    let mut right_edge = inner.x + inner.w;

    if show_dismiss {
        let dis_r = RectF::new(right_edge - 24.0, inner.y + (inner.h - 24.0) / 2.0, 24.0, 24.0);
        p.button(dis_r, "✕", false, hov(dis_r));
        hits.push(HitRegion { rect: dis_r, action: Action::CallDismiss, drag: false });
        right_edge = dis_r.x - 6.0;
    }

    let btn_h = 30.0f32.min(inner.h);
    let btn_y = inner.y + (inner.h - btn_h) / 2.0;
    let hang_w = 74.0;
    let pick_w = 74.0;
    let gap = 6.0;

    let hang_r = RectF::new(right_edge - hang_w, btn_y, hang_w, btn_h);
    let hang_lbl = if info.pending_action == Some(CallControlAction::HangUp) {
        "..."
    } else {
        "Hang Up"
    };
    draw_call_pill_button(
        p,
        hang_r,
        hang_lbl,
        Rgba(0xEF, 0x44, 0x44, 0x45),
        Rgba(0xEF, 0x44, 0x44, 0x70),
        Rgba(0xEF, 0x44, 0x44, 0xB0),
        Rgba(0xFC, 0xA5, 0xA5, 0xFF),
        hov,
    );
    hits.push(HitRegion { rect: hang_r, action: Action::CallHangUp, drag: false });

    let pick_r = RectF::new(hang_r.x - gap - pick_w, btn_y, pick_w, btn_h);
    let pick_lbl = if info.pending_action == Some(CallControlAction::PickUp) {
        "..."
    } else {
        "Pick Up"
    };
    draw_call_pill_button(
        p,
        pick_r,
        pick_lbl,
        p.theme.ok.with_alpha(0x40),
        p.theme.ok.with_alpha(0x68),
        p.theme.ok.with_alpha(0xB0),
        p.theme.ok,
        hov,
    );
    hits.push(HitRegion { rect: pick_r, action: Action::CallPickUp, drag: false });

    let icon_r = RectF::new(inner.x, inner.y + (inner.h - 32.0) / 2.0, 32.0, 32.0);
    p.fill_round(icon_r, 16.0, p.theme.ok.with_alpha(0x30));
    p.text(
        icon_r,
        "📞",
        TextStyle {
            size: 14.0,
            color: p.theme.ok,
            align: Align::Center,
            ..Default::default()
        },
    );

    let text_x = icon_r.x + icon_r.w + 8.0;
    let text_w = (pick_r.x - 8.0 - text_x).max(40.0);
    p.text(
        RectF::new(text_x, inner.y + 4.0, text_w, 20.0),
        &info.caller_name,
        TextStyle {
            size: 13.5,
            bold: true,
            color: p.theme.text,
            ..Default::default()
        },
    );

    let sub = if let Some(err) = &info.last_error {
        err.clone()
    } else if info.pending_action == Some(CallControlAction::PickUp) {
        "Answering on phone...".into()
    } else if info.pending_action == Some(CallControlAction::HangUp) {
        "Declining call...".into()
    } else if !info.number.is_empty() && info.number != info.caller_name {
        format!("Incoming · {} · {}", info.number, info.device_name)
    } else {
        format!("Incoming call · {}", info.device_name)
    };
    p.text(
        RectF::new(text_x, inner.y + 24.0, text_w, 18.0),
        &sub,
        TextStyle {
            size: 11.0,
            color: if info.last_error.is_some() { p.theme.warn } else { p.theme.muted },
            ..Default::default()
        },
    );
}

fn draw_call_active_pill<F: Fn(RectF) -> bool>(
    p: &Painter,
    rect: RectF,
    sh: f32,
    info: &CallInfo,
    bridge_cfg: &PhoneBridgeCfg,
    hits: &mut Vec<HitRegion>,
    hov: &F,
) {
    let inner = RectF::new(
        rect.x + sh + 12.0,
        rect.y + 5.0,
        (rect.w - 2.0 * (sh + 12.0)).max(80.0),
        (rect.h - 10.0).max(20.0),
    );
    let show_dismiss = should_show_call_dismiss(info, bridge_cfg);
    let mut right_edge = inner.x + inner.w;

    if show_dismiss {
        let dis_r = RectF::new(right_edge - 22.0, inner.y + (inner.h - 22.0) / 2.0, 22.0, 22.0);
        p.button(dis_r, "✕", false, hov(dis_r));
        hits.push(HitRegion { rect: dis_r, action: Action::CallDismiss, drag: false });
        right_edge = dis_r.x - 4.0;
    }

    let hang_w = 72.0;
    let hang_h = 24.0f32.min(inner.h);
    let hang_r = RectF::new(right_edge - hang_w, inner.y + (inner.h - hang_h) / 2.0, hang_w, hang_h);
    let hang_lbl = if info.pending_action == Some(CallControlAction::HangUp) {
        "..."
    } else {
        "Hang Up"
    };
    draw_call_pill_button(
        p,
        hang_r,
        hang_lbl,
        Rgba(0xEF, 0x44, 0x44, 0x45),
        Rgba(0xEF, 0x44, 0x44, 0x70),
        Rgba(0xEF, 0x44, 0x44, 0xB0),
        Rgba(0xFC, 0xA5, 0xA5, 0xFF),
        hov,
    );
    hits.push(HitRegion { rect: hang_r, action: Action::CallHangUp, drag: false });

    let dur_w = 42.0;
    let dur_r = RectF::new(hang_r.x - 6.0 - dur_w, inner.y, dur_w, inner.h);
    let dur = format_call_duration(info.connected_at, Instant::now());
    p.text(
        dur_r,
        &dur,
        TextStyle {
            size: 11.5,
            bold: true,
            mono: true,
            color: p.theme.ok,
            align: Align::Right,
            ..Default::default()
        },
    );

    p.circle(inner.x + 6.0, inner.y + inner.h / 2.0, 4.0, p.theme.ok);
    let caller_x = inner.x + 15.0;
    let caller_w = (dur_r.x - 4.0 - caller_x).max(40.0);
    let title = if info.last_error.is_some() {
        format!("{} · Err", info.caller_name)
    } else {
        info.caller_name.clone()
    };
    p.text(
        RectF::new(caller_x, inner.y, caller_w, inner.h),
        &title,
        TextStyle {
            size: 12.0,
            bold: true,
            color: if info.last_error.is_some() { p.theme.warn } else { p.theme.text },
            ..Default::default()
        },
    );
}

fn draw_expanded_call_banner<F: Fn(RectF) -> bool>(
    p: &Painter,
    bar: RectF,
    call: &CallState,
    bridge_cfg: &PhoneBridgeCfg,
    hits: &mut Vec<HitRegion>,
    hov: &F,
) {
    let Some(info) = call.info() else {
        return;
    };
    let is_incoming = call.is_incoming();
    p.fill_round(bar, 8.0, p.theme.surface);
    p.stroke_round(
        bar,
        8.0,
        if is_incoming {
            p.theme.ok.with_alpha(0x88)
        } else {
            p.theme.accent.with_alpha(0x68)
        },
        1.0,
    );

    let show_dismiss = should_show_call_dismiss(info, bridge_cfg);
    let mut right_edge = bar.x + bar.w - 6.0;
    let btn_h = 24.0;
    let btn_y = bar.y + (bar.h - btn_h) / 2.0;

    if show_dismiss {
        let dis_r = RectF::new(right_edge - 22.0, btn_y, 22.0, btn_h);
        p.button(dis_r, "✕", false, hov(dis_r));
        hits.push(HitRegion { rect: dis_r, action: Action::CallDismiss, drag: false });
        right_edge = dis_r.x - 6.0;
    }

    let hang_w = 68.0;
    let hang_r = RectF::new(right_edge - hang_w, btn_y, hang_w, btn_h);
    let hang_lbl = if info.pending_action == Some(CallControlAction::HangUp) {
        "..."
    } else {
        "Hang Up"
    };
    draw_call_pill_button(
        p,
        hang_r,
        hang_lbl,
        Rgba(0xEF, 0x44, 0x44, 0x45),
        Rgba(0xEF, 0x44, 0x44, 0x70),
        Rgba(0xEF, 0x44, 0x44, 0xB0),
        Rgba(0xFC, 0xA5, 0xA5, 0xFF),
        hov,
    );
    hits.push(HitRegion { rect: hang_r, action: Action::CallHangUp, drag: false });
    right_edge = hang_r.x - 6.0;

    if is_incoming {
        let pick_w = 68.0;
        let pick_r = RectF::new(right_edge - pick_w, btn_y, pick_w, btn_h);
        let pick_lbl = if info.pending_action == Some(CallControlAction::PickUp) {
            "..."
        } else {
            "Pick Up"
        };
        draw_call_pill_button(
            p,
            pick_r,
            pick_lbl,
            p.theme.ok.with_alpha(0x40),
            p.theme.ok.with_alpha(0x68),
            p.theme.ok.with_alpha(0xB0),
            p.theme.ok,
            hov,
        );
        hits.push(HitRegion { rect: pick_r, action: Action::CallPickUp, drag: false });
        right_edge = pick_r.x - 8.0;
    } else {
        let dur_w = 42.0;
        let dur_r = RectF::new(right_edge - dur_w, bar.y, dur_w, bar.h);
        p.text(
            dur_r,
            &format_call_duration(info.connected_at, Instant::now()),
            TextStyle {
                size: 11.5,
                bold: true,
                mono: true,
                color: p.theme.ok,
                align: Align::Right,
                ..Default::default()
            },
        );
        right_edge = dur_r.x - 6.0;
    }

    p.circle(bar.x + 12.0, bar.y + bar.h / 2.0, 4.0, p.theme.ok);
    let label_x = bar.x + 22.0;
    let label_w = (right_edge - label_x).max(40.0);
    let summary = if let Some(err) = &info.last_error {
        format!("{} · {}", info.caller_name, err)
    } else if is_incoming {
        format!("Incoming · {} · {}", info.caller_name, info.device_name)
    } else {
        format!("On call · {} · {}", info.caller_name, info.device_name)
    };
    p.text(
        RectF::new(label_x, bar.y, label_w, bar.h),
        &summary,
        TextStyle {
            size: 12.0,
            bold: true,
            color: if info.last_error.is_some() { p.theme.warn } else { p.theme.text },
            ..Default::default()
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::CallSource;

    fn sample_call_info(notif_public_id: Option<&str>, hangup_action: Option<&str>, adb_tracked: bool, last_error: Option<&str>) -> CallInfo {
        let now = Instant::now();
        CallInfo {
            seq: 1,
            device_id: "dev1".into(),
            device_name: "Pixel".into(),
            caller_name: "Alice".into(),
            number: "+15550101".into(),
            notif_public_id: notif_public_id.map(String::from),
            notif_internal_id: None,
            retired_incoming_public_id: None,
            hfp_call_path: None,
            hfp_bus: None,
            pickup_action: None,
            hangup_action: hangup_action.map(String::from),
            source: CallSource::KdeNotification,
            adb_tracked,
            started_at: now,
            connected_at: Some(now),
            pickup_grace_until: None,
            pending_action: None,
            last_error: last_error.map(String::from),
        }
    }

    #[test]
    fn desired_size_class_priority_and_pause_override() {
        let incoming = CallState::Incoming(sample_call_info(Some("p1"), Some("Decline"), false, None));
        let active = CallState::Active(sample_call_info(Some("p1"), Some("End"), false, None));
        let level = PopupKind::Level { icon: "🔊".into(), label: "50%".into(), frac: 0.5 };
        let notice = PopupKind::Notice { icon: "🔔".into(), title: "Hi".into(), body: "".into() };

        // Expanded beats everything
        assert_eq!(
            compute_desired_size_class(true, false, false, &incoming, true, Some(&notice), true, Idle::Clock),
            SizeClass::Expanded
        );
        assert_eq!(
            compute_desired_size_class(false, true, false, &active, true, None, false, Idle::Line),
            SizeClass::Expanded
        );
        assert_eq!(
            compute_desired_size_class(false, false, true, &incoming, false, None, false, Idle::Clock),
            SizeClass::Expanded
        );

        // CallPopup and CallActive override paused & transient popups
        assert_eq!(
            compute_desired_size_class(false, false, false, &incoming, true, Some(&notice), false, Idle::Line),
            SizeClass::CallPopup
        );
        assert_eq!(
            compute_desired_size_class(false, false, false, &active, true, Some(&level), false, Idle::Line),
            SizeClass::CallActive
        );

        // Idle falls back to paused / popup / strip / idle
        assert_eq!(
            compute_desired_size_class(false, false, false, &CallState::Idle, true, Some(&notice), true, Idle::Clock),
            SizeClass::Slim
        );
        assert_eq!(
            compute_desired_size_class(false, false, false, &CallState::Idle, false, Some(&level), true, Idle::Clock),
            SizeClass::Level
        );
        assert_eq!(
            compute_desired_size_class(false, false, false, &CallState::Idle, false, Some(&notice), false, Idle::Clock),
            SizeClass::Popup
        );
        assert_eq!(
            compute_desired_size_class(false, false, false, &CallState::Idle, false, None, true, Idle::Line),
            SizeClass::Collapsed
        );
        assert_eq!(
            compute_desired_size_class(false, false, false, &CallState::Idle, false, None, false, Idle::Line),
            SizeClass::Slim
        );
    }

    #[test]
    fn call_dismiss_visibility_rules() {
        let cfg = PhoneBridgeCfg::default();
        // Normal KDE Connect notification call: no dismiss button needed
        assert!(!should_show_call_dismiss(&sample_call_info(Some("p1"), Some("Decline"), false, None), &cfg));
        // Error present: show dismiss
        assert!(should_show_call_dismiss(&sample_call_info(Some("p1"), Some("Decline"), false, Some("failed")), &cfg));
        // Telephony-only without notif, hangup_action, adb, or hangup_cmd: show dismiss
        assert!(should_show_call_dismiss(&sample_call_info(None, None, false, None), &cfg));
        // ADB tracked or custom hangup_cmd suppresses forced dismiss unless error occurs
        assert!(!should_show_call_dismiss(&sample_call_info(None, None, true, None), &cfg));
        let mut custom_cfg = cfg;
        custom_cfg.hangup_cmd = Some("echo hangup".into());
        assert!(!should_show_call_dismiss(&sample_call_info(None, None, false, None), &custom_cfg));
    }

    #[test]
    fn popup_isolation_and_duration_format() {
        assert!(should_accept_transient_popup(false, false, &CallState::Idle));
        assert!(!should_accept_transient_popup(true, false, &CallState::Idle));
        assert!(!should_accept_transient_popup(false, true, &CallState::Idle));

        let incoming = CallState::Incoming(sample_call_info(Some("p1"), None, false, None));
        let active = CallState::Active(sample_call_info(Some("p1"), None, false, None));
        assert!(!should_accept_transient_popup(false, false, &incoming));
        assert!(!should_accept_transient_popup(false, false, &active));

        let t0 = Instant::now();
        assert_eq!(format_call_duration(None, t0), "00:00");
        assert_eq!(format_call_duration(Some(t0), t0 + Duration::from_secs(125)), "02:05");
    }

    fn center_of(r: RectF) -> (f32, f32) {
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    #[test]
    fn headless_notch_call_popup_pickup_active_hangup_flow_with_mock_bridge() {
        let surf = cairo::ImageSurface::create(cairo::Format::ARgb32, 720, 320).unwrap();
        let cr = cairo::Context::new(&surf).unwrap();
        let cfg = Config::default();
        let p = Painter::new(&cr, &cfg.theme);
        let bridge = crate::phone_bridge::MockPhoneBridge::new()
            .with_pick_up_result(Ok(()))
            .with_hang_up_result(Ok(()));
        let mut tracker = CallTracker::new();
        let hov = |_: RectF| false;

        // 1. Incoming call triggers SizeClass::CallPopup (even when island is paused) and draws Pick Up + Hang Up.
        tracker.apply(CallSignal::Incoming {
            device_id: "dev1".into(),
            device_name: "Pixel 8".into(),
            contact_name: "Alice".into(),
            number: "+15550101".into(),
            notif_public_id: Some("pub-1".into()),
            notif_internal_id: Some("0|dialer|1".into()),
            actions: vec!["Answer".into(), "Decline".into()],
            source: CallSource::KdeNotification,
        });
        assert_eq!(
            compute_desired_size_class(false, false, false, tracker.state(), true, None, false, Idle::Clock),
            SizeClass::CallPopup
        );

        let (pw, ph) = island_size_dip(&cfg.island, SizeClass::CallPopup);
        let popup_rect = RectF::new(0.0, 0.0, pw, ph);
        let mut hits = Vec::new();
        draw_call_popup(
            &p,
            popup_rect,
            shoulder_dip(&cfg.island, SizeClass::CallPopup),
            tracker.state().info().unwrap(),
            &cfg.phone_bridge,
            &mut hits,
            &hov,
        );

        let pick_region = hits.iter().find(|h| h.action == Action::CallPickUp).expect("Pick Up hit region");
        let hang_region = hits.iter().find(|h| h.action == Action::CallHangUp).expect("Hang Up hit region");
        assert!(hits.iter().all(|h| h.action != Action::CallDismiss));

        // 2. Click Pick Up hit-region -> invokes MockPhoneBridge::pick_up -> transitions to CallActive.
        let (px, py) = center_of(pick_region.rect);
        assert_eq!(hit_test(&hits, px, py).unwrap().action, Action::CallPickUp);
        let (hx, hy) = center_of(hang_region.rect);
        assert_eq!(hit_test(&hits, hx, hy).unwrap().action, Action::CallHangUp);

        let info = tracker.state().info().unwrap().clone();
        tracker.apply(CallSignal::ActionDispatched {
            seq: info.seq,
            action: CallControlAction::PickUp,
        });
        let pick_res = bridge.pick_up(&info);
        let tr = tracker.apply(CallSignal::ActionResult {
            seq: info.seq,
            action: CallControlAction::PickUp,
            device_id: info.device_id.clone(),
            result: pick_res,
        });
        assert!(tr.entered_active());
        assert_eq!(
            compute_desired_size_class(false, false, false, tracker.state(), true, None, false, Idle::Clock),
            SizeClass::CallActive
        );

        // 3. Active call pill keeps Hang Up clickable (no Pick Up).
        let (aw, ah) = island_size_dip(&cfg.island, SizeClass::CallActive);
        let active_rect = RectF::new(0.0, 0.0, aw, ah);
        let mut active_hits = Vec::new();
        draw_call_active_pill(
            &p,
            active_rect,
            shoulder_dip(&cfg.island, SizeClass::CallActive),
            tracker.state().info().unwrap(),
            &cfg.phone_bridge,
            &mut active_hits,
            &hov,
        );
        assert!(active_hits.iter().all(|h| h.action != Action::CallPickUp));
        let active_hang = active_hits.iter().find(|h| h.action == Action::CallHangUp).expect("Active Hang Up hit region");

        // Expanded call banner also exposes Hang Up (and Pick Up only when Incoming).
        let mut banner_hits = Vec::new();
        draw_expanded_call_banner(
            &p,
            RectF::new(10.0, 10.0, 600.0, 34.0),
            tracker.state(),
            &cfg.phone_bridge,
            &mut banner_hits,
            &hov,
        );
        assert!(banner_hits.iter().any(|h| h.action == Action::CallHangUp));
        assert!(banner_hits.iter().all(|h| h.action != Action::CallPickUp));

        // 4. Click Hang Up on active call pill -> invokes MockPhoneBridge::hang_up -> returns to Slim/Idle.
        let (ax, ay) = center_of(active_hang.rect);
        assert_eq!(hit_test(&active_hits, ax, ay).unwrap().action, Action::CallHangUp);
        let active_info = tracker.state().info().unwrap().clone();
        let hang_res = bridge.hang_up(&active_info);
        let tr = tracker.apply(CallSignal::ActionResult {
            seq: active_info.seq,
            action: CallControlAction::HangUp,
            device_id: active_info.device_id.clone(),
            result: hang_res,
        });
        assert!(tr.cleared());
        assert!(tracker.state().is_idle());
        assert_eq!(
            compute_desired_size_class(false, false, false, tracker.state(), true, None, false, Idle::Clock),
            SizeClass::Slim
        );

        let dispatched = bridge.dispatched();
        assert_eq!(dispatched.len(), 2);
        assert_eq!(dispatched[0].0, CallControlAction::PickUp);
        assert_eq!(dispatched[1].0, CallControlAction::HangUp);
    }

    #[test]
    fn headless_notch_failed_bridge_exposes_dismiss_and_clears_cleanly() {
        let surf = cairo::ImageSurface::create(cairo::Format::ARgb32, 720, 320).unwrap();
        let cr = cairo::Context::new(&surf).unwrap();
        let cfg = Config::default();
        let p = Painter::new(&cr, &cfg.theme);
        let bridge = crate::phone_bridge::MockPhoneBridge::new()
            .with_hang_up_result(Err(crate::phone_bridge::BridgeError::CommandFailed("dbus error".into())));
        let mut tracker = CallTracker::new();
        let hov = |_: RectF| false;

        tracker.apply(CallSignal::Incoming {
            device_id: "dev1".into(),
            device_name: "Pixel 8".into(),
            contact_name: "Bob".into(),
            number: "+15550202".into(),
            notif_public_id: Some("pub-2".into()),
            notif_internal_id: None,
            actions: vec!["Answer".into(), "Decline".into()],
            source: CallSource::KdeNotification,
        });

        let info = tracker.state().info().unwrap().clone();
        tracker.apply(CallSignal::ActionDispatched {
            seq: info.seq,
            action: CallControlAction::HangUp,
        });
        // While pending, drawing must not panic and still registers hit regions cleanly.
        let (pw, ph) = island_size_dip(&cfg.island, SizeClass::CallPopup);
        let popup_rect = RectF::new(0.0, 0.0, pw, ph);
        let mut hits = Vec::new();
        draw_call_popup(
            &p,
            popup_rect,
            shoulder_dip(&cfg.island, SizeClass::CallPopup),
            tracker.state().info().unwrap(),
            &cfg.phone_bridge,
            &mut hits,
            &hov,
        );
        assert!(hits.iter().any(|h| h.action == Action::CallHangUp));

        // Failed hangup exposes CallDismiss fallback; clicking it clears state back to Idle.
        let res = bridge.hang_up(&info);
        tracker.apply(CallSignal::ActionResult {
            seq: info.seq,
            action: CallControlAction::HangUp,
            device_id: info.device_id,
            result: res,
        });
        assert!(tracker.state().is_incoming());

        hits.clear();
        draw_call_popup(
            &p,
            popup_rect,
            shoulder_dip(&cfg.island, SizeClass::CallPopup),
            tracker.state().info().unwrap(),
            &cfg.phone_bridge,
            &mut hits,
            &hov,
        );
        let dismiss_region = hits.iter().find(|h| h.action == Action::CallDismiss).expect("CallDismiss fallback region");
        let (dx, dy) = center_of(dismiss_region.rect);
        assert_eq!(hit_test(&hits, dx, dy).unwrap().action, Action::CallDismiss);

        let tr = tracker.apply(CallSignal::LocalDismiss);
        assert!(tr.cleared());
        assert!(tracker.state().is_idle());
        assert_eq!(
            compute_desired_size_class(false, false, false, tracker.state(), false, None, false, Idle::Clock),
            SizeClass::Collapsed
        );
    }

    #[test]
    fn notch_bluetooth_hfp_call_pickup_and_hangup_hit_regions() {
        let cfg = Config::default();
        let surf = gtk4::cairo::ImageSurface::create(gtk4::cairo::Format::ARgb32, 700, 320).unwrap();
        let cr = gtk4::cairo::Context::new(&surf).unwrap();
        let p = Painter::new(&cr, &cfg.theme);
        let hov = |_: RectF| false;
        let mut tracker = CallTracker::new();

        tracker.apply(CallSignal::HfpCallState {
            bus: crate::call::HfpBusKind::PipeWireSession,
            call_path: "/org/pipewire/Telephony/ag1/call1".into(),
            device_id: "7C:F0:E5:F7:49:28".into(),
            device_name: "OnePlus Nord CE5".into(),
            state: crate::call::HfpCallState::Incoming,
            caller_name: "Alice".into(),
            number: "+15550101".into(),
        });

        let incoming_info = tracker.state().info().unwrap().clone();
        assert!(!should_show_call_dismiss(&incoming_info, &cfg.phone_bridge));
        assert_eq!(
            compute_desired_size_class(false, false, false, tracker.state(), false, None, false, Idle::Clock),
            SizeClass::CallPopup
        );

        let (pw, ph) = island_size_dip(&cfg.island, SizeClass::CallPopup);
        let mut hits = Vec::new();
        draw_call_popup(
            &p,
            RectF::new(0.0, 0.0, pw, ph),
            shoulder_dip(&cfg.island, SizeClass::CallPopup),
            &incoming_info,
            &cfg.phone_bridge,
            &mut hits,
            &hov,
        );
        let pick_region = hits.iter().find(|h| h.action == Action::CallPickUp).expect("Pick Up hit region");
        let (px, py) = center_of(pick_region.rect);
        assert_eq!(hit_test(&hits, px, py).unwrap().action, Action::CallPickUp);

        // Simulated PickUp success transitions to CallActive and keeps hfp_call_path for HangUp.
        tracker.apply(CallSignal::ActionResult {
            seq: incoming_info.seq,
            action: CallControlAction::PickUp,
            device_id: incoming_info.device_id.clone(),
            result: Ok(()),
        });
        assert_eq!(
            compute_desired_size_class(false, false, false, tracker.state(), false, None, false, Idle::Clock),
            SizeClass::CallActive
        );
        let active_info = tracker.state().info().unwrap().clone();
        assert_eq!(
            active_info.hfp_call_path.as_deref(),
            Some("/org/pipewire/Telephony/ag1/call1")
        );
        assert!(!should_show_call_dismiss(&active_info, &cfg.phone_bridge));

        let (aw, ah) = island_size_dip(&cfg.island, SizeClass::CallActive);
        hits.clear();
        draw_call_active_pill(
            &p,
            RectF::new(0.0, 0.0, aw, ah),
            shoulder_dip(&cfg.island, SizeClass::CallActive),
            &active_info,
            &cfg.phone_bridge,
            &mut hits,
            &hov,
        );
        let hang_region = hits.iter().find(|h| h.action == Action::CallHangUp).expect("Active Hang Up hit region");
        let (hx, hy) = center_of(hang_region.rect);
        assert_eq!(hit_test(&hits, hx, hy).unwrap().action, Action::CallHangUp);

        // Simulated HangUp success returns to Idle.
        tracker.apply(CallSignal::ActionResult {
            seq: active_info.seq,
            action: CallControlAction::HangUp,
            device_id: active_info.device_id,
            result: Ok(()),
        });
        assert!(tracker.state().is_idle());
    }
}
