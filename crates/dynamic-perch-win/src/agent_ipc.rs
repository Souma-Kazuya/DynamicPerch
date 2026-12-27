//! Localhost TCP IPC & CLI agent hook adapters for Windows (Claude, Cursor, Gemini, Codex, Grokbot).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const AGENT_IPC_ADDR: &str = "127.0.0.1:47471";
const MAX_AGENT_IPC_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentPromptWire {
    pub agent: String,
    pub title: String,
    pub detail: String,
    pub options: Vec<String>,
    #[serde(default)]
    pub token: String,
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
    pub reply_tx: Option<Sender<AgentReplyWire>>,
}

fn load_or_create_ipc_token() -> String {
    let path = dynamic_perch_core::config::data_dir().join("agent-ipc.token");
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let trimmed = existing.trim().to_string();
        if trimmed.len() >= 16 {
            return trimmed;
        }
    }
    let tok = dynamic_perch_core::crypto::generate_hex_token(16);
    let _ = std::fs::write(&path, &tok);
    tok
}

pub fn start_server<F>(on_request: F)
where
    F: Fn(PendingAgentRequest) + Send + Sync + 'static,
{
    let cb = std::sync::Arc::new(on_request);
    let expected_token = std::sync::Arc::new(load_or_create_ipc_token());
    std::thread::spawn(move || {
        let Ok(listener) = TcpListener::bind(AGENT_IPC_ADDR) else {
            return;
        };
        for stream in listener.incoming().flatten() {
            let cb = cb.clone();
            let tok = expected_token.clone();
            std::thread::spawn(move || handle_client(stream, cb, &tok));
        }
    });
}

fn handle_client<F>(mut stream: TcpStream, on_request: std::sync::Arc<F>, expected_token: &str)
where
    F: Fn(PendingAgentRequest) + Send + Sync + 'static,
{
    let Ok(cloned) = stream.try_clone() else { return };
    let mut reader = BufReader::new(cloned.take(MAX_AGENT_IPC_BYTES));
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let Ok(prompt) = serde_json::from_str::<AgentPromptWire>(line.trim()) else {
        return;
    };
    if !dynamic_perch_core::crypto::constant_time_eq(prompt.token.as_bytes(), expected_token.as_bytes()) {
        return;
    }
    let (rtx, rrx) = std::sync::mpsc::channel::<AgentReplyWire>();
    on_request(PendingAgentRequest {
        prompt,
        reply_tx: Some(rtx),
    });
    if let Ok(reply) = rrx.recv()
        && let Ok(json) = serde_json::to_string(&reply)
    {
        let _ = writeln!(stream, "{json}");
        let _ = stream.flush();
    }
}

pub fn ask_daemon(mut wire: AgentPromptWire, timeout_secs: Option<u64>) -> Result<AgentReplyWire, i32> {
    if wire.token.is_empty() {
        wire.token = load_or_create_ipc_token();
    }
    let mut stream = TcpStream::connect(AGENT_IPC_ADDR).map_err(|_| 2)?;
    if let Some(secs) = timeout_secs {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(secs.max(1))));
    }
    let payload = serde_json::to_string(&wire).map_err(|_| 2)?;
    stream.write_all(payload.as_bytes()).map_err(|_| 2)?;
    stream.write_all(b"\n").map_err(|_| 2)?;
    stream.flush().map_err(|_| 2)?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|_| 2)?;
    serde_json::from_str::<AgentReplyWire>(line.trim()).map_err(|_| 2)
}

pub fn arg_value<'a>(args: &'a [String], key: &str) -> Option<&'a str> {
    args.windows(2).find(|w| w[0] == key).map(|w| w[1].as_str())
}

pub fn is_approved_choice(choice: &str, _index: usize) -> bool {
    let low = choice.trim().to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    if ["deny", "reject", "no", "cancel", "block", "abort", "skip", "decline", "dismiss"]
        .iter()
        .any(|k| low == *k || low.split_whitespace().any(|w| w == *k))
    {
        return false;
    }
    matches!(
        low.as_str(),
        "allow" | "approve" | "yes" | "ok" | "accept" | "continue" | "confirm"
    )
}

pub fn send_ask_cli(args: &[String]) -> i32 {
    let title = arg_value(args, "--ask").unwrap_or("Confirm Action").to_string();
    let detail = arg_value(args, "--detail").unwrap_or("").to_string();
    let agent = arg_value(args, "--agent").unwrap_or("Agent").to_string();
    let opts: Vec<String> = arg_value(args, "--options")
        .unwrap_or("Allow,Deny")
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let wire = AgentPromptWire {
        agent,
        title,
        detail,
        options: if opts.is_empty() { vec!["Allow".into(), "Deny".into()] } else { opts },
        token: String::new(),
    };
    match ask_daemon(wire, Some(300)) {
        Ok(rep) => {
            println!("{}", rep.choice);
            if rep.approved { 0 } else { 1 }
        }
        Err(c) => c,
    }
}

pub fn send_notify_cli(args: &[String]) -> i32 {
    let title = arg_value(args, "--notify").unwrap_or("Agent Notice").to_string();
    let detail = arg_value(args, "--detail").unwrap_or("").to_string();
    let agent = arg_value(args, "--agent").unwrap_or("Agent").to_string();
    let wire = AgentPromptWire {
        agent,
        title,
        detail,
        options: Vec::new(),
        token: load_or_create_ipc_token(),
    };
    let Ok(mut stream) = TcpStream::connect(AGENT_IPC_ADDR) else { return 2 };
    if let Ok(payload) = serde_json::to_string(&wire) {
        let _ = writeln!(stream, "{payload}");
    }
    0
}

pub fn run_hook_cli(args: &[String]) -> i32 {
    let kind = arg_value(args, "--hook").unwrap_or("generic").to_ascii_lowercase();
    let mut raw = String::new();
    let _ = std::io::stdin().read_to_string(&mut raw);
    let parsed: Value = serde_json::from_str(raw.trim()).unwrap_or(Value::Null);
    let tool = parsed.get("tool_name").and_then(|v| v.as_str()).unwrap_or("Tool Action");
    let wire = AgentPromptWire {
        agent: match kind.as_str() {
            "claude" => "Claude Code",
            "cursor" => "Cursor",
            "gemini" => "Gemini",
            _ => "Agent",
        }.into(),
        title: format!("Allow {tool}?"),
        detail: raw.chars().take(160).collect(),
        options: vec!["Allow".into(), "Deny".into()],
        token: String::new(),
    };
    match ask_daemon(wire, Some(300)) {
        Ok(rep) => {
            if kind == "cursor" {
                println!("{}", json!({ "permission": if rep.approved { "allow" } else { "deny" } }));
            } else {
                println!("{}", json!({ "decision": if rep.approved { "allow" } else { "deny" } }));
            }
            if rep.approved { 0 } else { 1 }
        }
        Err(_) => {
            if kind == "cursor" {
                println!("{}", json!({ "permission": "deny" }));
            } else {
                println!("{}", json!({ "decision": "deny" }));
            }
            2
        }
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn install_agent_hooks() -> String {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "dynamic-perch-win".into());
    let home = home_dir();
    let mut notes = Vec::new();
    for (rel, kind) in [
        (".claude/settings.json", "claude"),
        (".cursor/hooks.json", "cursor"),
        (".gemini/settings.json", "gemini"),
    ] {
        let p = home.join(rel);
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut root = std::fs::read_to_string(&p)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .unwrap_or_else(|| json!({}));
        root["dynamicPerchHook"] = json!(format!("\"{exe}\" --hook {kind}"));
        if let Ok(pretty) = serde_json::to_string_pretty(&root) {
            if std::fs::write(&p, pretty).is_ok() {
                notes.push(format!("Configured {}", p.display()));
            }
        }
    }
    if notes.is_empty() {
        "No hooks written".into()
    } else {
        notes.join("; ")
    }
}

pub fn uninstall_agent_hooks() -> String {
    let home = home_dir();
    for rel in [".claude/settings.json", ".cursor/hooks.json", ".gemini/settings.json"] {
        let p = home.join(rel);
        if let Ok(txt) = std::fs::read_to_string(&p) {
            if let Ok(mut v) = serde_json::from_str::<Value>(&txt) {
                if let Some(obj) = v.as_object_mut() {
                    obj.remove("dynamicPerchHook");
                    if let Ok(pretty) = serde_json::to_string_pretty(&v) {
                        let _ = std::fs::write(&p, pretty);
                    }
                }
            }
        }
    }
    "Removed Dynamic Perch hook markers".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_classification_never_defaults_allow() {
        assert!(is_approved_choice("Allow", 0));
        assert!(is_approved_choice("Approve", 1));
        assert!(!is_approved_choice("Block Command", 0));
        assert!(!is_approved_choice("Inspect Only", 0));
        assert!(!is_approved_choice("Deny", 1));
    }
}
