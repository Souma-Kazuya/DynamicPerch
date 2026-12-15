//! Call state machine, D-Bus/GVariant/ADB pure parsers, and call-notification classification.
//! Pure Rust module with zero GTK4 dependency.

#![allow(dead_code)]

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::phone_bridge::BridgeError;

/// Grace window after PickUp during which removal of the incoming notification
/// (or transient `allNotificationsRemoved`) must not terminate the active call.
pub const POST_PICKUP_GRACE: Duration = Duration::from_secs(5);

/// Maximum lifetime of an unconfirmed TelephonySignal-only incoming call
/// (no notification ID and not tracked by ADB) if `missedCall` is dropped.
pub const INCOMING_TELEPHONY_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallControlAction {
    PickUp,
    HangUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallSource {
    TelephonySignal,
    KdeNotification,
    Adb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    UserHangup,
    Missed,
    RemoteHangup,
    NotificationRemoved,
    DeviceDisconnected,
    ReconciliationTimeout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallInfo {
    pub seq: u64,
    pub device_id: String,
    pub device_name: String,
    pub caller_name: String,
    pub number: String,
    /// KDE Connect D-Bus path segment / activeNotifications() entry / notificationRemoved() arg.
    pub notif_public_id: Option<String>,
    /// Android notification internalId (primary key for sendAction; falls back to notif_public_id).
    pub notif_internal_id: Option<String>,
    /// Incoming notification ID retired upon PickUp so its removal does not end the Active call.
    pub retired_incoming_public_id: Option<String>,
    pub pickup_action: Option<String>,
    pub hangup_action: Option<String>,
    pub source: CallSource,
    /// True only if ADB observed RINGING/OFFHOOK for this call (gates ADB reconciliation).
    pub adb_tracked: bool,
    pub started_at: Instant,
    pub connected_at: Option<Instant>,
    pub pickup_grace_until: Option<Instant>,
    pub pending_action: Option<CallControlAction>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallState {
    Idle,
    Incoming(CallInfo),
    Active(CallInfo),
}

impl CallState {
    pub fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }

    pub fn is_incoming(&self) -> bool {
        matches!(self, Self::Incoming(_))
    }

    pub fn is_active(&self) -> bool {
        matches!(self, Self::Active(_))
    }

    pub fn info(&self) -> Option<&CallInfo> {
        match self {
            Self::Idle => None,
            Self::Incoming(info) | Self::Active(info) => Some(info),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallSignal {
    Incoming {
        device_id: String,
        device_name: String,
        contact_name: String,
        number: String,
        notif_public_id: Option<String>,
        notif_internal_id: Option<String>,
        actions: Vec<String>,
        source: CallSource,
    },
    BecameActive {
        device_id: String,
        device_name: String,
        contact_name: String,
        number: String,
        notif_public_id: Option<String>,
        notif_internal_id: Option<String>,
        actions: Vec<String>,
        source: CallSource,
    },
    Ended {
        device_id: String,
        notif_public_id: Option<String>,
        reason: EndReason,
    },
    DeviceReachability {
        device_id: String,
        reachable: bool,
    },
    ActionDispatched {
        seq: u64,
        action: CallControlAction,
    },
    ActionResult {
        seq: u64,
        action: CallControlAction,
        device_id: String,
        result: Result<(), BridgeError>,
    },
    TickTimeoutCheck(Instant),
    LocalDismiss,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallTransition {
    None,
    Updated {
        entered_incoming: bool,
        entered_active: bool,
        cleared: bool,
        toast: Option<String>,
        reconcile_now: bool,
    },
}

impl CallTransition {
    pub fn is_changed(&self) -> bool {
        !matches!(self, Self::None)
    }

    pub fn entered_incoming(&self) -> bool {
        matches!(self, Self::Updated { entered_incoming: true, .. })
    }

    pub fn entered_active(&self) -> bool {
        matches!(self, Self::Updated { entered_active: true, .. })
    }

    pub fn cleared(&self) -> bool {
        matches!(self, Self::Updated { cleared: true, .. })
    }

    pub fn toast(&self) -> Option<&str> {
        match self {
            Self::Updated { toast: Some(t), .. } => Some(t.as_str()),
            _ => None,
        }
    }

    pub fn reconcile_now(&self) -> bool {
        matches!(self, Self::Updated { reconcile_now: true, .. })
    }
}

pub struct CallTracker {
    state: CallState,
    next_seq: u64,
}

impl Default for CallTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl CallTracker {
    pub fn new() -> Self {
        Self {
            state: CallState::Idle,
            next_seq: 0,
        }
    }

    pub fn state(&self) -> &CallState {
        &self.state
    }

    pub fn apply(&mut self, sig: CallSignal) -> CallTransition {
        let now = match &sig {
            CallSignal::TickTimeoutCheck(t) => *t,
            _ => Instant::now(),
        };
        self.apply_at(sig, now)
    }

    pub fn apply_at(&mut self, sig: CallSignal, now: Instant) -> CallTransition {
        match sig {
            CallSignal::Incoming {
                device_id,
                device_name,
                contact_name,
                number,
                notif_public_id,
                notif_internal_id,
                actions,
                source,
            } => {
                let pickup = match_pickup_action(&actions);
                let hangup = match_hangup_action(&actions);
                match &mut self.state {
                    CallState::Idle => {
                        self.next_seq += 1;
                        let caller_name = resolve_caller_name(&contact_name, &number);
                        let dev_name = resolve_device_name(&device_name, &device_id);
                        self.state = CallState::Incoming(CallInfo {
                            seq: self.next_seq,
                            device_id,
                            device_name: dev_name,
                            caller_name,
                            number: number.trim().to_string(),
                            notif_public_id,
                            notif_internal_id,
                            retired_incoming_public_id: None,
                            pickup_action: pickup,
                            hangup_action: hangup,
                            source,
                            adb_tracked: source == CallSource::Adb,
                            started_at: now,
                            connected_at: None,
                            pickup_grace_until: None,
                            pending_action: None,
                            last_error: None,
                        });
                        CallTransition::Updated {
                            entered_incoming: true,
                            entered_active: false,
                            cleared: false,
                            toast: None,
                            reconcile_now: false,
                        }
                    }
                    CallState::Incoming(cur) => {
                        let same_device = devices_match(&cur.device_id, &device_id);
                        if same_device {
                            if cur.device_id.is_empty() && !device_id.is_empty() {
                                cur.device_id = device_id;
                            }
                            if !device_name.trim().is_empty() && (cur.device_name.is_empty() || cur.device_name == cur.device_id) {
                                cur.device_name = device_name.trim().to_string();
                            }
                            merge_caller_and_number(cur, &contact_name, &number);
                            if let Some(pid) = notif_public_id {
                                cur.notif_public_id = Some(pid);
                            }
                            if let Some(iid) = notif_internal_id {
                                cur.notif_internal_id = Some(iid);
                            }
                            if pickup.is_some() {
                                cur.pickup_action = pickup;
                            }
                            if hangup.is_some() {
                                cur.hangup_action = hangup;
                            }
                            cur.adb_tracked |= source == CallSource::Adb;
                            CallTransition::Updated {
                                entered_incoming: false,
                                entered_active: false,
                                cleared: false,
                                toast: None,
                                reconcile_now: false,
                            }
                        } else {
                            self.next_seq += 1;
                            let caller_name = resolve_caller_name(&contact_name, &number);
                            let dev_name = resolve_device_name(&device_name, &device_id);
                            self.state = CallState::Incoming(CallInfo {
                                seq: self.next_seq,
                                device_id,
                                device_name: dev_name,
                                caller_name,
                                number: number.trim().to_string(),
                                notif_public_id,
                                notif_internal_id,
                                retired_incoming_public_id: None,
                                pickup_action: pickup,
                                hangup_action: hangup,
                                source,
                                adb_tracked: source == CallSource::Adb,
                                started_at: now,
                                connected_at: None,
                                pickup_grace_until: None,
                                pending_action: None,
                                last_error: None,
                            });
                            CallTransition::Updated {
                                entered_incoming: true,
                                entered_active: false,
                                cleared: false,
                                toast: None,
                                reconcile_now: false,
                            }
                        }
                    }
                    CallState::Active(_) => CallTransition::None,
                }
            }

            CallSignal::BecameActive {
                device_id,
                device_name,
                contact_name,
                number,
                notif_public_id,
                notif_internal_id,
                actions,
                source,
            } => {
                let hangup = match_hangup_action(&actions);
                match std::mem::replace(&mut self.state, CallState::Idle) {
                    CallState::Idle => {
                        self.next_seq += 1;
                        let caller_name = resolve_caller_name(&contact_name, &number);
                        let dev_name = resolve_device_name(&device_name, &device_id);
                        self.state = CallState::Active(CallInfo {
                            seq: self.next_seq,
                            device_id,
                            device_name: dev_name,
                            caller_name,
                            number: number.trim().to_string(),
                            notif_public_id,
                            notif_internal_id,
                            retired_incoming_public_id: None,
                            pickup_action: None,
                            hangup_action: hangup,
                            source,
                            adb_tracked: source == CallSource::Adb,
                            started_at: now,
                            connected_at: Some(now),
                            pickup_grace_until: None,
                            pending_action: None,
                            last_error: None,
                        });
                        CallTransition::Updated {
                            entered_incoming: false,
                            entered_active: true,
                            cleared: false,
                            toast: None,
                            reconcile_now: false,
                        }
                    }
                    CallState::Incoming(mut cur) => {
                        if !devices_match(&cur.device_id, &device_id) {
                            // Active call started on another device replaces the incoming call.
                            self.next_seq += 1;
                            let caller_name = resolve_caller_name(&contact_name, &number);
                            let dev_name = resolve_device_name(&device_name, &device_id);
                            self.state = CallState::Active(CallInfo {
                                seq: self.next_seq,
                                device_id,
                                device_name: dev_name,
                                caller_name,
                                number: number.trim().to_string(),
                                notif_public_id,
                                notif_internal_id,
                                retired_incoming_public_id: None,
                                pickup_action: None,
                                hangup_action: hangup,
                                source,
                                adb_tracked: source == CallSource::Adb,
                                started_at: now,
                                connected_at: Some(now),
                                pickup_grace_until: Some(now + POST_PICKUP_GRACE),
                                pending_action: None,
                                last_error: None,
                            });
                            return CallTransition::Updated {
                                entered_incoming: false,
                                entered_active: true,
                                cleared: false,
                                toast: None,
                                reconcile_now: false,
                            };
                        }

                        if cur.device_id.is_empty() && !device_id.is_empty() {
                            cur.device_id = device_id;
                        }
                        if !device_name.trim().is_empty() && (cur.device_name.is_empty() || cur.device_name == cur.device_id) {
                            cur.device_name = device_name.trim().to_string();
                        }
                        merge_caller_and_number(&mut cur, &contact_name, &number);
                        cur.connected_at.get_or_insert(now);
                        cur.pickup_grace_until = Some(now + POST_PICKUP_GRACE);
                        cur.pending_action = None;
                        cur.last_error = None;
                        cur.pickup_action = None;
                        cur.adb_tracked |= source == CallSource::Adb;

                        match notif_public_id {
                            Some(new_pid) if cur.notif_public_id.as_deref() == Some(new_pid.as_str()) => {
                                if let Some(iid) = notif_internal_id {
                                    cur.notif_internal_id = Some(iid);
                                }
                                cur.hangup_action = hangup.or(cur.hangup_action);
                            }
                            Some(new_pid) => {
                                if let Some(old_pid) = cur.notif_public_id.take() {
                                    cur.retired_incoming_public_id = Some(old_pid);
                                }
                                cur.notif_public_id = Some(new_pid);
                                cur.notif_internal_id = notif_internal_id;
                                cur.hangup_action = hangup;
                            }
                            None => {
                                if let Some(old_pid) = cur.notif_public_id.take() {
                                    cur.retired_incoming_public_id = Some(old_pid);
                                }
                                cur.notif_internal_id = None;
                                cur.hangup_action = None;
                            }
                        }

                        self.state = CallState::Active(cur);
                        CallTransition::Updated {
                            entered_incoming: false,
                            entered_active: true,
                            cleared: false,
                            toast: None,
                            reconcile_now: false,
                        }
                    }
                    CallState::Active(mut cur) => {
                        if !devices_match(&cur.device_id, &device_id) {
                            self.state = CallState::Active(cur);
                            return CallTransition::None;
                        }

                        let mut changed = false;
                        if cur.device_id.is_empty() && !device_id.is_empty() {
                            cur.device_id = device_id;
                            changed = true;
                        }
                        if !device_name.trim().is_empty() && (cur.device_name.is_empty() || cur.device_name == cur.device_id) {
                            cur.device_name = device_name.trim().to_string();
                            changed = true;
                        }
                        if merge_caller_and_number(&mut cur, &contact_name, &number) {
                            changed = true;
                        }
                        if let Some(pid) = notif_public_id {
                            if cur.retired_incoming_public_id.as_deref() == Some(pid.as_str()) {
                                cur.retired_incoming_public_id = None;
                                changed = true;
                            }
                            if cur.notif_public_id.as_deref() != Some(pid.as_str()) {
                                cur.notif_public_id = Some(pid);
                                changed = true;
                            }
                        }
                        if let Some(iid) = notif_internal_id {
                            if cur.notif_internal_id.as_deref() != Some(iid.as_str()) {
                                cur.notif_internal_id = Some(iid);
                                changed = true;
                            }
                        }
                        if let Some(h) = hangup {
                            if cur.hangup_action.as_deref() != Some(h.as_str()) {
                                cur.hangup_action = Some(h);
                                changed = true;
                            }
                        }
                        if source == CallSource::Adb && !cur.adb_tracked {
                            cur.adb_tracked = true;
                            changed = true;
                        }

                        self.state = CallState::Active(cur);
                        if changed {
                            CallTransition::Updated {
                                entered_incoming: false,
                                entered_active: false,
                                cleared: false,
                                toast: None,
                                reconcile_now: false,
                            }
                        } else {
                            CallTransition::None
                        }
                    }
                }
            }

            CallSignal::Ended {
                device_id,
                notif_public_id,
                reason,
            } => match &mut self.state {
                CallState::Idle => CallTransition::None,
                CallState::Incoming(cur) => {
                    if !devices_match(&cur.device_id, &device_id) {
                        return CallTransition::None;
                    }
                    if reason == EndReason::NotificationRemoved {
                        let matches_notif = match (&cur.notif_public_id, &notif_public_id) {
                            (Some(cur_id), Some(ev_id)) => cur_id == ev_id,
                            (Some(_), None) => true,  // allNotificationsRemoved
                            (None, None) => true,     // allNotificationsRemoved
                            (None, Some(_)) => false, // unrelated notification removed
                        };
                        if !matches_notif {
                            return CallTransition::None;
                        }
                        // If PickUp is currently in-flight, Android canceling the incoming
                        // notification does not mean the call ended — retire the ID and wait
                        // for ActionResult.
                        if cur.pending_action == Some(CallControlAction::PickUp) {
                            if let Some(old_pid) = cur.notif_public_id.take() {
                                cur.retired_incoming_public_id = Some(old_pid);
                            }
                            cur.notif_internal_id = None;
                            cur.pickup_action = None;
                            cur.hangup_action = None;
                            return CallTransition::Updated {
                                entered_incoming: false,
                                entered_active: false,
                                cleared: false,
                                toast: None,
                                reconcile_now: false,
                            };
                        }
                    }
                    self.state = CallState::Idle;
                    CallTransition::Updated {
                        entered_incoming: false,
                        entered_active: false,
                        cleared: true,
                        toast: None,
                        reconcile_now: false,
                    }
                }
                CallState::Active(cur) => {
                    if !devices_match(&cur.device_id, &device_id) {
                        return CallTransition::None;
                    }
                    if reason == EndReason::NotificationRemoved {
                        let in_grace = cur.notif_public_id.is_none()
                            && cur.pickup_grace_until.is_some_and(|g| now < g);
                        match &notif_public_id {
                            Some(ev_id) => {
                                if cur.retired_incoming_public_id.as_deref() == Some(ev_id.as_str()) {
                                    return CallTransition::None;
                                }
                                if in_grace {
                                    return CallTransition::None;
                                }
                                if cur.notif_public_id.as_deref() != Some(ev_id.as_str()) {
                                    return CallTransition::None;
                                }
                            }
                            None => {
                                // allNotificationsRemoved
                                if in_grace {
                                    return CallTransition::None;
                                }
                            }
                        }
                    }
                    self.state = CallState::Idle;
                    CallTransition::Updated {
                        entered_incoming: false,
                        entered_active: false,
                        cleared: true,
                        toast: None,
                        reconcile_now: false,
                    }
                }
            },

            CallSignal::DeviceReachability { device_id, reachable } => {
                if reachable {
                    return CallTransition::None;
                }
                let should_clear = match &self.state {
                    CallState::Idle => false,
                    CallState::Incoming(cur) | CallState::Active(cur) => {
                        devices_match(&cur.device_id, &device_id)
                    }
                };
                if should_clear {
                    self.state = CallState::Idle;
                    CallTransition::Updated {
                        entered_incoming: false,
                        entered_active: false,
                        cleared: true,
                        toast: Some("Phone disconnected — call cleared".into()),
                        reconcile_now: false,
                    }
                } else {
                    CallTransition::None
                }
            }

            CallSignal::ActionDispatched { seq, action } => match &mut self.state {
                CallState::Incoming(cur) | CallState::Active(cur) if cur.seq == seq => {
                    cur.pending_action = Some(action);
                    cur.last_error = None;
                    CallTransition::Updated {
                        entered_incoming: false,
                        entered_active: false,
                        cleared: false,
                        toast: None,
                        reconcile_now: false,
                    }
                }
                _ => CallTransition::None,
            },

            CallSignal::ActionResult {
                seq,
                action,
                device_id: _,
                result,
            } => {
                let Some(cur_seq) = self.state.info().map(|i| i.seq) else {
                    return CallTransition::None;
                };
                if cur_seq != seq {
                    return CallTransition::None;
                }
                match result {
                    Ok(()) => match (action, std::mem::replace(&mut self.state, CallState::Idle)) {
                        (CallControlAction::PickUp, CallState::Incoming(mut cur)) => {
                            cur.connected_at = Some(now);
                            if let Some(pid) = cur.notif_public_id.take() {
                                cur.retired_incoming_public_id = Some(pid);
                            }
                            cur.notif_internal_id = None;
                            cur.pickup_action = None;
                            cur.hangup_action = None;
                            cur.pickup_grace_until = Some(now + POST_PICKUP_GRACE);
                            cur.pending_action = None;
                            cur.last_error = None;
                            self.state = CallState::Active(cur);
                            CallTransition::Updated {
                                entered_incoming: false,
                                entered_active: true,
                                cleared: false,
                                toast: None,
                                reconcile_now: false,
                            }
                        }
                        (CallControlAction::PickUp, other) => {
                            self.state = other;
                            if let Some(info) = match &mut self.state {
                                CallState::Incoming(i) | CallState::Active(i) => Some(i),
                                CallState::Idle => None,
                            } {
                                info.pending_action = None;
                            }
                            CallTransition::None
                        }
                        (CallControlAction::HangUp, _) => {
                            self.state = CallState::Idle;
                            CallTransition::Updated {
                                entered_incoming: false,
                                entered_active: false,
                                cleared: true,
                                toast: None,
                                reconcile_now: false,
                            }
                        }
                    },
                    Err(err) => match (action, std::mem::replace(&mut self.state, CallState::Idle)) {
                        (CallControlAction::PickUp, CallState::Incoming(mut cur)) => {
                            if err.is_disconnected() {
                                self.state = CallState::Idle;
                                CallTransition::Updated {
                                    entered_incoming: false,
                                    entered_active: false,
                                    cleared: true,
                                    toast: Some("Phone disconnected — call cleared".into()),
                                    reconcile_now: false,
                                }
                            } else {
                                cur.pending_action = None;
                                cur.last_error = Some(err.to_string());
                                self.state = CallState::Incoming(cur);
                                CallTransition::Updated {
                                    entered_incoming: false,
                                    entered_active: false,
                                    cleared: false,
                                    toast: Some(format!("Pick up failed: {err}")),
                                    reconcile_now: true,
                                }
                            }
                        }
                        (CallControlAction::PickUp, CallState::Active(mut cur)) => {
                            cur.pending_action = None;
                            self.state = CallState::Active(cur);
                            CallTransition::None
                        }
                        (CallControlAction::HangUp, CallState::Incoming(mut cur)) => {
                            if err.is_disconnected() || err.is_not_found() {
                                self.state = CallState::Idle;
                                let toast = if err.is_disconnected() {
                                    "Phone disconnected — call cleared"
                                } else {
                                    "Call already ended"
                                };
                                CallTransition::Updated {
                                    entered_incoming: false,
                                    entered_active: false,
                                    cleared: true,
                                    toast: Some(toast.into()),
                                    reconcile_now: false,
                                }
                            } else {
                                cur.pending_action = None;
                                cur.last_error = Some(err.to_string());
                                self.state = CallState::Incoming(cur);
                                CallTransition::Updated {
                                    entered_incoming: false,
                                    entered_active: false,
                                    cleared: false,
                                    toast: Some(format!("Hang up failed: {err}")),
                                    reconcile_now: true,
                                }
                            }
                        }
                        (CallControlAction::HangUp, CallState::Active(mut cur)) => {
                            if err.is_disconnected() || err.is_not_found() {
                                self.state = CallState::Idle;
                                let toast = if err.is_disconnected() {
                                    "Phone disconnected — call cleared"
                                } else {
                                    "Call already ended"
                                };
                                CallTransition::Updated {
                                    entered_incoming: false,
                                    entered_active: false,
                                    cleared: true,
                                    toast: Some(toast.into()),
                                    reconcile_now: false,
                                }
                            } else {
                                cur.pending_action = None;
                                cur.last_error = Some(err.to_string());
                                self.state = CallState::Active(cur);
                                CallTransition::Updated {
                                    entered_incoming: false,
                                    entered_active: false,
                                    cleared: false,
                                    toast: Some(format!("Hang up failed: {err}")),
                                    reconcile_now: true,
                                }
                            }
                        }
                        (_, CallState::Idle) => CallTransition::None,
                    },
                }
            }

            CallSignal::TickTimeoutCheck(tick_now) => {
                if let CallState::Incoming(cur) = &self.state {
                    if cur.notif_public_id.is_none()
                        && !cur.adb_tracked
                        && tick_now.saturating_duration_since(cur.started_at) >= INCOMING_TELEPHONY_TIMEOUT
                    {
                        self.state = CallState::Idle;
                        return CallTransition::Updated {
                            entered_incoming: false,
                            entered_active: false,
                            cleared: true,
                            toast: None,
                            reconcile_now: false,
                        };
                    }
                }
                CallTransition::None
            }

            CallSignal::LocalDismiss => {
                if self.state.is_idle() {
                    CallTransition::None
                } else {
                    self.state = CallState::Idle;
                    CallTransition::Updated {
                        entered_incoming: false,
                        entered_active: false,
                        cleared: true,
                        toast: None,
                        reconcile_now: false,
                    }
                }
            }
        }
    }
}

fn devices_match(a: &str, b: &str) -> bool {
    a.is_empty() || b.is_empty() || a == b
}

fn resolve_device_name(device_name: &str, device_id: &str) -> String {
    let trimmed = device_name.trim();
    if !trimmed.is_empty() {
        trimmed.to_string()
    } else if !device_id.is_empty() {
        device_id.to_string()
    } else {
        "Phone".to_string()
    }
}

fn resolve_caller_name(contact_name: &str, number: &str) -> String {
    let c = contact_name.trim();
    if !c.is_empty() {
        return c.to_string();
    }
    let n = number.trim();
    if !n.is_empty() {
        return n.to_string();
    }
    "Unknown Caller".to_string()
}

fn merge_caller_and_number(cur: &mut CallInfo, contact_name: &str, number: &str) -> bool {
    let mut changed = false;
    let new_num = number.trim();
    if !new_num.is_empty() && cur.number.is_empty() {
        cur.number = new_num.to_string();
        changed = true;
    }
    let new_name = contact_name.trim();
    if !new_name.is_empty()
        && (cur.caller_name == "Unknown Caller"
            || cur.caller_name.is_empty()
            || (!cur.number.is_empty() && cur.caller_name == cur.number))
    {
        cur.caller_name = new_name.to_string();
        changed = true;
    } else if cur.caller_name == "Unknown Caller" && !cur.number.is_empty() {
        cur.caller_name = cur.number.clone();
        changed = true;
    }
    changed
}

// ============================================================================
// Action-Label Matching & Call Notification Classification
// ============================================================================

pub fn match_pickup_action(actions: &[String]) -> Option<String> {
    const EXACT_OR_PREFIX: &[&str] = &[
        "answer",
        "accept",
        "pick up",
        "pickup",
        "answer call",
        "accept call",
        "take call",
    ];
    for a in actions {
        let low = a.trim().to_lowercase();
        if EXACT_OR_PREFIX.iter().any(|k| low == *k) {
            return Some(a.clone());
        }
    }
    for a in actions {
        let low = a.trim().to_lowercase();
        if low.contains("answer") || low.contains("pick up") || low.contains("pickup") || low.contains("accept") {
            if !low.contains("decline") && !low.contains("reject") {
                return Some(a.clone());
            }
        }
    }
    None
}

pub fn match_hangup_action(actions: &[String]) -> Option<String> {
    const PREFERRED: &[&str] = &[
        "decline",
        "reject",
        "hang up",
        "hangup",
        "end call",
        "end",
        "dismiss",
        "ignore",
    ];
    for pref in PREFERRED {
        for a in actions {
            if a.trim().eq_ignore_ascii_case(pref) {
                return Some(a.clone());
            }
        }
    }
    for pref in PREFERRED {
        for a in actions {
            let low = a.trim().to_lowercase();
            if low.contains(pref) {
                return Some(a.clone());
            }
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallNotifKind {
    Incoming,
    Ongoing,
    Missed,
}

pub fn classify_call_notification(
    app_name: &str,
    title: &str,
    text: &str,
    actions: &[String],
    dialer_apps: &[String],
) -> Option<CallNotifKind> {
    let combined = format!("{title} {text}").to_lowercase();
    if combined.contains("missed call")
        || combined.contains("missed voice call")
        || combined.contains("missed video call")
        || combined.contains("missed audio call")
    {
        return Some(CallNotifKind::Missed);
    }

    let has_pickup = match_pickup_action(actions).is_some();
    let has_hangup = match_hangup_action(actions).is_some();
    let is_dialer_app = dialer_apps
        .iter()
        .any(|d| !d.is_empty() && app_name.to_lowercase().contains(&d.to_lowercase()));

    if has_pickup {
        return Some(CallNotifKind::Incoming);
    }

    if combined.contains("incoming call")
        || combined.contains("incoming voice call")
        || combined.contains("incoming video call")
        || combined.contains("is calling")
    {
        return Some(CallNotifKind::Incoming);
    }

    if combined.contains("ongoing call")
        || combined.contains("active call")
        || combined.contains("call in progress")
        || combined.contains("tap to return to call")
        || combined.contains("in call")
    {
        return Some(CallNotifKind::Ongoing);
    }

    if combined.contains("voicemail") {
        return None;
    }

    if is_dialer_app && has_hangup {
        if combined.contains("ringing") || combined.contains("incoming") {
            return Some(CallNotifKind::Incoming);
        }
        return Some(CallNotifKind::Ongoing);
    }

    if is_dialer_app && (combined.contains("dialing") || combined.contains("calling")) {
        return Some(CallNotifKind::Ongoing);
    }

    None
}

pub fn is_call_notification(
    app_name: &str,
    title: &str,
    text: &str,
    actions: &[String],
    dialer_apps: &[String],
) -> bool {
    matches!(
        classify_call_notification(app_name, title, text, actions, dialer_apps),
        Some(CallNotifKind::Incoming | CallNotifKind::Ongoing)
    )
}

// ============================================================================
// Pure Parsers: dbus-monitor --session
// ============================================================================

pub fn extract_kdeconnect_device_id(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/modules/kdeconnect/devices/")?;
    let id = rest.split('/').next()?.trim();
    if id.is_empty() {
        None
    } else {
        Some(id.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbusMonitorEvent {
    CallReceived {
        device_id: String,
        event: String,
        number: String,
        contact_name: String,
    },
    NotificationPosted {
        device_id: String,
        public_id: String,
    },
    NotificationUpdated {
        device_id: String,
        public_id: String,
    },
    NotificationRemoved {
        device_id: String,
        public_id: String,
    },
    AllNotificationsRemoved {
        device_id: String,
    },
    ReachableChanged {
        device_id: String,
        reachable: bool,
    },
    FreedesktopNotify {
        app_name: String,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParserMode {
    Idle,
    CallReceived {
        device_id: String,
        strings: Vec<String>,
    },
    NotifSingleId {
        device_id: String,
        member: NotifMemberKind,
    },
    ReachableChanged {
        device_id: String,
    },
    NotifyStrings {
        strings: Vec<String>,
    },
    NotifyActionsArray {
        strings: Vec<String>,
        raw_actions: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotifMemberKind {
    Posted,
    Updated,
    Removed,
}

pub struct DbusMonitorParser {
    mode: ParserMode,
    pending_string: Option<String>,
}

impl Default for DbusMonitorParser {
    fn default() -> Self {
        Self::new()
    }
}

impl DbusMonitorParser {
    pub fn new() -> Self {
        Self {
            mode: ParserMode::Idle,
            pending_string: None,
        }
    }

    pub fn feed_line(&mut self, line: &str) -> Option<DbusMonitorEvent> {
        let trimmed = line.trim();

        // Handle multi-line quoted string continuation if a notification body spans lines.
        if let Some(mut buf) = self.pending_string.take() {
            buf.push('\n');
            if let Some(closed) = extract_quoted_tail(trimmed) {
                buf.push_str(&closed);
                return self.handle_parsed_string(unescape_dbus_string(&buf));
            } else {
                buf.push_str(trimmed);
                self.pending_string = Some(buf);
                return None;
            }
        }

        if is_dbus_header_line(trimmed) {
            self.mode = ParserMode::Idle;
            return self.handle_header(trimmed);
        }

        if matches!(self.mode, ParserMode::Idle) {
            return None;
        }

        if let Some(rest) = trimmed.strip_prefix("string \"") {
            if let Some(inner) = extract_quoted_tail(rest) {
                return self.handle_parsed_string(unescape_dbus_string(&inner));
            } else {
                self.pending_string = Some(rest.to_string());
                return None;
            }
        }

        match &mut self.mode {
            ParserMode::ReachableChanged { device_id } => {
                if let Some(b_str) = trimmed.strip_prefix("boolean ") {
                    let reachable = b_str.trim() == "true";
                    let dev = device_id.clone();
                    self.mode = ParserMode::Idle;
                    return Some(DbusMonitorEvent::ReachableChanged {
                        device_id: dev,
                        reachable,
                    });
                }
            }
            ParserMode::NotifyActionsArray { strings, raw_actions } => {
                if trimmed == "array []"
                    || trimmed == "array [ ]"
                    || trimmed == "]"
                    || trimmed.starts_with("dict entry(")
                {
                    let s = std::mem::take(strings);
                    let raw = std::mem::take(raw_actions);
                    self.mode = ParserMode::Idle;
                    return Some(build_notify_event(s, raw));
                }
            }
            _ => {}
        }

        None
    }

    fn handle_header(&mut self, line: &str) -> Option<DbusMonitorEvent> {
        let path = extract_header_field(line, "path=")?;
        let interface = extract_header_field(line, "interface=")?;
        let member = extract_header_field(line, "member=")?;

        if line.starts_with("signal ") {
            if interface == "org.kde.kdeconnect.device.telephony" && member == "callReceived" {
                let device_id = extract_kdeconnect_device_id(&path)?;
                self.mode = ParserMode::CallReceived {
                    device_id,
                    strings: Vec::with_capacity(3),
                };
            } else if interface == "org.kde.kdeconnect.device.notifications" {
                let device_id = extract_kdeconnect_device_id(&path)?;
                match member.as_str() {
                    "notificationPosted" => {
                        self.mode = ParserMode::NotifSingleId {
                            device_id,
                            member: NotifMemberKind::Posted,
                        };
                    }
                    "notificationUpdated" => {
                        self.mode = ParserMode::NotifSingleId {
                            device_id,
                            member: NotifMemberKind::Updated,
                        };
                    }
                    "notificationRemoved" => {
                        self.mode = ParserMode::NotifSingleId {
                            device_id,
                            member: NotifMemberKind::Removed,
                        };
                    }
                    "allNotificationsRemoved" => {
                        self.mode = ParserMode::Idle;
                        return Some(DbusMonitorEvent::AllNotificationsRemoved { device_id });
                    }
                    _ => {}
                }
            } else if interface == "org.kde.kdeconnect.device" && member == "reachableChanged" {
                let device_id = extract_kdeconnect_device_id(&path)?;
                self.mode = ParserMode::ReachableChanged { device_id };
            }
        } else if line.starts_with("method call ")
            && interface == "org.freedesktop.Notifications"
            && member == "Notify"
        {
            self.mode = ParserMode::NotifyStrings {
                strings: Vec::with_capacity(4),
            };
        }

        None
    }

    fn handle_parsed_string(&mut self, value: String) -> Option<DbusMonitorEvent> {
        match &mut self.mode {
            ParserMode::CallReceived { device_id, strings } => {
                strings.push(value);
                if strings.len() >= 3 {
                    let dev = device_id.clone();
                    let event = strings[0].clone();
                    let number = strings[1].clone();
                    let contact_name = strings[2].clone();
                    self.mode = ParserMode::Idle;
                    return Some(DbusMonitorEvent::CallReceived {
                        device_id: dev,
                        event,
                        number,
                        contact_name,
                    });
                }
            }
            ParserMode::NotifSingleId { device_id, member } => {
                let dev = device_id.clone();
                let m = *member;
                self.mode = ParserMode::Idle;
                return Some(match m {
                    NotifMemberKind::Posted => DbusMonitorEvent::NotificationPosted {
                        device_id: dev,
                        public_id: value,
                    },
                    NotifMemberKind::Updated => DbusMonitorEvent::NotificationUpdated {
                        device_id: dev,
                        public_id: value,
                    },
                    NotifMemberKind::Removed => DbusMonitorEvent::NotificationRemoved {
                        device_id: dev,
                        public_id: value,
                    },
                });
            }
            ParserMode::NotifyStrings { strings } => {
                strings.push(value);
                if strings.len() >= 4 {
                    let taken = std::mem::take(strings);
                    // Wait for `array [` of actions, holding `taken` inside NotifyActionsArray?
                    // Store in NotifyExpectActionsWait! Let's use NotifyActionsArray with empty raw_actions? No, distinguish waiting for array vs inside array!
                    self.mode = ParserMode::NotifyActionsArray {
                        strings: taken,
                        raw_actions: Vec::new(),
                    };
                }
            }
            ParserMode::NotifyActionsArray { raw_actions, .. } => {
                raw_actions.push(value);
            }
            _ => {}
        }
        None
    }
}

// Note: in `NotifyStrings` -> `NotifyActionsArray`, what if `actions` is `array []` on the next line?
// Let's make sure `DbusMonitorParser` handles `array []` cleanly when waiting for actions!
// Actually, let's check: in `feed_line`, if `mode` is `NotifyActionsArray` and `raw_actions.is_empty()`,
// an `array []` line immediately finishes `FreedesktopNotify` with empty actions, and `array [` simply stays in `NotifyActionsArray`!
// Let's refine `DbusMonitorParser::feed_line` with a tiny helper check for `array []` and `dict entry(` in `NotifyActionsArray`.
impl DbusMonitorParser {
    pub fn feed_lines<'a>(&mut self, lines: impl IntoIterator<Item = &'a str>) -> Vec<DbusMonitorEvent> {
        let mut out = Vec::new();
        for l in lines {
            if let Some(ev) = self.feed_line(l) {
                out.push(ev);
            }
        }
        out
    }

    pub fn feed_line_checked(&mut self, line: &str) -> Option<DbusMonitorEvent> {
        self.feed_line(line)
    }
}

fn build_notify_event(strings: Vec<String>, raw_actions: Vec<String>) -> DbusMonitorEvent {
    let app_name = strings.first().cloned().unwrap_or_default();
    let app_icon = strings.get(1).cloned().unwrap_or_default();
    let summary = strings.get(2).cloned().unwrap_or_default();
    let body = strings.get(3).cloned().unwrap_or_default();
    let actions = extract_notify_action_labels(&raw_actions);
    DbusMonitorEvent::FreedesktopNotify {
        app_name,
        app_icon,
        summary,
        body,
        actions,
    }
}

fn extract_notify_action_labels(raw: &[String]) -> Vec<String> {
    if raw.len() >= 2 {
        // Freedesktop Notify actions array is [id0, label0, id1, label1, ...].
        let labels: Vec<String> = raw
            .chunks(2)
            .filter_map(|pair| pair.get(1).cloned())
            .filter(|l| !l.trim().is_empty())
            .collect();
        if !labels.is_empty() {
            return labels;
        }
    }
    raw.iter().filter(|s| !s.trim().is_empty()).cloned().collect()
}

fn is_dbus_header_line(trimmed: &str) -> bool {
    trimmed.starts_with("signal ")
        || trimmed.starts_with("method call ")
        || trimmed.starts_with("method return ")
        || trimmed.starts_with("error ")
}

fn extract_header_field(line: &str, key: &str) -> Option<String> {
    let idx = line.find(key)?;
    let rest = &line[idx + key.len()..];
    let end = rest.find([';', ' ']).unwrap_or(rest.len());
    let val = rest[..end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

fn extract_quoted_tail(s: &str) -> Option<String> {
    let mut escaped = false;
    for (i, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '"' {
            return Some(s[..i].to_string());
        }
    }
    None
}

fn unescape_dbus_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

// ============================================================================
// Pure Parsers: gdbus / qdbus6 GVariant Outputs
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KdeNotificationProps {
    pub internal_id: Option<String>,
    pub app_name: String,
    pub title: String,
    pub text: String,
    pub ticker: String,
    pub dismissable: bool,
    pub silent: bool,
}

pub fn parse_gvariant_bool(out: &str) -> Option<bool> {
    let t = out.trim();
    let stripped = t
        .trim_start_matches('(')
        .trim_end_matches(')')
        .trim_end_matches(',')
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim();
    match stripped {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

pub fn parse_gvariant_string(out: &str) -> Option<String> {
    let t = out.trim();
    if t.starts_with('(') {
        let inner = t
            .trim_start_matches('(')
            .trim_end_matches(')')
            .trim_end_matches(',')
            .trim()
            .trim_start_matches('<')
            .trim_end_matches('>')
            .trim();
        if let Some(quote) = inner.chars().next().filter(|&c| c == '\'' || c == '"') {
            let mut chars = inner.char_indices().peekable();
            chars.next();
            return parse_quoted_gvariant_string(quote, &mut chars);
        }
        return Some(inner.to_string());
    }
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

pub fn parse_gvariant_string_list(out: &str) -> Vec<String> {
    let t = out.trim();
    if t.is_empty() || t.contains("@as []") || t == "([],)" || t == "[]" {
        return Vec::new();
    }
    // `gdbus` GVariant tuple/array format: `(['id1', "id'2"],)` or `['id1', 'id2']`
    if t.starts_with('(') || t.starts_with('[') {
        let mut items = Vec::new();
        let mut chars = t.char_indices().peekable();
        while let Some((_, ch)) = chars.next() {
            if ch == '\'' || ch == '"' {
                if let Some(s) = parse_quoted_gvariant_string(ch, &mut chars) {
                    items.push(s);
                }
            }
        }
        return items;
    }
    // `qdbus6` fallback: one ID per line
    t.lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

pub fn parse_gvariant_notification_props(out: &str) -> Option<KdeNotificationProps> {
    let t = out.trim();
    if t.is_empty() {
        return None;
    }

    // `gdbus` dictionary format: `({'appName': <'Phone'>, 'internalId': <"...">, ...},)`
    if t.starts_with("({") || t.starts_with('{') {
        let map = parse_gvariant_dict(t);
        if map.is_empty() {
            return None;
        }
        let internal_id = map.get("internalId").filter(|s| !s.is_empty()).cloned();
        let app_name = map.get("appName").cloned().unwrap_or_default();
        let title = map.get("title").cloned().unwrap_or_default();
        let text = map.get("text").cloned().unwrap_or_default();
        let ticker = map.get("ticker").cloned().unwrap_or_default();
        let dismissable = map.get("dismissable").is_some_and(|v| v == "true");
        let silent = map.get("silent").is_some_and(|v| v == "true");
        return Some(KdeNotificationProps {
            internal_id,
            app_name,
            title,
            text,
            ticker,
            dismissable,
            silent,
        });
    }

    // `qdbus6` fallback line format (`key: value` or `key=value`)
    let mut props = KdeNotificationProps::default();
    let mut matched = false;
    for line in t.lines() {
        let line = line.trim();
        let Some((k, v)) = line.split_once(':').or_else(|| line.split_once('=')) else {
            continue;
        };
        let k = k.trim();
        let v = v.trim();
        match k {
            "internalId" => {
                if !v.is_empty() {
                    props.internal_id = Some(v.to_string());
                }
                matched = true;
            }
            "appName" => {
                props.app_name = v.to_string();
                matched = true;
            }
            "title" => {
                props.title = v.to_string();
                matched = true;
            }
            "text" => {
                props.text = v.to_string();
                matched = true;
            }
            "ticker" => {
                props.ticker = v.to_string();
                matched = true;
            }
            "dismissable" => {
                props.dismissable = v == "true";
                matched = true;
            }
            "silent" => {
                props.silent = v == "true";
                matched = true;
            }
            _ => {}
        }
    }
    if matched { Some(props) } else { None }
}

fn parse_gvariant_dict(input: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut chars = input.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        if ch != '\'' && ch != '"' {
            continue;
        }
        let Some(key) = parse_quoted_gvariant_string(ch, &mut chars) else {
            break;
        };
        // Skip whitespace and `:`
        while let Some(&(_, c)) = chars.peek() {
            if c.is_whitespace() || c == ':' {
                chars.next();
            } else {
                break;
            }
        }
        // Skip optional `<` or type annotation like `@s`
        while let Some(&(_, c)) = chars.peek() {
            if c.is_whitespace() || c == '<' {
                chars.next();
            } else {
                break;
            }
        }
        if let Some(&(_, next_c)) = chars.peek() {
            if next_c == '\'' || next_c == '"' {
                chars.next();
                if let Some(val) = parse_quoted_gvariant_string(next_c, &mut chars) {
                    map.insert(key, val);
                }
            } else {
                let mut token = String::new();
                while let Some(&(_, c)) = chars.peek() {
                    if c == '>' || c == ',' || c == '}' {
                        break;
                    }
                    token.push(c);
                    chars.next();
                }
                let trimmed = token.trim().to_string();
                if !trimmed.is_empty() {
                    map.insert(key, trimmed);
                }
            }
        }
    }
    map
}

fn parse_quoted_gvariant_string(
    quote: char,
    chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
) -> Option<String> {
    let mut out = String::new();
    while let Some((_, c)) = chars.next() {
        if c == '\\' {
            if let Some((_, esc)) = chars.next() {
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '\'' => out.push('\''),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            } else {
                out.push('\\');
            }
        } else if c == quote {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

// ============================================================================
// Pure Parser: adb shell dumpsys telephony.registry
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdbCallState {
    Idle,
    Ringing,
    Offhook,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbCallSnapshot {
    pub state: AdbCallState,
    pub number: String,
}

pub fn parse_adb_telephony_state(out: &str) -> Option<AdbCallSnapshot> {
    let mut saw_any = false;
    let mut best_state: Option<AdbCallState> = None;
    let mut cur_slot_state: Option<AdbCallState> = None;
    let mut best_number = String::new();
    let mut fallback_number = String::new();

    for line in out.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("mCallState=") {
            if let Ok(code) = rest.trim().parse::<i32>() {
                saw_any = true;
                let st = match code {
                    1 => AdbCallState::Ringing,
                    2 => AdbCallState::Offhook,
                    _ => AdbCallState::Idle,
                };
                cur_slot_state = Some(st);
                best_state = Some(match (best_state, st) {
                    (_, AdbCallState::Ringing) | (Some(AdbCallState::Ringing), _) => AdbCallState::Ringing,
                    (_, AdbCallState::Offhook) | (Some(AdbCallState::Offhook), _) => AdbCallState::Offhook,
                    _ => AdbCallState::Idle,
                });
            }
        } else if let Some(rest) = t.strip_prefix("mCallIncomingNumber=") {
            let num = rest.trim().trim_matches('"');
            if !num.is_empty() && !num.eq_ignore_ascii_case("null") {
                if matches!(cur_slot_state, Some(AdbCallState::Ringing | AdbCallState::Offhook)) {
                    best_number = num.to_string();
                } else if fallback_number.is_empty() {
                    fallback_number = num.to_string();
                }
            }
        }
    }

    if !saw_any {
        return None;
    }

    let state = best_state.unwrap_or(AdbCallState::Idle);
    let number = if !best_number.is_empty() {
        best_number
    } else if state != AdbCallState::Idle {
        fallback_number
    } else {
        String::new()
    };

    Some(AdbCallSnapshot { state, number })
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn incoming_sig(
        device_id: &str,
        contact: &str,
        number: &str,
        pub_id: Option<&str>,
        int_id: Option<&str>,
        actions: &[&str],
        source: CallSource,
    ) -> CallSignal {
        CallSignal::Incoming {
            device_id: device_id.into(),
            device_name: "Pixel 8".into(),
            contact_name: contact.into(),
            number: number.into(),
            notif_public_id: pub_id.map(String::from),
            notif_internal_id: int_id.map(String::from),
            actions: actions.iter().map(|s| s.to_string()).collect(),
            source,
        }
    }

    #[test]
    fn idle_incoming_active_idle_lifecycle() {
        let mut tracker = CallTracker::new();
        let t0 = Instant::now();
        assert!(tracker.state().is_idle());

        let tr = tracker.apply_at(
            incoming_sig(
                "dev1",
                "Alice",
                "+15551234",
                Some("notif-1"),
                Some("0|dialer|1"),
                &["Answer", "Decline"],
                CallSource::KdeNotification,
            ),
            t0,
        );
        assert!(tr.entered_incoming());
        assert!(tracker.state().is_incoming());
        let info = tracker.state().info().unwrap();
        assert_eq!(info.seq, 1);
        assert_eq!(info.caller_name, "Alice");
        assert_eq!(info.pickup_action.as_deref(), Some("Answer"));
        assert_eq!(info.hangup_action.as_deref(), Some("Decline"));

        // PickUp dispatched -> ActionResult Ok -> Active with post-pickup grace
        let tr = tracker.apply_at(
            CallSignal::ActionDispatched {
                seq: 1,
                action: CallControlAction::PickUp,
            },
            t0 + Duration::from_millis(500),
        );
        assert!(tr.is_changed());
        assert_eq!(tracker.state().info().unwrap().pending_action, Some(CallControlAction::PickUp));

        let tr = tracker.apply_at(
            CallSignal::ActionResult {
                seq: 1,
                action: CallControlAction::PickUp,
                device_id: "dev1".into(),
                result: Ok(()),
            },
            t0 + Duration::from_secs(1),
        );
        assert!(tr.entered_active());
        assert!(tracker.state().is_active());
        let active = tracker.state().info().unwrap();
        assert_eq!(active.retired_incoming_public_id.as_deref(), Some("notif-1"));
        assert!(active.notif_public_id.is_none());
        assert!(active.pending_action.is_none());

        // Retired incoming notificationRemoved must be ignored
        let tr = tracker.apply_at(
            CallSignal::Ended {
                device_id: "dev1".into(),
                notif_public_id: Some("notif-1".into()),
                reason: EndReason::NotificationRemoved,
            },
            t0 + Duration::from_secs(2),
        );
        assert_eq!(tr, CallTransition::None);
        assert!(tracker.state().is_active());

        // Unrelated notification removal within grace window must be ignored
        let tr = tracker.apply_at(
            CallSignal::Ended {
                device_id: "dev1".into(),
                notif_public_id: Some("gmail-99".into()),
                reason: EndReason::NotificationRemoved,
            },
            t0 + Duration::from_secs(3),
        );
        assert_eq!(tr, CallTransition::None);
        assert!(tracker.state().is_active());

        // allNotificationsRemoved within grace window must be ignored
        let tr = tracker.apply_at(
            CallSignal::Ended {
                device_id: "dev1".into(),
                notif_public_id: None,
                reason: EndReason::NotificationRemoved,
            },
            t0 + Duration::from_secs(4),
        );
        assert_eq!(tr, CallTransition::None);
        assert!(tracker.state().is_active());

        // New ongoing call notification binds to Active call
        let tr = tracker.apply_at(
            CallSignal::BecameActive {
                device_id: "dev1".into(),
                device_name: "Pixel 8".into(),
                contact_name: "Alice".into(),
                number: "+15551234".into(),
                notif_public_id: Some("ongoing-2".into()),
                notif_internal_id: Some("0|dialer|2".into()),
                actions: vec!["Hang up".into()],
                source: CallSource::KdeNotification,
            },
            t0 + Duration::from_secs(4),
        );
        assert!(tr.is_changed());
        assert_eq!(tracker.state().info().unwrap().notif_public_id.as_deref(), Some("ongoing-2"));
        assert_eq!(tracker.state().info().unwrap().hangup_action.as_deref(), Some("Hang up"));

        // Ongoing notification removed -> Idle
        let tr = tracker.apply_at(
            CallSignal::Ended {
                device_id: "dev1".into(),
                notif_public_id: Some("ongoing-2".into()),
                reason: EndReason::NotificationRemoved,
            },
            t0 + Duration::from_secs(10),
        );
        assert!(tr.cleared());
        assert!(tracker.state().is_idle());
    }

    #[test]
    fn incoming_reject_and_missed_transitions_to_idle() {
        let mut tracker = CallTracker::new();
        let t0 = Instant::now();

        tracker.apply_at(
            incoming_sig("dev1", "", "+1999", Some("n1"), None, &["Answer", "Decline"], CallSource::KdeNotification),
            t0,
        );
        assert_eq!(tracker.state().info().unwrap().caller_name, "+1999");

        // HangUp Ok -> Idle
        let tr = tracker.apply_at(
            CallSignal::ActionResult {
                seq: 1,
                action: CallControlAction::HangUp,
                device_id: "dev1".into(),
                result: Ok(()),
            },
            t0 + Duration::from_secs(1),
        );
        assert!(tr.cleared());
        assert!(tracker.state().is_idle());

        // Late notificationRemoved after Idle is an idempotent no-op
        let tr = tracker.apply_at(
            CallSignal::Ended {
                device_id: "dev1".into(),
                notif_public_id: Some("n1".into()),
                reason: EndReason::NotificationRemoved,
            },
            t0 + Duration::from_secs(2),
        );
        assert_eq!(tr, CallTransition::None);
    }

    #[test]
    fn strict_seq_guard_ignores_stale_action_results() {
        let mut tracker = CallTracker::new();
        let t0 = Instant::now();

        tracker.apply_at(
            incoming_sig("dev1", "Alice", "", None, None, &[], CallSource::TelephonySignal),
            t0,
        );
        assert_eq!(tracker.state().info().unwrap().seq, 1);

        // End call 1, start call 2 (seq == 2)
        tracker.apply_at(
            CallSignal::Ended {
                device_id: "dev1".into(),
                notif_public_id: None,
                reason: EndReason::Missed,
            },
            t0 + Duration::from_secs(1),
        );
        tracker.apply_at(
            incoming_sig("dev1", "Bob", "", None, None, &[], CallSource::TelephonySignal),
            t0 + Duration::from_secs(2),
        );
        assert_eq!(tracker.state().info().unwrap().seq, 2);

        // Late HangUp Ok from seq 1 must NOT clear seq 2!
        let tr = tracker.apply_at(
            CallSignal::ActionResult {
                seq: 1,
                action: CallControlAction::HangUp,
                device_id: "dev1".into(),
                result: Ok(()),
            },
            t0 + Duration::from_secs(3),
        );
        assert_eq!(tr, CallTransition::None);
        assert!(tracker.state().is_incoming());
        assert_eq!(tracker.state().info().unwrap().caller_name, "Bob");

        // Stale ActionDispatched for seq 1 must also be ignored
        let tr = tracker.apply_at(
            CallSignal::ActionDispatched {
                seq: 1,
                action: CallControlAction::PickUp,
            },
            t0 + Duration::from_secs(3),
        );
        assert_eq!(tr, CallTransition::None);
        assert!(tracker.state().info().unwrap().pending_action.is_none());
    }

    #[test]
    fn incoming_telephony_timeout_and_local_dismiss_and_errors() {
        let mut tracker = CallTracker::new();
        let t0 = Instant::now();

        tracker.apply_at(
            incoming_sig("dev1", "Unknown", "", None, None, &[], CallSource::TelephonySignal),
            t0,
        );
        // Before 60s: stays Incoming
        let tr = tracker.apply_at(CallSignal::TickTimeoutCheck(t0 + Duration::from_secs(59)), t0 + Duration::from_secs(59));
        assert_eq!(tr, CallTransition::None);
        assert!(tracker.state().is_incoming());

        // At 60s: clears
        let tr = tracker.apply_at(CallSignal::TickTimeoutCheck(t0 + INCOMING_TELEPHONY_TIMEOUT), t0 + INCOMING_TELEPHONY_TIMEOUT);
        assert!(tr.cleared());
        assert!(tracker.state().is_idle());

        // ActionUnavailable on HangUp clears call; CommandFailed keeps state with last_error + LocalDismiss clears
        tracker.apply_at(
            incoming_sig("dev1", "Carol", "", Some("n2"), None, &[], CallSource::KdeNotification),
            t0,
        );
        let tr = tracker.apply_at(
            CallSignal::ActionResult {
                seq: 2,
                action: CallControlAction::HangUp,
                device_id: "dev1".into(),
                result: Err(BridgeError::CommandFailed("dbus error".into())),
            },
            t0 + Duration::from_secs(1),
        );
        assert!(tr.is_changed());
        assert!(tr.reconcile_now());
        assert!(tracker.state().is_incoming());
        assert!(tracker.state().info().unwrap().last_error.is_some());

        let tr = tracker.apply_at(CallSignal::LocalDismiss, t0 + Duration::from_secs(2));
        assert!(tr.cleared());
        assert!(tracker.state().is_idle());

        // ActionUnavailable on HangUp clears
        tracker.apply_at(
            incoming_sig("dev1", "Dan", "", Some("n3"), None, &[], CallSource::KdeNotification),
            t0,
        );
        let tr = tracker.apply_at(
            CallSignal::ActionResult {
                seq: 3,
                action: CallControlAction::HangUp,
                device_id: "dev1".into(),
                result: Err(BridgeError::ActionUnavailable("missing".into())),
            },
            t0 + Duration::from_secs(1),
        );
        assert!(tr.cleared());
        assert!(tracker.state().is_idle());
    }

    #[test]
    fn disconnect_clears_active_and_incoming_calls() {
        let mut tracker = CallTracker::new();
        let t0 = Instant::now();
        tracker.apply_at(
            incoming_sig("dev1", "Eve", "", None, None, &[], CallSource::TelephonySignal),
            t0,
        );
        let tr = tracker.apply_at(
            CallSignal::DeviceReachability {
                device_id: "dev1".into(),
                reachable: false,
            },
            t0 + Duration::from_secs(1),
        );
        assert!(tr.cleared());
        assert_eq!(tr.toast(), Some("Phone disconnected — call cleared"));
        assert!(tracker.state().is_idle());
    }

    #[test]
    fn parses_dbus_monitor_signals_and_notify_stopping_before_hints() {
        let log = r#"
signal time=1700000000.123 sender=:1.45 -> destination=(null destination) serial=10 path=/modules/kdeconnect/devices/abc123/telephony; interface=org.kde.kdeconnect.device.telephony; member=callReceived
   string "ringing"
   string "+15550101"
   string "Alice"
method call time=1700000000.200 sender=:1.45 -> destination=:1.10 serial=11 path=/org/freedesktop/Notifications; interface=org.freedesktop.Notifications; member=Notify
   string "KDE Connect"
   uint32 0
   string "phone"
   string "Incoming call from Alice"
   string "+15550101"
   array [
      string "0"
      string "Answer"
      string "1"
      string "Decline"
   ]
   array [
      dict entry(
         string "desktop-entry"
         variant             string "org.kde.kdeconnect"
      )
      dict entry(
         string "x-kde-reply"
         variant             string "Ignore Me"
      )
   ]
   int32 -1
signal time=1700000000.250 sender=:1.45 -> destination=(null destination) serial=12 path=/modules/kdeconnect/devices/abc123/notifications; interface=org.kde.kdeconnect.device.notifications; member=notificationPosted
   string "pub_1"
signal time=1700000005.000 sender=:1.45 -> destination=(null destination) serial=13 path=/modules/kdeconnect/devices/abc123/notifications; interface=org.kde.kdeconnect.device.notifications; member=notificationRemoved
   string "pub_1"
signal time=1700000006.000 sender=:1.45 -> destination=(null destination) serial=14 path=/modules/kdeconnect/devices/abc123; interface=org.kde.kdeconnect.device; member=reachableChanged
   boolean false
"#;

        let mut parser = DbusMonitorParser::new();
        let events = parser.feed_lines(log.lines());
        assert_eq!(events.len(), 5);
        assert_eq!(
            events[0],
            DbusMonitorEvent::CallReceived {
                device_id: "abc123".into(),
                event: "ringing".into(),
                number: "+15550101".into(),
                contact_name: "Alice".into(),
            }
        );
        assert_eq!(
            events[1],
            DbusMonitorEvent::FreedesktopNotify {
                app_name: "KDE Connect".into(),
                app_icon: "phone".into(),
                summary: "Incoming call from Alice".into(),
                body: "+15550101".into(),
                actions: vec!["Answer".into(), "Decline".into()],
            }
        );
        assert_eq!(
            events[2],
            DbusMonitorEvent::NotificationPosted {
                device_id: "abc123".into(),
                public_id: "pub_1".into(),
            }
        );
        assert_eq!(
            events[3],
            DbusMonitorEvent::NotificationRemoved {
                device_id: "abc123".into(),
                public_id: "pub_1".into(),
            }
        );
        assert_eq!(
            events[4],
            DbusMonitorEvent::ReachableChanged {
                device_id: "abc123".into(),
                reachable: false,
            }
        );
    }

    #[test]
    fn parses_gvariant_outputs_with_escapes() {
        assert_eq!(
            parse_gvariant_string_list("(['id1', 'id\\'2', 'a\\\\b'],)"),
            vec!["id1", "id'2", "a\\b"]
        );
        assert!(parse_gvariant_string_list("(@as [],)").is_empty());
        assert_eq!(parse_gvariant_bool("(<true>,)"), Some(true));
        assert_eq!(parse_gvariant_bool("(<false>,)"), Some(false));
        assert_eq!(parse_gvariant_string("(<'Pixel 8 Pro'>,)"), Some("Pixel 8 Pro".into()));

        let props = parse_gvariant_notification_props(
            "({'appName': <'Phone'>, 'internalId': <'0|com.google.android.dialer|42|null|1000'>, 'title': <'Incoming call'>, 'text': <'Alice\\'s Phone'>, 'ticker': <'Incoming call: Alice'>, 'dismissable': <true>, 'silent': <false>},)"
        ).unwrap();
        assert_eq!(props.app_name, "Phone");
        assert_eq!(props.internal_id.as_deref(), Some("0|com.google.android.dialer|42|null|1000"));
        assert_eq!(props.title, "Incoming call");
        assert_eq!(props.text, "Alice's Phone");
        assert!(props.dismissable);
        assert!(!props.silent);
    }

    #[test]
    fn parses_adb_telephony_registry_state() {
        let ringing = "  mCallState=0\n  mCallIncomingNumber=\n  mCallState=1\n  mCallIncomingNumber=+15559999\n";
        assert_eq!(
            parse_adb_telephony_state(ringing),
            Some(AdbCallSnapshot {
                state: AdbCallState::Ringing,
                number: "+15559999".into(),
            })
        );

        let offhook = "  mCallState=2\n  mCallIncomingNumber=null\n";
        assert_eq!(
            parse_adb_telephony_state(offhook),
            Some(AdbCallSnapshot {
                state: AdbCallState::Offhook,
                number: "".into(),
            })
        );

        let idle = "  mCallState=0\n  mCallIncomingNumber=\n";
        assert_eq!(
            parse_adb_telephony_state(idle),
            Some(AdbCallSnapshot {
                state: AdbCallState::Idle,
                number: "".into(),
            })
        );
    }

    #[test]
    fn classifies_call_notifications_and_matches_actions() {
        let dialers = vec!["Phone".into(), "Dialer".into()];
        assert_eq!(
            classify_call_notification(
                "Phone",
                "Incoming call",
                "Alice",
                &["Answer".into(), "Decline".into()],
                &dialers,
            ),
            Some(CallNotifKind::Incoming)
        );
        assert_eq!(
            classify_call_notification(
                "Phone",
                "Ongoing call",
                "00:12",
                &["Hang up".into()],
                &dialers,
            ),
            Some(CallNotifKind::Ongoing)
        );
        assert!(!is_call_notification(
            "Phone",
            "Missed call from Alice",
            "10:30 AM",
            &["Call back".into()],
            &dialers,
        ));
        assert_eq!(
            match_pickup_action(&["Decline".into(), "Answer".into()]),
            Some("Answer".into())
        );
        assert_eq!(
            match_hangup_action(&["Mute".into(), "Decline".into()]),
            Some("Decline".into())
        );
    }

    #[test]
    fn incoming_enrichment_external_active_and_timeout_guards() {
        let mut tracker = CallTracker::new();
        let t0 = Instant::now();

        // TelephonySignal arrives first, then KdeNotification enriches without resetting seq.
        tracker.apply_at(
            incoming_sig("dev1", "", "+15550123", None, None, &[], CallSource::TelephonySignal),
            t0,
        );
        assert_eq!(tracker.state().info().unwrap().seq, 1);
        assert_eq!(tracker.state().info().unwrap().caller_name, "+15550123");

        let tr = tracker.apply_at(
            incoming_sig(
                "dev1",
                "Alice",
                "+15550123",
                Some("notif-a"),
                Some("0|dialer|99"),
                &["Answer", "Decline"],
                CallSource::KdeNotification,
            ),
            t0 + Duration::from_millis(200),
        );
        assert!(tr.is_changed());
        assert!(!tr.entered_incoming());
        let info = tracker.state().info().unwrap();
        assert_eq!(info.seq, 1);
        assert_eq!(info.caller_name, "Alice");
        assert_eq!(info.notif_public_id.as_deref(), Some("notif-a"));
        assert_eq!(info.pickup_action.as_deref(), Some("Answer"));

        // Notification-backed incoming call must NOT time out under INCOMING_TELEPHONY_TIMEOUT.
        let tr = tracker.apply_at(
            CallSignal::TickTimeoutCheck(t0 + INCOMING_TELEPHONY_TIMEOUT + Duration::from_secs(5)),
            t0 + INCOMING_TELEPHONY_TIMEOUT + Duration::from_secs(5),
        );
        assert_eq!(tr, CallTransition::None);
        assert!(tracker.state().is_incoming());

        // Different device replaces incoming call with a new seq.
        let tr = tracker.apply_at(
            incoming_sig("dev2", "Bob", "", None, None, &[], CallSource::Adb),
            t0 + Duration::from_secs(70),
        );
        assert!(tr.entered_incoming());
        assert_eq!(tracker.state().info().unwrap().seq, 2);
        assert!(tracker.state().info().unwrap().adb_tracked);

        // ADB-tracked incoming call also does not hit TelephonySignal-only timeout.
        let tr = tracker.apply_at(
            CallSignal::TickTimeoutCheck(t0 + Duration::from_secs(140)),
            t0 + Duration::from_secs(140),
        );
        assert_eq!(tr, CallTransition::None);

        // External BecameActive from Idle and ignoring duplicate Incoming while Active.
        tracker.apply_at(CallSignal::LocalDismiss, t0 + Duration::from_secs(141));
        assert!(tracker.state().is_idle());

        let tr = tracker.apply_at(
            CallSignal::BecameActive {
                device_id: "dev1".into(),
                device_name: "Pixel".into(),
                contact_name: "Carol".into(),
                number: "+15550999".into(),
                notif_public_id: Some("ongoing-1".into()),
                notif_internal_id: None,
                actions: vec!["End call".into()],
                source: CallSource::KdeNotification,
            },
            t0 + Duration::from_secs(150),
        );
        assert!(tr.entered_active());
        assert!(tracker.state().is_active());

        // Duplicate Incoming while Active is ignored.
        let tr = tracker.apply_at(
            incoming_sig("dev1", "Carol", "+15550999", Some("ring-1"), None, &[], CallSource::TelephonySignal),
            t0 + Duration::from_secs(151),
        );
        assert_eq!(tr, CallTransition::None);
        assert!(tracker.state().is_active());

        // Remote hangup clears Active -> Idle.
        let tr = tracker.apply_at(
            CallSignal::Ended {
                device_id: "dev1".into(),
                notif_public_id: None,
                reason: EndReason::RemoteHangup,
            },
            t0 + Duration::from_secs(160),
        );
        assert!(tr.cleared());
        assert!(tracker.state().is_idle());
    }

    #[test]
    fn action_result_error_matrix_and_empty_notify_actions() {
        let cases = [
            (
                CallControlAction::PickUp,
                false,
                BridgeError::CommandFailed("dbus error".into()),
                false,
                true,
            ),
            (
                CallControlAction::PickUp,
                false,
                BridgeError::DeviceUnreachable("offline".into()),
                true,
                false,
            ),
            (
                CallControlAction::HangUp,
                true,
                BridgeError::CommandFailed("cmd failed".into()),
                false,
                true,
            ),
            (
                CallControlAction::HangUp,
                true,
                BridgeError::ActionUnavailable("missing".into()),
                true,
                false,
            ),
            (
                CallControlAction::HangUp,
                true,
                BridgeError::DeviceUnreachable("gone".into()),
                true,
                false,
            ),
        ];

        for (action, start_active, err, expect_cleared, expect_reconcile) in cases {
            let mut tracker = CallTracker::new();
            let t0 = Instant::now();
            if start_active {
                tracker.apply_at(
                    CallSignal::BecameActive {
                        device_id: "dev1".into(),
                        device_name: "Pixel".into(),
                        contact_name: "Alice".into(),
                        number: "".into(),
                        notif_public_id: Some("n1".into()),
                        notif_internal_id: None,
                        actions: vec!["Hang up".into()],
                        source: CallSource::KdeNotification,
                    },
                    t0,
                );
            } else {
                tracker.apply_at(
                    incoming_sig("dev1", "Alice", "", Some("n1"), None, &["Answer", "Decline"], CallSource::KdeNotification),
                    t0,
                );
            }
            let seq = tracker.state().info().unwrap().seq;
            let tr = tracker.apply_at(
                CallSignal::ActionResult {
                    seq,
                    action,
                    device_id: "dev1".into(),
                    result: Err(err),
                },
                t0 + Duration::from_secs(1),
            );
            assert_eq!(tr.cleared(), expect_cleared);
            assert_eq!(tr.reconcile_now(), expect_reconcile);
            assert_eq!(tracker.state().is_idle(), expect_cleared);
            if !expect_cleared {
                assert!(tracker.state().info().unwrap().last_error.is_some());
            }
        }

        // DbusMonitorParser handles empty Notify actions (`array []`) and `allNotificationsRemoved`.
        let log = r#"
method call time=1700000001.000 sender=:1.45 -> destination=:1.10 serial=20 path=/org/freedesktop/Notifications; interface=org.freedesktop.Notifications; member=Notify
   string "KDE Connect"
   uint32 0
   string "phone"
   string "Missed call from Alice"
   string "Today"
   array []
   array [
   ]
   int32 -1
signal time=1700000002.000 sender=:1.45 -> destination=(null destination) serial=21 path=/modules/kdeconnect/devices/abc123/notifications; interface=org.kde.kdeconnect.device.notifications; member=allNotificationsRemoved
"#;
        let mut parser = DbusMonitorParser::new();
        let events = parser.feed_lines(log.lines());
        assert_eq!(
            events,
            vec![
                DbusMonitorEvent::FreedesktopNotify {
                    app_name: "KDE Connect".into(),
                    app_icon: "phone".into(),
                    summary: "Missed call from Alice".into(),
                    body: "Today".into(),
                    actions: Vec::new(),
                },
                DbusMonitorEvent::AllNotificationsRemoved {
                    device_id: "abc123".into(),
                },
            ]
        );
    }

    #[test]
    fn regression_double_quoted_gvariant_and_qdbus6_braces() {
        assert_eq!(
            parse_gvariant_string("(<\"Alice's Pixel\">,)"),
            Some("Alice's Pixel".into())
        );
        assert_eq!(
            parse_gvariant_string("(<\"He said \\\"hi\\\"\">,)"),
            Some("He said \"hi\"".into())
        );
        assert_eq!(
            parse_gvariant_string_list("([\"a'b\", 'c', \"d\\\"e\"],)"),
            vec!["a'b", "c", "d\"e"]
        );

        let props = parse_gvariant_notification_props(
            "({'appName': <'Phone'>, 'internalId': <\"0|dialer|1'2\">, 'title': <\"Smith, John's Work\">, 'text': <\"Incoming \\\"VIP\\\"\">, 'dismissable': <true>},)"
        ).unwrap();
        assert_eq!(props.app_name, "Phone");
        assert_eq!(props.internal_id.as_deref(), Some("0|dialer|1'2"));
        assert_eq!(props.title, "Smith, John's Work");
        assert_eq!(props.text, "Incoming \"VIP\"");
        assert!(props.dismissable);

        // qdbus6 output whose text contains `{` and `'` must NOT enter gdbus dict parser.
        let qdbus_text = "appName: Phone\ninternalId: 0|dialer|9\ntitle: Meeting {John's}\ntext: {Urgent} call\ndismissable: true\n";
        let qprops = parse_gvariant_notification_props(qdbus_text).unwrap();
        assert_eq!(qprops.app_name, "Phone");
        assert_eq!(qprops.internal_id.as_deref(), Some("0|dialer|9"));
        assert_eq!(qprops.title, "Meeting {John's}");
        assert_eq!(qprops.text, "{Urgent} call");
        assert!(qprops.dismissable);
    }

    #[test]
    fn regression_inflight_pickup_survives_notification_removed_race() {
        let mut tracker = CallTracker::new();
        let t0 = Instant::now();

        tracker.apply_at(
            incoming_sig(
                "dev1",
                "Alice",
                "+15550101",
                Some("pub-race"),
                Some("0|dialer|race"),
                &["Answer", "Decline"],
                CallSource::KdeNotification,
            ),
            t0,
        );
        let seq = tracker.state().info().unwrap().seq;

        tracker.apply_at(
            CallSignal::ActionDispatched {
                seq,
                action: CallControlAction::PickUp,
            },
            t0 + Duration::from_millis(100),
        );

        // Android cancels incoming notification before ActionResult(PickUp, Ok(())) returns.
        let tr = tracker.apply_at(
            CallSignal::Ended {
                device_id: "dev1".into(),
                notif_public_id: Some("pub-race".into()),
                reason: EndReason::NotificationRemoved,
            },
            t0 + Duration::from_millis(200),
        );
        assert!(!tr.cleared());
        assert!(tracker.state().is_incoming());
        assert_eq!(
            tracker.state().info().unwrap().retired_incoming_public_id.as_deref(),
            Some("pub-race")
        );
        assert!(tracker.state().info().unwrap().notif_public_id.is_none());

        // PickUp completes -> transitions cleanly to Active while preserving retired ID.
        let tr = tracker.apply_at(
            CallSignal::ActionResult {
                seq,
                action: CallControlAction::PickUp,
                device_id: "dev1".into(),
                result: Ok(()),
            },
            t0 + Duration::from_millis(300),
        );
        assert!(tr.entered_active());
        assert!(tracker.state().is_active());
        assert_eq!(
            tracker.state().info().unwrap().retired_incoming_public_id.as_deref(),
            Some("pub-race")
        );
    }

    #[test]
    fn regression_reused_notification_id_across_talking_and_ongoing_update() {
        let mut tracker = CallTracker::new();
        let t0 = Instant::now();

        tracker.apply_at(
            incoming_sig(
                "dev1",
                "Bob",
                "+15550202",
                Some("10"),
                Some("0|dialer|10"),
                &["Answer", "Decline"],
                CallSource::KdeNotification,
            ),
            t0,
        );

        // TelephonySignal("talking") arrives first with notif_public_id = None, retiring "10".
        let tr = tracker.apply_at(
            CallSignal::BecameActive {
                device_id: "dev1".into(),
                device_name: "Pixel 8".into(),
                contact_name: "Bob".into(),
                number: "+15550202".into(),
                notif_public_id: None,
                notif_internal_id: None,
                actions: Vec::new(),
                source: CallSource::TelephonySignal,
            },
            t0 + Duration::from_secs(1),
        );
        assert!(tr.entered_active());
        assert_eq!(tracker.state().info().unwrap().retired_incoming_public_id.as_deref(), Some("10"));

        // Android updates notification "10" in place to Ongoing with "Hang up".
        let tr = tracker.apply_at(
            CallSignal::BecameActive {
                device_id: "dev1".into(),
                device_name: "Pixel 8".into(),
                contact_name: "Bob".into(),
                number: "+15550202".into(),
                notif_public_id: Some("10".into()),
                notif_internal_id: Some("0|dialer|10".into()),
                actions: vec!["Hang up".into()],
                source: CallSource::KdeNotification,
            },
            t0 + Duration::from_secs(2),
        );
        assert!(tr.is_changed());
        let active = tracker.state().info().unwrap();
        assert_eq!(active.notif_public_id.as_deref(), Some("10"));
        assert_eq!(active.hangup_action.as_deref(), Some("Hang up"));
        assert!(active.retired_incoming_public_id.is_none());

        // Subsequent NotificationRemoved("10") clears cleanly to Idle.
        let tr = tracker.apply_at(
            CallSignal::Ended {
                device_id: "dev1".into(),
                notif_public_id: Some("10".into()),
                reason: EndReason::NotificationRemoved,
            },
            t0 + Duration::from_secs(10),
        );
        assert!(tr.cleared());
        assert!(tracker.state().is_idle());
    }

    #[test]
    fn regression_feed_line_handles_notify_with_empty_actions_and_hints() {
        let log = "\
method call time=1700000001.000 sender=:1.45 -> destination=:1.10 serial=20 path=/org/freedesktop/Notifications; interface=org.freedesktop.Notifications; member=Notify
   string \"KDE Connect\"
   uint32 0
   string \"phone\"
   string \"Incoming call\"
   string \"Alice\"
   array []
   array []
   int32 -1
";
        let mut parser = DbusMonitorParser::new();
        let mut events = Vec::new();
        for line in log.lines() {
            if let Some(ev) = parser.feed_line(line) {
                events.push(ev);
            }
        }
        assert_eq!(
            events,
            vec![DbusMonitorEvent::FreedesktopNotify {
                app_name: "KDE Connect".into(),
                app_icon: "phone".into(),
                summary: "Incoming call".into(),
                body: "Alice".into(),
                actions: Vec::new(),
            }]
        );
    }
}
