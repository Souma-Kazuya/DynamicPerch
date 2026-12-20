//! Call state machine for Windows (fed by Android Companion Bridge, KDE Connect CLI, or ADB).

use std::time::{Duration, Instant};

pub const POST_PICKUP_GRACE: Duration = Duration::from_secs(5);
pub const INCOMING_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallControlAction {
    PickUp,
    HangUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    UserHangup,
    Missed,
    RemoteHangup,
    DeviceDisconnected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallInfo {
    pub seq: u64,
    pub device_id: String,
    pub device_name: String,
    pub caller_name: String,
    pub number: String,
    pub notif_id: Option<String>,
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
            Self::Incoming(i) | Self::Active(i) => Some(i),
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
        notif_id: Option<String>,
    },
    BecameActive {
        device_id: String,
        device_name: String,
        contact_name: String,
        number: String,
        notif_id: Option<String>,
    },
    Ended {
        device_id: String,
        reason: EndReason,
    },
    ActionDispatched {
        seq: u64,
        action: CallControlAction,
    },
    ActionResult {
        seq: u64,
        action: CallControlAction,
        result: Result<(), String>,
    },
    Tick(Instant),
    LocalDismiss,
}

pub struct CallTracker {
    state: CallState,
    next_seq: u64,
}

impl CallTracker {
    pub fn new() -> Self {
        Self {
            state: CallState::Idle,
            next_seq: 1,
        }
    }

    pub fn state(&self) -> &CallState {
        &self.state
    }

    pub fn apply(&mut self, sig: CallSignal) -> bool {
        let now = Instant::now();
        match sig {
            CallSignal::Incoming {
                device_id,
                device_name,
                contact_name,
                number,
                notif_id,
            } => {
                if let CallState::Incoming(cur) = &mut self.state {
                    if cur.device_id == device_id || cur.device_id.is_empty() || device_id.is_empty() {
                        if !device_id.is_empty() && cur.device_id.is_empty() {
                            cur.device_id = device_id;
                        }
                        if !number.is_empty() && cur.number.is_empty() {
                            cur.number = number.clone();
                        }
                        if !contact_name.is_empty() && contact_name != "Incoming Call" {
                            cur.caller_name = contact_name;
                        } else if !number.is_empty() && (cur.caller_name.is_empty() || cur.caller_name == "Incoming Call") {
                            cur.caller_name = number;
                        }
                        if notif_id.is_some() {
                            cur.notif_id = notif_id;
                        }
                        return true;
                    }
                } else if self.state.is_active() {
                    return false;
                }
                let seq = self.next_seq;
                self.next_seq += 1;
                self.state = CallState::Incoming(CallInfo {
                    seq,
                    device_id,
                    device_name,
                    caller_name: if contact_name.is_empty() {
                        if number.is_empty() { "Incoming Call".into() } else { number.clone() }
                    } else {
                        contact_name
                    },
                    number,
                    notif_id,
                    started_at: now,
                    connected_at: None,
                    pickup_grace_until: None,
                    pending_action: None,
                    last_error: None,
                });
                true
            }
            CallSignal::BecameActive {
                device_id,
                device_name,
                contact_name,
                number,
                notif_id,
            } => {
                let next = match &self.state {
                    CallState::Incoming(old) | CallState::Active(old) if old.device_id == device_id => {
                        let mut updated = old.clone();
                        if updated.connected_at.is_none() {
                            updated.connected_at = Some(now);
                        }
                        if !contact_name.is_empty() {
                            updated.caller_name = contact_name;
                        }
                        updated.pending_action = None;
                        updated.last_error = None;
                        CallState::Active(updated)
                    }
                    _ => {
                        let seq = self.next_seq;
                        self.next_seq += 1;
                        CallState::Active(CallInfo {
                            seq,
                            device_id,
                            device_name,
                            caller_name: if contact_name.is_empty() { number.clone() } else { contact_name },
                            number,
                            notif_id,
                            started_at: now,
                            connected_at: Some(now),
                            pickup_grace_until: None,
                            pending_action: None,
                            last_error: None,
                        })
                    }
                };
                self.state = next;
                true
            }
            CallSignal::Ended { device_id, .. } => {
                if let Some(cur) = self.state.info() {
                    if cur.device_id == device_id || device_id.is_empty() {
                        if let Some(until) = cur.pickup_grace_until {
                            if now < until && matches!(self.state, CallState::Active(_)) {
                                return false;
                            }
                        }
                        self.state = CallState::Idle;
                        return true;
                    }
                }
                false
            }
            CallSignal::ActionDispatched { seq, action } => {
                match &mut self.state {
                    CallState::Incoming(i) | CallState::Active(i) if i.seq == seq => {
                        i.pending_action = Some(action);
                        i.last_error = None;
                        true
                    }
                    _ => false,
                }
            }
            CallSignal::ActionResult { seq, action, result } => {
                match &mut self.state {
                    CallState::Incoming(i) if i.seq == seq => match (action, result) {
                        (CallControlAction::PickUp, Ok(())) => {
                            let mut active = i.clone();
                            active.pending_action = None;
                            active.connected_at = Some(now);
                            active.pickup_grace_until = Some(now + POST_PICKUP_GRACE);
                            self.state = CallState::Active(active);
                            true
                        }
                        (CallControlAction::HangUp, Ok(())) => {
                            self.state = CallState::Idle;
                            true
                        }
                        (_, Err(e)) => {
                            i.pending_action = None;
                            i.last_error = Some(e);
                            true
                        }
                    },
                    CallState::Active(i) if i.seq == seq => match (action, result) {
                        (CallControlAction::HangUp, Ok(())) => {
                            self.state = CallState::Idle;
                            true
                        }
                        (_, Err(e)) => {
                            i.pending_action = None;
                            i.last_error = Some(e);
                            true
                        }
                        _ => false,
                    },
                    _ => false,
                }
            }
            CallSignal::Tick(t) => {
                if let CallState::Incoming(i) = &self.state {
                    if t.saturating_duration_since(i.started_at) >= INCOMING_TIMEOUT {
                        self.state = CallState::Idle;
                        return true;
                    }
                }
                false
            }
            CallSignal::LocalDismiss => {
                if self.state.is_idle() {
                    false
                } else {
                    self.state = CallState::Idle;
                    true
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incoming_accept_and_hangup_flow() {
        let mut t = CallTracker::new();
        assert!(t.apply(CallSignal::Incoming {
            device_id: "phone-1".into(),
            device_name: "Pixel".into(),
            contact_name: "Alice".into(),
            number: "+15550199".into(),
            notif_id: Some("n1".into()),
        }));
        assert!(t.state().is_incoming());

        assert!(t.apply(CallSignal::ActionDispatched {
            seq: 1,
            action: CallControlAction::PickUp,
        }));
        assert!(t.apply(CallSignal::ActionResult {
            seq: 1,
            action: CallControlAction::PickUp,
            result: Ok(()),
        }));
        assert!(t.state().is_active());

        assert!(t.apply(CallSignal::ActionResult {
            seq: 1,
            action: CallControlAction::HangUp,
            result: Ok(()),
        }));
        assert!(t.state().is_idle());
    }
}
