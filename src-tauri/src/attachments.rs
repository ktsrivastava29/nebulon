//! Files pasted or dropped into a session. The webview only gets their bytes,
//! not a path, so they're saved here and the path is typed into the prompt.
//! Old ones are removed at start.

use anyhow::{bail, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const MAX: usize = 50 * 1024 * 1024;
const KEEP: Duration = Duration::from_secs(7 * 24 * 3600);

pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("attachments")
}

/// A file name safe on every OS, keeping the extension Claude uses to spot images.
pub fn clean_name(name: &str) -> String {
    let base = Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let s: String = base.chars().map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect();
    let s = s.trim_matches('.').to_string();
    let s: String = s.chars().rev().take(80).collect::<Vec<_>>().into_iter().rev().collect();
    if s.is_empty() { "pasted".into() } else { s }
}

pub fn save(data_dir: &Path, name: &str, data: &[u8]) -> Result<PathBuf> {
    if data.len() > MAX {
        bail!("That file is over 50 MB");
    }
    let dir = dir(data_dir);
    crate::store::make_private_dir(&dir)?;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let path = dir.join(format!("{}-{}", &id[..8], clean_name(name)));
    std::fs::write(&path, data)?;
    Ok(path)
}

/// Delete attachments older than a week.
pub fn sweep(data_dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir(data_dir)) else { return };
    let now = SystemTime::now();
    for e in rd.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| now.duration_since(t).ok()).is_some_and(|age| age > KEEP);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(clean_name("shot 1.png"), "shot_1.png");
        assert_eq!(clean_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_name(""), "pasted");
        assert_eq!(clean_name(".."), "pasted");
        assert!(clean_name(&format!("{}.png", "a".repeat(200))).ends_with(".png"));
    }

    #[test]
    fn saves_inside_dir() {
        let d = std::env::temp_dir().join(format!("nebulon-att-{}", uuid::Uuid::new_v4()));
        let p = save(&d, "../x.txt", b"hi").unwrap();
        assert!(p.starts_with(dir(&d)) && std::fs::read(&p).unwrap() == b"hi");
        let _ = std::fs::remove_dir_all(&d);
    }
}
