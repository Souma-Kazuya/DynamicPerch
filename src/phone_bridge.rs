//! Phone-side call control bridges (KDE Connect D-Bus, ADB, custom command)
//! and resilient `dbus-monitor` + ADB call state monitor.

#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use dynamic_perch_core::bridge_proto::{
    BridgeCallDirection, BridgeEnvelope, CompanionHub,
};

use crate::call::{
    AdbCallSnapshot, AdbCallState, CallInfo, CallNotifKind, CallSignal,
    CallSource, DbusMonitorEvent, DbusMonitorParser, EndReason, HfpBusKind, HfpCallInfo,
    HfpCallState, HfpDbusParser, HfpMonitorEvent, KdeNotificationProps,
    classify_call_notification, match_hangup_action, match_pickup_action,
    parse_adb_telephony_state, parse_gvariant_bool, parse_gvariant_notification_props,
    parse_gvariant_string, parse_gvariant_string_list, parse_hfp_get_calls,
    parse_hfp_get_modems, parse_hfp_managed_objects,
};
use crate::config::PhoneBridgeCfg;
use crate::events::{AppEvent, EventSender};

pub const BRIDGE_CMD_TIMEOUT: Duration = Duration::from_secs(4);
const NOTIFY_CACHE_TTL: Duration = Duration::from_secs(15);

static MONITOR_STARTED: AtomicBool = AtomicBool::new(false);
static COMPANION_HUB: OnceLock<CompanionHub> = OnceLock::new();
static NEXT_CMD_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn global_companion_hub() -> &'static CompanionHub {
    COMPANION_HUB.get_or_init(CompanionHub::new)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeError {
    DeviceUnreachable(String),
    ActionUnavailable(String),
    CommandFailed(String),
}

impl BridgeError {
    pub fn is_disconnected(&self) -> bool {
        matches!(self, Self::DeviceUnreachable(_))
    }

    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::ActionUnavailable(_))
    }
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeviceUnreachable(msg) => write!(f, "device unreachable: {msg}"),
            Self::ActionUnavailable(msg) => write!(f, "action unavailable: {msg}"),
            Self::CommandFailed(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for BridgeError {}

pub trait PhoneBridge: Send + Sync {
    fn pick_up(&self, call: &CallInfo) -> Result<(), BridgeError>;
    fn hang_up(&self, call: &CallInfo) -> Result<(), BridgeError>;
    fn reconcile(&self, call: &CallInfo) -> Option<CallSignal>;
}

/// Runs a subprocess with a strict bounded timeout so background threads and
/// pending call actions never hang indefinitely.
pub fn run_with_timeout(cmd: &mut Command, timeout: Duration) -> Result<Output, BridgeError> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| BridgeError::CommandFailed(format!("spawn failed: {e}")))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_process_group(&mut child);
                    // Detach pipe readers instead of joining in case any surviving
                    // external process inherited a pipe FD.
                    return Err(BridgeError::CommandFailed("timed out".into()));
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(e) => {
                kill_process_group(&mut child);
                return Err(BridgeError::CommandFailed(format!("wait failed: {e}")));
            }
        }
    };

    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();

    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn kill_process_group(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let pid = child.id();
        if pid > 1 {
            unsafe {
                libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

// ============================================================================
// Notify Correlation Cache (15s TTL)
// ============================================================================

#[derive(Debug, Clone)]
struct CachedNotify {
    summary: String,
    body: String,
    actions: Vec<String>,
    at: Instant,
}

#[derive(Debug, Default)]
pub struct NotifyCorrelationCache {
    entries: VecDeque<CachedNotify>,
}

impl NotifyCorrelationCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, summary: String, body: String, actions: Vec<String>, now: Instant) {
        self.prune(now);
        if self.entries.len() >= 32 {
            self.entries.pop_front();
        }
        self.entries.push_back(CachedNotify {
            summary,
            body,
            actions,
            at: now,
        });
    }

    pub fn match_for(&mut self, title: &str, text: &str, ticker: &str, now: Instant) -> Vec<String> {
        self.prune(now);
        let nt = normalize_corr(title);
        let nx = normalize_corr(text);
        let nk = normalize_corr(ticker);

        for item in self.entries.iter().rev() {
            let ns = normalize_corr(&item.summary);
            let nb = normalize_corr(&item.body);

            let title_match =
                !nt.is_empty() && !ns.is_empty() && (ns.contains(&nt) || nt.contains(&ns));
            let body_match = match (nx.is_empty(), nb.is_empty()) {
                (true, true) => true,
                (false, false) => nb.contains(&nx) || nx.contains(&nb),
                _ => false,
            };
            let ticker_match = !nk.is_empty()
                && !ns.is_empty()
                && nk.contains(&ns)
                && (nb.is_empty() || nk.contains(&nb));

            if (title_match && body_match) || ticker_match {
                return item.actions.clone();
            }
        }
        Vec::new()
    }

    fn prune(&mut self, now: Instant) {
        while let Some(front) = self.entries.front() {
            if now.saturating_duration_since(front.at) > NOTIFY_CACHE_TTL {
                self.entries.pop_front();
            } else {
                break;
            }
        }
    }
}

fn normalize_corr(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

// ============================================================================
// KDE Connect Bridge
// ============================================================================

pub struct KdeConnectBridge {
    cfg: Arc<RwLock<PhoneBridgeCfg>>,
    notify_cache: Arc<Mutex<NotifyCorrelationCache>>,
}

impl KdeConnectBridge {
    pub fn new(
        cfg: Arc<RwLock<PhoneBridgeCfg>>,
        notify_cache: Arc<Mutex<NotifyCorrelationCache>>,
    ) -> Self {
        Self { cfg, notify_cache }
    }

    pub fn is_reachable(&self, device_id: &str) -> Result<bool, BridgeError> {
        let path = format!("/modules/kdeconnect/devices/{device_id}");
        let gdbus_res = run_with_timeout(
            Command::new("gdbus").args([
                "call",
                "--session",
                "--dest",
                "org.kde.kdeconnect",
                "--object-path",
                &path,
                "--method",
                "org.freedesktop.DBus.Properties.Get",
                "org.kde.kdeconnect.device",
                "isReachable",
            ]),
            BRIDGE_CMD_TIMEOUT,
        );
        match gdbus_res {
            Ok(out) if out.status.success() => {
                let txt = String::from_utf8_lossy(&out.stdout);
                if let Some(b) = parse_gvariant_bool(&txt) {
                    return Ok(b);
                }
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr);
                if looks_unreachable_dbus_error(&err) {
                    return Err(BridgeError::DeviceUnreachable(err.trim().to_string()));
                }
            }
            Err(_) => {}
        }

        // Fallback: qdbus6
        let qdbus_res = run_with_timeout(
            Command::new("qdbus6").args([
                "org.kde.kdeconnect",
                &path,
                "org.kde.kdeconnect.device.isReachable",
            ]),
            BRIDGE_CMD_TIMEOUT,
        )?;
        if qdbus_res.status.success() {
            let txt = String::from_utf8_lossy(&qdbus_res.stdout);
            parse_gvariant_bool(&txt)
                .ok_or_else(|| BridgeError::CommandFailed(format!("unexpected isReachable output: {}", txt.trim())))
        } else {
            let err = String::from_utf8_lossy(&qdbus_res.stderr);
            if looks_unreachable_dbus_error(&err) {
                Err(BridgeError::DeviceUnreachable(err.trim().to_string()))
            } else {
                Err(BridgeError::CommandFailed(err.trim().to_string()))
            }
        }
    }

    pub fn device_name(&self, device_id: &str) -> Option<String> {
        let path = format!("/modules/kdeconnect/devices/{device_id}");
        if let Ok(out) = run_with_timeout(
            Command::new("gdbus").args([
                "call",
                "--session",
                "--dest",
                "org.kde.kdeconnect",
                "--object-path",
                &path,
                "--method",
                "org.freedesktop.DBus.Properties.Get",
                "org.kde.kdeconnect.device",
                "name",
            ]),
            BRIDGE_CMD_TIMEOUT,
        ) {
            if out.status.success() {
                if let Some(name) = parse_gvariant_string(&String::from_utf8_lossy(&out.stdout)) {
                    if !name.is_empty() {
                        return Some(name);
                    }
                }
            }
        }
        if let Ok(out) = run_with_timeout(
            Command::new("qdbus6").args([
                "org.kde.kdeconnect",
                &path,
                "org.kde.kdeconnect.device.name",
            ]),
            BRIDGE_CMD_TIMEOUT,
        ) {
            if out.status.success() {
                let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !name.is_empty() {
                    return Some(name);
                }
            }
        }
        None
    }

    pub fn list_active_notifications(&self, device_id: &str) -> Result<Vec<String>, BridgeError> {
        let path = format!("/modules/kdeconnect/devices/{device_id}/notifications");
        if let Ok(out) = run_with_timeout(
            Command::new("gdbus").args([
                "call",
                "--session",
                "--dest",
                "org.kde.kdeconnect",
                "--object-path",
                &path,
                "--method",
                "org.kde.kdeconnect.device.notifications.activeNotifications",
            ]),
            BRIDGE_CMD_TIMEOUT,
        ) {
            if out.status.success() {
                return Ok(parse_gvariant_string_list(&String::from_utf8_lossy(&out.stdout)));
            }
            let err = String::from_utf8_lossy(&out.stderr);
            if looks_unreachable_dbus_error(&err) {
                return Err(BridgeError::DeviceUnreachable(err.trim().to_string()));
            }
        }

        let q_out = run_with_timeout(
            Command::new("qdbus6").args([
                "org.kde.kdeconnect",
                &path,
                "org.kde.kdeconnect.device.notifications.activeNotifications",
            ]),
            BRIDGE_CMD_TIMEOUT,
        )?;
        if q_out.status.success() {
            Ok(parse_gvariant_string_list(&String::from_utf8_lossy(&q_out.stdout)))
        } else {
            let err = String::from_utf8_lossy(&q_out.stderr);
            if looks_unreachable_dbus_error(&err) {
                Err(BridgeError::DeviceUnreachable(err.trim().to_string()))
            } else {
                Err(BridgeError::CommandFailed(err.trim().to_string()))
            }
        }
    }

    pub fn get_notification_props(
        &self,
        device_id: &str,
        public_id: &str,
    ) -> Result<KdeNotificationProps, BridgeError> {
        let path = format!("/modules/kdeconnect/devices/{device_id}/notifications/{public_id}");
        if let Ok(out) = run_with_timeout(
            Command::new("gdbus").args([
                "call",
                "--session",
                "--dest",
                "org.kde.kdeconnect",
                "--object-path",
                &path,
                "--method",
                "org.freedesktop.DBus.Properties.GetAll",
                "org.kde.kdeconnect.device.notifications.notification",
            ]),
            BRIDGE_CMD_TIMEOUT,
        ) {
            if out.status.success() {
                if let Some(props) =
                    parse_gvariant_notification_props(&String::from_utf8_lossy(&out.stdout))
                {
                    return Ok(props);
                }
            }
        }

        let q_out = run_with_timeout(
            Command::new("qdbus6").args([
                "org.kde.kdeconnect",
                &path,
                "org.freedesktop.DBus.Properties.GetAll",
                "org.kde.kdeconnect.device.notifications.notification",
            ]),
            BRIDGE_CMD_TIMEOUT,
        )?;
        if q_out.status.success() {
            parse_gvariant_notification_props(&String::from_utf8_lossy(&q_out.stdout))
                .ok_or_else(|| BridgeError::ActionUnavailable("notification properties unavailable".into()))
        } else {
            Err(BridgeError::ActionUnavailable(
                String::from_utf8_lossy(&q_out.stderr).trim().to_string(),
            ))
        }
    }

    pub fn send_action(&self, device_id: &str, key: &str, action: &str) -> Result<(), BridgeError> {
        let path = format!("/modules/kdeconnect/devices/{device_id}/notifications");
        let gdbus_res = run_with_timeout(
            Command::new("gdbus").args([
                "call",
                "--session",
                "--dest",
                "org.kde.kdeconnect",
                "--object-path",
                &path,
                "--method",
                "org.kde.kdeconnect.device.notifications.sendAction",
                key,
                action,
            ]),
            BRIDGE_CMD_TIMEOUT,
        );
        match gdbus_res {
            Ok(out) if out.status.success() => return Ok(()),
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr);
                if looks_unreachable_dbus_error(&err) {
                    return Err(BridgeError::DeviceUnreachable(err.trim().to_string()));
                }
            }
            Err(_) => {}
        }

        let q_out = run_with_timeout(
            Command::new("qdbus6").args([
                "org.kde.kdeconnect",
                &path,
                "org.kde.kdeconnect.device.notifications.sendAction",
                key,
                action,
            ]),
            BRIDGE_CMD_TIMEOUT,
        )?;
        if q_out.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&q_out.stderr);
            if looks_unreachable_dbus_error(&err) {
                Err(BridgeError::DeviceUnreachable(err.trim().to_string()))
            } else {
                Err(BridgeError::CommandFailed(err.trim().to_string()))
            }
        }
    }

    fn resolve_notification_keys_and_actions(
        &self,
        call: &CallInfo,
        is_pickup: bool,
    ) -> Result<(Vec<String>, Vec<String>), BridgeError> {
        let mut keys = Vec::new();
        if let Some(iid) = &call.notif_internal_id {
            if !iid.is_empty() {
                keys.push(iid.clone());
            }
        }
        if let Some(pid) = &call.notif_public_id {
            if !pid.is_empty() && !keys.contains(pid) {
                keys.push(pid.clone());
            }
        }

        let mut actions = Vec::new();
        if is_pickup {
            if let Some(a) = &call.pickup_action {
                actions.push(a.clone());
            }
        } else if let Some(a) = &call.hangup_action {
            actions.push(a.clone());
        }

        // If we do not have notification keys yet (e.g. call came from TelephonySignal),
        // scan activeNotifications() to locate the matching call notification.
        if keys.is_empty() {
            let dialer_apps = self
                .cfg
                .read()
                .map(|c| c.dialer_apps.clone())
                .unwrap_or_default();
            if let Ok(active) = self.list_active_notifications(&call.device_id) {
                for pid in active {
                    if call.retired_incoming_public_id.as_deref() == Some(pid.as_str()) {
                        continue;
                    }
                    if let Ok(props) = self.get_notification_props(&call.device_id, &pid) {
                        let cached_actions = self
                            .notify_cache
                            .lock()
                            .map(|mut c| {
                                c.match_for(&props.title, &props.text, &props.ticker, Instant::now())
                            })
                            .unwrap_or_default();
                        let kind = classify_call_notification(
                            &props.app_name,
                            &props.title,
                            &props.text,
                            &cached_actions,
                            &dialer_apps,
                        );
                        if matches!(kind, Some(CallNotifKind::Incoming | CallNotifKind::Ongoing)) {
                            if let Some(iid) = props.internal_id {
                                keys.push(iid);
                            }
                            if !keys.contains(&pid) {
                                keys.push(pid);
                            }
                            if is_pickup {
                                if let Some(a) = match_pickup_action(&cached_actions) {
                                    if !actions.contains(&a) {
                                        actions.push(a);
                                    }
                                }
                            } else if let Some(a) = match_hangup_action(&cached_actions) {
                                if !actions.contains(&a) {
                                    actions.push(a);
                                }
                            }
                            break;
                        }
                    }
                }
            }
        }

        let defaults: &[&str] = if is_pickup {
            &["Answer", "Accept", "Pick up", "Pickup"]
        } else {
            &["Decline", "Reject", "Hang up", "Hangup", "End call", "Dismiss"]
        };
        for d in defaults {
            if !actions.iter().any(|x| x.eq_ignore_ascii_case(d)) {
                actions.push((*d).to_string());
            }
        }

        if keys.is_empty() {
            return Err(BridgeError::ActionUnavailable(
                "no KDE Connect call notification key found".into(),
            ));
        }

        Ok((keys, actions))
    }
}

impl PhoneBridge for KdeConnectBridge {
    fn pick_up(&self, call: &CallInfo) -> Result<(), BridgeError> {
        if call.device_id.is_empty() || call.device_id == "adb" {
            return Err(BridgeError::ActionUnavailable("no KDE Connect device id".into()));
        }
        match self.is_reachable(&call.device_id) {
            Ok(false) => return Err(BridgeError::DeviceUnreachable("phone is not reachable".into())),
            Err(e) if e.is_disconnected() => return Err(e),
            _ => {}
        }

        let (keys, actions) = self.resolve_notification_keys_and_actions(call, true)?;
        let mut last_err = None;
        for key in &keys {
            for act in &actions {
                match self.send_action(&call.device_id, key, act) {
                    Ok(()) => return Ok(()),
                    Err(e) if e.is_disconnected() => return Err(e),
                    Err(e) => last_err = Some(e),
                }
            }
        }
        Err(last_err.unwrap_or_else(|| BridgeError::ActionUnavailable("pick up action unavailable".into())))
    }

    fn hang_up(&self, call: &CallInfo) -> Result<(), BridgeError> {
        if call.device_id.is_empty() || call.device_id == "adb" {
            return Err(BridgeError::ActionUnavailable("no KDE Connect device id".into()));
        }
        match self.is_reachable(&call.device_id) {
            Ok(false) => return Err(BridgeError::DeviceUnreachable("phone is not reachable".into())),
            Err(e) if e.is_disconnected() => return Err(e),
            _ => {}
        }

        let (keys, actions) = self.resolve_notification_keys_and_actions(call, false)?;
        let mut last_err = None;
        for key in &keys {
            for act in &actions {
                match self.send_action(&call.device_id, key, act) {
                    Ok(()) => return Ok(()),
                    Err(e) if e.is_disconnected() => return Err(e),
                    Err(e) => last_err = Some(e),
                }
            }
        }
        Err(last_err.unwrap_or_else(|| BridgeError::ActionUnavailable("hang up action unavailable".into())))
    }

    fn reconcile(&self, call: &CallInfo) -> Option<CallSignal> {
        if call.device_id.is_empty() || call.device_id == "adb" {
            return None;
        }
        match self.is_reachable(&call.device_id) {
            Ok(false) => {
                return Some(CallSignal::Ended {
                    device_id: call.device_id.clone(),
                    notif_public_id: None,
                    reason: EndReason::DeviceDisconnected,
                });
            }
            Err(e) if e.is_disconnected() => {
                return Some(CallSignal::Ended {
                    device_id: call.device_id.clone(),
                    notif_public_id: None,
                    reason: EndReason::DeviceDisconnected,
                });
            }
            _ => {}
        }

        let active = self.list_active_notifications(&call.device_id).ok()?;

        if let Some(pub_id) = &call.notif_public_id {
            if active.contains(pub_id) {
                return None;
            }
            // Before ending, check if Android replaced the incoming/old notification
            // with an Ongoing call notification under a new ID.
            let dialer_apps = self
                .cfg
                .read()
                .map(|c| c.dialer_apps.clone())
                .unwrap_or_default();
            for pid in &active {
                if call.retired_incoming_public_id.as_deref() == Some(pid.as_str()) {
                    continue;
                }
                if let Ok(props) = self.get_notification_props(&call.device_id, pid) {
                    let actions = self
                        .notify_cache
                        .lock()
                        .map(|mut c| c.match_for(&props.title, &props.text, &props.ticker, Instant::now()))
                        .unwrap_or_default();
                    let kind = classify_call_notification(
                        &props.app_name,
                        &props.title,
                        &props.text,
                        &actions,
                        &dialer_apps,
                    );
                    if matches!(kind, Some(CallNotifKind::Ongoing)) {
                        return Some(CallSignal::BecameActive {
                            device_id: call.device_id.clone(),
                            device_name: call.device_name.clone(),
                            contact_name: props.title,
                            number: props.text,
                            notif_public_id: Some(pid.clone()),
                            notif_internal_id: props.internal_id,
                            actions,
                            source: CallSource::KdeNotification,
                        });
                    }
                }
            }
            return Some(CallSignal::Ended {
                device_id: call.device_id.clone(),
                notif_public_id: Some(pub_id.clone()),
                reason: EndReason::NotificationRemoved,
            });
        }

        // If Active and notif_public_id is None (e.g. post-pickup), scan for ongoing dialer notification.
        if call.connected_at.is_some() {
            let dialer_apps = self
                .cfg
                .read()
                .map(|c| c.dialer_apps.clone())
                .unwrap_or_default();
            for pid in active {
                if call.retired_incoming_public_id.as_deref() == Some(pid.as_str()) {
                    continue;
                }
                if let Ok(props) = self.get_notification_props(&call.device_id, &pid) {
                    let actions = self
                        .notify_cache
                        .lock()
                        .map(|mut c| c.match_for(&props.title, &props.text, &props.ticker, Instant::now()))
                        .unwrap_or_default();
                    let kind = classify_call_notification(
                        &props.app_name,
                        &props.title,
                        &props.text,
                        &actions,
                        &dialer_apps,
                    );
                    if matches!(kind, Some(CallNotifKind::Ongoing)) {
                        return Some(CallSignal::BecameActive {
                            device_id: call.device_id.clone(),
                            device_name: call.device_name.clone(),
                            contact_name: props.title,
                            number: props.text,
                            notif_public_id: Some(pid),
                            notif_internal_id: props.internal_id,
                            actions,
                            source: CallSource::KdeNotification,
                        });
                    }
                }
            }
        }

        None
    }
}

fn looks_unreachable_dbus_error(err: &str) -> bool {
    let low = err.to_lowercase();
    low.contains("unknownobject")
        || low.contains("unknown object")
        || low.contains("no such object")
        || low.contains("serviceunknown")
        || low.contains("not reachable")
        || low.contains("namehasnoowner")
}

// ============================================================================
// ADB Bridge
// ============================================================================

#[derive(Default)]
pub struct AdbBridge;

impl AdbBridge {
    pub fn new() -> Self {
        Self
    }

    pub fn query_state(&self) -> Option<AdbCallSnapshot> {
        let out = run_with_timeout(
            Command::new("adb").args(["shell", "dumpsys", "telephony.registry"]),
            BRIDGE_CMD_TIMEOUT,
        )
        .ok()?;
        if !out.status.success() {
            return None;
        }
        parse_adb_telephony_state(&String::from_utf8_lossy(&out.stdout))
    }

    fn run_adb_shell(&self, args: &[&str]) -> Result<(), BridgeError> {
        let out = run_with_timeout(
            Command::new("adb").arg("shell").args(args),
            BRIDGE_CMD_TIMEOUT,
        )?;
        if out.status.success() {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let stdout = String::from_utf8_lossy(&out.stdout);
            let combined = format!("{stderr} {stdout}").trim().to_string();
            let low = combined.to_lowercase();
            if low.contains("no devices") || low.contains("device offline") || low.contains("not found") {
                Err(BridgeError::DeviceUnreachable(combined))
            } else {
                Err(BridgeError::CommandFailed(if combined.is_empty() {
                    "adb command failed".into()
                } else {
                    combined
                }))
            }
        }
    }
}

impl PhoneBridge for AdbBridge {
    fn pick_up(&self, _call: &CallInfo) -> Result<(), BridgeError> {
        match self.run_adb_shell(&["cmd", "telecom", "accept-ringing-call"]) {
            Ok(()) => Ok(()),
            Err(e) if e.is_disconnected() => Err(e),
            Err(_) => self.run_adb_shell(&["input", "keyevent", "5"]),
        }
    }

    fn hang_up(&self, _call: &CallInfo) -> Result<(), BridgeError> {
        match self.run_adb_shell(&["cmd", "telecom", "end-call"]) {
            Ok(()) => Ok(()),
            Err(e) if e.is_disconnected() => Err(e),
            Err(_) => self.run_adb_shell(&["input", "keyevent", "6"]),
        }
    }

    fn reconcile(&self, call: &CallInfo) -> Option<CallSignal> {
        // Strictly scoped: never let an unrelated idle ADB device terminate a KDE Connect call.
        if call.source != CallSource::Adb && !call.adb_tracked {
            return None;
        }
        let snap = self.query_state()?;
        match snap.state {
            AdbCallState::Idle => Some(CallSignal::Ended {
                device_id: call.device_id.clone(),
                notif_public_id: None,
                reason: EndReason::RemoteHangup,
            }),
            AdbCallState::Offhook if call.connected_at.is_none() => Some(CallSignal::BecameActive {
                device_id: call.device_id.clone(),
                device_name: call.device_name.clone(),
                contact_name: String::new(),
                number: snap.number,
                notif_public_id: None,
                notif_internal_id: None,
                actions: Vec::new(),
                source: CallSource::Adb,
            }),
            _ => None,
        }
    }
}

// ============================================================================
// Command Bridge
// ============================================================================

pub struct CommandBridge {
    cfg: Arc<RwLock<PhoneBridgeCfg>>,
}

impl CommandBridge {
    pub fn new(cfg: Arc<RwLock<PhoneBridgeCfg>>) -> Self {
        Self { cfg }
    }

    fn run_custom(&self, cmd_str: &str, call: &CallInfo) -> Result<(), BridgeError> {
        use dynamic_perch_core::config::sanitize_env_value;
        let state_str = if call.connected_at.is_some() { "active" } else { "incoming" };
        let out = run_with_timeout(
            Command::new("sh")
                .args(["-c", cmd_str])
                .env("DP_CALL_DEVICE_ID", sanitize_env_value(&call.device_id))
                .env("DP_CALL_DEVICE_NAME", sanitize_env_value(&call.device_name))
                .env("DP_CALL_CALLER", sanitize_env_value(&call.caller_name))
                .env("DP_CALL_NUMBER", sanitize_env_value(&call.number))
                .env("DP_CALL_STATE", state_str),
            BRIDGE_CMD_TIMEOUT,
        )?;
        if out.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(BridgeError::CommandFailed(if err.is_empty() {
                format!("custom command exited with {}", out.status)
            } else {
                err
            }))
        }
    }
}

impl PhoneBridge for CommandBridge {
    fn pick_up(&self, call: &CallInfo) -> Result<(), BridgeError> {
        let cmd_opt = self
            .cfg
            .read()
            .ok()
            .and_then(|c| c.pickup_cmd.clone())
            .filter(|s| !s.trim().is_empty());
        let Some(cmd) = cmd_opt else {
            return Err(BridgeError::ActionUnavailable("no pickup_cmd configured".into()));
        };
        self.run_custom(&cmd, call)
    }

    fn hang_up(&self, call: &CallInfo) -> Result<(), BridgeError> {
        let cmd_opt = self
            .cfg
            .read()
            .ok()
            .and_then(|c| c.hangup_cmd.clone())
            .filter(|s| !s.trim().is_empty());
        let Some(cmd) = cmd_opt else {
            return Err(BridgeError::ActionUnavailable("no hangup_cmd configured".into()));
        };
        self.run_custom(&cmd, call)
    }

    fn reconcile(&self, _call: &CallInfo) -> Option<CallSignal> {
        None
    }
}

// ============================================================================
// Bluetooth HFP Bridge (org.pipewire.Telephony + org.ofono)
// ============================================================================

pub fn select_hfp_target_call(
    calls: &[HfpCallInfo],
    modem_addresses: &HashMap<String, String>,
    device_id: &str,
    number: &str,
    incoming_only: bool,
) -> Option<HfpCallInfo> {
    let candidates: Vec<&HfpCallInfo> = calls
        .iter()
        .filter(|c| c.state != HfpCallState::Disconnected)
        .filter(|c| {
            if incoming_only {
                matches!(c.state, HfpCallState::Incoming | HfpCallState::Waiting)
            } else {
                true
            }
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }

    let clean_num = number.trim();
    if !clean_num.is_empty() {
        if let Some(hit) = candidates.iter().find(|c| c.line_id.trim() == clean_num) {
            return Some((*hit).clone());
        }
    }
    if !device_id.is_empty() {
        if let Some(hit) = candidates.iter().find(|c| {
            modem_addresses
                .get(&c.modem_path)
                .is_some_and(|addr| addr.eq_ignore_ascii_case(device_id))
        }) {
            return Some((*hit).clone());
        }
    }
    if candidates.len() == 1 {
        return Some(candidates[0].clone());
    }
    candidates.first().map(|c| (*c).clone())
}

pub fn map_hfp_dbus_error(err: &str) -> BridgeError {
    let trimmed = err.trim();
    let low = trimmed.to_lowercase();
    if low.contains("unknownobject")
        || low.contains("unknown object")
        || low.contains("no such object")
        || low.contains("invalidstate")
    {
        BridgeError::ActionUnavailable(trimmed.to_string())
    } else if low.contains("serviceunknown")
        || low.contains("namehasnoowner")
        || low.contains("not connected")
        || low.contains("not reachable")
    {
        BridgeError::DeviceUnreachable(trimmed.to_string())
    } else {
        BridgeError::CommandFailed(if trimmed.is_empty() {
            "bluetooth HFP command failed".into()
        } else {
            trimmed.to_string()
        })
    }
}

#[derive(Default)]
pub struct BluetoothHfpBridge {
    modem_addresses: Mutex<HashMap<String, String>>,
    device_names: Mutex<HashMap<String, String>>,
    call_states: Mutex<HashMap<String, HfpCallState>>,
}

impl BluetoothHfpBridge {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_call_state(&self, call_path: &str, state: HfpCallState) {
        if let Ok(mut guard) = self.call_states.lock() {
            if state == HfpCallState::Disconnected {
                guard.remove(call_path);
            } else {
                guard.insert(call_path.to_string(), state);
            }
        }
    }

    pub fn cached_call_state(&self, call_path: &str) -> Option<HfpCallState> {
        self.call_states
            .lock()
            .ok()
            .and_then(|g| g.get(call_path).copied())
    }

    pub fn clear_call_state(&self, call_path: &str) {
        if let Ok(mut guard) = self.call_states.lock() {
            guard.remove(call_path);
        }
    }

    fn bus_flag(bus: HfpBusKind) -> &'static str {
        match bus {
            HfpBusKind::PipeWireSession => "--session",
            HfpBusKind::OfonoSystem => "--system",
        }
    }

    fn bus_dest(bus: HfpBusKind) -> &'static str {
        match bus {
            HfpBusKind::PipeWireSession => "org.pipewire.Telephony",
            HfpBusKind::OfonoSystem => "org.ofono",
        }
    }

    fn call_ifaces(bus: HfpBusKind) -> &'static [&'static str] {
        match bus {
            HfpBusKind::PipeWireSession => &[
                "org.pipewire.Telephony.Call1",
                "org.ofono.VoiceCall",
            ],
            HfpBusKind::OfonoSystem => &["org.ofono.VoiceCall"],
        }
    }

    pub fn record_modem_address(&self, modem_path: &str, address: &str) {
        if modem_path.is_empty() || address.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.modem_addresses.lock() {
            guard.insert(modem_path.to_string(), address.to_string());
        }
    }

    pub fn modem_address(&self, modem_path: &str) -> String {
        self.modem_addresses
            .lock()
            .ok()
            .and_then(|g| g.get(modem_path).cloned())
            .unwrap_or_default()
    }

    pub fn resolve_device_identity(&self, modem_path: &str) -> (String, String) {
        let mut mac = self.modem_address(modem_path);
        if mac.is_empty() && modem_path.starts_with("/org/pipewire/Telephony/") {
            if let Ok(out) = run_with_timeout(
                Command::new("gdbus").args([
                    "call",
                    "--session",
                    "--dest",
                    "org.pipewire.Telephony",
                    "--object-path",
                    modem_path,
                    "--method",
                    "org.freedesktop.DBus.Properties.Get",
                    "org.pipewire.Telephony.AudioGateway1",
                    "Address",
                ]),
                BRIDGE_CMD_TIMEOUT,
            ) {
                if out.status.success() {
                    if let Some(addr) = parse_gvariant_string(&String::from_utf8_lossy(&out.stdout)) {
                        if !addr.is_empty() {
                            self.record_modem_address(modem_path, &addr);
                            mac = addr;
                        }
                    }
                }
            }
        }
        if mac.is_empty() {
            return (modem_path.to_string(), "Bluetooth Phone".to_string());
        }
        if let Ok(guard) = self.device_names.lock() {
            if let Some(name) = guard.get(&mac) {
                return (mac, name.clone());
            }
        }
        let dev_path = format!("/org/bluez/hci0/dev_{}", mac.replace(':', "_"));
        let name = run_with_timeout(
            Command::new("gdbus").args([
                "call",
                "--system",
                "--dest",
                "org.bluez",
                "--object-path",
                &dev_path,
                "--method",
                "org.freedesktop.DBus.Properties.Get",
                "org.bluez.Device1",
                "Alias",
            ]),
            BRIDGE_CMD_TIMEOUT,
        )
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| parse_gvariant_string(&String::from_utf8_lossy(&o.stdout)))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| mac.clone());

        if let Ok(mut guard) = self.device_names.lock() {
            guard.insert(mac.clone(), name.clone());
        }
        (mac, name)
    }

    pub fn query_snapshot(
        &self,
        bus: HfpBusKind,
    ) -> Result<(HashMap<String, String>, Vec<HfpCallInfo>), BridgeError> {
        match bus {
            HfpBusKind::PipeWireSession => {
                let out = run_with_timeout(
                    Command::new("gdbus").args([
                        "call",
                        "--session",
                        "--dest",
                        "org.pipewire.Telephony",
                        "--object-path",
                        "/org/pipewire/Telephony",
                        "--method",
                        "org.freedesktop.DBus.ObjectManager.GetManagedObjects",
                    ]),
                    BRIDGE_CMD_TIMEOUT,
                )?;
                if !out.status.success() {
                    return Err(map_hfp_dbus_error(&String::from_utf8_lossy(&out.stderr)));
                }
                let (addrs, calls) = parse_hfp_managed_objects(&String::from_utf8_lossy(&out.stdout));
                for (m, a) in &addrs {
                    self.record_modem_address(m, a);
                }
                Ok((addrs, calls))
            }
            HfpBusKind::OfonoSystem => {
                let out = run_with_timeout(
                    Command::new("gdbus").args([
                        "call",
                        "--system",
                        "--dest",
                        "org.ofono",
                        "--object-path",
                        "/",
                        "--method",
                        "org.ofono.Manager.GetModems",
                    ]),
                    BRIDGE_CMD_TIMEOUT,
                )?;
                if !out.status.success() {
                    return Err(map_hfp_dbus_error(&String::from_utf8_lossy(&out.stderr)));
                }
                let modems = parse_hfp_get_modems(&String::from_utf8_lossy(&out.stdout));
                let mut calls = Vec::new();
                for modem in modems {
                    if let Ok(c_out) = run_with_timeout(
                        Command::new("gdbus").args([
                            "call",
                            "--system",
                            "--dest",
                            "org.ofono",
                            "--object-path",
                            &modem,
                            "--method",
                            "org.ofono.VoiceCallManager.GetCalls",
                        ]),
                        BRIDGE_CMD_TIMEOUT,
                    ) {
                        if c_out.status.success() {
                            calls.extend(parse_hfp_get_calls(
                                &modem,
                                &String::from_utf8_lossy(&c_out.stdout),
                            ));
                        }
                    }
                }
                Ok((HashMap::new(), calls))
            }
        }
    }

    fn resolve_target(
        &self,
        call: &CallInfo,
        incoming_only: bool,
    ) -> Result<(HfpBusKind, HfpCallInfo), BridgeError> {
        if let (Some(bus), Some(path)) = (call.hfp_bus, call.hfp_call_path.as_ref()) {
            let modem_path = path.rsplit_once('/').map(|(p, _)| p).unwrap_or("").to_string();
            return Ok((
                bus,
                HfpCallInfo {
                    call_path: path.clone(),
                    modem_path,
                    state: if call.connected_at.is_some() {
                        HfpCallState::Active
                    } else {
                        HfpCallState::Incoming
                    },
                    line_id: call.number.clone(),
                    name: call.caller_name.clone(),
                },
            ));
        }

        let mut last_err = None;
        for bus in [HfpBusKind::PipeWireSession, HfpBusKind::OfonoSystem] {
            match self.query_snapshot(bus) {
                Ok((addrs, calls)) => {
                    if let Some(found) = select_hfp_target_call(
                        &calls,
                        &addrs,
                        &call.device_id,
                        &call.number,
                        incoming_only,
                    ) {
                        return Ok((bus, found));
                    }
                }
                Err(e) => last_err = Some(e),
            }
        }

        Err(last_err.unwrap_or_else(|| {
            BridgeError::ActionUnavailable("no active Bluetooth HFP call".into())
        }))
    }

    fn invoke_call_method(
        &self,
        bus: HfpBusKind,
        call_path: &str,
        method: &str,
    ) -> Result<(), BridgeError> {
        let mut last_err = None;
        for iface in Self::call_ifaces(bus) {
            let full_method = format!("{iface}.{method}");
            let out = run_with_timeout(
                Command::new("gdbus").args([
                    "call",
                    Self::bus_flag(bus),
                    "--dest",
                    Self::bus_dest(bus),
                    "--object-path",
                    call_path,
                    "--method",
                    &full_method,
                ]),
                BRIDGE_CMD_TIMEOUT,
            )?;
            if out.status.success() {
                return Ok(());
            }
            let err_str = String::from_utf8_lossy(&out.stderr);
            let mapped = map_hfp_dbus_error(&err_str);
            let low = err_str.to_lowercase();
            // Try fallback interface only if this interface/method wasn't recognized.
            if low.contains("unknowninterface") || low.contains("unknownmethod") {
                last_err = Some(mapped);
                continue;
            }
            return Err(mapped);
        }
        Err(last_err.unwrap_or_else(|| {
            BridgeError::ActionUnavailable(format!("HFP {method} unavailable"))
        }))
    }

    fn invoke_hangup_all(&self, bus: HfpBusKind, modem_path: &str) -> Result<(), BridgeError> {
        if modem_path.is_empty() {
            return Err(BridgeError::ActionUnavailable("no HFP modem path".into()));
        }
        let ifaces: &[&str] = match bus {
            HfpBusKind::PipeWireSession => &[
                "org.pipewire.Telephony.AudioGateway1",
                "org.ofono.VoiceCallManager",
            ],
            HfpBusKind::OfonoSystem => &["org.ofono.VoiceCallManager"],
        };
        let mut last_err = None;
        for iface in ifaces {
            let full_method = format!("{iface}.HangupAll");
            let out = run_with_timeout(
                Command::new("gdbus").args([
                    "call",
                    Self::bus_flag(bus),
                    "--dest",
                    Self::bus_dest(bus),
                    "--object-path",
                    modem_path,
                    "--method",
                    &full_method,
                ]),
                BRIDGE_CMD_TIMEOUT,
            )?;
            if out.status.success() {
                return Ok(());
            }
            last_err = Some(map_hfp_dbus_error(&String::from_utf8_lossy(&out.stderr)));
        }
        Err(last_err.unwrap_or_else(|| BridgeError::ActionUnavailable("HangupAll unavailable".into())))
    }
}

impl PhoneBridge for BluetoothHfpBridge {
    fn pick_up(&self, call: &CallInfo) -> Result<(), BridgeError> {
        let (bus, target) = self.resolve_target(call, true)?;
        self.invoke_call_method(bus, &target.call_path, "Answer")
    }

    fn hang_up(&self, call: &CallInfo) -> Result<(), BridgeError> {
        let (bus, target) = self.resolve_target(call, false)?;
        match self.invoke_call_method(bus, &target.call_path, "Hangup") {
            Ok(()) => Ok(()),
            Err(e) if e.is_not_found() => self.invoke_hangup_all(bus, &target.modem_path).or(Err(e)),
            Err(e) => Err(e),
        }
    }

    fn reconcile(&self, call: &CallInfo) -> Option<CallSignal> {
        if call.source != CallSource::BluetoothHfp && call.hfp_call_path.is_none() {
            return None;
        }
        let bus = call.hfp_bus.unwrap_or(HfpBusKind::PipeWireSession);
        let call_path = call.hfp_call_path.as_ref()?;
        let (_, calls) = self.query_snapshot(bus).ok()?;
        let Some(found) = calls.into_iter().find(|c| &c.call_path == call_path) else {
            return Some(CallSignal::HfpCallRemoved {
                call_path: call_path.clone(),
            });
        };
        if found.state == HfpCallState::Disconnected {
            return Some(CallSignal::HfpCallRemoved {
                call_path: call_path.clone(),
            });
        }
        if call.connected_at.is_none()
            && matches!(
                found.state,
                HfpCallState::Active | HfpCallState::Dialing | HfpCallState::Alerting | HfpCallState::Held
            )
        {
            let (dev_id, dev_name) = self.resolve_device_identity(&found.modem_path);
            return Some(CallSignal::HfpCallState {
                bus,
                call_path: found.call_path,
                device_id: dev_id,
                device_name: dev_name,
                state: found.state,
                caller_name: found.name,
                number: found.line_id,
            });
        }
        None
    }
}

// ============================================================================
// Composite Phone Bridge
// ============================================================================

pub struct CompositePhoneBridge {
    cfg: Arc<RwLock<PhoneBridgeCfg>>,
    notify_cache: Arc<Mutex<NotifyCorrelationCache>>,
    hfp: BluetoothHfpBridge,
    kde: KdeConnectBridge,
    adb: AdbBridge,
    cmd: CommandBridge,
}

impl CompositePhoneBridge {
    pub fn new(initial_cfg: PhoneBridgeCfg) -> Self {
        let cfg = Arc::new(RwLock::new(initial_cfg));
        let notify_cache = Arc::new(Mutex::new(NotifyCorrelationCache::new()));
        let hfp = BluetoothHfpBridge::new();
        let kde = KdeConnectBridge::new(cfg.clone(), notify_cache.clone());
        let adb = AdbBridge::new();
        let cmd = CommandBridge::new(cfg.clone());
        Self {
            cfg,
            notify_cache,
            hfp,
            kde,
            adb,
            cmd,
        }
    }

    pub fn update_config(&self, new_cfg: PhoneBridgeCfg) {
        if let Ok(mut guard) = self.cfg.write() {
            *guard = new_cfg;
        }
    }

    pub fn config_snapshot(&self) -> PhoneBridgeCfg {
        self.cfg.read().map(|c| c.clone()).unwrap_or_default()
    }

    pub fn notify_cache(&self) -> Arc<Mutex<NotifyCorrelationCache>> {
        self.notify_cache.clone()
    }
}

impl PhoneBridge for CompositePhoneBridge {
    fn pick_up(&self, call: &CallInfo) -> Result<(), BridgeError> {
        let cfg = self.config_snapshot();
        if !cfg.enabled {
            return Err(BridgeError::ActionUnavailable("phone bridge disabled".into()));
        }

        if cfg.pickup_cmd.as_ref().is_some_and(|s| !s.trim().is_empty()) {
            match self.cmd.pick_up(call) {
                Ok(()) => return Ok(()),
                Err(e) => return Err(e),
            }
        }

        if call.source == CallSource::BluetoothHfp || call.hfp_call_path.is_some() {
            match self.hfp.pick_up(call) {
                Ok(()) => return Ok(()),
                Err(hfp_err) => {
                    if call.notif_public_id.is_some() && self.kde.pick_up(call).is_ok() {
                        return Ok(());
                    }
                    return Err(hfp_err);
                }
            }
        }

        let hub = global_companion_hub();
        if hub.has_device(&call.device_id) {
            let cmd_id = format!("cmd-{}", NEXT_CMD_SEQ.fetch_add(1, Ordering::Relaxed));
            if hub
                .send_to(
                    &call.device_id,
                    &BridgeEnvelope::CallCommand {
                        command_id: cmd_id,
                        action: "pick_up".into(),
                        number: String::new(),
                    },
                )
                .is_ok()
            {
                return Ok(());
            }
        }

        if cfg.prefer_adb || call.source == CallSource::Adb {
            match self.adb.pick_up(call) {
                Ok(()) => return Ok(()),
                Err(adb_err) => {
                    if call.device_id != "adb" && !call.device_id.is_empty() {
                        if self.kde.pick_up(call).is_ok() {
                            return Ok(());
                        }
                    }
                    return Err(adb_err);
                }
            }
        }

        match self.kde.pick_up(call) {
            Ok(()) => Ok(()),
            Err(kde_err) => {
                if self.hfp.pick_up(call).is_ok() {
                    return Ok(());
                }
                if call.adb_tracked || !kde_err.is_disconnected() {
                    if let Some(snap) = self.adb.query_state() {
                        if snap.state == AdbCallState::Ringing && self.adb.pick_up(call).is_ok() {
                            return Ok(());
                        }
                    }
                }
                Err(kde_err)
            }
        }
    }

    fn hang_up(&self, call: &CallInfo) -> Result<(), BridgeError> {
        let cfg = self.config_snapshot();
        if !cfg.enabled {
            return Err(BridgeError::ActionUnavailable("phone bridge disabled".into()));
        }

        if cfg.hangup_cmd.as_ref().is_some_and(|s| !s.trim().is_empty()) {
            match self.cmd.hang_up(call) {
                Ok(()) => return Ok(()),
                Err(e) => return Err(e),
            }
        }

        if call.source == CallSource::BluetoothHfp || call.hfp_call_path.is_some() {
            match self.hfp.hang_up(call) {
                Ok(()) => return Ok(()),
                Err(hfp_err) => {
                    if call.notif_public_id.is_some() && self.kde.hang_up(call).is_ok() {
                        return Ok(());
                    }
                    return Err(hfp_err);
                }
            }
        }

        let hub = global_companion_hub();
        if hub.has_device(&call.device_id) {
            let cmd_id = format!("cmd-{}", NEXT_CMD_SEQ.fetch_add(1, Ordering::Relaxed));
            if hub
                .send_to(
                    &call.device_id,
                    &BridgeEnvelope::CallCommand {
                        command_id: cmd_id,
                        action: "hang_up".into(),
                        number: String::new(),
                    },
                )
                .is_ok()
            {
                return Ok(());
            }
        }

        if cfg.prefer_adb || call.source == CallSource::Adb {
            match self.adb.hang_up(call) {
                Ok(()) => return Ok(()),
                Err(adb_err) => {
                    if call.device_id != "adb" && !call.device_id.is_empty() {
                        if self.kde.hang_up(call).is_ok() {
                            return Ok(());
                        }
                    }
                    return Err(adb_err);
                }
            }
        }

        match self.kde.hang_up(call) {
            Ok(()) => Ok(()),
            Err(kde_err) => {
                if self.hfp.hang_up(call).is_ok() {
                    return Ok(());
                }
                if call.adb_tracked || !kde_err.is_disconnected() {
                    if let Some(snap) = self.adb.query_state() {
                        if snap.state != AdbCallState::Idle && self.adb.hang_up(call).is_ok() {
                            return Ok(());
                        }
                    }
                }
                Err(kde_err)
            }
        }
    }

    fn reconcile(&self, call: &CallInfo) -> Option<CallSignal> {
        let cfg = self.config_snapshot();
        if !cfg.enabled {
            return None;
        }
        if let Some(sig) = self.hfp.reconcile(call) {
            return Some(sig);
        }
        if let Some(sig) = self.kde.reconcile(call) {
            return Some(sig);
        }
        self.adb.reconcile(call)
    }
}

// ============================================================================
// Call Monitor (dbus-monitor + optional ADB polling)
// ============================================================================

pub fn start_call_monitor(tx: EventSender, bridge: Arc<CompositePhoneBridge>) {
    if MONITOR_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }

    // 0. Dynamic Perch Android Companion Bridge TCP listener
    {
        let snap = bridge.config_snapshot();
        let port = snap.companion_port;
        let hub = global_companion_hub().clone();
        hub.set_auth_token(snap.companion_token);
        let hub_for_cb = hub.clone();
        let bridge_for_cb = bridge.clone();
        let tx_c = tx.clone();
        hub.start_listener(port, move |peer_id, env| match env {
            BridgeEnvelope::Hello { device_name, .. } => {
                let list = hub_for_cb
                    .connected_devices()
                    .into_iter()
                    .map(|d| crate::events::KdeDevice {
                        id: d.device_id,
                        name: d.device_name,
                        battery: d.battery,
                        charging: d.charging,
                        notifications: Vec::new(),
                    })
                    .collect();
                tx_c.send(AppEvent::KdeConnect(list));
                tx_c.send(AppEvent::StatusToast(format!("{device_name} connected")));
            }
            BridgeEnvelope::CallState {
                device_id,
                device_name,
                state,
                caller_name,
                number,
                notif_id,
            } => {
                let dev = if device_id.is_empty() {
                    peer_id.to_string()
                } else {
                    device_id
                };
                match state.as_str() {
                    "ringing" => tx_c.send(AppEvent::CallSignal(CallSignal::Incoming {
                        device_id: dev,
                        device_name,
                        contact_name: caller_name,
                        number,
                        notif_public_id: notif_id,
                        notif_internal_id: None,
                        actions: vec!["Answer".into(), "Decline".into()],
                        source: CallSource::TelephonySignal,
                    })),
                    "offhook" => tx_c.send(AppEvent::CallSignal(CallSignal::BecameActive {
                        device_id: dev,
                        device_name,
                        contact_name: caller_name,
                        number,
                        notif_public_id: notif_id,
                        notif_internal_id: None,
                        actions: vec!["Hang Up".into()],
                        source: CallSource::TelephonySignal,
                    })),
                    "missed" => tx_c.send(AppEvent::CallSignal(CallSignal::Ended {
                        device_id: dev,
                        notif_public_id: notif_id,
                        reason: EndReason::Missed,
                    })),
                    _ => tx_c.send(AppEvent::CallSignal(CallSignal::Ended {
                        device_id: dev,
                        notif_public_id: notif_id,
                        reason: EndReason::RemoteHangup,
                    })),
                }
            }
            BridgeEnvelope::RecentCallsSync { calls, .. } => {
                let mapped = calls
                    .into_iter()
                    .map(|c| crate::panels::calls::RecentCall {
                        name: c.name,
                        number: c.number,
                        direction: match c.direction {
                            BridgeCallDirection::Incoming => crate::panels::calls::CallDirection::Incoming,
                            BridgeCallDirection::Outgoing => crate::panels::calls::CallDirection::Outgoing,
                            BridgeCallDirection::Missed => crate::panels::calls::CallDirection::Missed,
                        },
                        timestamp: c.timestamp,
                        device_id: if c.device_id.is_empty() {
                            peer_id.to_string()
                        } else {
                            c.device_id
                        },
                    })
                    .collect();
                tx_c.send(AppEvent::RecentCallsSynced(mapped));
            }
            BridgeEnvelope::NotificationPosted {
                app,
                title,
                body,
                ..
            } => {
                let now_hm = chrono::Local::now().format("%I:%M %p").to_string();
                let summary = if title.is_empty() { app.clone() } else { title.clone() };
                tx_c.send(AppEvent::NotificationNew(crate::events::NotifEntry {
                    id: NEXT_CMD_SEQ.fetch_add(1, Ordering::Relaxed),
                    app: app.clone(),
                    summary: summary.clone(),
                    body: body.clone(),
                    time: now_hm,
                }));
                tx_c.send(AppEvent::Popup(crate::events::PopupKind::Notice {
                    icon: "📱".into(),
                    title: if app.is_empty() { summary } else { format!("{app}: {summary}") },
                    body,
                }));
            }
            BridgeEnvelope::ClipboardSync { text, .. } => {
                if bridge_for_cb.config_snapshot().allow_remote_clipboard
                    && !text.is_empty()
                    && text.len() <= 64 * 1024
                {
                    tx_c.send(AppEvent::ClipboardText(text));
                }
            }
            _ => {}
        });
    }

    // 1. Resilient D-Bus monitor thread (auto-restarts on exit with 2s backoff)
    {
        let tx = tx.clone();
        let bridge = bridge.clone();
        std::thread::spawn(move || {
            loop {
                let spawn_res = Command::new("dbus-monitor")
                    .args([
                        "--session",
                        "type='signal',interface='org.kde.kdeconnect.device.telephony'",
                        "type='signal',interface='org.kde.kdeconnect.device.notifications'",
                        "type='signal',interface='org.kde.kdeconnect.device',member='reachableChanged'",
                        "type='method_call',interface='org.freedesktop.Notifications',member='Notify'",
                    ])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn();

                let Ok(mut child) = spawn_res else {
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                };

                if let Some(stdout) = child.stdout.take() {
                    let reader = BufReader::new(stdout);
                    let mut parser = DbusMonitorParser::new();
                    for line in reader.lines().map_while(Result::ok) {
                        if let Some(ev) = parser.feed_line(&line) {
                            handle_dbus_monitor_event(ev, &tx, &bridge);
                        }
                    }
                }

                let _ = child.kill();
                let _ = child.wait();
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    }

    // 2. Bluetooth HFP Telephony monitor threads (PipeWire session + oFono system)
    spawn_hfp_monitor_loop(HfpBusKind::PipeWireSession, tx.clone(), bridge.clone());
    spawn_hfp_monitor_loop(HfpBusKind::OfonoSystem, tx.clone(), bridge.clone());

    // 3. Optional ADB polling thread when `prefer_adb` is enabled
    {
        let tx = tx;
        let bridge = bridge;
        std::thread::spawn(move || {
            let mut prev_state = AdbCallState::Idle;
            let mut prev_number = String::new();
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let cfg = bridge.config_snapshot();
                if !cfg.enabled || !cfg.prefer_adb {
                    prev_state = AdbCallState::Idle;
                    prev_number.clear();
                    continue;
                }
                let Some(snap) = bridge.adb.query_state() else {
                    continue;
                };
                if snap.state != prev_state || (!snap.number.is_empty() && snap.number != prev_number) {
                    match snap.state {
                        AdbCallState::Ringing => {
                            tx.send(AppEvent::CallSignal(CallSignal::Incoming {
                                device_id: "adb".into(),
                                device_name: "Android (ADB)".into(),
                                contact_name: String::new(),
                                number: snap.number.clone(),
                                notif_public_id: None,
                                notif_internal_id: None,
                                actions: Vec::new(),
                                source: CallSource::Adb,
                            }));
                        }
                        AdbCallState::Offhook => {
                            tx.send(AppEvent::CallSignal(CallSignal::BecameActive {
                                device_id: "adb".into(),
                                device_name: "Android (ADB)".into(),
                                contact_name: String::new(),
                                number: snap.number.clone(),
                                notif_public_id: None,
                                notif_internal_id: None,
                                actions: Vec::new(),
                                source: CallSource::Adb,
                            }));
                        }
                        AdbCallState::Idle if prev_state != AdbCallState::Idle => {
                            tx.send(AppEvent::CallSignal(CallSignal::Ended {
                                device_id: "adb".into(),
                                notif_public_id: None,
                                reason: EndReason::RemoteHangup,
                            }));
                        }
                        AdbCallState::Idle => {}
                    }
                    prev_state = snap.state;
                    prev_number = snap.number;
                }
            }
        });
    }
}

fn spawn_hfp_monitor_loop(
    bus: HfpBusKind,
    tx: EventSender,
    bridge: Arc<CompositePhoneBridge>,
) {
    let (bus_flag, sender_name) = match bus {
        HfpBusKind::PipeWireSession => ("--session", "org.pipewire.Telephony"),
        HfpBusKind::OfonoSystem => ("--system", "org.ofono"),
    };
    let sender_rule = format!("type='signal',sender='{sender_name}'");
    let owner_rule = format!(
        "type='signal',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{sender_name}'"
    );

    std::thread::spawn(move || {
        loop {
            if bridge.config_snapshot().enabled {
                sync_hfp_snapshot(bus, &tx, &bridge);
            }

            let spawn_res = Command::new("dbus-monitor")
                .args([bus_flag, &sender_rule, &owner_rule])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();

            let Ok(mut child) = spawn_res else {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            };

            if let Some(stdout) = child.stdout.take() {
                let reader = BufReader::new(stdout);
                let mut parser = HfpDbusParser::new();
                for line in reader.lines().map_while(Result::ok) {
                    if let Some(ev) = parser.feed_line(&line) {
                        handle_hfp_monitor_event(bus, ev, &tx, &bridge);
                    }
                }
            }

            let _ = child.kill();
            let _ = child.wait();
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

fn sync_hfp_snapshot(
    bus: HfpBusKind,
    tx: &EventSender,
    bridge: &CompositePhoneBridge,
) {
    if !bridge.config_snapshot().enabled {
        return;
    }
    let Ok((_, calls)) = bridge.hfp.query_snapshot(bus) else {
        return;
    };
    for call in calls {
        if call.state == HfpCallState::Disconnected {
            continue;
        }
        bridge.hfp.record_call_state(&call.call_path, call.state);
        let (device_id, device_name) = bridge.hfp.resolve_device_identity(&call.modem_path);
        tx.send(AppEvent::CallSignal(CallSignal::HfpCallState {
            bus,
            call_path: call.call_path,
            device_id,
            device_name,
            state: call.state,
            caller_name: call.name,
            number: call.line_id,
        }));
    }
}

pub fn handle_hfp_monitor_event(
    bus: HfpBusKind,
    ev: HfpMonitorEvent,
    tx: &EventSender,
    bridge: &CompositePhoneBridge,
) {
    if !bridge.config_snapshot().enabled {
        return;
    }
    match ev {
        HfpMonitorEvent::ModemAddress { modem_path, address } => {
            bridge.hfp.record_modem_address(&modem_path, &address);
        }
        HfpMonitorEvent::CallUpdated {
            call_path,
            modem_path,
            state,
            line_id,
            name,
        } => {
            let effective_state = match state {
                Some(st) => {
                    bridge.hfp.record_call_state(&call_path, st);
                    st
                }
                None => match bridge.hfp.cached_call_state(&call_path) {
                    Some(st) => st,
                    None => return,
                },
            };
            let (device_id, device_name) = bridge.hfp.resolve_device_identity(&modem_path);
            tx.send(AppEvent::CallSignal(CallSignal::HfpCallState {
                bus,
                call_path,
                device_id,
                device_name,
                state: effective_state,
                caller_name: name,
                number: line_id,
            }));
        }
        HfpMonitorEvent::CallRemoved { call_path } => {
            bridge.hfp.clear_call_state(&call_path);
            tx.send(AppEvent::CallSignal(CallSignal::HfpCallRemoved {
                call_path,
            }));
        }
        HfpMonitorEvent::ServiceOwnerAppeared => {
            sync_hfp_snapshot(bus, tx, bridge);
        }
    }
}

fn handle_dbus_monitor_event(
    ev: DbusMonitorEvent,
    tx: &EventSender,
    bridge: &CompositePhoneBridge,
) {
    let cfg = bridge.config_snapshot();
    if !cfg.enabled {
        return;
    }

    match ev {
        DbusMonitorEvent::CallReceived {
            device_id,
            event,
            number,
            contact_name,
        } => {
            let dev_name = bridge
                .kde
                .device_name(&device_id)
                .unwrap_or_else(|| device_id.clone());
            match event.as_str() {
                "ringing" => {
                    tx.send(AppEvent::CallSignal(CallSignal::Incoming {
                        device_id,
                        device_name: dev_name,
                        contact_name,
                        number,
                        notif_public_id: None,
                        notif_internal_id: None,
                        actions: Vec::new(),
                        source: CallSource::TelephonySignal,
                    }));
                }
                "talking" => {
                    tx.send(AppEvent::CallSignal(CallSignal::BecameActive {
                        device_id,
                        device_name: dev_name,
                        contact_name,
                        number,
                        notif_public_id: None,
                        notif_internal_id: None,
                        actions: Vec::new(),
                        source: CallSource::TelephonySignal,
                    }));
                }
                "missedCall" | "missed" => {
                    tx.send(AppEvent::CallSignal(CallSignal::Ended {
                        device_id,
                        notif_public_id: None,
                        reason: EndReason::Missed,
                    }));
                }
                _ => {}
            }
        }
        DbusMonitorEvent::FreedesktopNotify {
            app_name,
            app_icon: _,
            summary,
            body,
            actions,
        } => {
            if app_name.eq_ignore_ascii_case("KDE Connect") {
                let has_explicit_call_action = match_pickup_action(&actions).is_some()
                    || actions.iter().any(|a| {
                        let low = a.trim().to_lowercase();
                        low.contains("decline")
                            || low.contains("reject")
                            || low.contains("hang up")
                            || low.contains("hangup")
                            || low.contains("end call")
                    });
                let looks_call = classify_call_notification(
                    &app_name,
                    &summary,
                    &body,
                    &actions,
                    &cfg.dialer_apps,
                )
                .is_some();
                if has_explicit_call_action || looks_call {
                    if let Ok(mut cache) = bridge.notify_cache.lock() {
                        cache.insert(summary, body, actions, Instant::now());
                    }
                }
            }
        }
        DbusMonitorEvent::NotificationPosted { device_id, public_id }
        | DbusMonitorEvent::NotificationUpdated { device_id, public_id } => {
            let Ok(props) = bridge.kde.get_notification_props(&device_id, &public_id) else {
                return;
            };
            let actions = bridge
                .notify_cache
                .lock()
                .map(|mut c| c.match_for(&props.title, &props.text, &props.ticker, Instant::now()))
                .unwrap_or_default();
            let Some(kind) = classify_call_notification(
                &props.app_name,
                &props.title,
                &props.text,
                &actions,
                &cfg.dialer_apps,
            ) else {
                return;
            };
            let dev_name = bridge
                .kde
                .device_name(&device_id)
                .unwrap_or_else(|| device_id.clone());
            match kind {
                CallNotifKind::Incoming => {
                    tx.send(AppEvent::CallSignal(CallSignal::Incoming {
                        device_id,
                        device_name: dev_name,
                        contact_name: props.title,
                        number: props.text,
                        notif_public_id: Some(public_id),
                        notif_internal_id: props.internal_id,
                        actions,
                        source: CallSource::KdeNotification,
                    }));
                }
                CallNotifKind::Ongoing => {
                    tx.send(AppEvent::CallSignal(CallSignal::BecameActive {
                        device_id,
                        device_name: dev_name,
                        contact_name: props.title,
                        number: props.text,
                        notif_public_id: Some(public_id),
                        notif_internal_id: props.internal_id,
                        actions,
                        source: CallSource::KdeNotification,
                    }));
                }
                CallNotifKind::Missed => {}
            }
        }
        DbusMonitorEvent::NotificationRemoved { device_id, public_id } => {
            tx.send(AppEvent::CallSignal(CallSignal::Ended {
                device_id,
                notif_public_id: Some(public_id),
                reason: EndReason::NotificationRemoved,
            }));
        }
        DbusMonitorEvent::AllNotificationsRemoved { device_id } => {
            tx.send(AppEvent::CallSignal(CallSignal::Ended {
                device_id,
                notif_public_id: None,
                reason: EndReason::NotificationRemoved,
            }));
        }
        DbusMonitorEvent::ReachableChanged { device_id, reachable } => {
            tx.send(AppEvent::CallSignal(CallSignal::DeviceReachability {
                device_id,
                reachable,
            }));
        }
    }
}

// ============================================================================
// MockPhoneBridge (Test Double)
// ============================================================================

#[cfg(test)]
use crate::call::CallControlAction;

#[cfg(test)]
pub struct MockPhoneBridge {
    pub dispatched: Mutex<Vec<(CallControlAction, CallInfo)>>,
    pub pick_up_results: Mutex<VecDeque<Result<(), BridgeError>>>,
    pub hang_up_results: Mutex<VecDeque<Result<(), BridgeError>>>,
    pub reconcile_signal: Mutex<Option<CallSignal>>,
}

#[cfg(test)]
impl Default for MockPhoneBridge {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
impl MockPhoneBridge {
    pub fn new() -> Self {
        Self {
            dispatched: Mutex::new(Vec::new()),
            pick_up_results: Mutex::new(VecDeque::new()),
            hang_up_results: Mutex::new(VecDeque::new()),
            reconcile_signal: Mutex::new(None),
        }
    }

    pub fn with_pick_up_result(self, res: Result<(), BridgeError>) -> Self {
        self.pick_up_results.lock().unwrap().push_back(res);
        self
    }

    pub fn with_hang_up_result(self, res: Result<(), BridgeError>) -> Self {
        self.hang_up_results.lock().unwrap().push_back(res);
        self
    }

    pub fn with_reconcile(self, sig: Option<CallSignal>) -> Self {
        *self.reconcile_signal.lock().unwrap() = sig;
        self
    }

    pub fn dispatched(&self) -> Vec<(CallControlAction, CallInfo)> {
        self.dispatched.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl PhoneBridge for MockPhoneBridge {
    fn pick_up(&self, call: &CallInfo) -> Result<(), BridgeError> {
        self.dispatched
            .lock()
            .unwrap()
            .push((CallControlAction::PickUp, call.clone()));
        self.pick_up_results
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Ok(()))
    }

    fn hang_up(&self, call: &CallInfo) -> Result<(), BridgeError> {
        self.dispatched
            .lock()
            .unwrap()
            .push((CallControlAction::HangUp, call.clone()));
        self.hang_up_results
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Ok(()))
    }

    fn reconcile(&self, _call: &CallInfo) -> Option<CallSignal> {
        self.reconcile_signal.lock().unwrap().clone()
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::CallTracker;

    #[test]
    fn mock_phone_bridge_dispatches_pickup_and_hangup_with_tracker() {
        let bridge = MockPhoneBridge::new()
            .with_pick_up_result(Ok(()))
            .with_hang_up_result(Ok(()));

        let mut tracker = CallTracker::new();
        tracker.apply(CallSignal::Incoming {
            device_id: "dev1".into(),
            device_name: "Pixel 8".into(),
            contact_name: "Alice".into(),
            number: "+15550101".into(),
            notif_public_id: Some("pub1".into()),
            notif_internal_id: Some("0|dialer|1".into()),
            actions: vec!["Answer".into(), "Decline".into()],
            source: CallSource::KdeNotification,
        });

        let call = tracker.state().info().unwrap().clone();
        assert_eq!(bridge.pick_up(&call), Ok(()));
        tracker.apply(CallSignal::ActionResult {
            seq: call.seq,
            action: CallControlAction::PickUp,
            device_id: call.device_id.clone(),
            result: Ok(()),
        });
        assert!(tracker.state().is_active());

        let active_call = tracker.state().info().unwrap().clone();
        assert_eq!(bridge.hang_up(&active_call), Ok(()));
        tracker.apply(CallSignal::ActionResult {
            seq: active_call.seq,
            action: CallControlAction::HangUp,
            device_id: active_call.device_id.clone(),
            result: Ok(()),
        });
        assert!(tracker.state().is_idle());

        let dispatched = bridge.dispatched();
        assert_eq!(dispatched.len(), 2);
        assert_eq!(dispatched[0].0, CallControlAction::PickUp);
        assert_eq!(dispatched[0].1.notif_internal_id.as_deref(), Some("0|dialer|1"));
        assert_eq!(dispatched[1].0, CallControlAction::HangUp);
    }

    #[test]
    fn mock_phone_bridge_error_recovery_and_disconnect() {
        let bridge = MockPhoneBridge::new()
            .with_pick_up_result(Err(BridgeError::DeviceUnreachable("offline".into())))
            .with_hang_up_result(Err(BridgeError::CommandFailed("dbus timeout".into())));

        let mut tracker = CallTracker::new();
        tracker.apply(CallSignal::Incoming {
            device_id: "dev1".into(),
            device_name: "Pixel 8".into(),
            contact_name: "Bob".into(),
            number: "".into(),
            notif_public_id: Some("pub1".into()),
            notif_internal_id: None,
            actions: vec!["Answer".into(), "Decline".into()],
            source: CallSource::KdeNotification,
        });

        let call = tracker.state().info().unwrap().clone();
        let res = bridge.pick_up(&call);
        assert!(res.as_ref().unwrap_err().is_disconnected());
        let tr = tracker.apply(CallSignal::ActionResult {
            seq: call.seq,
            action: CallControlAction::PickUp,
            device_id: call.device_id,
            result: res,
        });
        assert!(tr.cleared());
        assert_eq!(tr.toast(), Some("Phone disconnected — call cleared"));
        assert!(tracker.state().is_idle());
    }

    #[test]
    fn notify_correlation_cache_matches_and_expires() {
        let mut cache = NotifyCorrelationCache::new();
        let t0 = Instant::now();
        cache.insert(
            "Incoming call from Alice".into(),
            "+15550101".into(),
            vec!["Answer".into(), "Decline".into()],
            t0,
        );

        let matched = cache.match_for(
            "Incoming call",
            "+15550101",
            "Incoming call from Alice: +15550101",
            t0 + Duration::from_secs(5),
        );
        assert_eq!(matched, vec!["Answer", "Decline"]);

        let expired = cache.match_for(
            "Incoming call",
            "+15550101",
            "",
            t0 + Duration::from_secs(16),
        );
        assert!(expired.is_empty());

        // Empty-body entry must not wildcard-match a different notification with the same/similar title.
        let mut strict_cache = NotifyCorrelationCache::new();
        strict_cache.insert(
            "LinkedIn".into(),
            "".into(),
            vec!["Accept".into(), "Ignore".into()],
            t0,
        );
        assert!(
            strict_cache
                .match_for("LinkedIn", "New message from Bob", "", t0 + Duration::from_secs(1))
                .is_empty()
        );
    }

    #[test]
    fn run_with_timeout_enforces_bound_and_captures_output() {
        let ok_out = run_with_timeout(
            Command::new("sh").args(["-c", "printf hello"]),
            Duration::from_secs(2),
        )
        .unwrap();
        assert!(ok_out.status.success());
        assert_eq!(String::from_utf8_lossy(&ok_out.stdout), "hello");

        let timed_out = run_with_timeout(
            Command::new("sh").args(["-c", "sleep 2"]),
            Duration::from_millis(80),
        );
        assert_eq!(timed_out.unwrap_err(), BridgeError::CommandFailed("timed out".into()));
    }

    #[test]
    fn run_with_timeout_kills_process_group_without_pipe_hang() {
        let start = Instant::now();
        let res = run_with_timeout(
            Command::new("sh").args(["-c", "sleep 1.2 & sleep 5"]),
            Duration::from_millis(80),
        );
        let elapsed = start.elapsed();
        assert_eq!(res.unwrap_err(), BridgeError::CommandFailed("timed out".into()));
        assert!(
            elapsed < Duration::from_millis(500),
            "run_with_timeout blocked on grandchild pipe FD: {elapsed:?}"
        );
    }

    #[test]
    fn config_backward_compatibility_and_composite_update() {
        let old_toml = r#"
weather_place = "London"
[general]
updates = false
"#;
        let parsed: crate::config::Config = toml::from_str(old_toml).unwrap();
        assert!(parsed.phone_bridge.enabled);
        assert!(!parsed.phone_bridge.prefer_adb);
        assert!(parsed.phone_bridge.dialer_apps.contains(&"Phone".to_string()));

        let composite = CompositePhoneBridge::new(parsed.phone_bridge.clone());
        let mut updated = parsed.phone_bridge;
        updated.enabled = false;
        composite.update_config(updated);

        let mut tracker = CallTracker::new();
        tracker.apply(CallSignal::Incoming {
            device_id: "dev1".into(),
            device_name: "Pixel".into(),
            contact_name: "Alice".into(),
            number: "".into(),
            notif_public_id: None,
            notif_internal_id: None,
            actions: vec![],
            source: CallSource::TelephonySignal,
        });
        let call = tracker.state().info().unwrap().clone();
        assert_eq!(
            composite.pick_up(&call),
            Err(BridgeError::ActionUnavailable("phone bridge disabled".into()))
        );
    }

    #[test]
    fn dbus_monitor_event_pipeline_emits_expected_call_signals() {
        let (tx, rx) = EventSender::new();
        let bridge = CompositePhoneBridge::new(PhoneBridgeCfg::default());

        handle_dbus_monitor_event(
            DbusMonitorEvent::FreedesktopNotify {
                app_name: "KDE Connect".into(),
                app_icon: "phone".into(),
                summary: "Incoming call from Alice".into(),
                body: "+15550101".into(),
                actions: vec!["Answer".into(), "Decline".into()],
            },
            &tx,
            &bridge,
        );
        assert!(rx.try_recv().is_err());
        {
            let cache_arc = bridge.notify_cache();
            let mut cache = cache_arc.lock().unwrap();
            assert_eq!(
                cache.match_for("Incoming call from Alice", "+15550101", "", Instant::now()),
                vec!["Answer", "Decline"]
            );
        }

        handle_dbus_monitor_event(
            DbusMonitorEvent::CallReceived {
                device_id: "dev1".into(),
                event: "ringing".into(),
                number: "+15550101".into(),
                contact_name: "Alice".into(),
            },
            &tx,
            &bridge,
        );
        handle_dbus_monitor_event(
            DbusMonitorEvent::CallReceived {
                device_id: "dev1".into(),
                event: "talking".into(),
                number: "+15550101".into(),
                contact_name: "Alice".into(),
            },
            &tx,
            &bridge,
        );
        handle_dbus_monitor_event(
            DbusMonitorEvent::CallReceived {
                device_id: "dev1".into(),
                event: "missedCall".into(),
                number: "+15550101".into(),
                contact_name: "Alice".into(),
            },
            &tx,
            &bridge,
        );
        handle_dbus_monitor_event(
            DbusMonitorEvent::NotificationRemoved {
                device_id: "dev1".into(),
                public_id: "pub-1".into(),
            },
            &tx,
            &bridge,
        );
        handle_dbus_monitor_event(
            DbusMonitorEvent::AllNotificationsRemoved {
                device_id: "dev1".into(),
            },
            &tx,
            &bridge,
        );
        handle_dbus_monitor_event(
            DbusMonitorEvent::ReachableChanged {
                device_id: "dev1".into(),
                reachable: false,
            },
            &tx,
            &bridge,
        );

        let mut received = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            if let AppEvent::CallSignal(sig) = ev {
                received.push(sig);
            }
        }
        assert_eq!(received.len(), 6);
        assert!(matches!(received[0], CallSignal::Incoming { source: CallSource::TelephonySignal, .. }));
        assert!(matches!(received[1], CallSignal::BecameActive { source: CallSource::TelephonySignal, .. }));
        assert!(matches!(received[2], CallSignal::Ended { reason: EndReason::Missed, .. }));
        assert!(matches!(received[3], CallSignal::Ended { reason: EndReason::NotificationRemoved, notif_public_id: Some(_), .. }));
        assert!(matches!(received[4], CallSignal::Ended { reason: EndReason::NotificationRemoved, notif_public_id: None, .. }));
        assert!(matches!(received[5], CallSignal::DeviceReachability { reachable: false, .. }));

        // Disabled phone_bridge suppresses D-Bus call events.
        let mut disabled_cfg = PhoneBridgeCfg::default();
        disabled_cfg.enabled = false;
        bridge.update_config(disabled_cfg);
        handle_dbus_monitor_event(
            DbusMonitorEvent::CallReceived {
                device_id: "dev1".into(),
                event: "ringing".into(),
                number: "+15550101".into(),
                contact_name: "Alice".into(),
            },
            &tx,
            &bridge,
        );
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn composite_command_bridge_and_scoped_adb_reconcile() {
        let mut cfg = PhoneBridgeCfg::default();
        cfg.pickup_cmd = Some(r#"test "$DP_CALL_DEVICE_ID" = "dev1" && test "$DP_CALL_STATE" = "incoming""#.into());
        cfg.hangup_cmd = Some("echo fail >&2; exit 2".into());
        let bridge = CompositePhoneBridge::new(cfg);

        let mut tracker = CallTracker::new();
        tracker.apply(CallSignal::Incoming {
            device_id: "dev1".into(),
            device_name: "Pixel".into(),
            contact_name: "Alice".into(),
            number: "+15550101".into(),
            notif_public_id: None,
            notif_internal_id: None,
            actions: vec![],
            source: CallSource::KdeNotification,
        });
        let call = tracker.state().info().unwrap().clone();

        assert_eq!(bridge.pick_up(&call), Ok(()));
        assert_eq!(
            bridge.hang_up(&call),
            Err(BridgeError::CommandFailed("fail".into()))
        );

        // ADB reconcile must stay strictly scoped and never run/terminate non-ADB KDE Connect calls.
        let adb = AdbBridge::new();
        assert_eq!(adb.reconcile(&call), None);
    }

    #[test]
    fn mock_phone_bridge_incoming_hangup_and_external_reconcile() {
        let bridge = MockPhoneBridge::new()
            .with_hang_up_result(Ok(()))
            .with_reconcile(Some(CallSignal::Ended {
                device_id: "dev1".into(),
                notif_public_id: Some("n-ext".into()),
                reason: EndReason::RemoteHangup,
            }));

        let mut tracker = CallTracker::new();
        tracker.apply(CallSignal::Incoming {
            device_id: "dev1".into(),
            device_name: "Pixel".into(),
            contact_name: "Bob".into(),
            number: "".into(),
            notif_public_id: Some("n1".into()),
            notif_internal_id: None,
            actions: vec!["Answer".into(), "Decline".into()],
            source: CallSource::KdeNotification,
        });
        let call = tracker.state().info().unwrap().clone();
        assert_eq!(bridge.hang_up(&call), Ok(()));
        tracker.apply(CallSignal::ActionResult {
            seq: call.seq,
            action: CallControlAction::HangUp,
            device_id: call.device_id.clone(),
            result: Ok(()),
        });
        assert!(tracker.state().is_idle());
        assert_eq!(bridge.dispatched().len(), 1);
        assert_eq!(bridge.dispatched()[0].0, CallControlAction::HangUp);

        // External termination via reconcile clears active call.
        tracker.apply(CallSignal::BecameActive {
            device_id: "dev1".into(),
            device_name: "Pixel".into(),
            contact_name: "Bob".into(),
            number: "".into(),
            notif_public_id: Some("n-ext".into()),
            notif_internal_id: None,
            actions: vec!["Hang up".into()],
            source: CallSource::KdeNotification,
        });
        let active = tracker.state().info().unwrap().clone();
        let sig = bridge.reconcile(&active).unwrap();
        let tr = tracker.apply(sig);
        assert!(tr.cleared());
        assert!(tracker.state().is_idle());
    }

    #[test]
    fn bluetooth_hfp_target_resolution_and_error_mapping() {
        let calls = vec![HfpCallInfo {
            call_path: "/org/pipewire/Telephony/ag1/call1".into(),
            modem_path: "/org/pipewire/Telephony/ag1".into(),
            state: crate::call::HfpCallState::Incoming,
            line_id: "+15550101".into(),
            name: "Alice".into(),
        }];
        let mut addrs = HashMap::new();
        addrs.insert(
            "/org/pipewire/Telephony/ag1".to_string(),
            "7C:F0:E5:F7:49:28".to_string(),
        );

        let found = select_hfp_target_call(&calls, &addrs, "7C:F0:E5:F7:49:28", "+15550101", true);
        assert_eq!(
            found.as_ref().map(|c| c.call_path.as_str()),
            Some("/org/pipewire/Telephony/ag1/call1")
        );

        assert!(map_hfp_dbus_error("GDBus.Error:org.freedesktop.DBus.Error.UnknownObject: No such object").is_not_found());
        assert!(map_hfp_dbus_error("GDBus.Error:org.freedesktop.DBus.Error.ServiceUnknown: The name org.pipewire.Telephony was not provided").is_disconnected());
        assert_eq!(
            map_hfp_dbus_error("GDBus.Error:org.pipewire.Telephony.Error.Failed: Command failed"),
            BridgeError::CommandFailed("GDBus.Error:org.pipewire.Telephony.Error.Failed: Command failed".into())
        );
    }

    #[test]
    fn hfp_monitor_event_pipeline_emits_and_enriches_without_state() {
        let (tx, rx) = EventSender::new();
        let bridge = CompositePhoneBridge::new(PhoneBridgeCfg::default());

        handle_hfp_monitor_event(
            HfpBusKind::PipeWireSession,
            HfpMonitorEvent::ModemAddress {
                modem_path: "/org/pipewire/Telephony/ag1".into(),
                address: "7C:F0:E5:F7:49:28".into(),
            },
            &tx,
            &bridge,
        );
        handle_hfp_monitor_event(
            HfpBusKind::PipeWireSession,
            HfpMonitorEvent::CallUpdated {
                call_path: "/org/pipewire/Telephony/ag1/call1".into(),
                modem_path: "/org/pipewire/Telephony/ag1".into(),
                state: Some(HfpCallState::Incoming),
                line_id: "+15550101".into(),
                name: String::new(),
            },
            &tx,
            &bridge,
        );
        // PropertyChanged("Name", "Alice") omits `state` (None) — should still emit enrichment using cached state!
        handle_hfp_monitor_event(
            HfpBusKind::PipeWireSession,
            HfpMonitorEvent::CallUpdated {
                call_path: "/org/pipewire/Telephony/ag1/call1".into(),
                modem_path: "/org/pipewire/Telephony/ag1".into(),
                state: None,
                line_id: String::new(),
                name: "Alice".into(),
            },
            &tx,
            &bridge,
        );
        handle_hfp_monitor_event(
            HfpBusKind::PipeWireSession,
            HfpMonitorEvent::CallUpdated {
                call_path: "/org/pipewire/Telephony/ag1/call1".into(),
                modem_path: "/org/pipewire/Telephony/ag1".into(),
                state: Some(HfpCallState::Active),
                line_id: String::new(),
                name: String::new(),
            },
            &tx,
            &bridge,
        );
        handle_hfp_monitor_event(
            HfpBusKind::PipeWireSession,
            HfpMonitorEvent::CallRemoved {
                call_path: "/org/pipewire/Telephony/ag1/call1".into(),
            },
            &tx,
            &bridge,
        );

        let mut signals = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            if let AppEvent::CallSignal(sig) = ev {
                signals.push(sig);
            }
        }
        assert_eq!(signals.len(), 4);
        assert!(matches!(
            &signals[0],
            CallSignal::HfpCallState { state: HfpCallState::Incoming, number, .. }
            if number == "+15550101"
        ));
        assert!(matches!(
            &signals[1],
            CallSignal::HfpCallState { state: HfpCallState::Incoming, caller_name, .. }
            if caller_name == "Alice"
        ));
        assert!(matches!(
            &signals[2],
            CallSignal::HfpCallState { state: HfpCallState::Active, .. }
        ));
        assert!(matches!(
            &signals[3],
            CallSignal::HfpCallRemoved { call_path }
            if call_path == "/org/pipewire/Telephony/ag1/call1"
        ));
    }
}
