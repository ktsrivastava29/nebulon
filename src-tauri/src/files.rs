//! Clickable file paths in terminal output (Ctrl/⌘+click `src/main.rs:42`)
//! and saving text to a file the user picked.
//!
//! Paths come from terminal output, so they are untrusted: they are resolved
//! against the session's folder, must name an existing file, and are opened in
//! an editor (never run). Without an editor, the default app is used, except
//! for executables, which are only shown in the file manager.

use crate::platform;
use anyhow::{anyhow, bail, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `path` resolved against `cwd` when relative (`~/` = home). No existence check.
pub fn resolve(cwd: &str, home: &Path, path: &str) -> PathBuf {
    let p = path.trim();
    if let Some(rest) = p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
        return home.join(rest);
    }
    let pb = PathBuf::from(p);
    if pb.is_absolute() { pb } else { Path::new(cwd).join(pb) }
}

/// Which of `paths` name existing files (for underlining only real paths).
pub fn existing(cwd: &str, home: &Path, paths: &[String]) -> Vec<bool> {
    paths.iter().take(64).map(|p| p.len() < 1024 && resolve(cwd, home, p).is_file()).collect()
}

/// The editor command to use: the setting, else VS Code or Cursor if installed.
fn editor(setting: Option<&str>, path_env: &str) -> Option<PathBuf> {
    match setting.map(str::trim).filter(|s| !s.is_empty()) {
        Some("default") => None,
        Some(name) => platform::resolve_program(name, path_env),
        None => ["code", "cursor", "codium"].iter().find_map(|c| platform::resolve_program(c, path_env)),
    }
}

/// Open `path` (from terminal output) at `line`/`col`.
/// Returns how it was opened: "editor", "app" or "revealed".
pub fn open_at(cwd: &str, home: &Path, path_env: &str, editor_setting: Option<&str>, path: &str, line: Option<u32>, col: Option<u32>) -> Result<&'static str> {
    let full = resolve(cwd, home, path);
    let full = full.canonicalize().map_err(|_| anyhow!("{path} doesn't exist"))?;
    if !full.is_file() {
        bail!("{path} is not a file");
    }
    if let Some(ed) = editor(editor_setting, path_env) {
        // VS Code, Cursor and VSCodium all take `-g file:line:col`.
        let mut target = full.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        if let Some(l) = line {
            target.push_str(&format!(":{l}"));
            if let Some(c) = col {
                target.push_str(&format!(":{c}"));
            }
        }
        let mut cmd = Command::new(ed);
        cmd.arg("-g").arg(target).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.env("PATH", path_env).spawn()?;
        return Ok("editor");
    }
    if crate::changes::is_executable(&full.to_string_lossy()) {
        platform::reveal(&full)?;
        return Ok("revealed");
    }
    platform::open_file(&full)?;
    Ok("app")
}

/// Write text to a file the user chose in a save dialog.
pub fn save_text(path: &str, text: &str) -> Result<()> {
    let p = Path::new(path);
    if !p.is_absolute() || p.is_dir() {
        bail!("choose a file to save to");
    }
    std::fs::write(p, text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_and_checks() {
        let dir = std::env::temp_dir().join(format!("nebulon-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "x").unwrap();
        let cwd = dir.to_string_lossy().to_string();
        let home = dir.join("home");
        let found = existing(&cwd, &home, &["src/a.rs".into(), "src/missing.rs".into(), "src".into(), dir.join("src/a.rs").to_string_lossy().into()]);
        assert_eq!(found, [true, false, false, true]);
        assert_eq!(resolve(&cwd, &home, "~/x.txt"), home.join("x.txt"));
        assert!(open_at(&cwd, &home, "", Some("default"), "nope.rs", Some(1), None).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_needs_a_file_path() {
        assert!(save_text("relative.txt", "x").is_err());
        let p = std::env::temp_dir().join(format!("nebulon-save-{}.txt", uuid::Uuid::new_v4()));
        save_text(&p.to_string_lossy(), "hello").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "hello");
        let _ = std::fs::remove_file(&p);
    }
}
