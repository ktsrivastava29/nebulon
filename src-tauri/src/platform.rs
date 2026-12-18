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
    let q = |s: &str| ps_quote(s);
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

/// Quote a string as a PowerShell single-quoted literal. PowerShell treats
/// the typographic quotes U+2018..U+201B like `'`, so all of them are
/// doubled; otherwise a value such as `x’; calc; ’` would break out.
pub fn ps_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// Is this a plain web link that is safe to hand to the OS browser?
pub fn is_web_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && url.len() <= 4096
        && !url.chars().any(|c| c.is_control() || c.is_whitespace() || c == '"' || c == '`')
}

/// Open an http(s) URL in the default browser, without going through a shell.
pub fn open_url(url: &str) -> anyhow::Result<()> {
    if !is_web_url(url) {
        anyhow::bail!("only http and https links can be opened");
    }
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("rundll32.exe");
        c.args(["url.dll,FileProtocolHandler", url]).creation_flags(0x0800_0000);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    Ok(())
}

/// Show a folder in the system file manager (no shell involved).
pub fn open_folder(dir: &Path) -> anyhow::Result<()> {
    if !dir.is_dir() {
        anyhow::bail!("{} is not a folder", dir.display());
    }
    #[cfg(windows)]
    let prog = "explorer.exe";
    #[cfg(target_os = "macos")]
    let prog = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let prog = "xdg-open";
    Command::new(prog).arg(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    Ok(())
}

/// Open a file with its default app (caller must refuse executables).
pub fn open_file(path: &Path) -> anyhow::Result<()> {
    // explorer.exe opens a file with its default app, including Microsoft
    // Store apps (Windows 11 Notepad, Photos), which ShellExec_RunDLL silently
    // ignored. It doesn't accept the \\?\ prefix that canonicalize adds.
    #[cfg(windows)]
    let mut cmd = {
        let shown = path.to_string_lossy();
        let mut c = Command::new("explorer.exe");
        c.arg(shown.strip_prefix(r"\\?\").unwrap_or(&shown));
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(path);
        c
    };
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    Ok(())
}

/// Show a file (selected) or folder in the system file manager.
pub fn reveal(path: &Path) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        let mut c = Command::new("explorer.exe");
        if path.is_file() {
            // explorer parses its own command line: /select,"path"
            use std::os::windows::process::CommandExt;
            c.raw_arg(format!("/select,\"{}\"", path.display()));
        } else {
            c.arg(path);
        }
        c.spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        let mut c = Command::new("open");
        if path.is_file() { c.arg("-R"); }
        c.arg(path).spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = if path.is_file() { path.parent().unwrap_or(path) } else { path };
        Command::new("xdg-open").arg(dir).spawn()?;
    }
    Ok(())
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
    fn ps_quote_doubles_every_quote_kind() {
        assert_eq!(ps_quote("a'b"), "'a''b'");
        assert_eq!(ps_quote("x\u{2019}y"), "'x\u{2019}\u{2019}y'");
        assert_eq!(ps_quote("\u{2018}\u{201A}\u{201B}"), "'\u{2018}\u{2018}\u{201A}\u{201A}\u{201B}\u{201B}'");
    }

    /// Real PowerShell: injection payloads must come back as literal text.
    #[cfg(windows)]
    #[test]
    fn ps_quote_blocks_injection_in_real_powershell() {
        let payloads = [
            "x'; Write-Output INJECTED; '",
            "x\u{2019}; Write-Output INJECTED; \u{2019}",
            "x\u{2018}; Write-Output INJECTED; \u{201B}",
            "$(Write-Output INJECTED)",
            "`; Write-Output INJECTED",
            "don\u{2019}t break",
        ];
        for p in payloads {
            let out = std::process::Command::new("powershell.exe")
                .args(["-NoLogo", "-NoProfile", "-Command", &format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; Write-Output {}", ps_quote(p))])
                .output()
                .expect("powershell");
            let text = String::from_utf8_lossy(&out.stdout);
            assert_eq!(text.trim_end(), p, "payload not literal: {p:?} -> {text:?}");
            assert!(!text.lines().any(|l| l.trim() == "INJECTED"), "executed: {p:?}");
        }
    }

    #[test]
    fn web_url_filter() {
        assert!(is_web_url("https://example.com/a?b=c#d"));
        assert!(is_web_url("HTTP://example.com"));
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "ms-settings:", "https://x.com/\" & calc", "https://a b", "ftp://x", "https://x\n"] {
            assert!(!is_web_url(bad), "{bad}");
        }
    }

    #[test]
    fn canon_trailing_slash() {
        let d = tempfile::tempdir().unwrap();
        let a = canon(d.path());
        let b = canon(&d.path().join("."));
        assert_eq!(a, b);
    }
}
