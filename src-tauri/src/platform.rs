//! OS differences: PATH resolution, default shells, privilege detection,
//! and launching Windows script shims (`claude.cmd`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct EnvInfo {
    /// Absolute path of the running Nebulon binary (doubles as the CLI).
    pub exe: PathBuf,
    /// PATH used for every child: Nebulon's dir + login-shell PATH + common install dirs.
    pub path_env: String,
    pub is_root: bool,
    pub is_admin: bool,
    pub os: &'static str,
    pub home: PathBuf,
}

#[cfg(windows)]
pub const PATH_SEP: char = ';';
#[cfg(not(windows))]
pub const PATH_SEP: char = ':';

pub fn detect() -> EnvInfo {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("nebulon"));
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let path_env = build_path(&exe, &home);
    EnvInfo {
        exe,
        path_env,
        is_root: is_root(),
        is_admin: is_admin(),
        os: std::env::consts::OS,
        home,
    }
}

fn build_path(exe: &Path, home: &Path) -> String {
    let mut parts: Vec<String> = vec![];
    if let Some(d) = exe.parent() {
        parts.push(d.to_string_lossy().into_owned());
    }
    if let Some(p) = login_shell_path() {
        parts.extend(p.split(PATH_SEP).map(String::from));
    }
    if let Ok(p) = std::env::var("PATH") {
        parts.extend(p.split(PATH_SEP).map(String::from));
    }
    let h = |s: &str| home.join(s).to_string_lossy().into_owned();
    #[cfg(windows)]
    {
        parts.push(h(".local\\bin"));
        if let Ok(a) = std::env::var("APPDATA") {
            parts.push(format!("{a}\\npm"));
        }
    }
    #[cfg(not(windows))]
    {
        for p in [".local/bin", ".claude/local", ".npm-global/bin", ".bun/bin", ".volta/bin"] {
            parts.push(h(p));
        }
        for p in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"] {
            parts.push(p.into());
        }
    }
    let mut seen = std::collections::HashSet::new();
    parts.retain(|p| !p.is_empty() && seen.insert(p.clone()));
    parts.join(&PATH_SEP.to_string())
}

/// GUI apps on macOS (and some Linux launchers) inherit a minimal PATH, so
/// `claude` installed via npm/homebrew isn't found. Ask the user's login
/// shell for its real PATH, with a hard timeout so a slow rc file can't hang us.
#[cfg(not(windows))]
fn login_shell_path() -> Option<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let mut child = Command::new(&shell)
        .args(["-l", "-i", "-c", "printf '__NEBULON_PATH__=%s\\n' \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let mut out = child.stdout.take()?;
    std::thread::spawn(move || {
        use std::io::Read;
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        let _ = tx.send(s);
    });
    let res = rx.recv_timeout(Duration::from_secs(4)).ok();
    let _ = child.kill();
    let _ = child.wait();
    res?.lines()
        .find_map(|l| l.strip_prefix("__NEBULON_PATH__=").map(|s| s.trim().to_string()))
}

#[cfg(windows)]
fn login_shell_path() -> Option<String> {
    let _ = (Command::new("cmd"), Stdio::null(), Duration::from_secs(0));
    None
}

#[cfg(unix)]
fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}
#[cfg(not(unix))]
fn is_root() -> bool {
    false
}

#[cfg(windows)]
fn is_admin() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}
#[cfg(not(windows))]
fn is_admin() -> bool {
    is_root()
}

pub fn resolve_program(name: &str, path_env: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() {
        return p.exists().then(|| p.to_path_buf());
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    which::which_in(name, Some(path_env), cwd).ok()
}

/// Default interactive shell for plain terminal sessions.
pub fn default_shell(override_: Option<&str>, path_env: &str) -> (PathBuf, Vec<String>) {
    if let Some(s) = override_.filter(|s| !s.trim().is_empty()) {
        let mut parts = s.split_whitespace();
        let prog = parts.next().unwrap_or(s);
        let args = parts.map(String::from).collect();
        let resolved = resolve_program(prog, path_env).unwrap_or_else(|| PathBuf::from(prog));
        return (resolved, args);
    }
    #[cfg(windows)]
    {
        for c in ["pwsh.exe", "powershell.exe"] {
            if let Some(p) = resolve_program(c, path_env) {
                return (p, vec!["-NoLogo".into()]);
            }
        }
        let comspec = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
        (PathBuf::from(comspec), vec![])
    }
    #[cfg(not(windows))]
    {
        let sh = std::env::var("SHELL").ok().filter(|s| Path::new(s).exists()).unwrap_or_else(|| {
            if cfg!(target_os = "macos") { "/bin/zsh".into() } else { "/bin/bash".into() }
        });
        (PathBuf::from(sh), vec!["-l".into()])
    }
}

/// Windows can't exec `.cmd`/`.bat`/`.ps1` shims directly through ConPTY,
/// and `cmd /c` quoting breaks on arguments with spaces or quotes. Route
/// shims through PowerShell with single-quoted literal arguments instead.
pub fn wrap_script(program: PathBuf, args: Vec<String>) -> (PathBuf, Vec<String>) {
    let ext = program.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if !cfg!(windows) || !matches!(ext.as_str(), "cmd" | "bat" | "ps1") {
        return (program, args);
    }
    let q = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let mut script = format!("& {}", q(&program.to_string_lossy()));
    for a in &args {
        script.push(' ');
        script.push_str(&q(a));
    }
    script.push_str("; exit $LASTEXITCODE");
    let ps = which::which("pwsh.exe").or_else(|_| which::which("powershell.exe"))
        .unwrap_or_else(|_| PathBuf::from("powershell.exe"));
    (ps, vec!["-NoLogo".into(), "-NoProfile".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-Command".into(), script])
}

/// Run git and return trimmed stdout on success.
pub fn git(cwd: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(cwd).args(args).stdin(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Like [`git`] but returns stderr on failure, for user-facing errors.
pub fn git_checked(cwd: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(cwd).args(args).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("git not available: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Canonical, comparable form of a path (resolves symlinks, case-folds on
/// Windows/macOS, strips the `\\?\` prefix).
pub fn canon(p: &Path) -> String {
    let c = dunce_canon(p);
    let s = c.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/').to_string();
    if cfg!(any(windows, target_os = "macos")) { s.to_lowercase() } else { s }
}

fn dunce_canon(p: &Path) -> PathBuf {
    let c = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = c.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        if !rest.starts_with("UNC\\") {
            return PathBuf::from(rest);
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_noop_for_exe() {
        let (p, a) = wrap_script(PathBuf::from("claude.exe"), vec!["--x".into()]);
        assert_eq!(p, PathBuf::from("claude.exe"));
        assert_eq!(a, vec!["--x".to_string()]);
    }

    #[cfg(windows)]
    #[test]
    fn wrap_cmd_quotes() {
        let (_, a) = wrap_script(PathBuf::from(r"C:\npm\claude.cmd"), vec!["it's here".into(), "--model".into()]);
        assert_eq!(a.last().unwrap(), r"& 'C:\npm\claude.cmd' 'it''s here' '--model'; exit $LASTEXITCODE");
    }

    #[test]
    fn canon_trailing_slash() {
        let d = tempfile::tempdir().unwrap();
        let a = canon(d.path());
        let b = canon(&d.path().join("."));
        assert_eq!(a, b);
    }
}
