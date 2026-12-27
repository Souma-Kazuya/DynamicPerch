//! Core Windows island state machine: smooth spring geometry, 12h clock, Liquid Glass/Cyberpunk,
//! incoming call controls, CLI agent popups, and action routing.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use chrono::Local;
use dynamic_perch_core::bridge_proto::{BridgeEnvelope, CompanionHub};
use dynamic_perch_core::config::{Config, Idle, Shape, Theme, ThemePreset, save_config, save_json, save_text};
use dynamic_perch_core::layout::{RectF, SizeClass, Spring2D, corner_radius, island_size_dip, shoulder_dip};
use dynamic_perch_core::updater::ReleaseInfo;

use crate::agent_ipc::{AgentReplyWire, PendingAgentRequest, is_approved_choice};
use crate::call::{CallControlAction, CallSignal, CallState, CallTracker};
use crate::draw::{Align, DrawList, TextStyle};
use crate::events::{EventSender, PopupKind, RecentCall, WinAppEvent};
use crate::hit::{Action, HitRegion, WinPanelId, hit_test};
use crate::panels::{WinPanelsState, clean_dial_number, days_in_month, open_url_in_browser, parse_reminder, query_open_meteo};
use crate::updater;

pub struct WinIslandState {
    pub cfg: Config,
    pub tx: EventSender,
    pub tab_ids: Vec<WinPanelId>,
    pub active_tab: usize,
    pub expanded: bool,
    pub pointer_inside: bool,
    pub hover: Option<(f32, f32)>,
    pub hover_enter_at: Option<Instant>,
    pub hover_leave_at: Option<Instant>,
    pub spring: Spring2D,
    pub target_w: f32,
    pub target_h: f32,
    pub hits: Vec<HitRegion>,
    pub panels: WinPanelsState,
    pub call_tracker: CallTracker,
    pub active_popup: Option<(PopupKind, Instant)>,
    pub agent_queue: VecDeque<PendingAgentRequest>,
    pub update_offer: Option<ReleaseInfo>,
    pub toast: Option<(String, Instant)>,
}

impl WinIslandState {
    pub fn new(cfg: Config, tx: EventSender, hub: CompanionHub) -> Self {
        let tab_ids = enabled_tabs(&cfg);
        let (cw, ch) = island_size_dip(&cfg.island, SizeClass::Collapsed);
        let panels = WinPanelsState::new(&cfg, hub);
        Self {
            cfg,
            tx,
            tab_ids,
            active_tab: 0,
            expanded: false,
            pointer_inside: false,
            hover: None,
            hover_enter_at: None,
            hover_leave_at: None,
            spring: Spring2D::new(cw, ch),
            target_w: cw,
            target_h: ch,
            hits: Vec::new(),
            panels,
            call_tracker: CallTracker::new(),
            active_popup: None,
            agent_queue: VecDeque::new(),
            update_offer: None,
            toast: None,
        }
    }

    pub fn desired_size_class(&self) -> SizeClass {
        if self.expanded || !self.agent_queue.is_empty() {
            return SizeClass::Expanded;
        }
        if self.call_tracker.state().is_incoming() {
            return SizeClass::CallPopup;
        }
        if self.call_tracker.state().is_active() {
            return SizeClass::CallActive;
        }
        if self.cfg.island.paused {
            return SizeClass::Slim;
        }
        if let Some((kind, _)) = &self.active_popup {
            return match kind {
                PopupKind::Level { .. } => SizeClass::Level,
                PopupKind::Notice { .. } => SizeClass::Popup,
            };
        }
        if self.panels.strip_indicator().is_some() {
            SizeClass::Collapsed
        } else {
            match self.cfg.island.idle {
                Idle::Line => SizeClass::Slim,
                Idle::Clock | Idle::Pill => SizeClass::Collapsed,
            }
        }
    }

    pub fn sync_target(&mut self) {
        let (tw, th) = island_size_dip(&self.cfg.island, self.desired_size_class());
        self.target_w = tw;
        self.target_h = th;
    }

    pub fn set_expanded(&mut self, open: bool) {
        self.expanded = open;
        self.sync_target();
    }

    pub fn step_animation(&mut self, dt_sec: f32) -> bool {
        let moving = self.spring.step(self.target_w, self.target_h, dt_sec);
        let now = Instant::now();
        if let Some((_, at)) = &self.active_popup {
            if at.elapsed() >= Duration::from_millis(2800) {
                self.active_popup = None;
                self.sync_target();
            }
        }
        if let Some((_, at)) = &self.toast {
            if at.elapsed() >= Duration::from_secs(3) {
                self.toast = None;
            }
        }
        if !self.expanded && !self.cfg.island.paused && !self.call_tracker.state().is_incoming() {
            if let Some(t) = self.hover_enter_at {
                if t.elapsed() >= Duration::from_millis(self.cfg.island.hover_delay_ms as u64) {
                    self.hover_enter_at = None;
                    self.set_expanded(true);
                }
            }
        } else if self.expanded && !self.pointer_inside && self.agent_queue.is_empty() {
            if let Some(t) = self.hover_leave_at {
                if t.elapsed() >= Duration::from_millis(self.cfg.island.collapse_delay_ms as u64) {
                    self.hover_leave_at = None;
                    self.set_expanded(false);
                }
            }
        }
        let _ = self.call_tracker.apply(CallSignal::Tick(now));
        moving
    }

    pub fn handle_event(&mut self, ev: WinAppEvent) {
        match ev {
            WinAppEvent::Media(m) => self.panels.media = m,
            WinAppEvent::Weather(w) => self.panels.weather = Some(w),
            WinAppEvent::Drives(d) => self.panels.drives = d,
            WinAppEvent::Processes(p) => self.panels.procs = p,
            WinAppEvent::SearchApps(a) => self.panels.apps = a,
            WinAppEvent::ClipboardText(t) => {
                if !t.is_empty() && self.panels.clipboard.first().is_none_or(|f| f != &t) {
                    self.panels.clipboard.retain(|x| x != &t);
                    self.panels.clipboard.insert(0, t);
                    self.panels.clipboard.truncate(20);
                    save_json("clipboard_win.json", &self.panels.clipboard);
                }
            }
            WinAppEvent::NotificationNew(n) => {
                self.panels.notifications.insert(0, n);
                self.panels.notifications.truncate(20);
            }
            WinAppEvent::RecentCallsSynced(list) => {
                for c in list.into_iter().rev() {
                    self.panels.record_call(c);
                }
                self.panels.calls_status = format!("{} recent calls", self.panels.calls.len());
            }
            WinAppEvent::Companions(list) => {
                self.panels.companions = list;
                self.panels.companion_status = if self.panels.companions.is_empty() {
                    "Listening on TCP :47470".into()
                } else {
                    format!("{} phone connected", self.panels.companions.len())
                };
            }
            WinAppEvent::CallSignal(sig) => {
                if let CallSignal::Incoming { ref contact_name, ref number, ref device_id, .. } = sig {
                    self.panels.record_call(RecentCall {
                        name: contact_name.clone(),
                        number: number.clone(),
                        direction: dynamic_perch_core::bridge_proto::BridgeCallDirection::Incoming,
                        timestamp: Local::now().timestamp(),
                        device_id: device_id.clone(),
                    });
                }
                self.call_tracker.apply(sig);
                self.sync_target();
            }
            WinAppEvent::CallActionResult { seq, action, result } => {
                self.call_tracker.apply(CallSignal::ActionResult { seq, action, result });
                self.sync_target();
            }
            WinAppEvent::Popup(k) => {
                if !self.expanded && !self.cfg.island.paused && self.call_tracker.state().is_idle() {
                    self.active_popup = Some((k, Instant::now()));
                    self.sync_target();
                }
            }
            WinAppEvent::AgentRequest(req) => {
                if req.prompt.options.is_empty() {
                    self.active_popup = Some((
                        PopupKind::Notice {
                            icon: "🤖".into(),
                            title: format!("{}: {}", req.prompt.agent, req.prompt.title),
                            body: req.prompt.detail,
                        },
                        Instant::now(),
                    ));
                } else if self.agent_queue.len() < 32 {
                    self.cfg.island.paused = false;
                    self.agent_queue.push_back(req);
                    self.set_expanded(true);
                }
                self.sync_target();
            }
            WinAppEvent::UpdateAvailable(info) => self.update_offer = Some(info),
            WinAppEvent::UpdateInstalled { relaunch_path, .. } => {
                updater::spawn_self_replace_and_relaunch(&relaunch_path);
            }
            WinAppEvent::ConfigUpdated(new_cfg) => {
                self.cfg = *new_cfg;
                self.panels.hub.set_auth_token(self.cfg.phone_bridge.companion_token.clone());
                self.tab_ids = enabled_tabs(&self.cfg);
                if self.active_tab >= self.tab_ids.len() {
                    self.active_tab = 0;
                }
                self.sync_target();
            }
            WinAppEvent::OpenSearch => {
                if let Some(i) = self.tab_ids.iter().position(|&id| id == WinPanelId::Search) {
                    self.active_tab = i;
                    self.set_expanded(true);
                }
            }
            WinAppEvent::TogglePause => {
                self.cfg.island.paused = !self.cfg.island.paused;
                if self.cfg.island.paused {
                    self.set_expanded(false);
                }
                save_config(&self.cfg);
                self.sync_target();
            }
            WinAppEvent::StatusToast(m) => self.toast = Some((m, Instant::now())),
            WinAppEvent::TriggerScreenshot | WinAppEvent::Redraw => {}
        }
    }

    pub fn set_theme_preset(&mut self, preset: ThemePreset) {
        self.cfg.theme = Theme::from_preset(preset);
        save_config(&self.cfg);
    }

    pub fn set_shape(&mut self, shape: Shape) {
        self.cfg.island.shape = shape;
        save_config(&self.cfg);
        self.sync_target();
    }

    pub fn handle_click(&mut self, x: f32, y: f32) -> bool {
        if let Some(region) = hit_test(&self.hits, x, y).cloned() {
            return self.perform_action(&region.action);
        }
        if !self.expanded {
            self.set_expanded(true);
            return true;
        }
        false
    }

    pub fn perform_action(&mut self, action: &Action) -> bool {
        match action {
            Action::SelectTab(id) => {
                if let Some(pos) = self.tab_ids.iter().position(|t| t == id) {
                    self.active_tab = pos;
                    return true;
                }
            }
            Action::OpenUpdate => {
                if let Some(info) = self.update_offer.take() {
                    updater::install_update(info, self.tx.clone());
                    self.toast = Some(("Downloading update...".into(), Instant::now()));
                }
            }
            Action::AgentChoice(idx) => {
                if let Some(req) = self.agent_queue.pop_front() {
                    let choice = req.prompt.options.get(*idx).cloned().unwrap_or_else(|| "Allow".into());
                    let approved = is_approved_choice(&choice, *idx);
                    if let Some(rtx) = req.reply_tx {
                        let _ = rtx.send(AgentReplyWire { approved, choice, index: *idx });
                    }
                    if self.agent_queue.is_empty() {
                        self.set_expanded(false);
                    }
                    return true;
                }
            }
            Action::CallDismiss => return self.call_tracker.apply(CallSignal::LocalDismiss),
            Action::CallPickUp | Action::CallHangUp => {
                let ctrl = if matches!(action, Action::CallPickUp) {
                    CallControlAction::PickUp
                } else {
                    CallControlAction::HangUp
                };
                let Some(info) = self.call_tracker.state().info().cloned() else { return false };
                self.call_tracker.apply(CallSignal::ActionDispatched { seq: info.seq, action: ctrl });
                let hub = self.panels.hub.clone();
                let tx = self.tx.clone();
                let dev = info.device_id.clone();
                let seq = info.seq;
                std::thread::spawn(move || {
                    let cmd = if ctrl == CallControlAction::PickUp { "pick_up" } else { "hang_up" };
                    let res = hub.send_to(
                        &dev,
                        &BridgeEnvelope::CallCommand {
                            command_id: format!("cmd-{seq}"),
                            action: cmd.into(),
                            number: String::new(),
                        },
                    );
                    tx.send(WinAppEvent::CallActionResult { seq, action: ctrl, result: res });
                });
                return true;
            }
            Action::OpenAi(i) => {
                if let Some(link) = self.cfg.ai.get(*i) {
                    open_url_in_browser(&link.url);
                }
            }
            Action::SearchWeb => {
                let q = self.panels.search_query.trim().replace(' ', "+");
                if !q.is_empty() {
                    open_url_in_browser(&format!("https://www.google.com/search?q={q}"));
                }
            }
            Action::SearchLaunch(idx) => {
                if let Some(app) = self.panels.apps.get(*idx) {
                    #[cfg(windows)]
                    crate::platform_win::shell_open_path(&app.path);
                    let _ = &app.path;
                    self.set_expanded(false);
                }
            }
            Action::CalPrevMonth => {
                if self.panels.cal_month == 1 {
                    self.panels.cal_month = 12;
                    self.panels.cal_year -= 1;
                } else {
                    self.panels.cal_month -= 1;
                }
            }
            Action::CalNextMonth => {
                if self.panels.cal_month == 12 {
                    self.panels.cal_month = 1;
                    self.panels.cal_year += 1;
                } else {
                    self.panels.cal_month += 1;
                }
            }
            Action::CalSelectDay(d) => self.panels.cal_selected_day = (*d).min(days_in_month(self.panels.cal_year, self.panels.cal_month)),
            Action::CalDeleteReminder(i) => {
                if *i < self.panels.reminders.len() {
                    self.panels.reminders.remove(*i);
                    save_json("reminders.json", &self.panels.reminders);
                }
            }
            Action::NotesClear => {
                self.panels.notes.clear();
                save_text("notes.txt", "");
            }
            Action::WidgetRefreshWeather => {
                let place = self.panels.weather_place.clone();
                let tx = self.tx.clone();
                std::thread::spawn(move || tx.send(WinAppEvent::Weather(query_open_meteo(&place))));
            }
            Action::WidgetTimerToggle => {
                if !self.panels.timer_running && self.panels.timer_rem_sec == 0 {
                    self.panels.timer_rem_sec = self.panels.timer_total_sec;
                }
                self.panels.timer_running = !self.panels.timer_running;
                self.panels.last_tick = Instant::now();
            }
            Action::WidgetTimerReset => {
                self.panels.timer_running = false;
                self.panels.timer_rem_sec = self.panels.timer_total_sec;
            }
            Action::WidgetTimerPreset(s) => {
                self.panels.timer_total_sec = *s;
                self.panels.timer_rem_sec = *s;
                self.panels.timer_running = false;
            }
            Action::CallsDial(i) => {
                if let Some(c) = self.panels.calls.get(*i).cloned() {
                    let num = clean_dial_number(&c.number);
                    let _ = self.panels.hub.send_to(
                        &c.device_id,
                        &BridgeEnvelope::CallCommand {
                            command_id: format!("dial-{}", Local::now().timestamp()),
                            action: "dial".into(),
                            number: num.clone(),
                        },
                    );
                    self.toast = Some((format!("Dialing {num}..."), Instant::now()));
                }
            }
            Action::CallsDialInput => {
                let num = clean_dial_number(&self.panels.dial_input);
                if !num.is_empty() {
                    let _ = self.panels.hub.send_to(
                        "",
                        &BridgeEnvelope::CallCommand {
                            command_id: format!("dial-{}", Local::now().timestamp()),
                            action: "dial".into(),
                            number: num.clone(),
                        },
                    );
                    self.panels.record_call(RecentCall {
                        name: num.clone(),
                        number: num,
                        direction: dynamic_perch_core::bridge_proto::BridgeCallDirection::Outgoing,
                        timestamp: Local::now().timestamp(),
                        device_id: String::new(),
                    });
                    self.panels.dial_input.clear();
                }
            }
            Action::CallsSync => {
                let _ = self.panels.hub.send_to("", &BridgeEnvelope::RequestRecentCalls);
            }
            Action::CallsRemove(i) => {
                if *i < self.panels.calls.len() {
                    self.panels.calls.remove(*i);
                    save_json("calls.json", &self.panels.calls);
                }
            }
            Action::CallsClear => {
                self.panels.calls.clear();
                save_json("calls.json", &self.panels.calls);
            }
            Action::NotifDismiss(id) => self.panels.notifications.retain(|n| n.id != *id),
            Action::NotifClearAll => self.panels.notifications.clear(),
            Action::ClipClear => {
                self.panels.clipboard.clear();
                save_json("clipboard_win.json", &self.panels.clipboard);
            }
            Action::CompanionRing => {
                let _ = self.panels.hub.send_to("", &BridgeEnvelope::RingPhone { device_id: String::new() });
            }
            Action::CompanionClearNotifications => {
                self.panels.notifications.clear();
                let _ = self.panels.hub.send_to("", &BridgeEnvelope::NotificationClearAll { device_id: String::new() });
            }
            Action::CompanionRefresh => {
                self.panels.companions = self.panels.hub.connected_devices();
            }
            _ => {}
        }
        true
    }

    pub fn handle_key(&mut self, ch: Option<char>, backspace: bool, enter: bool) -> bool {
        let Some(tab) = self.tab_ids.get(self.active_tab).copied() else { return false };
        match tab {
            WinPanelId::Search => {
                if backspace {
                    self.panels.search_query.pop();
                    return true;
                }
                if enter {
                    if let Some((idx, _)) = self.panels.filtered_apps().first().copied() {
                        return self.perform_action(&Action::SearchLaunch(idx));
                    }
                    return self.perform_action(&Action::SearchWeb);
                }
                if let Some(c) = ch.filter(|c| !c.is_control()) {
                    self.panels.search_query.push(c);
                    return true;
                }
            }
            WinPanelId::Calendar => {
                if backspace {
                    self.panels.cal_input.pop();
                    return true;
                }
                if enter {
                    let ymd = format!("{:04}-{:02}-{:02}", self.panels.cal_year, self.panels.cal_month, self.panels.cal_selected_day);
                    if let Some(rem) = parse_reminder(&self.panels.cal_input, &ymd) {
                        self.panels.reminders.push(rem);
                        save_json("reminders.json", &self.panels.reminders);
                        self.panels.cal_input.clear();
                        return true;
                    }
                }
                if let Some(c) = ch.filter(|c| !c.is_control()) {
                    self.panels.cal_input.push(c);
                    return true;
                }
            }
            WinPanelId::Notes => {
                if backspace {
                    self.panels.notes.pop();
                    save_text("notes.txt", &self.panels.notes);
                    return true;
                }
                if enter {
                    self.panels.notes.push('\n');
                    save_text("notes.txt", &self.panels.notes);
                    return true;
                }
                if let Some(c) = ch {
                    self.panels.notes.push(c);
                    save_text("notes.txt", &self.panels.notes);
                    return true;
                }
            }
            WinPanelId::Calls => {
                if backspace {
                    self.panels.dial_input.pop();
                    return true;
                }
                if enter {
                    return self.perform_action(&Action::CallsDialInput);
                }
                if let Some(c) = ch.filter(|c| c.is_ascii_digit() || matches!(c, '+' | '*' | '#' | ' ')) {
                    self.panels.dial_input.push(c);
                    return true;
                }
            }
            _ => {}
        }
        false
    }

    pub fn build_draw_list(&mut self, frame_w: f32) -> DrawList {
        let mut dl = DrawList::new(self.cfg.theme.clone());
        self.hits.clear();

        let sc = self.desired_size_class();
        let w = self.spring.cur_w;
        let h = self.spring.cur_h;
        let y = match self.cfg.island.shape {
            Shape::Hanging => 0.0,
            Shape::Floating => self.cfg.island.top_offset,
        };
        let rect = RectF::new((frame_w - w) / 2.0, y, w, h);
        let sh = shoulder_dip(&self.cfg.island, sc);
        let rad = corner_radius(&self.cfg.island, sc);
        dl.draw_island_shell(rect, rad, self.cfg.island.shape, sh);

        let inner = RectF::new(rect.x + sh + 12.0, rect.y + 4.0, (rect.w - 2.0 * sh - 24.0).max(20.0), (rect.h - 8.0).max(4.0));
        if h <= 14.0 {
            return dl;
        }

        if let Some(req) = self.agent_queue.front() {
            let p = &req.prompt;
            dl.text(RectF::new(inner.x, inner.y + 8.0, inner.w, 18.0), format!("{} CONFIRMATION", p.agent.to_ascii_uppercase()), TextStyle { size: 11.0, bold: true, color: dl.theme.accent, ..Default::default() });
            dl.text(RectF::new(inner.x, inner.y + 34.0, inner.w, 26.0), &p.title, TextStyle { size: 16.0, bold: true, color: dl.theme.text, ..Default::default() });
            dl.text(RectF::new(inner.x, inner.y + 68.0, inner.w, 80.0), &p.detail, TextStyle { size: 12.0, color: dl.theme.muted, ellipsis: false, ..Default::default() });
            let n = p.options.len().max(1);
            let bw = ((inner.w - 8.0 * (n - 1) as f32) / n as f32).min(180.0);
            for (i, opt) in p.options.iter().enumerate() {
                let r = RectF::new(inner.x + i as f32 * (bw + 8.0), inner.y + inner.h - 44.0, bw, 34.0);
                let hov = self.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                dl.button(r, opt, is_approved_choice(opt, i), hov);
                self.hits.push(HitRegion { rect: r, action: Action::AgentChoice(i) });
            }
            return dl;
        }

        if let CallState::Incoming(info) = self.call_tracker.state() {
            if !self.expanded || h < 100.0 {
                dl.text(RectF::new(inner.x, inner.y + 10.0, inner.w - 200.0, 20.0), format!("📞 {} — Incoming", info.caller_name), TextStyle { size: 13.0, bold: true, color: dl.theme.text, ..Default::default() });
                dl.text(RectF::new(inner.x, inner.y + 32.0, inner.w - 200.0, 18.0), &info.number, TextStyle { size: 11.0, color: dl.theme.muted, ..Default::default() });
                let pick = RectF::new(inner.x + inner.w - 186.0, inner.y + 14.0, 70.0, 32.0);
                let hang = RectF::new(inner.x + inner.w - 110.0, inner.y + 14.0, 76.0, 32.0);
                let dis = RectF::new(inner.x + inner.w - 28.0, inner.y + 14.0, 24.0, 32.0);
                dl.button(pick, "Pick Up", true, self.hover.is_some_and(|(hx, hy)| pick.contains(hx, hy)));
                dl.button(hang, "Hang Up", false, self.hover.is_some_and(|(hx, hy)| hang.contains(hx, hy)));
                dl.button(dis, "✕", false, self.hover.is_some_and(|(hx, hy)| dis.contains(hx, hy)));
                self.hits.push(HitRegion { rect: pick, action: Action::CallPickUp });
                self.hits.push(HitRegion { rect: hang, action: Action::CallHangUp });
                self.hits.push(HitRegion { rect: dis, action: Action::CallDismiss });
                return dl;
            }
        }

        if !self.expanded && h < 100.0 {
            if let Some((kind, _)) = &self.active_popup {
                match kind {
                    PopupKind::Notice { icon, title, body } => {
                        dl.text(RectF::new(inner.x, inner.y + 6.0, inner.w, 18.0), format!("{icon} {title}"), TextStyle { size: 12.5, bold: true, color: dl.theme.text, ..Default::default() });
                        dl.text(RectF::new(inner.x, inner.y + 26.0, inner.w, 16.0), body, TextStyle { size: 11.0, color: dl.theme.muted, ..Default::default() });
                    }
                    PopupKind::Level { icon, label, frac } => {
                        dl.text(RectF::new(inner.x, inner.y + 2.0, inner.w * 0.5, 22.0), format!("{icon} {label}"), TextStyle { size: 11.5, bold: true, color: dl.theme.text, ..Default::default() });
                        dl.progress_bar(RectF::new(inner.x + inner.w * 0.52, inner.y + 10.0, inner.w * 0.48, 8.0), *frac);
                    }
                }
                return dl;
            }
            if let CallState::Active(info) = self.call_tracker.state() {
                let secs = info.connected_at.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                let dur = format!("{:02}:{:02}", secs / 60, secs % 60);
                dl.text(RectF::new(inner.x, inner.y, inner.w - 146.0, inner.h), format!("🟢 On Call · {}", info.caller_name), TextStyle { size: 12.0, bold: true, color: dl.theme.ok, ..Default::default() });
                dl.text(RectF::new(inner.x + inner.w - 144.0, inner.y, 44.0, inner.h), &dur, TextStyle { size: 11.0, bold: true, mono: true, color: dl.theme.ok, align: Align::Right, ..Default::default() });
                let hang = RectF::new(inner.x + inner.w - 94.0, inner.y + 4.0, 68.0, (inner.h - 8.0).max(20.0));
                let dis = RectF::new(inner.x + inner.w - 22.0, inner.y + 4.0, 22.0, (inner.h - 8.0).max(20.0));
                dl.button(hang, "Hang Up", false, self.hover.is_some_and(|(hx, hy)| hang.contains(hx, hy)));
                dl.button(dis, "✕", false, self.hover.is_some_and(|(hx, hy)| dis.contains(hx, hy)));
                self.hits.push(HitRegion { rect: hang, action: Action::CallHangUp });
                self.hits.push(HitRegion { rect: dis, action: Action::CallDismiss });
                return dl;
            }
            let now = Local::now();
            let time_s = now.format("%-I:%M %p").to_string();
            let date_s = now.format("%a %d").to_string();
            dl.text(RectF::new(inner.x, inner.y, inner.w * 0.55, inner.h), &time_s, TextStyle { size: 13.5, bold: true, mono: true, color: dl.theme.text, ..Default::default() });
            dl.text(RectF::new(inner.x + inner.w * 0.55, inner.y, inner.w * 0.45, inner.h), &date_s, TextStyle { size: 11.5, color: dl.theme.muted, align: Align::Right, ..Default::default() });
            return dl;
        }

        // Expanded persistent call banner (so Call Receiver stays visible even when notch is expanded)
        let call_offset = if let Some(info) = self.call_tracker.state().info() {
            let bar = RectF::new(inner.x, inner.y + 2.0, inner.w, 30.0);
            dl.fill_round(bar, 8.0, dl.theme.surface);
            let is_in = self.call_tracker.state().is_incoming();
            let secs = info.connected_at.map(|t| t.elapsed().as_secs()).unwrap_or(0);
            let lbl = if is_in {
                format!("📞 Incoming · {}", info.caller_name)
            } else {
                format!("🟢 On Call ({:02}:{:02}) · {}", secs / 60, secs % 60, info.caller_name)
            };
            dl.text(RectF::new(bar.x + 10.0, bar.y, bar.w - 190.0, bar.h), lbl, TextStyle { size: 11.5, bold: true, color: dl.theme.text, ..Default::default() });
            if is_in {
                let pick = RectF::new(bar.x + bar.w - 178.0, bar.y + 3.0, 64.0, 24.0);
                dl.button(pick, "Pick Up", true, self.hover.is_some_and(|(hx, hy)| pick.contains(hx, hy)));
                self.hits.push(HitRegion { rect: pick, action: Action::CallPickUp });
            }
            let hang = RectF::new(bar.x + bar.w - 108.0, bar.y + 3.0, 72.0, 24.0);
            let dis = RectF::new(bar.x + bar.w - 30.0, bar.y + 3.0, 24.0, 24.0);
            dl.button(hang, "Hang Up", false, self.hover.is_some_and(|(hx, hy)| hang.contains(hx, hy)));
            dl.button(dis, "✕", false, self.hover.is_some_and(|(hx, hy)| dis.contains(hx, hy)));
            self.hits.push(HitRegion { rect: hang, action: Action::CallHangUp });
            self.hits.push(HitRegion { rect: dis, action: Action::CallDismiss });
            36.0
        } else {
            0.0
        };

        // Expanded strip + active panel
        let strip_y = inner.y + call_offset;
        let strip_h = 30.0;
        let n = self.tab_ids.len().max(1);
        let tw = ((inner.w - 4.0 * (n - 1) as f32) / n as f32).min(42.0);
        for (i, id) in self.tab_ids.iter().enumerate() {
            let r = RectF::new(inner.x + i as f32 * (tw + 4.0), strip_y + 2.0, tw, strip_h);
            dl.button(r, id.icon(), i == self.active_tab, self.hover.is_some_and(|(hx, hy)| r.contains(hx, hy)));
            self.hits.push(HitRegion { rect: r, action: Action::SelectTab(*id) });
        }

        if let Some(info) = &self.update_offer {
            let ur = RectF::new(inner.x + inner.w - 110.0, strip_y + 4.0, 110.0, 24.0);
            dl.button(ur, &format!("↑ v{}", info.version), true, false);
            self.hits.push(HitRegion { rect: ur, action: Action::OpenUpdate });
        }

        let content = RectF::new(inner.x, strip_y + strip_h + 10.0, inner.w, (inner.h - call_offset - strip_h - 14.0).max(40.0));
        if let Some(active_id) = self.tab_ids.get(self.active_tab).copied() {
            self.panels.draw(active_id, &mut dl, content, &mut self.hits, &self.cfg, self.hover);
        }
        dl
    }
}

fn enabled_tabs(cfg: &Config) -> Vec<WinPanelId> {
    let mut out = Vec::new();
    for name in &cfg.panels {
        if let Some(id) = WinPanelId::from_config_name(name) {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    if out.is_empty() {
        out.push(WinPanelId::Music);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_state_renders_liquid_glass_cyberpunk_and_call_controls() {
        let cfg = Config::default();
        assert_eq!(cfg.theme.preset, ThemePreset::LiquidGlass);
        let (tx, _rx) = EventSender::new();
        let hub = CompanionHub::new();
        let mut st = WinIslandState::new(cfg.clone(), tx, hub);

        let dl_collapsed = st.build_draw_list(800.0);
        assert!(!dl_collapsed.cmds.is_empty());

        st.set_theme_preset(ThemePreset::Cyberpunk);
        assert_eq!(st.cfg.theme.preset, ThemePreset::Cyberpunk);

        st.handle_event(WinAppEvent::CallSignal(CallSignal::Incoming {
            device_id: "android-1".into(),
            device_name: "Pixel".into(),
            contact_name: "Alice".into(),
            number: "+15550199".into(),
            notif_id: Some("n1".into()),
        }));
        assert_eq!(st.desired_size_class(), SizeClass::CallPopup);
        let dl_call = st.build_draw_list(800.0);
        assert!(st.hits.iter().any(|h| h.action == Action::CallPickUp));
        assert!(st.hits.iter().any(|h| h.action == Action::CallHangUp));
        assert!(!dl_call.cmds.is_empty());
    }
}
