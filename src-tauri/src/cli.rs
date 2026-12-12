//! `nebulon <subcommand>`: the same binary acts as a CLI so Claude sessions
//! (via their Bash tool) and Claude Code hooks can talk to the running app.

use crate::control::request;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::io::Read;
use std::time::{Duration, Instant};

const USAGE: &str = "nebulon — terminal orchestrator for parallel Claude Code sessions

USAGE
  nebulon                         launch the desktop app
  nebulon list [--json]           list sessions with status
  nebulon status <session>        status of one session (JSON)
  nebulon read <session> [--lines N]
                                  print a session's recent screen text
  nebulon send <session> [text…]  type text into a session and press Enter
        --no-submit               paste without pressing Enter
        (text omitted or '-'      read text from stdin)
  nebulon wait <session> [--until idle|waiting|exited|done] [--timeout SECS]
                                  block until the session reaches a state
  nebulon spawn --name N [--cwd DIR] [--role R] [--model M] [--effort E]
                [--mode normal|auto|dangerous] [--prompt TEXT] [--cluster NAME]
                [--shell] [--shell-cmd CMD] [--isolate]
                                  start a new session (defaults to caller's
                                  cluster and folder)
  nebulon keys <session> <key>…   press keys in a session: enter esc tab up down
                                  left right space backspace ctrl-c ctrl-d, or text
  nebulon start|stop|restart <session>

<session> is a session name (case-insensitive) or id. Inside a Nebulon
session the connection is automatic; elsewhere it uses the running app's
control.json.";

const COMMANDS: &[&str] = &[
    "hook", "list", "ls", "status", "read", "send", "keys", "wait", "spawn", "start", "stop", "restart", "help", "--help", "-h",
    "--version", "-V",
];

/// If the process was invoked as a CLI, run it and return the exit code.
pub fn maybe_run() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first()?.clone();
    if !COMMANDS.contains(&cmd.as_str()) {
        return None;
    }
    attach_console();
    if cmd == "hook" {
        hook(args.get(1).map(String::as_str).unwrap_or(""));
        return Some(0); // hooks must never fail Claude
    }
    Some(match run(&cmd, &args[1..]) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("nebulon: {e:#}");
            1
        }
    })
}

#[cfg(windows)]
fn attach_console() {
    // Release builds use the GUI subsystem; reattach to the caller's console
    // so output is visible when run interactively. Pipes work regardless.
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
}
#[cfg(not(windows))]
fn attach_console() {}

struct Conn {
    port: u16,
    token: String,
    caller: Option<String>,
}

fn conn() -> Result<Conn> {
    let caller = std::env::var("NEBULON_SESSION_ID").ok();
    if let (Ok(p), Ok(t)) = (std::env::var("NEBULON_PORT"), std::env::var("NEBULON_TOKEN")) {
        if let Ok(port) = p.parse() {
            return Ok(Conn { port, token: t, caller });
        }
    }
    let path = crate::data_dir().join("control.json");
    let v: Value = serde_json::from_slice(&std::fs::read(&path).map_err(|_| anyhow!("Nebulon doesn't appear to be running ({} missing)", path.display()))?)?;
    Ok(Conn {
        port: v["port"].as_u64().ok_or_else(|| anyhow!("bad control.json"))? as u16,
        token: v["token"].as_str().unwrap_or_default().to_string(),
        caller,
    })
}

impl Conn {
    fn call(&self, mut req: Value, timeout: Duration) -> Result<Value> {
        if let Some(c) = &self.caller {
            req["caller"] = json!(c);
        }
        request(self.port, &self.token, req, timeout)
    }
}

fn hook(event: &str) {
    let Ok(session) = std::env::var("NEBULON_SESSION_ID") else { return };
    // Tool events can carry whole files (Write content), so read generously
    // but forward only what Nebulon needs.
    let mut input = String::new();
    let _ = std::io::stdin().take(64 << 20).read_to_string(&mut input);
    let payload = slim_payload(serde_json::from_str(&input).unwrap_or(Value::Null));
    if let Ok(c) = conn() {
        let _ = c.call(json!({ "cmd": "hook", "session": session, "event": event, "payload": payload }), Duration::from_secs(2));
    }
}

/// Keep hook payloads small: drop tool input/output, keep the edited file path.
fn slim_payload(mut v: Value) -> Value {
    let Some(obj) = v.as_object_mut() else { return v };
    if let Some(input) = obj.remove("tool_input") {
        let raw = input.get("file_path").or_else(|| input.get("notebook_path")).and_then(|p| p.as_str()).unwrap_or("");
        if !raw.is_empty() {
            let p = std::path::Path::new(raw);
            let full = match obj.get("cwd").and_then(|c| c.as_str()) {
                Some(cwd) if p.is_relative() => std::path::Path::new(cwd).join(p),
                _ => p.to_path_buf(),
            };
            obj.insert("file_path".into(), json!(full.to_string_lossy()));
        }
    }
    obj.remove("tool_response");
    v
}

struct Args {
    pos: Vec<String>,
    flags: std::collections::HashMap<String, String>,
}

fn parse(args: &[String], bool_flags: &[&str]) -> Args {
    let mut pos = vec![];
    let mut flags = std::collections::HashMap::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(name) = a.strip_prefix("--") {
            if let Some((k, v)) = name.split_once('=') {
                flags.insert(k.to_string(), v.to_string());
            } else if bool_flags.contains(&name) {
                flags.insert(name.to_string(), "true".into());
            } else {
                flags.insert(name.to_string(), args.get(i + 1).cloned().unwrap_or_default());
                i += 1;
            }
        } else {
            pos.push(a.clone());
        }
        i += 1;
    }
    Args { pos, flags }
}

fn run(cmd: &str, rest: &[String]) -> Result<()> {
    let t = Duration::from_secs(15);
    match cmd {
        "help" | "--help" | "-h" => println!("{USAGE}"),
        "--version" | "-V" => println!("nebulon {}", env!("CARGO_PKG_VERSION")),
        "list" | "ls" => {
            let a = parse(rest, &["json"]);
            let v = conn()?.call(json!({ "cmd": "list" }), t)?;
            if a.flags.contains_key("json") {
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                println!("{:<22} {:<16} {:<9} {:<9} {:<10} CWD", "NAME", "CLUSTER", "STATUS", "ROLE", "MODEL");
                for s in v.as_array().cloned().unwrap_or_default() {
                    let g = |k: &str| s[k].as_str().unwrap_or("-").to_string();
                    println!("{:<22} {:<16} {:<9} {:<9} {:<10} {}", g("name"), g("cluster"), g("status"), g("role"), g("model"), g("cwd"));
                }
            }
        }
        "status" => {
            let a = parse(rest, &[]);
            let target = a.pos.first().cloned().or_else(|| std::env::var("NEBULON_SESSION_ID").ok()).ok_or_else(|| anyhow!("usage: nebulon status <session>"))?;
            let v = conn()?.call(json!({ "cmd": "status", "target": target }), t)?;
            println!("{}", serde_json::to_string_pretty(&v)?);
        }
        "read" => {
            let a = parse(rest, &[]);
            let target = a.pos.first().ok_or_else(|| anyhow!("usage: nebulon read <session> [--lines N]"))?;
            let lines: u64 = a.flags.get("lines").and_then(|l| l.parse().ok()).unwrap_or(60);
            let v = conn()?.call(json!({ "cmd": "read", "target": target, "lines": lines }), t)?;
            println!("{}", v.as_str().unwrap_or_default());
        }
        "send" => {
            let a = parse(rest, &["no-submit"]);
            let target = a.pos.first().ok_or_else(|| anyhow!("usage: nebulon send <session> [text…]"))?;
            let mut text = a.pos[1..].join(" ");
            if text.is_empty() || text == "-" {
                text.clear();
                std::io::stdin().read_to_string(&mut text)?;
            }
            if text.trim().is_empty() {
                bail!("nothing to send");
            }
            conn()?.call(json!({ "cmd": "send", "target": target, "text": text, "submit": !a.flags.contains_key("no-submit") }), t)?;
        }
        "keys" => {
            let target = rest.first().ok_or_else(|| anyhow!("usage: nebulon keys <session> <key>…"))?;
            let c = conn()?;
            for k in &rest[1..] {
                c.call(json!({ "cmd": "send", "target": target, "text": key_bytes(k), "raw": true }), t)?;
                std::thread::sleep(Duration::from_millis(120));
            }
        }
        "wait" => {
            let a = parse(rest, &[]);
            let target = a.pos.first().ok_or_else(|| anyhow!("usage: nebulon wait <session> [--until idle]"))?;
            let until = a.flags.get("until").map(String::as_str).unwrap_or("idle").to_string();
            let timeout = Duration::from_secs(a.flags.get("timeout").and_then(|s| s.parse().ok()).unwrap_or(1800));
            wait(&conn()?, target, &until, timeout)?;
        }
        "spawn" => {
            let a = parse(rest, &["shell", "isolate"]);
            let mut req = json!({ "cmd": "spawn" });
            for k in ["name", "cwd", "role", "model", "effort", "mode", "prompt", "cluster"] {
                if let Some(v) = a.flags.get(k) {
                    req[k] = json!(v);
                }
            }
            if let Some(cwd) = req.get("cwd").and_then(|v| v.as_str()).map(String::from) {
                let abs = std::fs::canonicalize(&cwd).map(|p| p.to_string_lossy().trim_start_matches(r"\\?\").to_string()).unwrap_or(cwd);
                req["cwd"] = json!(abs);
            }
            if a.flags.contains_key("shell") {
                req["kind"] = json!("shell");
            }
            if let Some(cmd) = a.flags.get("shell-cmd") {
                req["shellCmd"] = json!(cmd);
            }
            req["isolate"] = json!(a.flags.contains_key("isolate"));
            let v = conn()?.call(req, Duration::from_secs(60))?;
            println!("spawned {} ({}) in {}", v["name"].as_str().unwrap_or(""), v["id"].as_str().unwrap_or(""), v["cwd"].as_str().unwrap_or(""));
        }
        "start" | "stop" | "restart" => {
            let target = rest.first().ok_or_else(|| anyhow!("usage: nebulon {cmd} <session>"))?;
            conn()?.call(json!({ "cmd": cmd, "target": target }), Duration::from_secs(30))?;
        }
        _ => bail!("unknown command"),
    }
    Ok(())
}

fn key_bytes(k: &str) -> String {
    match k.to_ascii_lowercase().as_str() {
        "enter" | "return" => "\r".into(),
        "esc" | "escape" => "\x1b".into(),
        "tab" => "\t".into(),
        "shift-tab" => "\x1b[Z".into(),
        "up" => "\x1b[A".into(),
        "down" => "\x1b[B".into(),
        "right" => "\x1b[C".into(),
        "left" => "\x1b[D".into(),
        "space" => " ".into(),
        "backspace" => "\x7f".into(),
        "ctrl-c" => "\x03".into(),
        "ctrl-d" => "\x04".into(),
        _ => k.to_string(),
    }
}

fn wait(c: &Conn, target: &str, until: &str, timeout: Duration) -> Result<()> {
    let wanted: &[&str] = match until {
        "idle" => &["idle", "exited", "errored", "stopped"],
        "waiting" => &["waiting"],
        "exited" => &["exited", "errored", "stopped"],
        "done" => &["idle", "waiting", "exited", "errored", "stopped"],
        other => bail!("unknown state '{other}'"),
    };
    let start = Instant::now();
    let start_ms = crate::model::now_ms();
    // A state that was already true when we started only counts after a short
    // grace period: a message sent just before `wait` needs a moment to flip
    // the target to "working".
    let grace = Duration::from_secs(4);
    loop {
        let v = c.call(json!({ "cmd": "status", "target": target }), Duration::from_secs(10))?;
        let st = v["status"].as_str().unwrap_or("");
        let since = v["since"].as_u64().unwrap_or(0);
        if wanted.contains(&st) && (since >= start_ms || start.elapsed() >= grace) {
            println!("{st}");
            return Ok(());
        }
        if start.elapsed() > timeout {
            bail!("timed out after {}s (status: {st})", timeout.as_secs());
        }
        std::thread::sleep(Duration::from_millis(700));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slim_keeps_path_drops_content() {
        let big = "x".repeat(5_000_000);
        let v = json!({"tool_name":"Write","cwd":"/w","tool_input":{"file_path":"src/a.rs","content":big},"tool_response":{"ok":true}});
        let s = slim_payload(v);
        assert_eq!(s["tool_name"], "Write");
        assert_eq!(std::path::Path::new(s["file_path"].as_str().unwrap()), std::path::Path::new("/w").join("src/a.rs"));
        assert!(s.get("tool_input").is_none() && s.get("tool_response").is_none());
        assert!(s.to_string().len() < 200);
        let n = slim_payload(json!({"tool_name":"NotebookEdit","tool_input":{"notebook_path":"/n/x.ipynb"}}));
        assert_eq!(n["file_path"], "/n/x.ipynb");
        assert_eq!(slim_payload(json!({"session_id":"abc"}))["session_id"], "abc");
    }
}
