//! Nebulon core: owns the workspace, the PTY processes and their history.
//!
//! The core never depends on Tauri. The GUI (and tests) plug in through
//! [`EventSink`] for notifications and [`OutputSink`] closures for terminal
//! bytes. Sessions keep running regardless of what the UI is showing.

use crate::claude::{self, LaunchPlan, PlanInput, Resolved};
use crate::conflict;
use crate::model::*;
use crate::platform::{self, EnvInfo};
use crate::scrollback::Scrollback;
use crate::store::{LoadSource, Store};
use anyhow::{anyhow, bail, Result};
use parking_lot::Mutex;
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Bytes of history replayed into a terminal when (re)attaching.
const RESTORE_BYTES: u64 = 2 * 1024 * 1024;
/// Output within this window counts as "working" for heuristic status.
const ACTIVE_WINDOW_MS: u64 = 1500;
/// A resumed Claude that dies this fast with an error is treated as a failed resume.
const RESUME_FAIL_WINDOW: Duration = Duration::from_secs(8);

/// Status detail set when Claude ends a turn (`Stop` hook), as opposed to
/// becoming idle for other reasons (starting up, resuming).
pub const FINISHED_DETAIL: &str = "finished — ready for input";
/// Status detail when a permission box is on screen.
pub const APPROVAL_DETAIL: &str = "waiting for your approval";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Not running (never started, paused on restore, or stopped by user).
    Stopped,
    Starting,
    /// Producing output / Claude is thinking or running tools.
    Working,
    /// Claude is blocked on the user (permission prompt, question).
    Waiting,
    /// Running and ready for input.
    Idle,
    /// Process exited cleanly.
    Exited,
    /// Process failed to start or exited with an error.
    Errored,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StatusInfo {
    pub status: Status,
    pub detail: Option<String>,
    pub exit_code: Option<i32>,
    pub since: u64,
    pub running: bool,
    /// True once Claude hooks reported in (status is exact, not heuristic).
    pub hook_driven: bool,
}

impl Default for StatusInfo {
    fn default() -> Self {
        Self { status: Status::Stopped, detail: None, exit_code: None, since: now_ms(), running: false, hook_driven: false }
    }
}

pub enum CoreEvent {
    Status { id: String, info: StatusInfo },
    WorkspaceChanged,
    /// A session changed files (or ran a command that may have).
    Files { id: String, path: Option<String> },
}

pub trait EventSink: Send + Sync + 'static {
    fn emit(&self, ev: CoreEvent);
}

/// Receives terminal output; return `false` to unsubscribe.
pub type OutputSink = Box<dyn FnMut(&[u8]) -> bool + Send>;

struct Output {
    log: Scrollback,
    subs: Vec<OutputSink>,
}

struct Proc {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    gen: u64,
}

pub struct SessionRt {
    output: Mutex<Output>,
    status: Mutex<StatusInfo>,
    proc: Mutex<Option<Proc>>,
    start_lock: Mutex<()>,
    last_output: AtomicU64,
    size: Mutex<(u16, u16)>,
    gen: AtomicU64,
    stopping: AtomicBool,
    fallback_used: AtomicBool,
}

impl SessionRt {
    fn push_output(&self, data: &[u8]) {
        if data.is_empty() {
            return; // empty chunks are reserved as the end-of-history marker
        }
        self.last_output.store(now_ms(), Ordering::Relaxed);
        let mut o = self.output.lock();
        o.log.append(data);
        o.subs.retain_mut(|s| s(data));
    }

    fn note(&self, text: &str, color: &str) {
        let line = format!("\r\n\x1b[{color}m› nebulon: {text}\x1b[0m\r\n");
        self.push_output(line.as_bytes());
    }

    fn is_running(&self) -> bool {
        self.proc.lock().is_some()
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct NewSession {
    pub name: String,
    pub cwd: String,
    pub cluster_id: Option<String>,
    /// Group for a session created outside any cluster.
    pub group_id: Option<String>,
    pub kind: SessionKind,
    pub role: Option<String>,
    pub model: Option<String>,
    pub permission_mode: Option<PermissionMode>,
    pub effort: Option<String>,
    pub initial_prompt: Option<String>,
    pub shell: Option<String>,
    pub isolate: bool,
    pub start: bool,
    /// Adopt an existing Claude Code conversation (started outside Nebulon).
    pub resume_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformInfo {
    pub os: String,
    pub is_root: bool,
    pub is_admin: bool,
    pub claude_path: Option<String>,
    pub exe: String,
    pub data_dir: String,
    pub log_file: Option<String>,
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub workspace: Workspace,
    pub statuses: HashMap<String, StatusInfo>,
    pub resolved: HashMap<String, Resolved>,
    pub conflicts: HashMap<String, Vec<String>>,
    pub platform: PlatformInfo,
    pub load_source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionBrief {
    pub id: String,
    pub name: String,
    pub cluster: Option<String>,
    pub kind: SessionKind,
    pub role: Option<String>,
    pub model: Option<String>,
    pub mode: PermissionMode,
    pub cwd: String,
    pub status: Status,
    pub detail: Option<String>,
}

pub struct Core {
    pub data_dir: PathBuf,
    store: Store,
    ws: Mutex<Workspace>,
    rts: Mutex<HashMap<String, Arc<SessionRt>>>,
    sink: Arc<dyn EventSink>,
    pub env: EnvInfo,
    control: Mutex<Option<(u16, String)>>,
    /// Per-session control tokens (session id -> token). A child process only
    /// ever sees its own session's token, so the control server can tell who
    /// is calling without trusting anything in the request.
    session_tokens: Mutex<HashMap<String, String>>,
    /// Files each session edited this run (from PostToolUse hooks).
    touched: Mutex<HashMap<String, Vec<crate::changes::Touch>>>,
    dirty: AtomicBool,
    shutting_down: AtomicBool,
    roots: conflict::RootCache,
    hooks_file: PathBuf,
    load_source: LoadSource,
}

impl Core {
    pub fn new(data_dir: PathBuf, sink: Arc<dyn EventSink>) -> Result<Arc<Self>> {
        Self::with_env(data_dir, sink, platform::detect())
    }

    pub fn with_env(data_dir: PathBuf, sink: Arc<dyn EventSink>, env: EnvInfo) -> Result<Arc<Self>> {
        let store = Store::new(&data_dir)?;
        let (ws, load_source) = store.load();
        crate::skills::clean_import_tmp(&data_dir);
        crate::attachments::sweep(&data_dir);
        // Only trust the session list when the workspace file itself loaded:
        // a recovered or fresh workspace must never cost anyone their history.
        if matches!(load_source, crate::store::LoadSource::Main) {
            let ids: Vec<String> = ws.sessions.iter().map(|s| s.id.clone()).collect();
            let n = sweep_orphans(&data_dir, &ids);
            if n > 0 {
                crate::diag::info(format!("removed {n} leftover files of deleted sessions"));
            }
        }
        let hooks_file = data_dir.join("claude-hooks.json");
        let hooks = serde_json::to_vec_pretty(&claude::hooks_settings_json(&env.exe))?;
        crate::store::write_atomic(&hooks_file, &hooks)?;
        let core = Arc::new(Self {
            data_dir,
            store,
            ws: Mutex::new(ws),
            rts: Mutex::new(HashMap::new()),
            sink,
            env,
            control: Mutex::new(None),
            session_tokens: Mutex::new(HashMap::new()),
            touched: Mutex::new(HashMap::new()),
            dirty: AtomicBool::new(false),
            shutting_down: AtomicBool::new(false),
            roots: conflict::RootCache::default(),
            hooks_file,
            load_source,
        });
        Self::spawn_ticker(Arc::downgrade(&core));
        Ok(core)
    }

    /// Background housekeeping: flush scrollback, heuristic status, debounced save.
    fn spawn_ticker(weak: Weak<Self>) {
        std::thread::Builder::new()
            .name("nebulon-ticker".into())
            .spawn(move || loop {
                std::thread::sleep(Duration::from_millis(300));
                let Some(core) = weak.upgrade() else { break };
                core.tick();
            })
            .expect("spawn ticker");
    }

    fn tick(&self) {
        let rts: Vec<(String, Arc<SessionRt>)> = self.rts.lock().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let now = now_ms();
        for (id, rt) in rts {
            rt.output.lock().log.flush();
            if !rt.is_running() {
                continue;
            }
            let (cur, hooked) = {
                let s = rt.status.lock();
                (s.status, s.hook_driven)
            };
            if hooked || !matches!(cur, Status::Starting | Status::Working | Status::Idle) {
                continue;
            }
            let active = now.saturating_sub(rt.last_output.load(Ordering::Relaxed)) < ACTIVE_WINDOW_MS;
            let next = if active { Status::Working } else { Status::Idle };
            if next != cur {
                self.set_status(&id, &rt, next, None, None);
            }
        }
        if self.dirty.swap(false, Ordering::AcqRel) {
            self.save_now();
        }
    }

    pub fn save_now(&self) {
        let snap = self.ws.lock().clone();
        if let Err(e) = self.store.save(&snap) {
            crate::diag::error(format!("workspace save failed: {e:#}"));
            self.dirty.store(true, Ordering::Release);
        }
    }

    pub fn set_control(&self, port: u16, token: String) {
        *self.control.lock() = Some((port, token));
    }

    /// The control token handed to one session's processes (created on first use).
    pub fn session_token(&self, id: &str) -> String {
        self.session_tokens.lock().entry(id.to_string()).or_insert_with(|| new_id().replace('-', "")).clone()
    }

    /// Who a control token belongs to: `Some(None)` = the user (master token from
    /// control.json), `Some(Some(id))` = a session, `None` = nobody.
    pub fn token_owner(&self, token: &str) -> Option<Option<String>> {
        if let Some((_, master)) = self.control.lock().as_ref() {
            if crate::control::ct_eq(token, master) {
                return Some(None);
            }
        }
        let tokens = self.session_tokens.lock();
        let mut found = None;
        for (sid, t) in tokens.iter() {
            if crate::control::ct_eq(token, t) {
                found = Some(sid.clone());
            }
        }
        found.map(Some)
    }

    /// Privilege of a session for control-API checks: what it could do to the
    /// machine. 1 = Claude asking before risky actions, 2 = Claude auto mode,
    /// 3 = unrestricted (skip-permissions Claude, or a plain shell).
    pub fn privilege(&self, id: &str) -> u8 {
        let ws = self.ws.lock();
        let Some(s) = ws.session(id) else { return 0 };
        if s.kind == SessionKind::Shell {
            return 3;
        }
        let cl = s.cluster_id.as_ref().and_then(|c| ws.cluster(c));
        privilege_of(claude::resolve(s, cl, &ws.settings).mode)
    }

    pub fn workspace(&self) -> Workspace {
        self.ws.lock().clone()
    }

    pub fn mutate<R>(&self, f: impl FnOnce(&mut Workspace) -> R) -> R {
        let r = f(&mut self.ws.lock());
        self.dirty.store(true, Ordering::Release);
        r
    }

    fn changed(&self) {
        self.sink.emit(CoreEvent::WorkspaceChanged);
    }

    fn rt(&self, id: &str) -> Arc<SessionRt> {
        let max = self.ws.lock().settings.scrollback_max_bytes;
        self.rts
            .lock()
            .entry(id.to_string())
            .or_insert_with(|| {
                Arc::new(SessionRt {
                    output: Mutex::new(Output {
                        log: Scrollback::open(self.data_dir.join("scrollback").join(format!("{}.log", file_safe(id))), max),
                        subs: vec![],
                    }),
                    status: Mutex::new(StatusInfo::default()),
                    proc: Mutex::new(None),
                    start_lock: Mutex::new(()),
                    last_output: AtomicU64::new(0),
                    size: Mutex::new((120, 32)),
                    gen: AtomicU64::new(0),
                    stopping: AtomicBool::new(false),
                    fallback_used: AtomicBool::new(false),
                })
            })
            .clone()
    }

    fn set_status(&self, id: &str, rt: &SessionRt, status: Status, detail: Option<String>, exit_code: Option<i32>) {
        let info = {
            let mut s = rt.status.lock();
            let running = rt.is_running();
            if s.status == status && s.detail == detail && s.running == running && s.exit_code == exit_code {
                return;
            }
            s.status = status;
            s.detail = detail;
            s.exit_code = exit_code;
            s.running = running;
            s.since = now_ms();
            s.clone()
        };
        self.sink.emit(CoreEvent::Status { id: id.to_string(), info });
    }

    pub fn status(&self, id: &str) -> StatusInfo {
        self.rts.lock().get(id).map(|r| r.status.lock().clone()).unwrap_or_default()
    }

    pub fn snapshot(&self) -> Snapshot {
        let ws = self.workspace();
        let mut statuses = HashMap::new();
        let mut resolved = HashMap::new();
        for s in &ws.sessions {
            statuses.insert(s.id.clone(), self.status(&s.id));
            let cl = s.cluster_id.as_ref().and_then(|c| ws.cluster(c));
            resolved.insert(s.id.clone(), claude::resolve(s, cl, &ws.settings));
        }
        let conflicts = if ws.settings.conflict_warnings { conflict::find(&ws.sessions, &self.roots) } else { HashMap::new() };
        let claude_path = platform::resolve_program(&ws.settings.claude_command, &self.env.path_env)
            .map(|p| p.to_string_lossy().into_owned());
        Snapshot {
            platform: PlatformInfo {
                os: self.env.os.into(),
                is_root: self.env.is_root,
                is_admin: self.env.is_admin,
                claude_path,
                exe: self.env.exe.to_string_lossy().into_owned(),
                data_dir: self.data_dir.to_string_lossy().into_owned(),
                log_file: crate::diag::path().map(|p| p.to_string_lossy().into_owned()),
                version: env!("CARGO_PKG_VERSION").into(),
            },
            load_source: format!("{:?}", self.load_source).to_lowercase(),
            workspace: ws,
            statuses,
            resolved,
            conflicts,
        }
    }

    // ---------------------------------------------------------------- safety

    pub fn check_dangerous(&self, settings: &Settings) -> Result<()> {
        if !settings.allow_dangerous {
            bail!("Skip-permissions mode is locked. Unlock it in Settings → Safety first.");
        }
        if self.env.is_root {
            bail!("Refusing skip-permissions mode while running as root/sudo (Claude Code blocks it too). Run Nebulon as a normal user, or use Auto mode.");
        }
        Ok(())
    }

    // ---------------------------------------------------------------- clusters

    pub fn create_cluster(&self, name: &str) -> Cluster {
        let c = Cluster {
            id: new_id(),
            name: if name.trim().is_empty() { "New cluster".into() } else { name.to_string() },
            ..Default::default()
        };
        self.mutate(|ws| ws.clusters.push(c.clone()));
        self.changed();
        c
    }

    pub fn update_cluster(&self, c: Cluster) -> Result<()> {
        let settings = self.ws.lock().settings.clone();
        if c.permission_mode == Some(PermissionMode::Dangerous) {
            self.check_dangerous(&settings)?;
        }
        self.mutate(|ws| match ws.cluster_mut(&c.id) {
            Some(cur) => {
                *cur = c;
                Ok(())
            }
            None => Err(anyhow!("cluster not found")),
        })?;
        self.changed();
        Ok(())
    }

    pub fn delete_cluster(&self, id: &str, with_sessions: bool) {
        let ids: Vec<String> = self.ws.lock().sessions.iter().filter(|s| s.cluster_id.as_deref() == Some(id)).map(|s| s.id.clone()).collect();
        for sid in ids {
            if with_sessions {
                self.delete_session(&sid);
            } else {
                self.mutate(|ws| ws.session_mut(&sid).map(|s| s.cluster_id = None));
            }
        }
        self.mutate(|ws| {
            ws.clusters.retain(|c| c.id != id);
            ws.normalize();
        });
        self.changed();
    }

    pub fn move_cluster(&self, id: &str, before: Option<&str>) {
        self.mutate(|ws| {
            let Some(i) = ws.clusters.iter().position(|c| c.id == id) else { return };
            let c = ws.clusters.remove(i);
            let at = before.and_then(|b| ws.clusters.iter().position(|c| c.id == b)).unwrap_or(ws.clusters.len());
            ws.clusters.insert(at, c);
        });
        self.changed();
    }

    // ---------------------------------------------------------------- groups

    /// Claude Code conversations on this machine, flagged if already adopted.
    pub fn claude_conversations(&self) -> Vec<crate::history::Conversation> {
        let ids: std::collections::HashSet<String> = self.ws.lock().sessions.iter().filter_map(|s| s.claude_session_id.clone()).collect();
        crate::history::list(&self.env.home, &ids)
    }

    /// Conversations active outside Nebulon since `since_ms` (cheap; ids only).
    pub fn claude_outside(&self, since_ms: u64) -> Vec<String> {
        let ids: std::collections::HashSet<String> = self.ws.lock().sessions.iter().filter_map(|s| s.claude_session_id.clone()).collect();
        crate::history::changed_outside(&self.env.home, &ids, since_ms)
    }

    pub fn create_group(&self, name: &str) -> Group {
        let g = Group {
            id: new_id(),
            name: if name.trim().is_empty() { "New group".into() } else { name.to_string() },
            ..Default::default()
        };
        self.mutate(|ws| ws.groups.push(g.clone()));
        self.changed();
        g
    }

    pub fn update_group(&self, g: Group) -> Result<()> {
        self.mutate(|ws| match ws.groups.iter_mut().find(|x| x.id == g.id) {
            Some(cur) => {
                *cur = g;
                Ok(())
            }
            None => Err(anyhow!("group not found")),
        })?;
        self.changed();
        Ok(())
    }

    /// Remove a group. Its clusters and sessions stay, just ungrouped.
    pub fn delete_group(&self, id: &str) {
        self.mutate(|ws| {
            ws.groups.retain(|g| g.id != id);
            ws.normalize();
        });
        self.changed();
    }

    pub fn move_group(&self, id: &str, before: Option<&str>) {
        self.mutate(|ws| {
            let Some(i) = ws.groups.iter().position(|g| g.id == id) else { return };
            let g = ws.groups.remove(i);
            let at = before.and_then(|b| ws.groups.iter().position(|g| g.id == b)).unwrap_or(ws.groups.len());
            ws.groups.insert(at, g);
        });
        self.changed();
    }

    /// File a cluster under a group (or none).
    pub fn set_cluster_group(&self, cluster_id: &str, group_id: Option<String>) {
        self.mutate(|ws| {
            let gid = group_id.filter(|g| ws.groups.iter().any(|x| &x.id == g));
            if let Some(c) = ws.cluster_mut(cluster_id) {
                c.group_id = gid;
            }
        });
        self.changed();
    }

    /// Put a session directly in a group (taking it out of its cluster), or
    /// back to the top level with `None`.
    pub fn set_session_group(&self, session_id: &str, group_id: Option<String>, before: Option<&str>) {
        self.mutate(|ws| {
            let gid = group_id.filter(|g| ws.groups.iter().any(|x| &x.id == g));
            let Some(i) = ws.sessions.iter().position(|s| s.id == session_id) else { return };
            let mut s = ws.sessions.remove(i);
            s.cluster_id = None;
            s.group_id = gid;
            let at = before.and_then(|b| ws.sessions.iter().position(|s| s.id == b)).unwrap_or(ws.sessions.len());
            ws.sessions.insert(at, s);
        });
        self.changed();
    }

    // ---------------------------------------------------------------- sessions

    pub fn create_session(self: &Arc<Self>, n: NewSession) -> Result<SessionSpec> {
        let (settings, count, cluster_ok) = {
            let ws = self.ws.lock();
            let ok = n.cluster_id.as_ref().map(|c| ws.cluster(c).is_some()).unwrap_or(true);
            (ws.settings.clone(), ws.sessions.len(), ok)
        };
        if !cluster_ok {
            bail!("cluster not found");
        }
        if n.kind == SessionKind::Claude && n.permission_mode == Some(PermissionMode::Dangerous) {
            self.check_dangerous(&settings)?;
        }
        let mut cwd = n.cwd.trim().to_string();
        if cwd.is_empty() {
            cwd = self.env.home.to_string_lossy().into_owned();
        }
        if !Path::new(&cwd).is_dir() {
            bail!("folder does not exist: {cwd}");
        }
        let resume_id = match n.resume_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some(id) => {
                if n.kind != SessionKind::Claude || n.isolate {
                    bail!("only a Claude session in its own folder can resume a conversation");
                }
                if !crate::claude::transcript_exists(&self.env.home, &cwd, id) {
                    bail!("Claude conversation {id} not found");
                }
                if self.ws.lock().sessions.iter().any(|s| s.claude_session_id.as_deref() == Some(id)) {
                    bail!("that conversation is already open in Nebulon");
                }
                Some(id.to_string())
            }
        };
        let name = if n.name.trim().is_empty() {
            format!("{}-{}", if n.kind == SessionKind::Claude { "claude" } else { "shell" }, count + 1)
        } else {
            n.name.clone()
        };
        let mut worktree = None;
        if n.isolate {
            let (c, w) = conflict::create_worktree(&cwd, &name).map_err(|e| anyhow!(e))?;
            cwd = c;
            worktree = Some(w);
            self.roots.invalidate();
        }
        let blank = |o: Option<String>| o.filter(|s| !s.trim().is_empty());
        let spec = SessionSpec {
            id: new_id(),
            name,
            group_id: if n.cluster_id.is_some() { None } else { n.group_id },
            cluster_id: n.cluster_id,
            cwd,
            kind: n.kind,
            role: blank(n.role).map(|r| r.to_lowercase()),
            model: blank(n.model),
            permission_mode: n.permission_mode,
            effort: blank(n.effort),
            claude_session_id: resume_id,
            shell: blank(n.shell),
            extra_args: vec![],
            initial_prompt: blank(n.initial_prompt),
            worktree,
            created_at: now_ms(),
            was_running: false,
        };
        self.mutate(|ws| ws.sessions.push(spec.clone()));
        self.changed();
        if n.start {
            let _ = self.start_session(&spec.id, false);
        }
        Ok(spec)
    }

    /// Replace user-editable fields. Returns true if a running session needs a
    /// restart for the change to take effect.
    pub fn update_session(&self, s: SessionSpec) -> Result<bool> {
        let settings = self.ws.lock().settings.clone();
        let restart = self.mutate(|ws| -> Result<bool> {
            let cluster_mode = s.cluster_id.as_ref().and_then(|c| ws.cluster(c)).and_then(|c| c.permission_mode);
            let cur = ws.session_mut(&s.id).ok_or_else(|| anyhow!("session not found"))?;
            let new_mode = s.permission_mode.or(cluster_mode).unwrap_or(settings.defaults.permission_mode);
            if s.kind == SessionKind::Claude
                && new_mode == PermissionMode::Dangerous
                && s.permission_mode != cur.permission_mode
                && (!settings.allow_dangerous || self.env.is_root)
            {
                return Err(anyhow!("Skip-permissions mode is locked (Settings → Safety) or not allowed as root."));
            }
            let needs = cur.model != s.model
                || cur.permission_mode != s.permission_mode
                || cur.effort != s.effort
                || cur.role != s.role
                || cur.cwd != s.cwd
                || cur.extra_args != s.extra_args
                || cur.shell != s.shell;
            cur.name = s.name;
            if s.cluster_id.is_some() {
                cur.group_id = None;
            }
            cur.cluster_id = s.cluster_id;
            cur.role = s.role.filter(|r| !r.trim().is_empty()).map(|r| r.to_lowercase());
            cur.model = s.model.filter(|m| !m.trim().is_empty());
            cur.permission_mode = s.permission_mode;
            cur.effort = s.effort.filter(|m| !m.trim().is_empty());
            cur.cwd = s.cwd;
            cur.extra_args = s.extra_args;
            cur.initial_prompt = s.initial_prompt;
            cur.shell = s.shell;
            ws.normalize();
            Ok(needs)
        })?;
        self.roots.invalidate();
        self.changed();
        Ok(restart && self.rts.lock().get(&s.id).map(|r| r.is_running()).unwrap_or(false))
    }

    pub fn delete_session(&self, id: &str) {
        self.stop_session(id);
        if let Some(rt) = self.rts.lock().remove(id) {
            rt.output.lock().log.clear();
        }
        self.touched.lock().remove(id);
        crate::changes::save(&self.data_dir, id, &[]);
        // Also when the session never ran this launch (no runtime to clear).
        let _ = std::fs::remove_file(self.data_dir.join("scrollback").join(format!("{}.log", file_safe(id))));
        self.mutate(|ws| {
            ws.sessions.retain(|s| s.id != id);
            ws.normalize();
        });
        self.changed();
    }

    pub fn move_session(&self, id: &str, cluster_id: Option<String>, before: Option<&str>) {
        self.mutate(|ws| {
            let Some(i) = ws.sessions.iter().position(|s| s.id == id) else { return };
            let mut s = ws.sessions.remove(i);
            s.cluster_id = cluster_id.filter(|c| ws.cluster(c).is_some());
            if s.cluster_id.is_some() {
                s.group_id = None;
            }
            let at = before.and_then(|b| ws.sessions.iter().position(|s| s.id == b)).unwrap_or(ws.sessions.len());
            ws.sessions.insert(at, s);
        });
        self.changed();
    }

    pub fn clear_history(&self, id: &str) {
        self.rt(id).output.lock().log.clear();
    }

    // ---------------------------------------------------------------- processes

    pub fn start_session(self: &Arc<Self>, id: &str, fresh: bool) -> Result<()> {
        let rt = self.rt(id);
        let _g = rt.start_lock.lock();
        if rt.is_running() {
            return Ok(());
        }
        if !fresh {
            rt.fallback_used.store(false, Ordering::Relaxed);
        }
        match self.start_inner(id, &rt, fresh) {
            Ok(()) => Ok(()),
            Err(e) => {
                crate::diag::warn(format!("session {id} failed to start: {e:#}"));
                rt.note(&format!("{e:#}"), "31");
                self.set_status(id, &rt, Status::Errored, Some(format!("{e:#}")), None);
                Err(e)
            }
        }
    }

    fn start_inner(self: &Arc<Self>, id: &str, rt: &Arc<SessionRt>, fresh: bool) -> Result<()> {
        let (mut spec, cluster, settings) = {
            let ws = self.ws.lock();
            let spec = ws.session(id).cloned().ok_or_else(|| anyhow!("session not found"))?;
            let cl = spec.cluster_id.as_ref().and_then(|c| ws.cluster(c).cloned());
            (spec, cl, ws.settings.clone())
        };
        let mut notes = vec![];
        if spec.cwd.is_empty() || !Path::new(&spec.cwd).is_dir() {
            notes.push(format!("working directory '{}' is missing; using home folder", spec.cwd));
            spec.cwd = self.env.home.to_string_lossy().into_owned();
        }
        let resolved = claude::resolve(&spec, cluster.as_ref(), &settings);
        let plan = match spec.kind {
            SessionKind::Claude => {
                if resolved.mode == PermissionMode::Dangerous {
                    self.check_dangerous(&settings)?;
                }
                let plugin_dir = if settings.shared_skills { crate::skills::plugin_dir(&self.data_dir) } else { None };
                claude::plan(PlanInput {
                    spec: &spec,
                    resolved: &resolved,
                    settings: &settings,
                    env: &self.env,
                    hooks_file: settings.status_hooks.then_some(self.hooks_file.as_path()),
                    plugin_dir: plugin_dir.as_deref(),
                    fresh,
                })?
            }
            SessionKind::Shell => {
                let (program, args) = platform::default_shell(spec.shell.as_deref().or(settings.default_shell.as_deref()), &self.env.path_env);
                LaunchPlan { program, args, notes: vec![], claude_session_id: None, resumed: false }
            }
        };
        notes.extend(plan.notes.iter().cloned());

        let (cols, rows) = *rt.size.lock();
        let pair = native_pty_system()
            .openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
            .map_err(|e| anyhow!("could not open a terminal: {e}"))?;
        let mut cmd = CommandBuilder::new(&plan.program);
        cmd.args(&plan.args);
        cmd.cwd(&spec.cwd);
        // Nebulon may itself be launched from inside Claude Code; don't make
        // children think they're nested.
        cmd.env_remove("CLAUDECODE");
        cmd.env_remove("CLAUDE_CODE_ENTRYPOINT");
        cmd.env("PATH", &self.env.path_env);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("NEBULON_SESSION_ID", id);
        cmd.env("NEBULON_SESSION_NAME", &spec.name);
        cmd.env("NEBULON_CLI", &self.env.exe);
        if let Some((port, _)) = self.control.lock().clone() {
            cmd.env("NEBULON_PORT", port.to_string());
            cmd.env("NEBULON_TOKEN", self.session_token(id));
        }
        let mut child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| anyhow!("failed to launch {}: {e}", plan.program.display()))?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(|e| anyhow!("{e}"))?;
        let writer = pair.master.take_writer().map_err(|e| anyhow!("{e}"))?;
        let killer = child.clone_killer();
        let gen = rt.gen.fetch_add(1, Ordering::AcqRel) + 1;
        rt.stopping.store(false, Ordering::Release);

        // Reset modes a previous (crashed) process may have left on, then a banner.
        let mut banner = String::from("\x1b[?1049l\x1b[0m\x1b[?25h\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l");
        if cfg!(windows) {
            // ConPTY repaints with absolute coordinates relative to where it
            // believes the cursor starts. Push history into scrollback and home
            // the cursor so its repaints never overwrite replayed history.
            banner.push_str(&"\r\n".repeat(rows as usize));
            banner.push_str("\x1b[H");
        }
        let what = match spec.kind {
            SessionKind::Claude => format!(
                "claude · {} · {}",
                resolved.model.clone().unwrap_or_else(|| "default model".into()),
                match resolved.mode {
                    PermissionMode::Normal => "normal",
                    PermissionMode::Auto => "auto",
                    PermissionMode::Dangerous => "SKIP-PERMISSIONS",
                }
            ),
            SessionKind::Shell => format!("shell · {}", plan.program.file_name().unwrap_or_default().to_string_lossy()),
        };
        let title = format!("── nebulon · {what} · {} ──", spec.cwd);
        banner.push_str(&format!("\r\n\x1b[38;5;141m{title}\x1b[0m\r\n"));
        let mut lines = vec![title];
        for n in &notes {
            banner.push_str(&format!("\x1b[2m  › {n}\x1b[0m\r\n"));
            lines.push(format!("  › {n}"));
        }
        // Rows the banner occupies incl. soft wraps, so ConPTY's cursor query
        // gets the true position and its first paint doesn't overwrite it.
        let wrap = |l: &String| (l.chars().count() as u16).div_ceil(cols.max(1)).max(1);
        let banner_rows = 1 + lines.iter().map(wrap).sum::<u16>();
        rt.push_output(banner.as_bytes());

        *rt.proc.lock() = Some(Proc { master: pair.master, writer, killer, gen });
        {
            let mut s = rt.status.lock();
            s.hook_driven = false;
        }
        self.set_status(id, rt, Status::Starting, None, None);

        self.mutate(|ws| {
            if let Some(s) = ws.session_mut(id) {
                s.was_running = true;
                if plan.claude_session_id.is_some() {
                    s.claude_session_id = plan.claude_session_id.clone();
                }
            }
        });

        let rt_r = rt.clone();
        let screen_core = (spec.kind == SessionKind::Claude).then(|| (Arc::downgrade(self), id.to_string()));
        std::thread::Builder::new().name(format!("pty-read-{id}")).spawn(move || {
            let mut buf = vec![0u8; 32 * 1024];
            // End of the previous chunk, so screen signals split across reads are seen.
            let mut tail: Vec<u8> = Vec::new();
            // Windows ConPTY sends one cursor-position query (ESC[6n) at startup
            // and blocks the child until it is answered. Answer it here so a
            // session runs even when no UI is attached (restore, CLI spawn).
            let mut dsr_pending = cfg!(windows);
            let started = Instant::now();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let mut chunk = &buf[..n];
                        let owned;
                        if dsr_pending {
                            if let Some(i) = find(chunk, b"\x1b[6n") {
                                dsr_pending = false;
                                if let Some(p) = rt_r.proc.lock().as_mut() {
                                    let _ = p.writer.write_all(format!("\x1b[{};1R", banner_rows + 1).as_bytes());
                                    let _ = p.writer.flush();
                                }
                                owned = [&chunk[..i], &chunk[i + 4..]].concat();
                                chunk = &owned;
                            } else if started.elapsed() > Duration::from_secs(3) {
                                dsr_pending = false;
                            }
                        }
                        rt_r.push_output(chunk);
                        if let Some((core, sid)) = &screen_core {
                            let from = tail.len();
                            tail.extend_from_slice(chunk);
                            let signals = crate::screen::scan(&tail, from);
                            if !signals.is_empty() {
                                if let Some(core) = core.upgrade() {
                                    for sig in signals {
                                        core.screen_signal(sid, &rt_r, sig);
                                    }
                                }
                            }
                            let keep = tail.len().saturating_sub(4096);
                            tail.drain(..keep);
                        }
                    }
                }
            }
        })?;

        let weak = Arc::downgrade(self);
        let id_w = id.to_string();
        let started = Instant::now();
        let resumed = plan.resumed;
        std::thread::Builder::new().name(format!("pty-wait-{id}")).spawn(move || {
            let code = child.wait().map(|s| s.exit_code() as i32).unwrap_or(-1);
            if let Some(core) = weak.upgrade() {
                core.on_exit(&id_w, gen, code, started.elapsed(), resumed);
            }
        })?;
        Ok(())
    }

    fn on_exit(self: &Arc<Self>, id: &str, gen: u64, code: i32, elapsed: Duration, resumed: bool) {
        let Some(rt) = self.rts.lock().get(id).cloned() else { return };
        {
            let mut p = rt.proc.lock();
            if p.as_ref().map(|p| p.gen) != Some(gen) {
                return; // a newer process already replaced this one
            }
            *p = None; // drops the master: unblocks the reader on Windows
        }
        if self.shutting_down.load(Ordering::Acquire) {
            return; // keep was_running so the next launch restores it
        }
        if rt.stopping.load(Ordering::Acquire) {
            rt.note("stopped", "2");
            self.set_status(id, &rt, Status::Stopped, None, Some(code));
            return;
        }
        let is_claude = self.ws.lock().session(id).map(|s| s.kind == SessionKind::Claude).unwrap_or(false);
        if is_claude && resumed && code != 0 && elapsed < RESUME_FAIL_WINDOW && !rt.fallback_used.swap(true, Ordering::AcqRel) {
            crate::diag::warn(format!("session {id}: resume failed (exit {code}), falling back to fresh"));
            rt.note(&format!("resuming the previous conversation failed (exit {code}); starting a fresh one"), "33");
            let me = self.clone();
            let id = id.to_string();
            std::thread::spawn(move || {
                let _ = me.start_session(&id, true);
            });
            return;
        }
        crate::diag::info(format!("session {id} exited with code {code}"));
        // Claude quits when its folder-trust prompt is answered "No" (the
        // default). Say so plainly instead of a bare exit code.
        let untrusted = is_claude && code != 0 && {
            let tail = rt.output.lock().log.tail(8192).unwrap_or_default();
            find(&tail, b"isn't trusted").is_some() || find(&tail, b"not trusted").is_some()
        };
        if untrusted {
            rt.note("Claude stopped: this folder wasn't trusted. Press Start, then pick “Yes, I trust this folder” (arrow down, Enter).", "33");
        } else {
            rt.note(&format!("process exited with code {code}"), if code == 0 { "2" } else { "31" });
        }
        self.mutate(|ws| ws.session_mut(id).map(|s| s.was_running = false));
        if code == 0 {
            self.set_status(id, &rt, Status::Exited, None, Some(code));
        } else if untrusted {
            self.set_status(id, &rt, Status::Errored, Some("folder not trusted: press Start and choose “Yes, I trust this folder”".into()), Some(code));
        } else {
            self.set_status(id, &rt, Status::Errored, Some(format!("exited with code {code}")), Some(code));
        }
    }

    pub fn stop_session(&self, id: &str) {
        let Some(rt) = self.rts.lock().get(id).cloned() else { return };
        rt.stopping.store(true, Ordering::Release);
        if let Some(p) = rt.proc.lock().as_mut() {
            let _ = p.killer.kill();
        }
        self.mutate(|ws| ws.session_mut(id).map(|s| s.was_running = false));
    }

    pub fn restart_session(self: &Arc<Self>, id: &str, fresh: bool) -> Result<()> {
        let rt = self.rt(id);
        if rt.is_running() {
            self.stop_session(id);
            let t = Instant::now();
            while rt.is_running() && t.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(30));
            }
            // Force-detach a process that ignores the kill so the restart proceeds.
            rt.proc.lock().take();
        }
        self.start_session(id, fresh)
    }

    /// Start every session that was running last time, honoring the restore policy.
    pub fn restore(self: &Arc<Self>) {
        let ws = self.workspace();
        for s in &ws.sessions {
            let rt = self.rt(&s.id);
            if !s.was_running {
                continue;
            }
            let cl = s.cluster_id.as_ref().and_then(|c| ws.cluster(c));
            let mode = claude::resolve(s, cl, &ws.settings).mode;
            let allowed = match ws.settings.restore_policy {
                RestorePolicy::All => true,
                RestorePolicy::SkipDangerous => !(s.kind == SessionKind::Claude && mode == PermissionMode::Dangerous),
                RestorePolicy::None => false,
            };
            if allowed {
                let _ = self.start_session(&s.id, false);
            } else {
                rt.note("restored paused (restore policy). Press ▶ Start to resume this session.", "33");
            }
        }
    }

    pub fn shutdown(&self) {
        self.shutting_down.store(true, Ordering::Release);
        let rts: Vec<Arc<SessionRt>> = self.rts.lock().values().cloned().collect();
        for rt in rts {
            if let Some(p) = rt.proc.lock().as_mut() {
                let _ = p.killer.kill();
            }
            rt.output.lock().log.flush();
        }
        self.save_now();
        // The control token is useless once the app is gone; don't leave it around.
        let _ = std::fs::remove_file(self.data_dir.join("control.json"));
    }

    // ---------------------------------------------------------------- terminal io

    /// Replay history into `sink`, then stream live output. Replaces any
    /// previous subscriber (the UI is a single consumer).
    pub fn attach(&self, id: &str, mut sink: OutputSink) -> Result<()> {
        let rt = self.rt(id);
        let mut o = rt.output.lock();
        let hist = o.log.tail(RESTORE_BYTES)?;
        if !hist.is_empty() {
            sink(&hist);
        }
        // An empty chunk marks the end of replayed history. The UI must not
        // forward the terminal's automatic replies to queries inside that
        // history (cursor reports, device attributes, focus events) to the
        // live process: they would arrive as stray keystrokes, e.g. an Esc
        // that cancels Claude's folder-trust prompt.
        sink(&[]);
        o.subs.clear();
        o.subs.push(sink);
        Ok(())
    }

    pub fn write_input(&self, id: &str, data: &[u8]) -> Result<()> {
        let rt = self.rts.lock().get(id).cloned().ok_or_else(|| anyhow!("session not found"))?;
        let mut p = rt.proc.lock();
        let p = p.as_mut().ok_or_else(|| anyhow!("session is not running"))?;
        p.writer.write_all(data)?;
        p.writer.flush()?;
        Ok(())
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) {
        if cols < 2 || rows < 2 {
            return;
        }
        let rt = self.rt(id);
        *rt.size.lock() = (cols, rows);
        let guard = rt.proc.lock();
        if let Some(p) = guard.as_ref() {
            let _ = p.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
        }
    }

    /// Type text into a session like a paste, optionally pressing Enter.
    pub fn send_text(&self, id: &str, text: &str, submit: bool) -> Result<()> {
        let rt = self.rts.lock().get(id).cloned().ok_or_else(|| anyhow!("session not found"))?;
        if !rt.is_running() {
            bail!("session is not running");
        }
        let body = text.replace("\r\n", "\n");
        let payload = if body.contains('\n') {
            format!("\x1b[200~{}\x1b[201~", body.replace('\n', "\r"))
        } else {
            body
        };
        self.write_input(id, payload.as_bytes())?;
        if submit {
            // Give the TUI a moment to ingest the paste before Enter.
            std::thread::sleep(Duration::from_millis(150));
            self.write_input(id, b"\r")?;
        }
        Ok(())
    }

    /// Rendered text of the session's recent screen output (ANSI interpreted,
    /// not just stripped, so redraws/spinners collapse to what a human saw).
    pub fn read_screen(&self, id: &str, lines: usize) -> Result<String> {
        let rt = self.rt(id);
        let cols = rt.size.lock().0.max(40);
        let bytes = rt.output.lock().log.tail(512 * 1024)?;
        let mut parser = vt100::Parser::new(1000, cols, 0);
        parser.process(&bytes);
        let text = parser.screen().contents();
        let all: Vec<&str> = text.lines().map(|l| l.trim_end()).collect();
        let end = all.iter().rposition(|l| !l.is_empty()).map(|i| i + 1).unwrap_or(0);
        // Collapse runs of blank lines (TUI padding) so `lines` counts content.
        let mut kept: Vec<&str> = Vec::with_capacity(end);
        for l in &all[..end] {
            if l.is_empty() && kept.last().map_or(true, |p| p.is_empty()) {
                continue;
            }
            kept.push(l);
        }
        let start = kept.len().saturating_sub(lines.max(1));
        Ok(kept[start..].join("\n"))
    }

    pub fn forward(&self, from: &str, to: &str, text: Option<String>, lines: usize, prefix: Option<String>, submit: bool) -> Result<()> {
        let from_name = self.ws.lock().session(from).map(|s| s.name.clone()).unwrap_or_else(|| from.to_string());
        let content = match text.filter(|t| !t.trim().is_empty()) {
            Some(t) => t,
            None => self.read_screen(from, lines)?,
        };
        let head = prefix.filter(|p| !p.trim().is_empty()).unwrap_or_else(|| format!("Output from session \"{from_name}\":"));
        let msg = format!("{head}\n```\n{}\n```", content.trim_end());
        self.send_text(to, &msg, submit)
    }

    // ---------------------------------------------------------------- hooks & peers

    pub fn hook(&self, id: &str, event: &str, payload: &serde_json::Value) {
        let Some(rt) = self.rts.lock().get(id).cloned() else { return };
        rt.status.lock().hook_driven = true;
        match event {
            "SessionStart" => {
                if let Some(sid) = payload.get("session_id").and_then(|v| v.as_str()) {
                    let sid = sid.to_string();
                    self.mutate(|ws| {
                        if let Some(s) = ws.session_mut(id) {
                            if s.claude_session_id.as_deref() != Some(&sid) {
                                s.claude_session_id = Some(sid);
                            }
                        }
                    });
                }
                self.set_status(id, &rt, Status::Idle, Some("ready".into()), None);
            }
            "PostToolUse" => {
                self.set_status(id, &rt, Status::Working, None, None);
                let tool = payload.get("tool_name").and_then(|v| v.as_str()).unwrap_or("");
                let path = payload.get("file_path").and_then(|v| v.as_str()).filter(|p| !p.is_empty());
                if crate::changes::is_edit_tool(tool) {
                    if let Some(p) = path {
                        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
                        let list = {
                            let mut map = self.touched.lock();
                            let list = map.entry(id.to_string()).or_insert_with(|| crate::changes::load(&self.data_dir, id));
                            crate::changes::record(list, p, tool, at);
                            list.clone()
                        };
                        crate::changes::save(&self.data_dir, id, &list);
                        self.sink.emit(CoreEvent::Files { id: id.to_string(), path: Some(p.to_string()) });
                    }
                } else if tool == "Bash" || tool == "PowerShell" {
                    // A shell command may have changed files; the UI re-reads git status.
                    self.sink.emit(CoreEvent::Files { id: id.to_string(), path: None });
                }
            }
            "UserPromptSubmit" | "PreToolUse" => self.set_status(id, &rt, Status::Working, None, None),
            "Notification" => {
                let kind = payload.get("notification_type").and_then(|v| v.as_str()).unwrap_or("");
                let msg = payload.get("message").and_then(|v| v.as_str()).map(String::from);
                if kind == "idle_prompt" {
                    self.set_status(id, &rt, Status::Idle, Some("waiting for your next prompt".into()), None);
                } else {
                    self.set_status(id, &rt, Status::Waiting, msg.or(Some("needs your attention".into())), None);
                }
            }
            "Stop" => self.set_status(id, &rt, Status::Idle, Some(FINISHED_DETAIL.into()), None),
            _ => {}
        }
    }

    /// Apply a status signal read from a Claude session's output (see screen.rs).
    fn screen_signal(&self, id: &str, rt: &SessionRt, sig: crate::screen::Signal) {
        use crate::screen::Signal;
        let cur = rt.status.lock().status;
        match sig {
            Signal::Working if matches!(cur, Status::Starting | Status::Idle | Status::Waiting) => {
                self.set_status(id, rt, Status::Working, None, None)
            }
            // ✳ only ends work; it never clears "needs approval".
            Signal::Ready if cur == Status::Working => self.set_status(id, rt, Status::Idle, Some("ready".into()), None),
            Signal::Approval if matches!(cur, Status::Working | Status::Idle | Status::Starting) => {
                self.set_status(id, rt, Status::Waiting, Some(APPROVAL_DETAIL.into()), None)
            }
            Signal::Interrupted if matches!(cur, Status::Working | Status::Waiting | Status::Idle) => {
                self.set_status(id, rt, Status::Idle, Some("interrupted — ready for input".into()), None)
            }
            _ => {}
        }
    }

    /// Files a session changed, plus other uncommitted changes in its folder.
    pub fn session_changes(&self, id: &str) -> Result<crate::changes::SessionChanges> {
        let cwd = self.ws.lock().session(id).map(|s| s.cwd.clone()).ok_or_else(|| anyhow!("no such session"))?;
        let touched = self.touched_of(id);
        Ok(crate::changes::snapshot(&cwd, &touched))
    }

    fn change_access(&self, id: &str, path: &str) -> Result<()> {
        let cwd = self.ws.lock().session(id).map(|s| s.cwd.clone()).ok_or_else(|| anyhow!("no such session"))?;
        let touched = self.touched_of(id);
        if !crate::changes::allowed(path, &cwd, &touched) {
            bail!("that file is outside this session's folder");
        }
        Ok(())
    }

    pub fn file_diff(&self, id: &str, path: &str) -> Result<crate::changes::FileDiff> {
        self.change_access(id, path)?;
        let cwd = self.ws.lock().session(id).map(|s| s.cwd.clone()).unwrap_or_default();
        Ok(crate::changes::diff(path, &cwd))
    }

    /// Open a changed file with its default app, or show it in the file manager.
    /// Executables are only ever revealed, never run. Returns true if revealed.
    pub fn open_changed_file(&self, id: &str, path: &str, reveal: bool) -> Result<bool> {
        self.change_access(id, path)?;
        let p = Path::new(path);
        let reveal = reveal || crate::changes::is_executable(path) || !p.is_file();
        if reveal {
            let target = if p.exists() { p.to_path_buf() } else { p.parent().map(Path::to_path_buf).unwrap_or_default() };
            platform::reveal(&target)?;
        } else {
            platform::open_file(p)?;
        }
        Ok(reveal)
    }

    /// Files a session edited (kept on disk, so they survive restarts).
    fn touched_of(&self, id: &str) -> Vec<crate::changes::Touch> {
        self.touched.lock().entry(id.to_string()).or_insert_with(|| crate::changes::load(&self.data_dir, id)).clone()
    }

    pub fn clear_changes(&self, id: &str) {
        self.touched.lock().insert(id.to_string(), vec![]);
        crate::changes::save(&self.data_dir, id, &[]);
        self.sink.emit(CoreEvent::Files { id: id.to_string(), path: None });
    }

    /// Resolve a session by id or (case-insensitive) name. Names in the
    /// caller's own cluster win over identical names elsewhere.
    pub fn find_session(&self, query: &str, caller: Option<&str>) -> Result<String> {
        let ws = self.ws.lock();
        if ws.session(query).is_some() {
            return Ok(query.to_string());
        }
        let q = query.to_lowercase();
        let matches: Vec<&SessionSpec> = ws.sessions.iter().filter(|s| s.name.to_lowercase() == q).collect();
        match matches.len() {
            0 => bail!("no session named \"{query}\" (try `nebulon list`)"),
            1 => Ok(matches[0].id.clone()),
            _ => {
                let cc = caller.and_then(|c| ws.session(c)).and_then(|s| s.cluster_id.clone());
                let local: Vec<_> = matches.iter().filter(|s| s.cluster_id == cc).collect();
                if local.len() == 1 {
                    Ok(local[0].id.clone())
                } else {
                    bail!("\"{query}\" is ambiguous ({} sessions); use the session id", matches.len())
                }
            }
        }
    }

    pub fn list(&self) -> Vec<SessionBrief> {
        let ws = self.workspace();
        ws.sessions
            .iter()
            .map(|s| {
                let cl = s.cluster_id.as_ref().and_then(|c| ws.cluster(c));
                let r = claude::resolve(s, cl, &ws.settings);
                let st = self.status(&s.id);
                SessionBrief {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    cluster: cl.map(|c| c.name.clone()),
                    kind: s.kind,
                    role: s.role.clone(),
                    model: r.model,
                    mode: r.mode,
                    cwd: s.cwd.clone(),
                    status: st.status,
                    detail: st.detail,
                }
            })
            .collect()
    }

    pub fn update_settings(&self, s: Settings) {
        let max = s.scrollback_max_bytes;
        self.mutate(|ws| ws.settings = s);
        for rt in self.rts.lock().values() {
            rt.output.lock().log.set_max(max);
        }
        self.changed();
    }

    pub fn set_ui(&self, ui: UiState) {
        self.mutate(|ws| ws.ui = ui);
    }

    // ---------------------------------------------------------------- templates

    pub fn apply_template(self: &Arc<Self>, t: &Template, base: &str, cluster_name: Option<String>) -> Result<Cluster> {
        if !Path::new(base).is_dir() {
            bail!("folder does not exist: {base}");
        }
        let mut c = self.create_cluster(&cluster_name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| t.name.clone()));
        c.layout = t.layout;
        self.update_cluster(c.clone())?;
        for ts in &t.sessions {
            // Templates may only point inside the chosen project folder.
            let rel = Path::new(&ts.rel_cwd);
            let inside = rel.components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir));
            let dir = if inside { Path::new(base).join(rel) } else { PathBuf::from(base) };
            let cwd = if dir.is_dir() { dir } else { PathBuf::from(base) };
            let mode = ts.permission_mode.filter(|m| *m != PermissionMode::Dangerous || self.check_dangerous(&self.ws.lock().settings).is_ok());
            self.create_session(NewSession {
                name: ts.name.clone(),
                cwd: cwd.to_string_lossy().into_owned(),
                cluster_id: Some(c.id.clone()),
                group_id: None,
                kind: ts.kind,
                role: ts.role.clone(),
                model: ts.model.clone(),
                permission_mode: mode,
                effort: ts.effort.clone(),
                initial_prompt: ts.initial_prompt.clone(),
                shell: None,
                isolate: ts.isolate,
                start: true,
                resume_id: None,
            })?;
        }
        self.mutate(|ws| ws.ui.view = Some(ViewRef::Cluster { id: c.id.clone() }));
        self.changed();
        Ok(c)
    }

    pub fn save_cluster_as_template(&self, cluster_id: &str, name: &str) -> Result<Template> {
        let ws = self.workspace();
        let c = ws.cluster(cluster_id).ok_or_else(|| anyhow!("cluster not found"))?;
        let sessions: Vec<&SessionSpec> = ws.sessions.iter().filter(|s| s.cluster_id.as_deref() == Some(cluster_id)).collect();
        let dirs: Vec<PathBuf> = sessions
            .iter()
            .map(|s| s.worktree.as_ref().map(|w| PathBuf::from(&w.repo_root)).unwrap_or_else(|| PathBuf::from(&s.cwd)))
            .collect();
        let base = common_base(&dirs);
        let t = Template {
            id: new_id(),
            name: if name.trim().is_empty() { c.name.clone() } else { name.to_string() },
            description: format!("Saved from cluster \"{}\"", c.name),
            layout: c.layout,
            builtin: false,
            sessions: sessions
                .iter()
                .zip(dirs.iter())
                .map(|(s, d)| TemplateSession {
                    name: s.name.clone(),
                    rel_cwd: base.as_ref().and_then(|b| d.strip_prefix(b).ok()).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default(),
                    kind: s.kind,
                    role: s.role.clone(),
                    model: s.model.clone(),
                    permission_mode: s.permission_mode,
                    effort: s.effort.clone(),
                    initial_prompt: s.initial_prompt.clone(),
                    isolate: s.worktree.is_some(),
                })
                .collect(),
        };
        self.mutate(|ws| ws.templates.push(t.clone()));
        self.changed();
        Ok(t)
    }

    pub fn delete_template(&self, id: &str) {
        self.mutate(|ws| ws.templates.retain(|t| t.id != id));
        self.changed();
    }
}

/// File-name-safe form of a session id. Ids are UUIDs, but never let one
/// reach the filesystem with separators or `..` in it.
/// Delete scrollback and change lists left by sessions that no longer exist
/// (deleted while not loaded, or lost in a crash). Runs once at startup.
pub fn sweep_orphans(data_dir: &Path, session_ids: &[String]) -> usize {
    let keep: std::collections::HashSet<String> = session_ids.iter().map(|id| file_safe(id)).collect();
    let mut removed = 0;
    for (dir, exts) in [("scrollback", &["log", "tmp"][..]), ("changes", &["json"][..])] {
        for e in std::fs::read_dir(data_dir.join(dir)).into_iter().flatten().flatten() {
            let p = e.path();
            if !p.is_file() || !p.extension().and_then(|x| x.to_str()).map(|x| exts.contains(&x)).unwrap_or(false) {
                continue;
            }
            // "<id>.log", "<id>.log.tmp" or "<id>.json"
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let stem = name.split('.').next().unwrap_or("");
            if !keep.contains(stem) && std::fs::remove_file(&p).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

fn file_safe(id: &str) -> String {
    let s: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(80).collect();
    if s.is_empty() { "_".into() } else { s }
}

pub fn privilege_of(mode: PermissionMode) -> u8 {
    match mode {
        PermissionMode::Normal => 1,
        PermissionMode::Auto => 2,
        PermissionMode::Dangerous => 3,
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn common_base(dirs: &[PathBuf]) -> Option<PathBuf> {
    let first = dirs.first()?;
    let mut base = first.clone();
    while !dirs.iter().all(|d| d.starts_with(&base)) {
        if !base.pop() {
            return None;
        }
    }
    Some(base)
}

#[cfg(test)]
mod sweep_tests {
    use super::*;

    #[test]
    fn sweep_removes_only_files_of_deleted_sessions() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        std::fs::create_dir_all(d.join("scrollback")).unwrap();
        std::fs::create_dir_all(d.join("changes")).unwrap();
        let live = "11111111-aaaa-4bbb-8ccc-000000000001".to_string();
        let gone = "22222222-aaaa-4bbb-8ccc-000000000002";
        for f in [format!("scrollback/{live}.log"), format!("changes/{live}.json"), format!("scrollback/{gone}.log"), format!("scrollback/{gone}.log.tmp"), format!("changes/{gone}.json"), "scrollback/readme.txt".into()] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        assert_eq!(sweep_orphans(d, std::slice::from_ref(&live)), 3);
        assert!(d.join(format!("scrollback/{live}.log")).exists());
        assert!(d.join(format!("changes/{live}.json")).exists());
        assert!(!d.join(format!("scrollback/{gone}.log")).exists());
        assert!(d.join("scrollback/readme.txt").exists(), "unknown file types are left alone");
    }
}
