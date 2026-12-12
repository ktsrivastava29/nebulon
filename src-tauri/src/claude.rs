//! Everything Claude-Code specific: model/effort/permission resolution,
//! command line construction, resume detection, and hook injection.

use crate::model::*;
use crate::platform::{self, EnvInfo};
use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// The effective configuration of a session plus where each value came from,
/// so the UI can show e.g. "haiku · role:tester".
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Resolved {
    pub model: Option<String>,
    pub model_source: String,
    pub effort: Option<String>,
    pub effort_source: String,
    pub mode: PermissionMode,
    pub mode_source: String,
}

fn nonempty(o: &Option<String>) -> Option<String> {
    o.as_ref().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Precedence (highest first):
///   model/effort: session > role route (only if token saver on) > cluster > global default > Claude default
///   permission:   session > cluster > global default
pub fn resolve(spec: &SessionSpec, cluster: Option<&Cluster>, s: &Settings) -> Resolved {
    let role_route = if s.token_saver.enabled {
        spec.role.as_ref().and_then(|r| s.token_saver.roles.get(&r.to_lowercase()))
    } else {
        None
    };
    let role_label = spec.role.clone().unwrap_or_default().to_lowercase();

    let pick = |sess: &Option<String>, role: Option<&Option<String>>, cl: Option<&Option<String>>, def: &Option<String>| {
        if let Some(v) = nonempty(sess) {
            return (Some(v), "session".to_string());
        }
        if let Some(v) = role.and_then(nonempty) {
            return (Some(v), format!("role:{role_label}"));
        }
        if let Some(v) = cl.and_then(nonempty) {
            return (Some(v), "cluster".to_string());
        }
        if let Some(v) = nonempty(def) {
            return (Some(v), "default".to_string());
        }
        (None, "claude".to_string())
    };

    let (model, model_source) = pick(&spec.model, role_route.map(|r| &r.model), cluster.map(|c| &c.model), &s.defaults.model);
    let (effort, effort_source) = pick(&spec.effort, role_route.map(|r| &r.effort), cluster.map(|c| &c.effort), &s.defaults.effort);

    let (mode, mode_source) = if let Some(m) = spec.permission_mode {
        (m, "session")
    } else if let Some(m) = cluster.and_then(|c| c.permission_mode) {
        (m, "cluster")
    } else {
        (s.defaults.permission_mode, "default")
    };

    Resolved { model, model_source, effort, effort_source, mode, mode_source: mode_source.into() }
}

#[derive(Debug, Clone)]
pub struct LaunchPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Human-readable lines printed into the terminal before the process starts.
    pub notes: Vec<String>,
    pub claude_session_id: Option<String>,
    pub resumed: bool,
}

pub fn claude_config_dir(home: &Path) -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| home.join(".claude"))
}

/// Claude Code stores transcripts at `<config>/projects/<cwd with every
/// non-alphanumeric char replaced by '-'>/<session-id>.jsonl`.
pub fn project_dir_name(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// Whether a resumable transcript exists. Checks the expected folder first,
/// then scans all project folders (handles path-encoding differences and
/// sessions whose cwd changed).
pub fn transcript_exists(home: &Path, cwd: &str, id: &str) -> bool {
    if uuid::Uuid::parse_str(id).is_err() {
        return false;
    }
    let projects = claude_config_dir(home).join("projects");
    let file = format!("{id}.jsonl");
    if projects.join(project_dir_name(cwd)).join(&file).is_file() {
        return true;
    }
    std::fs::read_dir(&projects)
        .map(|rd| rd.flatten().any(|e| e.path().join(&file).is_file()))
        .unwrap_or(false)
}

pub fn peer_prompt(cli: &str) -> String {
    format!(
        "You are running inside Nebulon, a multi-session terminal orchestrator. Other Claude sessions may run in parallel. \
Your session name is in $NEBULON_SESSION_NAME. You can coordinate with peers via the `nebulon` CLI (also at \"{cli}\"): \
`nebulon list` (sessions + status), `nebulon read <name> --lines 80` (peer's recent screen output), \
`nebulon send <name> \"message\"` (type a message into a peer and submit it), \
`nebulon wait <name> --until idle --timeout 600` (block until a peer finishes), \
`nebulon spawn --name <n> --role tester --prompt \"...\"` (start a helper session). \
Only use these when the user's task calls for cooperating with other sessions."
    )
}

pub struct PlanInput<'a> {
    pub spec: &'a SessionSpec,
    pub resolved: &'a Resolved,
    pub settings: &'a Settings,
    pub env: &'a EnvInfo,
    pub hooks_file: Option<&'a Path>,
    /// Shared skills plugin folder, when enabled and not empty.
    pub plugin_dir: Option<&'a Path>,
    pub fresh: bool,
}

pub fn plan(i: PlanInput) -> Result<LaunchPlan> {
    let s = i.settings;
    let program = platform::resolve_program(&s.claude_command, &i.env.path_env).ok_or_else(|| {
        anyhow!(
            "Claude Code CLI `{}` not found on PATH. Install it (https://docs.anthropic.com/claude-code) or set the full path in Settings → Claude command.",
            s.claude_command
        )
    })?;

    let mut args: Vec<String> = vec![];
    let mut notes = vec![];

    // Resume an existing conversation if we can prove it exists; otherwise
    // pin a new id up-front so we can resume it after any crash or reboot.
    let mut resumed = false;
    let claude_id = match (&i.spec.claude_session_id, i.fresh) {
        (Some(id), false) if transcript_exists(&i.env.home, &i.spec.cwd, id) => {
            resumed = true;
            args.extend(["--resume".into(), id.clone()]);
            notes.push(format!("resuming Claude conversation {}", &id[..8.min(id.len())]));
            id.clone()
        }
        (Some(id), false) => {
            let new = new_id();
            notes.push(format!(
                "previous Claude conversation {} not found; starting a fresh one (history above is preserved)",
                &id[..8.min(id.len())]
            ));
            args.extend(["--session-id".into(), new.clone()]);
            new
        }
        _ => {
            let new = new_id();
            args.extend(["--session-id".into(), new.clone()]);
            new
        }
    };

    // Values are bound with `--flag=value` so a value that starts with `-`
    // can never be parsed as another flag.
    if let Some(m) = &i.resolved.model {
        if !valid_model(m) {
            bail!("invalid model name {m:?}: use letters, digits and . _ - : / [ ]");
        }
        args.push(format!("--model={m}"));
    }
    if let Some(e) = &i.resolved.effort {
        if !valid_effort(e) {
            bail!("invalid effort {e:?}: use low, medium, high, xhigh or max");
        }
        args.push(format!("--effort={e}"));
    }
    args.extend(s.permission_args.for_mode(i.resolved.mode).iter().cloned());
    if s.pass_session_name && !i.spec.name.trim().is_empty() {
        args.push(format!("--name={}", i.spec.name));
    }
    if let Some(h) = i.hooks_file {
        args.extend(["--settings".into(), h.to_string_lossy().into_owned()]);
    }
    if let Some(p) = i.plugin_dir {
        args.push(format!("--plugin-dir={}", p.to_string_lossy()));
    }
    if s.peer_awareness {
        args.extend(["--append-system-prompt".into(), peer_prompt(&i.env.exe.to_string_lossy().replace('\\', "/"))]);
    }
    args.extend(i.spec.extra_args.iter().cloned());
    if !resumed {
        if let Some(p) = nonempty(&i.spec.initial_prompt) {
            if i.spec.claude_session_id.is_none() {
                // `--` ends option parsing: the prompt is always text, never a
                // flag such as --dangerously-skip-permissions or --settings.
                args.push("--".into());
                args.push(p);
            }
        }
    }

    let (program, args) = platform::wrap_script(program, args);
    Ok(LaunchPlan { program, args, notes, claude_session_id: Some(claude_id), resumed })
}

/// Model ids and aliases Claude accepts (`opus`, `claude-sonnet-5-5`, `sonnet[1m]`, ...).
pub fn valid_model(m: &str) -> bool {
    let m = m.trim();
    !m.is_empty()
        && m.len() <= 100
        && !m.starts_with('-')
        && m.chars().all(|c| c.is_ascii_alphanumeric() || "._-:/[]".contains(c))
}

pub fn valid_effort(e: &str) -> bool {
    matches!(e.trim(), "low" | "medium" | "high" | "xhigh" | "max")
}

/// Claude Code hooks that report status back to Nebulon. Each hook runs
/// `nebulon hook <Event>`; the Nebulon session id travels via the
/// NEBULON_SESSION_ID env var inherited by Claude and its hooks.
pub fn hooks_settings_json(exe: &Path) -> serde_json::Value {
    // Forward slashes work in both cmd and Git Bash (Claude's hook shell on Windows).
    let exe = exe.to_string_lossy().replace('\\', "/");
    let h = |ev: &str| {
        serde_json::json!([{ "hooks": [{ "type": "command", "command": format!("\"{exe}\" hook {ev}"), "timeout": 5 }] }])
    };
    let hm = |ev: &str| {
        serde_json::json!([{ "matcher": "*", "hooks": [{ "type": "command", "command": format!("\"{exe}\" hook {ev}"), "timeout": 5 }] }])
    };
    serde_json::json!({
        "hooks": {
            "SessionStart": h("SessionStart"),
            "UserPromptSubmit": h("UserPromptSubmit"),
            "PostToolUse": hm("PostToolUse"),
            "Notification": h("Notification"),
            "Stop": h("Stop"),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings::default()
    }

    #[test]
    fn precedence() {
        let s = settings();
        let mut spec = SessionSpec { role: Some("Tester".into()), ..Default::default() };
        let cl = Cluster { model: Some("sonnet".into()), permission_mode: Some(PermissionMode::Auto), ..Default::default() };
        let r = resolve(&spec, Some(&cl), &s);
        assert_eq!(r.model.as_deref(), Some("haiku"));
        assert_eq!(r.model_source, "role:tester");
        assert_eq!(r.mode, PermissionMode::Auto);
        assert_eq!(r.mode_source, "cluster");

        // token saver off -> role ignored, cluster wins
        let mut s2 = settings();
        s2.token_saver.enabled = false;
        let r = resolve(&spec, Some(&cl), &s2);
        assert_eq!(r.model.as_deref(), Some("sonnet"));
        assert_eq!(r.effort, None);

        // session explicit wins over everything
        spec.model = Some("opus".into());
        spec.permission_mode = Some(PermissionMode::Normal);
        let r = resolve(&spec, Some(&cl), &s);
        assert_eq!((r.model.as_deref(), r.model_source.as_str()), (Some("opus"), "session"));
        assert_eq!(r.mode, PermissionMode::Normal);

        // nothing anywhere -> Claude's own default
        let r = resolve(&SessionSpec::default(), None, &s2);
        assert_eq!((r.model, r.model_source.as_str()), (None, "claude"));
    }

    #[test]
    fn model_and_effort_validation() {
        for ok in ["opus", "claude-sonnet-5-5", "sonnet[1m]", "us.anthropic.claude-opus-5-5:0", "opusplan"] {
            assert!(valid_model(ok), "{ok}");
        }
        for bad in ["--dangerously-skip-permissions", "-x", "opus;calc", "a b", "", "x'y"] {
            assert!(!valid_model(bad), "{bad}");
        }
        assert!(valid_effort("high") && !valid_effort("--x") && !valid_effort("ultra"));
    }

    #[test]
    fn dir_name_matches_claude() {
        assert_eq!(project_dir_name(r"D:\projects\newClaude"), "D--projects-newClaude");
        assert_eq!(project_dir_name("/home/a/my.app"), "-home-a-my-app");
    }

    #[test]
    fn transcript_lookup() {
        let d = tempfile::tempdir().unwrap();
        std::env::set_var("CLAUDE_CONFIG_DIR", d.path());
        let id = new_id();
        assert!(!transcript_exists(d.path(), "/x/y", &id));
        let p = d.path().join("projects").join("-other");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join(format!("{id}.jsonl")), "{}").unwrap();
        assert!(transcript_exists(d.path(), "/x/y", &id), "found via scan");
        assert!(!transcript_exists(d.path(), "/x/y", "../../etc/passwd"));
        std::env::remove_var("CLAUDE_CONFIG_DIR");
    }
}
