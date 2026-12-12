//! Local control server used by the `nebulon` CLI and Claude Code hooks.
//!
//! Transport: TCP on 127.0.0.1 (random port), one JSON request line per
//! connection, one JSON response line. Every request must carry the random
//! token, which is only handed to Nebulon's own child processes (env) and
//! written to `control.json` in the user's private data dir.
//! Plain TCP keeps it identical on all three OSes with zero dependencies.

use crate::core::{Core, NewSession, Status};
use crate::model::{new_id, PermissionMode, SessionKind, SessionSpec};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Most simultaneous control connections; more are refused.
const MAX_CONNECTIONS: usize = 32;
/// Largest accepted request line.
const MAX_REQUEST: u64 = 1024 * 1024;

pub fn start(core: Arc<Core>) -> Result<(u16, String)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let token = new_id().replace('-', "");
    let info = json!({ "port": port, "token": token, "pid": std::process::id() });
    crate::store::write_atomic(&core.data_dir.join("control.json"), info.to_string().as_bytes())?;
    core.set_control(port, token.clone());
    let active = Arc::new(AtomicUsize::new(0));
    std::thread::Builder::new().name("nebulon-control".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            if active.load(Ordering::Acquire) >= MAX_CONNECTIONS {
                drop(stream);
                continue;
            }
            active.fetch_add(1, Ordering::AcqRel);
            let core = core.clone();
            let active = active.clone();
            std::thread::spawn(move || {
                handle(&core, stream);
                active.fetch_sub(1, Ordering::AcqRel);
            });
        }
    })?;
    Ok((port, token))
}

fn handle(core: &Arc<Core>, stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let mut line = String::new();
    let Ok(read_half) = stream.try_clone() else { return };
    if BufReader::new(read_half.take(MAX_REQUEST)).read_line(&mut line).is_err() {
        return;
    }
    let resp = match serde_json::from_str::<Value>(&line) {
        Ok(req) => match core.token_owner(req.get("token").and_then(|t| t.as_str()).unwrap_or("")) {
            Some(caller) => match dispatch(core, &req, caller.as_deref()) {
                Ok(v) => json!({ "ok": true, "data": v }),
                Err(e) => json!({ "ok": false, "error": format!("{e:#}") }),
            },
            None => json!({ "ok": false, "error": "unauthorized" }),
        },
        Err(e) => json!({ "ok": false, "error": format!("bad request: {e}") }),
    };
    let mut w = stream;
    let _ = w.write_all(format!("{resp}\n").as_bytes());
}

pub fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn s<'a>(req: &'a Value, k: &str) -> Option<&'a str> {
    req.get(k).and_then(|v| v.as_str()).filter(|v| !v.is_empty())
}

/// May `caller` (a session, or `None` for the user) act on `target`?
/// A session can never drive a session that could do more than itself, and
/// only an unrestricted session may answer another session's prompts.
fn authorize(core: &Core, caller: Option<&str>, target: &str, answering: bool) -> Result<()> {
    let Some(c) = caller else { return Ok(()) };
    if c == target {
        return Ok(());
    }
    let (mine, theirs) = (core.privilege(c), core.privilege(target));
    let name = |id: &str| core.workspace().session(id).map(|s| s.name.clone()).unwrap_or_else(|| id.to_string());
    if theirs > mine {
        bail!(
            "permission denied: \"{}\" has more permissions than \"{}\" (a session can only control sessions with the same or fewer permissions)",
            name(target),
            name(c)
        );
    }
    if answering && mine < 3 && core.status(target).status == Status::Waiting {
        bail!("permission denied: \"{}\" is waiting for a decision; only you can answer it", name(target));
    }
    Ok(())
}

/// `caller` is derived from the token: `None` = the user (master token),
/// `Some(id)` = the session that token was issued to. Nothing in the
/// request can change who the caller is.
fn dispatch(core: &Arc<Core>, req: &Value, caller: Option<&str>) -> Result<Value> {
    let target = |k: &str| -> Result<String> {
        let q = s(req, k).ok_or_else(|| anyhow!("missing '{k}'"))?;
        core.find_session(q, caller)
    };
    Ok(match s(req, "cmd").unwrap_or("") {
        "ping" => json!("pong"),
        "hook" => {
            // A session may only report its own status.
            let id = caller.map(String::from).or_else(|| s(req, "session").map(String::from));
            if let (Some(id), Some(ev)) = (id, s(req, "event")) {
                core.hook(&id, ev, req.get("payload").unwrap_or(&Value::Null));
            }
            Value::Null
        }
        "list" => serde_json::to_value(core.list())?,
        "status" => serde_json::to_value(core.status(&target("target")?))?,
        "read" => {
            let lines = req.get("lines").and_then(|v| v.as_u64()).unwrap_or(60).min(5000) as usize;
            json!(core.read_screen(&target("target")?, lines)?)
        }
        "send" => {
            let id = target("target")?;
            authorize(core, caller, &id, true)?;
            let text = s(req, "text").ok_or_else(|| anyhow!("missing 'text'"))?;
            let submit = req.get("submit").and_then(|v| v.as_bool()).unwrap_or(true);
            if req.get("raw").and_then(|v| v.as_bool()) == Some(true) {
                core.write_input(&id, text.as_bytes())?;
            } else {
                core.send_text(&id, text, submit)?;
            }
            Value::Null
        }
        "start" => {
            let id = target("target")?;
            authorize(core, caller, &id, false)?;
            core.start_session(&id, false)?;
            Value::Null
        }
        "stop" => {
            let id = target("target")?;
            authorize(core, caller, &id, false)?;
            core.stop_session(&id);
            Value::Null
        }
        "restart" => {
            let id = target("target")?;
            authorize(core, caller, &id, false)?;
            core.restart_session(&id, false)?;
            Value::Null
        }
        "spawn" => spawn(core, req, caller)?,
        other => bail!("unknown command '{other}'"),
    })
}

fn spawn(core: &Arc<Core>, req: &Value, caller: Option<&str>) -> Result<Value> {
    let ws = core.workspace();
    let parent = caller.and_then(|c| ws.session(c));
    let mode = match s(req, "mode") {
        None => None,
        Some("normal") => Some(PermissionMode::Normal),
        Some("auto") => Some(PermissionMode::Auto),
        Some("dangerous") | Some("skip") => Some(PermissionMode::Dangerous),
        Some(m) => bail!("unknown mode '{m}' (normal|auto|dangerous)"),
    };
    let cluster_id = match s(req, "cluster") {
        Some(name) => Some(
            ws.clusters
                .iter()
                .find(|c| c.id == name || c.name.eq_ignore_ascii_case(name))
                .map(|c| c.id.clone())
                .unwrap_or_else(|| core.create_cluster(name).id),
        ),
        None => parent.and_then(|p| p.cluster_id.clone()),
    };
    let kind = if s(req, "kind") == Some("shell") || s(req, "shellCmd").is_some() { SessionKind::Shell } else { SessionKind::Claude };
    let role = s(req, "role").map(String::from);
    let model = s(req, "model").map(String::from);
    // Safety: a session can never spawn a peer that could do more than itself.
    // Judge the new session by its *resolved* mode (cluster, role and default
    // included), and treat a plain shell as unrestricted.
    if let Some(c) = caller {
        let ws = core.workspace();
        let probe = SessionSpec { kind, role: role.clone(), model: model.clone(), permission_mode: mode, cluster_id: cluster_id.clone(), ..Default::default() };
        let cl = probe.cluster_id.as_ref().and_then(|id| ws.cluster(id));
        let new_priv = if kind == SessionKind::Shell { 3 } else { crate::core::privilege_of(crate::claude::resolve(&probe, cl, &ws.settings).mode) };
        if new_priv > core.privilege(c) {
            bail!("permission denied: a session can't start a peer with more permissions than itself (shell sessions and skip-permissions need you to start them)");
        }
    }
    let cwd = s(req, "cwd").map(String::from).or_else(|| parent.map(|p| p.cwd.clone())).unwrap_or_default();
    // Without a cluster, a spawned peer lands in the caller's group.
    let group_id = if cluster_id.is_none() { parent.and_then(|p| p.group_id.clone()) } else { None };
    let spec = core.create_session(NewSession {
        name: s(req, "name").unwrap_or("").to_string(),
        cwd,
        cluster_id,
        group_id,
        kind,
        role,
        model,
        permission_mode: mode,
        effort: s(req, "effort").map(String::from),
        initial_prompt: s(req, "prompt").map(String::from),
        shell: s(req, "shellCmd").map(String::from),
        isolate: req.get("isolate").and_then(|v| v.as_bool()).unwrap_or(false),
        start: true,
        // Peers can't attach to other conversations through the control API.
        resume_id: None,
    })?;
    Ok(json!({ "id": spec.id, "name": spec.name, "cwd": spec.cwd }))
}

/// Client side: one request, one response.
pub fn request(port: u16, token: &str, mut req: Value, timeout: Duration) -> Result<Value> {
    req["token"] = json!(token);
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, timeout.min(Duration::from_secs(3)))
        .map_err(|e| anyhow!("Nebulon is not reachable on port {port}: {e}"))?;
    stream.set_read_timeout(Some(timeout))?;
    stream.write_all(format!("{req}\n").as_bytes())?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    let v: Value = serde_json::from_str(&line).map_err(|e| anyhow!("bad response: {e}"))?;
    if v.get("ok").and_then(|o| o.as_bool()) == Some(true) {
        Ok(v.get("data").cloned().unwrap_or(Value::Null))
    } else {
        bail!("{}", v.get("error").and_then(|e| e.as_str()).unwrap_or("unknown error"))
    }
}
