//! Headless end-to-end tests of the Nebulon core: real PTYs, real files,
//! real control socket. No GUI required.

use nebulon_lib::control;
use nebulon_lib::core::{Core, CoreEvent, EventSink, NewSession, Status};
use nebulon_lib::model::*;
use parking_lot::Mutex;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Sink(Mutex<Vec<(String, Status)>>);
impl EventSink for Sink {
    fn emit(&self, ev: CoreEvent) {
        if let CoreEvent::Status { id, info } = ev {
            self.0.lock().push((id, info.status));
        }
    }
}

fn wait_until(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(secs), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn collector(core: &Core, id: &str) -> Arc<Mutex<Vec<u8>>> {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let b = buf.clone();
    core.attach(id, Box::new(move |d: &[u8]| {
        b.lock().extend_from_slice(d);
        true
    }))
    .unwrap();
    buf
}

fn text(b: &Arc<Mutex<Vec<u8>>>) -> String {
    String::from_utf8_lossy(&b.lock()).into_owned()
}

/// A shell that prints a marker and exits.
fn echo_shell(marker: &str) -> String {
    if cfg!(windows) { format!("cmd.exe /d /c echo {marker}") } else { format!("/bin/sh -c echo\u{20}{marker}") }
}

#[test]
fn shell_session_output_persists_across_restart() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let id;
    {
        let core = Core::new(data.path().to_path_buf(), Arc::new(Sink::default())).unwrap();
        let c = core.create_cluster("Backend 🚀  (exact name)");
        let spec = core
            .create_session(NewSession {
                name: "  builder · one  ".into(),
                cwd: work.path().to_string_lossy().into(),
                cluster_id: Some(c.id.clone()),
                kind: SessionKind::Shell,
                shell: Some(if cfg!(windows) { echo_shell("NEBULON_MARK_1") } else { "/bin/sh".into() }),
                ..Default::default()
            })
            .unwrap();
        id = spec.id.clone();
        let out = collector(&core, &id);
        core.start_session(&id, false).unwrap();
        if !cfg!(windows) {
            core.write_input(&id, b"echo NEBULON_MARK_1; exit 0\n").unwrap();
        }
        wait_until("marker output", 20, || text(&out).contains("NEBULON_MARK_1"));
        wait_until("exit", 20, || matches!(core.status(&id).status, Status::Exited | Status::Errored));
        core.set_ui(UiState { view: Some(ViewRef::Cluster { id: c.id.clone() }), sidebar_width: 333, sidebar_hidden: false, ..Default::default() });
        core.shutdown();
    }
    // "Reboot": brand new core over the same data dir.
    let core = Core::new(data.path().to_path_buf(), Arc::new(Sink::default())).unwrap();
    let ws = core.workspace();
    assert_eq!(ws.clusters[0].name, "Backend 🚀  (exact name)");
    assert_eq!(ws.sessions[0].name, "  builder · one  ", "names preserved verbatim");
    assert_eq!(ws.ui.sidebar_width, 333);
    assert!(matches!(ws.ui.view, Some(ViewRef::Cluster { .. })));
    let out = collector(&core, &id);
    assert!(text(&out).contains("NEBULON_MARK_1"), "history replayed after restart");
    let screen = core.read_screen(&id, 50).unwrap();
    assert!(screen.contains("NEBULON_MARK_1"), "rendered screen text: {screen}");
}

#[test]
fn control_server_hooks_and_peers() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let core = Core::new(data.path().to_path_buf(), Arc::new(Sink::default())).unwrap();
    let (port, token) = control::start(core.clone()).unwrap();
    let interactive = if cfg!(windows) { "cmd.exe /d /q" } else { "/bin/sh" };
    let mk = |name: &str| {
        core.create_session(NewSession {
            name: name.into(),
            cwd: work.path().to_string_lossy().into(),
            kind: SessionKind::Shell,
            shell: Some(interactive.into()),
            start: true,
            ..Default::default()
        })
        .unwrap()
    };
    let a = mk("Builder");
    let b = mk("tester");
    let out_b = collector(&core, &b.id);
    let t = Duration::from_secs(5);

    // bad token rejected
    assert!(control::request(port, "nope", json!({"cmd":"list"}), t).is_err());

    let list = control::request(port, &token, json!({"cmd":"list"}), t).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 2);

    // send by case-insensitive name; the shell echoes the command back
    control::request(port, &token, json!({"cmd":"send","target":"TESTER","text":"echo PEER_MSG_42","caller":a.id}), t).unwrap();
    wait_until("peer message delivered", 15, || text(&out_b).contains("PEER_MSG_42"));
    let read = control::request(port, &token, json!({"cmd":"read","target":"tester","lines":20}), t).unwrap();
    assert!(read.as_str().unwrap().contains("PEER_MSG_42"));

    // hooks drive exact status
    control::request(port, &token, json!({"cmd":"hook","session":a.id,"event":"UserPromptSubmit"}), t).unwrap();
    assert_eq!(core.status(&a.id).status, Status::Working);
    control::request(port, &token, json!({"cmd":"hook","session":a.id,"event":"Notification","payload":{"notification_type":"permission_prompt","message":"Claude needs permission"}}), t).unwrap();
    let st = core.status(&a.id);
    assert_eq!(st.status, Status::Waiting);
    assert_eq!(st.detail.as_deref(), Some("Claude needs permission"));
    let new_cid = new_id();
    control::request(port, &token, json!({"cmd":"hook","session":a.id,"event":"SessionStart","payload":{"session_id":new_cid}}), t).unwrap();
    assert_eq!(core.workspace().session(&a.id).unwrap().claude_session_id.as_deref(), Some(new_cid.as_str()));
    control::request(port, &token, json!({"cmd":"hook","session":a.id,"event":"Stop"}), t).unwrap();
    assert_eq!(core.status(&a.id).status, Status::Idle);

    // --- authorization: the caller is whoever owns the token ---
    // A normal-mode Claude session (not started: it only needs a token).
    let low = core
        .create_session(NewSession { name: "lowpriv".into(), cwd: work.path().to_string_lossy().into(), start: false, ..Default::default() })
        .unwrap();
    let low_tok = core.session_token(&low.id);
    assert_ne!(low_tok, token, "sessions never get the master token");
    let denied = |req: serde_json::Value, what: &str| {
        let err = control::request(port, &low_tok, req, t).unwrap_err().to_string();
        assert!(err.contains("permission denied"), "{what}: {err}");
    };
    // spawning anything more powerful is refused, however it is asked for
    denied(json!({"cmd":"spawn","name":"x","mode":"dangerous"}), "explicit dangerous");
    denied(json!({"cmd":"spawn","name":"x","kind":"shell"}), "shell");
    denied(json!({"cmd":"spawn","name":"x","shellCmd":"calc.exe"}), "shell command");
    denied(json!({"cmd":"spawn","name":"x","mode":"auto"}), "auto");
    let danger_cluster = core.create_cluster("Danger");
    core.mutate(|w| w.settings.allow_dangerous = true);
    core.update_cluster(Cluster { permission_mode: Some(PermissionMode::Dangerous), ..danger_cluster.clone() }).unwrap();
    core.mutate(|w| w.settings.allow_dangerous = false);
    denied(json!({"cmd":"spawn","name":"x","cluster":"Danger"}), "inherited from cluster");
    // claiming to be a more powerful session changes nothing
    denied(json!({"cmd":"spawn","name":"x","mode":"dangerous","caller":a.id}), "spoofed caller");
    // driving a more powerful session (a shell) is refused
    denied(json!({"cmd":"send","target":"tester","text":"echo PWNED"}), "send to shell");
    denied(json!({"cmd":"send","target":"tester","text":"x","raw":true}), "raw keys to shell");
    denied(json!({"cmd":"restart","target":"tester"}), "restart shell");
    denied(json!({"cmd":"stop","target":"tester"}), "stop shell");
    // reading and listing stay allowed
    control::request(port, &low_tok, json!({"cmd":"list"}), t).unwrap();
    // a session can only report its own hook status
    control::request(port, &low_tok, json!({"cmd":"hook","session":a.id,"event":"UserPromptSubmit"}), t).unwrap();
    assert_eq!(core.status(&a.id).status, Status::Idle, "hook for another session was applied");
    // stale or made-up tokens are rejected
    assert!(control::request(port, &format!("{low_tok}x"), json!({"cmd":"list"}), t).is_err());
    // the user (master token) is not limited by session privileges, only by the Safety lock
    let err = control::request(port, &token, json!({"cmd":"spawn","name":"x","mode":"dangerous"}), t).unwrap_err().to_string();
    assert!(err.contains("locked"), "user hits only the Safety lock: {err}");

    // forward: builder screen -> tester as a fenced block
    core.forward(&a.id, &b.id, Some("RESULT_LINE".into()), 10, None, false).unwrap();
    wait_until("forwarded paste", 15, || text(&out_b).contains("RESULT_LINE"));

    // overlapping folders are flagged only for Claude sessions
    assert!(core.snapshot().conflicts.is_empty());
    core.stop_session(&a.id);
    core.stop_session(&b.id);
    wait_until("stopped", 15, || core.status(&a.id).status == Status::Stopped && core.status(&b.id).status == Status::Stopped);
    assert!(!core.workspace().session(&a.id).unwrap().was_running, "user stop clears restore flag");
}

#[test]
fn dangerous_mode_is_guarded() {
    let data = tempfile::tempdir().unwrap();
    let core = Core::new(data.path().to_path_buf(), Arc::new(Sink::default())).unwrap();
    let r = core.create_session(NewSession { permission_mode: Some(PermissionMode::Dangerous), ..Default::default() });
    assert!(r.unwrap_err().to_string().contains("locked"));
    let mut s = core.workspace().settings;
    s.allow_dangerous = true;
    core.update_settings(s);
    let r = core.create_session(NewSession { permission_mode: Some(PermissionMode::Dangerous), ..Default::default() });
    assert_eq!(r.is_ok(), !core.env.is_root);
}

#[test]
fn adopting_a_conversation_is_validated() {
    let data = tempfile::tempdir().unwrap();
    let core = Core::new(data.path().to_path_buf(), Arc::new(Sink::default())).unwrap();
    let new = |id: &str, kind: SessionKind| NewSession { resume_id: Some(id.into()), kind, start: false, ..Default::default() };
    // not a uuid / no such transcript / shell sessions can't resume
    for id in ["../../etc/passwd", "00000000-0000-4000-8000-000000000000"] {
        let err = core.create_session(new(id, SessionKind::Claude)).unwrap_err().to_string();
        assert!(err.contains("not found"), "{id}: {err}");
    }
    let err = core.create_session(new("00000000-0000-4000-8000-000000000000", SessionKind::Shell)).unwrap_err().to_string();
    assert!(err.contains("only a Claude session"), "{err}");
    // a blank id is just a normal new session
    assert!(core.create_session(new("  ", SessionKind::Claude)).unwrap().claude_session_id.is_none());
}

/// Fake `claude` that records its args, fails on `--resume`, else stays alive.
fn fake_claude(dir: &Path) -> String {
    let log = dir.join("args.log");
    if cfg!(windows) {
        let p = dir.join("fake-claude.cmd");
        std::fs::write(
            &p,
            format!(
                "@echo off\r\necho %* >> \"{}\"\r\nif \"%1\"==\"--resume\" (echo No conversation found & exit /b 1)\r\necho FAKE_CLAUDE_READY\r\nping -n 30 127.0.0.1 >nul\r\n",
                log.display()
            ),
        )
        .unwrap();
        p.to_string_lossy().into()
    } else {
        let p = dir.join("fake-claude");
        std::fs::write(
            &p,
            format!(
                "#!/bin/sh\necho \"$@\" >> '{}'\nif [ \"$1\" = \"--resume\" ]; then echo 'No conversation found'; exit 1; fi\necho FAKE_CLAUDE_READY\nsleep 30\n",
                log.display()
            ),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        p.to_string_lossy().into()
    }
}

#[test]
fn failed_resume_falls_back_to_fresh_conversation() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let cfg = tempfile::tempdir().unwrap();
    std::env::set_var("CLAUDE_CONFIG_DIR", cfg.path());
    let core = Core::new(data.path().to_path_buf(), Arc::new(Sink::default())).unwrap();
    let mut s = core.workspace().settings;
    s.claude_command = fake_claude(work.path());
    s.peer_awareness = false;
    core.update_settings(s);
    let spec = core
        .create_session(NewSession {
            name: "tester".into(),
            cwd: work.path().to_string_lossy().into(),
            role: Some("tester".into()),
            ..Default::default()
        })
        .unwrap();
    // Pretend a previous run left a transcript (so Nebulon attempts --resume).
    let old = new_id();
    core.mutate(|ws| ws.session_mut(&spec.id).unwrap().claude_session_id = Some(old.clone()));
    let proj = cfg.path().join("projects").join("x");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join(format!("{old}.jsonl")), "{}").unwrap();

    let out = collector(&core, &spec.id);
    core.start_session(&spec.id, false).unwrap();
    wait_until("fallback started fresh claude", 30, || text(&out).contains("FAKE_CLAUDE_READY"));
    let log = std::fs::read_to_string(work.path().join("args.log")).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert!(lines[0].contains("--resume") && lines[0].contains(&old), "first try resumes: {log}");
    assert!(lines[1].contains("--session-id"), "then fresh: {log}");
    assert!(lines[1].contains("--model=haiku") && lines[1].contains("--effort=low"), "role routing applied: {log}");
    assert!(lines[1].contains("--name=tester"), "{log}");
    assert!(text(&out).contains("starting a fresh one"));
    let cid = core.workspace().session(&spec.id).unwrap().claude_session_id.clone().unwrap();
    assert_ne!(cid, old, "new conversation id persisted for the next restore");
    core.shutdown();
    std::env::remove_var("CLAUDE_CONFIG_DIR");
}

#[test]
fn groups_organize_clusters_and_sessions_and_persist() {
    let data = tempfile::tempdir().unwrap();
    let core = Core::new(data.path().to_path_buf(), Arc::new(Sink::default())).unwrap();
    let g = core.create_group("Payments revamp");
    let c = core.create_cluster("API");
    core.set_cluster_group(&c.id, Some(g.id.clone()));
    let loose = core.create_session(NewSession { name: "notes".into(), group_id: Some(g.id.clone()), kind: SessionKind::Shell, ..Default::default() }).unwrap();
    let other = core.create_session(NewSession { name: "scratch".into(), kind: SessionKind::Shell, ..Default::default() }).unwrap();
    core.set_session_group(&other.id, Some(g.id.clone()), None);
    let ws = core.workspace();
    assert_eq!(ws.cluster(&c.id).unwrap().group_id.as_deref(), Some(g.id.as_str()));
    assert_eq!(ws.sessions.iter().find(|s| s.id == loose.id).unwrap().group_id.as_deref(), Some(g.id.as_str()));
    // Moving a session into a cluster hands its grouping to the cluster.
    core.move_session(&other.id, Some(c.id.clone()), None);
    let ws = core.workspace();
    let s = ws.sessions.iter().find(|s| s.id == other.id).unwrap();
    assert_eq!((s.cluster_id.as_deref(), s.group_id.as_deref()), (Some(c.id.as_str()), None));
    // Survives a restart with names verbatim.
    core.save_now();
    drop(core);
    let core = Core::new(data.path().to_path_buf(), Arc::new(Sink::default())).unwrap();
    assert_eq!(core.workspace().groups[0].name, "Payments revamp");
    // Deleting the group keeps its contents, just ungrouped.
    core.delete_group(&g.id);
    let ws = core.workspace();
    assert!(ws.groups.is_empty());
    assert_eq!(ws.cluster(&c.id).unwrap().group_id, None);
    assert!(ws.sessions.iter().all(|s| s.group_id.is_none()));
    assert_eq!(ws.sessions.len(), 2);
}
