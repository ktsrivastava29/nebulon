//! Local control server used by the `nebulon` CLI and Claude Code hooks.
//!
//! Transport: TCP on 127.0.0.1 (random port), one JSON request line per
//! connection, one JSON response line. Every request must carry the random
//! token, which is only handed to Nebulon's own child processes (env) and
//! written to `control.json` in the user's private data dir.
//! Plain TCP keeps it identical on all three OSes with zero dependencies.

use crate::core::{Core, NewSession};
use crate::model::{new_id, PermissionMode, SessionKind};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

pub fn start(core: Arc<Core>) -> Result<(u16, String)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let token = new_id().replace('-', "");
    let info = json!({ "port": port, "token": token, "pid": std::process::id() });
    crate::store::write_atomic(&core.data_dir.join("control.json"), info.to_string().as_bytes())?;
    core.set_control(port, token.clone());
    let tok = token.clone();
    std::thread::Builder::new().name("nebulon-control".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let core = core.clone();
            let tok = tok.clone();
            std::thread::spawn(move || handle(&core, stream, &tok));
        }
    })?;
    Ok((port, token))
}

fn handle(core: &Arc<Core>, stream: TcpStream, token: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut line = String::new();
    let Ok(read_half) = stream.try_clone() else { return };
    if BufReader::new(read_half.take(8 * 1024 * 1024)).read_line(&mut line).is_err() {
        return;
    }
    let resp = match serde_json::from_str::<Value>(&line) {
        Ok(req) if ct_eq(req.get("token").and_then(|t| t.as_str()).unwrap_or(""), token) => match dispatch(core, &req) {
            Ok(v) => json!({ "ok": true, "data": v }),
            Err(e) => json!({ "ok": false, "error": format!("{e:#}") }),
        },
        Ok(_) => json!({ "ok": false, "error": "unauthorized" }),
        Err(e) => json!({ "ok": false, "error": format!("bad request: {e}") }),
    };
    let mut w = stream;
    let _ = w.write_all(format!("{resp}\n").as_bytes());
}

fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn s<'a>(req: &'a Value, k: &str) -> Option<&'a str> {
    req.get(k).and_then(|v| v.as_str()).filter(|v| !v.is_empty())
}

fn dispatch(core: &Arc<Core>, req: &Value) -> Result<Value> {
    let caller = s(req, "caller");
    let target = |k: &str| -> Result<String> {
        let q = s(req, k).ok_or_else(|| anyhow!("missing '{k}'"))?;
        core.find_session(q, caller)
    };
    Ok(match s(req, "cmd").unwrap_or("") {
        "ping" => json!("pong"),
        "hook" => {
            if let (Some(id), Some(ev)) = (s(req, "session"), s(req, "event")) {
                core.hook(id, ev, req.get("payload").unwrap_or(&Value::Null));
            }
            Value::Null
        }
        "list" => serde_json::to_value(core.list())?,
        "status" => serde_json::to_value(core.status(&target("target")?))?,
        "read" => {
            let lines = req.get("lines").and_then(|v| v.as_u64()).unwrap_or(60) as usize;
            json!(core.read_screen(&target("target")?, lines)?)
        }
        "send" => {
            let id = target("target")?;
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
            core.start_session(&target("target")?, false)?;
            Value::Null
        }
        "stop" => {
            core.stop_session(&target("target")?);
            Value::Null
        }
        "restart" => {
            core.restart_session(&target("target")?, false)?;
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
    // Safety: a session can never spawn a peer with more privilege than itself.
    if mode == Some(PermissionMode::Dangerous) {
        let parent_mode = parent.map(|p| {
            let cl = p.cluster_id.as_ref().and_then(|c| ws.cluster(c));
            crate::claude::resolve(p, cl, &ws.settings).mode
        });
        if parent_mode != Some(PermissionMode::Dangerous) {
            bail!("only a skip-permissions session may spawn a skip-permissions peer");
        }
    }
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
    let cwd = s(req, "cwd").map(String::from).or_else(|| parent.map(|p| p.cwd.clone())).unwrap_or_default();
    // Without a cluster, a spawned peer lands in the caller's group.
    let group_id = if cluster_id.is_none() { parent.and_then(|p| p.group_id.clone()) } else { None };
    let spec = core.create_session(NewSession {
        name: s(req, "name").unwrap_or("").to_string(),
        cwd,
        cluster_id,
        group_id,
        kind: if s(req, "kind") == Some("shell") || s(req, "shellCmd").is_some() { SessionKind::Shell } else { SessionKind::Claude },
        role: s(req, "role").map(String::from),
        model: s(req, "model").map(String::from),
        permission_mode: mode,
        effort: s(req, "effort").map(String::from),
        initial_prompt: s(req, "prompt").map(String::from),
        shell: s(req, "shellCmd").map(String::from),
        isolate: req.get("isolate").and_then(|v| v.as_bool()).unwrap_or(false),
        start: true,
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
