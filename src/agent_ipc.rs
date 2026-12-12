//! Unix domain socket IPC for CLI agents requesting user confirmation or sending notices.
//!
//! CLI usage:
//!   dynamic-perch --ask "Allow command?" --detail "rm -rf build" --agent "Agent" --options "Allow,Deny"
//!   dynamic-perch --notify "Task completed" --agent "Agent"

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::events::{AppEvent, EventSender, PopupKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentPromptWire {
    pub agent: String,
    pub title: String,
    pub detail: String,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentReplyWire {
    pub approved: bool,
    pub choice: String,
    pub index: usize,
}

#[derive(Debug)]
pub struct PendingAgentRequest {
    pub prompt: AgentPromptWire,
    pub reply_tx: Sender<AgentReplyWire>,
}

pub fn socket_path() -> PathBuf {
    if let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR") {
        return PathBuf::from(rt).join("dynamic-perch-agent.sock");
    }
    let uid = unsafe { libc::geteuid() };
    PathBuf::from(format!("/tmp/dynamic-perch-agent-{uid}.sock"))
}

pub fn start_server(tx: EventSender) {
    std::thread::spawn(move || {
        let path = socket_path();
        let _ = std::fs::remove_file(&path);
        let Ok(listener) = UnixListener::bind(&path) else {
            eprintln!("dynamic-perch: failed to bind agent socket {}", path.display());
            return;
        };
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || handle_client(stream, tx));
        }
    });
}

fn handle_client(mut stream: UnixStream, tx: EventSender) {
    let Ok(cloned) = stream.try_clone() else { return };
    let mut reader = BufReader::new(cloned);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let Ok(prompt) = serde_json::from_str::<AgentPromptWire>(line.trim()) else {
        return;
    };
    let (rtx, rrx) = std::sync::mpsc::channel::<AgentReplyWire>();
    tx.send(AppEvent::AgentRequest(PendingAgentRequest { prompt, reply_tx: rtx }));

    if let Ok(reply) = rrx.recv() {
        if let Ok(json) = serde_json::to_string(&reply) {
            let _ = stream.write_all(json.as_bytes());
            let _ = stream.write_all(b"\n");
            let _ = stream.flush();
        }
    }
}

pub fn send_ask_cli(args: &[String]) -> i32 {
    let title = flag_val(args, "--ask").unwrap_or_else(|| "Agent confirmation required".into());
    let detail = flag_val(args, "--detail").unwrap_or_default();
    let agent = flag_val(args, "--agent").unwrap_or_else(|| "CLI Agent".into());
    let opts_raw = flag_val(args, "--options").unwrap_or_else(|| "Allow,Deny".into());
    let json_out = args.iter().any(|a| a == "--json");
    let timeout_secs: Option<u64> = flag_val(args, "--timeout").and_then(|s| s.parse().ok());

    let mut options: Vec<String> = opts_raw
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(4)
        .collect();
    if options.is_empty() {
        options = vec!["Allow".into(), "Deny".into()];
    }

    let path = socket_path();
    let Ok(mut stream) = UnixStream::connect(&path) else {
        eprintln!("dynamic-perch is not running (socket {} not found)", path.display());
        return 2;
    };
    if let Some(secs) = timeout_secs {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(secs.max(1))));
    }

    let wire = AgentPromptWire { agent, title, detail, options };
    let Ok(payload) = serde_json::to_string(&wire) else { return 2 };
    if stream.write_all(payload.as_bytes()).is_err() || stream.write_all(b"\n").is_err() {
        return 2;
    }
    let _ = stream.flush();

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(n) if n > 0 => {
            if let Ok(reply) = serde_json::from_str::<AgentReplyWire>(line.trim()) {
                if json_out {
                    println!("{}", line.trim());
                } else {
                    println!("{}", reply.choice);
                }
                if reply.approved { 0 } else { 1 }
            } else {
                2
            }
        }
        _ => {
            eprintln!("dynamic-perch: confirmation timed out or cancelled");
            1
        }
    }
}

pub fn send_notify_cli(args: &[String]) -> i32 {
    let title = flag_val(args, "--notify").unwrap_or_else(|| "Agent Notice".into());
    let body = flag_val(args, "--detail").unwrap_or_default();
    let agent = flag_val(args, "--agent").unwrap_or_else(|| "CLI Agent".into());
    // Send as an auto-approved single-toast/notice? Let's use a fire-and-forget socket message:
    let path = socket_path();
    let Ok(mut stream) = UnixStream::connect(&path) else {
        eprintln!("dynamic-perch is not running (socket {} not found)", path.display());
        return 2;
    };
    let wire = AgentPromptWire {
        agent,
        title,
        detail: body,
        options: Vec::new(), // empty options = non-blocking notice popup
    };
    if let Ok(payload) = serde_json::to_string(&wire) {
        let _ = stream.write_all(payload.as_bytes());
        let _ = stream.write_all(b"\n");
        let _ = stream.flush();
    }
    0
}

pub fn is_approved_choice(idx: usize, choice: &str) -> bool {
    let lower = choice.to_lowercase();
    if matches!(lower.as_str(), "deny" | "reject" | "no" | "cancel" | "abort" | "decline" | "block") {
        return false;
    }
    idx == 0 || matches!(lower.as_str(), "allow" | "approve" | "yes" | "confirm" | "ok" | "accept")
}

pub fn to_notice(prompt: &AgentPromptWire) -> PopupKind {
    PopupKind::Notice {
        icon: "✦".into(),
        title: format!("{} — {}", prompt.agent, prompt.title),
        body: prompt.detail.clone(),
    }
}

fn flag_val(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_approval_choices_correctly() {
        assert!(is_approved_choice(0, "Allow"));
        assert!(is_approved_choice(1, "Approve"));
        assert!(!is_approved_choice(1, "Deny"));
        assert!(!is_approved_choice(0, "Cancel"));
    }
}
