//! In-app updates. Checking asks GitHub for the latest release (with the
//! system `curl`, present on Windows 10+, macOS and Linux). Installing writes
//! the same install script the README gives (embedded in this binary, pinned
//! to the checked version, so it verifies the SHA-256 checksum the same way),
//! starts a small helper that waits for Nebulon to quit, runs it and starts
//! Nebulon again, then Nebulon quits. Sessions resume on the next start.

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

const REPO: &str = "ktsrivastava29/nebulon";
#[cfg(windows)]
const INSTALL_PS1: &str = include_str!("../../scripts/install.ps1");
#[cfg(unix)]
const INSTALL_SH: &str = include_str!("../../scripts/install.sh");

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub available: bool,
    /// Changelog sections newer than the running version (Markdown).
    pub notes: String,
    pub url: String,
    /// False when this copy was not installed by the installer (a dev build,
    /// an .msi in Program Files, a .deb...): then the UI offers the download page.
    pub can_install: bool,
}

/// Parse "v1.2.3" / "1.2.3-beta" into comparable numbers.
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let core = v.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse_version(latest), parse_version(current)), (Some(l), Some(c)) if l > c)
}

/// The changelog sections for versions newer than `current`, newest first.
pub fn notes_since(changelog: &str, current: &str) -> String {
    let mut out = String::new();
    let mut keep = false;
    for line in changelog.lines() {
        if let Some(rest) = line.strip_prefix("## [") {
            let ver = rest.split(']').next().unwrap_or("");
            keep = is_newer(ver, current);
        }
        if keep {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.trim().to_string()
}

fn curl(url: &str) -> Result<String> {
    curl_with(&["-fsSL"], url)
}

fn curl_with(flags: &[&str], url: &str) -> Result<String> {
    let mut cmd = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    cmd.args(flags).args(["--proto", "=https", "-m", "20", "-H", "User-Agent: nebulon-updater", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().context("couldn't run curl to check for updates")?;
    if !out.status.success() {
        bail!("couldn't reach GitHub to check for updates ({})", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Where the installer puts Nebulon, if this copy is there: the path to
/// start again after updating (the .app bundle on macOS, the AppImage on Linux).
pub fn installed_target(exe: &Path) -> Option<PathBuf> {
    let same = |a: &Path, b: &Path| {
        let (a, b) = (a.canonicalize().unwrap_or(a.into()), b.canonicalize().unwrap_or(b.into()));
        if cfg!(windows) { a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()) } else { a == b }
    };
    if cfg!(windows) {
        let dir = dirs::data_local_dir()?.join("Nebulon").join("nebulon.exe");
        return same(exe, &dir).then(|| exe.to_path_buf());
    }
    if cfg!(target_os = "macos") {
        // .../Nebulon.app/Contents/MacOS/nebulon in /Applications or ~/Applications
        let app = exe.parent()?.parent()?.parent()?;
        let ok = [PathBuf::from("/Applications/Nebulon.app"), dirs::home_dir()?.join("Applications/Nebulon.app")].iter().any(|p| same(app, p));
        return ok.then(|| app.to_path_buf());
    }
    // Linux: only the AppImage in ~/.local/bin updates without sudo.
    let image = PathBuf::from(std::env::var_os("APPIMAGE")?);
    same(&image, &dirs::home_dir()?.join(".local/bin/nebulon")).then_some(image)
}

/// The tag in a `…/releases/tag/<tag>` URL, if it looks like a version.
pub fn tag_from_release_url(url: &str) -> Option<String> {
    let tag = url.trim().rsplit_once("/releases/tag/")?.1.trim_end_matches('/');
    (tag.starts_with('v') && parse_version(tag).is_some() && tag.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')))
        .then(|| tag.to_string())
}

/// The latest release, from the `releases/latest` redirect on github.com.
/// Not the GitHub API: that allows only 60 requests an hour per internet
/// connection, shared with everything else on it, and then refuses (403).
fn latest_release() -> Result<(String, String)> {
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let target = curl_with(&["-sS", "-o", null, "-w", "%{redirect_url}"], &format!("https://github.com/{REPO}/releases/latest"))?;
    let tag = tag_from_release_url(&target).ok_or_else(|| anyhow!("couldn't find the latest version on GitHub"))?;
    Ok((tag, target.trim().to_string()))
}

pub fn check(exe: &Path) -> Result<UpdateInfo> {
    let current = std::env::var("NEBULON_PRETEND_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_string());
    let (tag, url) = latest_release()?;
    let available = is_newer(&tag, &current);
    let notes = if available {
        curl(&format!("https://raw.githubusercontent.com/{REPO}/{tag}/CHANGELOG.md")).map(|c| notes_since(&c, &current)).unwrap_or_default()
    } else {
        String::new()
    };
    Ok(UpdateInfo {
        current,
        latest: tag.trim_start_matches('v').to_string(),
        available,
        notes,
        url,
        can_install: installed_target(exe).is_some(),
    })
}

/// Start the helper that installs `version` once this process has quit.
/// The caller must quit right after this returns.
pub fn start_install(exe: &Path, data_dir: &Path, version: &str) -> Result<()> {
    if parse_version(version).is_none() {
        bail!("bad version {version:?}");
    }
    let target = installed_target(exe).ok_or_else(|| anyhow!("This copy of Nebulon wasn't installed by the installer, so it can't update itself. Download the new version instead."))?;
    let dir = data_dir.join("update");
    std::fs::create_dir_all(&dir)?;
    let log = dir.join("update.log");
    std::fs::write(dir.join("pending"), version)?;
    let pid = std::process::id().to_string();
    let tag = format!("v{}", version.trim_start_matches('v'));

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::fs::write(dir.join("install.ps1"), INSTALL_PS1)?;
        std::fs::write(
            dir.join("update.ps1"),
            "param([int]$WaitPid, [string]$Exe, [string]$Log)\r\n\
             Start-Transcript -Path $Log -Force | Out-Null\r\n\
             Wait-Process -Id $WaitPid -Timeout 90 -ErrorAction SilentlyContinue\r\n\
             try { & (Join-Path $PSScriptRoot 'install.ps1') } catch { Write-Host \"nebulon: update failed: $_\" }\r\n\
             Stop-Transcript | Out-Null\r\n\
             Start-Process -FilePath $Exe\r\n",
        )?;
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"])
            .arg(dir.join("update.ps1"))
            .args(["-WaitPid", &pid, "-Exe"])
            .arg(&target)
            .arg("-Log")
            .arg(&log)
            .env("NEBULON_VERSION", &tag);
        // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP, and leave any job object
        // so the helper outlives Nebulon; retry without breakaway if refused.
        let base = 0x0800_0000 | 0x0000_0200;
        if cmd.creation_flags(base | 0x0100_0000).spawn().is_err() {
            cmd.creation_flags(base).spawn().context("couldn't start the updater")?;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        std::fs::write(dir.join("install.sh"), INSTALL_SH)?;
        std::fs::write(dir.join("update.sh"), unix_helper(cfg!(target_os = "macos")))?;
        Command::new("/bin/sh")
            .arg(dir.join("update.sh"))
            .arg(&pid)
            .arg(&target)
            .arg(&log)
            .env("NEBULON_VERSION", &tag)
            .process_group(0)
            .spawn()
            .context("couldn't start the updater")?;
    }
    Ok(())
}

/// The macOS/Linux helper: `update.sh <pid> <app to start> <log>`.
pub fn unix_helper(macos: bool) -> String {
    let relaunch = if macos { r#"open "$2""# } else { r#"nohup "$2" >/dev/null 2>&1 &"# };
    format!(
        r#"#!/bin/sh
exec >"$3" 2>&1
i=0
while kill -0 "$1" 2>/dev/null && [ $i -lt 180 ]; do sleep 0.5; i=$((i+1)); done
NEBULON_LINUX_FORMAT=appimage sh "$(dirname "$0")/install.sh" || echo "nebulon: update failed"
{relaunch}
"#
    )
}

/// After a restart: did the update we started finish? Returns (wanted, log path)
/// when an update was pending, and forgets it.
pub fn take_pending(data_dir: &Path) -> Option<(String, String)> {
    let dir = data_dir.join("update");
    let wanted = std::fs::read_to_string(dir.join("pending")).ok()?;
    let _ = std::fs::remove_file(dir.join("pending"));
    Some((wanted.trim().to_string(), dir.join("update.log").to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("v0.1.7", "0.1.6"));
        assert!(is_newer("0.2.0", "0.1.99"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("v0.1.6", "0.1.6"));
        assert!(!is_newer("v0.1.5", "0.1.6"));
        assert!(!is_newer("garbage", "0.1.6"));
        assert_eq!(parse_version("v0.1.7-beta.1"), Some((0, 1, 7)));
    }

    #[test]
    fn unix_helper_script() {
        let s = unix_helper(true);
        assert!(s.starts_with("#!/bin/sh\n") && s.contains("open \"$2\"") && s.contains("/install.sh"));
        if let Ok(path) = std::env::var("NEBULON_DUMP_HELPER") {
            std::fs::write(path, unix_helper(false)).unwrap();
        }
    }

    #[test]
    fn release_redirects() {
        assert_eq!(tag_from_release_url("https://github.com/o/r/releases/tag/v0.1.12\n").as_deref(), Some("v0.1.12"));
        assert_eq!(tag_from_release_url("https://github.com/o/r/releases/tag/v1.0.0-beta.1").as_deref(), Some("v1.0.0-beta.1"));
        assert_eq!(tag_from_release_url("https://github.com/o/r/releases"), None);
        assert_eq!(tag_from_release_url("https://github.com/o/r/releases/tag/v1.0;rm"), None);
        assert_eq!(tag_from_release_url(""), None);
    }

    #[test]
    fn changelog_notes() {
        let c = "# Changelog\n\n## [Unreleased]\n\n## [0.1.8] - x\n- eight\n\n## [0.1.7] - x\n- seven\n\n## [0.1.6] - x\n- six\n";
        let n = notes_since(c, "0.1.6");
        assert!(n.contains("eight") && n.contains("seven") && !n.contains("six") && !n.contains("Unreleased"));
    }
}
