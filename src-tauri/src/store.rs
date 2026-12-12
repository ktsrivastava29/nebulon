//! Crash-safe persistence for `workspace.json`.
//!
//! Save protocol (survives power loss at any instruction):
//!   1. write full JSON to `workspace.json.tmp`, fsync it
//!   2. copy the current good `workspace.json` to `workspace.json.bak`
//!   3. atomically rename tmp -> `workspace.json` (rename is atomic on
//!      NTFS/APFS/ext4), fsync the directory where supported
//!
//! Load protocol: main -> bak -> tmp. A file that fails to parse is moved
//! aside as `*.corrupt-<ts>` so it is never silently overwritten.

use crate::model::Workspace;
use anyhow::{Context, Result};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

pub struct Store {
    dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LoadSource {
    Main,
    Backup,
    Temp,
    Fresh,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        make_private_dir(&dir)?;
        Ok(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn main_path(&self) -> PathBuf {
        self.dir.join("workspace.json")
    }
    fn bak_path(&self) -> PathBuf {
        self.dir.join("workspace.json.bak")
    }
    fn tmp_path(&self) -> PathBuf {
        self.dir.join("workspace.json.tmp")
    }

    pub fn load(&self) -> (Workspace, LoadSource) {
        let candidates = [
            (self.main_path(), LoadSource::Main),
            (self.bak_path(), LoadSource::Backup),
            (self.tmp_path(), LoadSource::Temp),
        ];
        for (path, src) in candidates {
            match fs::read(&path) {
                Ok(bytes) => match serde_json::from_slice::<Workspace>(&bytes) {
                    Ok(mut ws) => {
                        ws.normalize();
                        return (ws, src);
                    }
                    Err(_) => {
                        let ts = crate::model::now_ms();
                        let aside = path.with_extension(format!("corrupt-{ts}"));
                        let _ = fs::rename(&path, aside);
                    }
                },
                Err(_) => continue,
            }
        }
        (Workspace::default(), LoadSource::Fresh)
    }

    pub fn save(&self, ws: &Workspace) -> Result<()> {
        let json = serde_json::to_vec_pretty(ws)?;
        let tmp = self.tmp_path();
        {
            let mut f = File::create(&tmp).context("create tmp")?;
            f.write_all(&json)?;
            f.sync_all()?;
        }
        let main = self.main_path();
        if main.exists() {
            // Only rotate a backup that is itself valid JSON.
            if let Ok(bytes) = fs::read(&main) {
                if serde_json::from_slice::<serde_json::Value>(&bytes).is_ok() {
                    let _ = write_synced(&self.bak_path(), &bytes);
                }
            }
        }
        fs::rename(&tmp, &main).context("rename tmp -> workspace.json")?;
        sync_dir(&self.dir);
        Ok(())
    }
}

pub fn write_synced(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = File::create(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

/// Write a file atomically (tmp + rename). Used for small side files.
/// Create a folder only the current user can open (0700 on Unix; on Windows
/// the per-user profile folder already restricts access). Everything Nebulon
/// stores (control token, workspace, terminal history) lives under it.
pub fn make_private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).with_context(|| format!("secure {}", dir.display()))?;
    }
    Ok(())
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp-write");
    write_synced(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(unix)]
fn sync_dir(dir: &Path) {
    if let Ok(f) = File::open(dir) {
        let _ = f.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn roundtrip_and_backup() {
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path()).unwrap();
        let mut ws = Workspace::default();
        ws.clusters.push(Cluster { id: "c1".into(), name: "Backend  ✨ (exact)".into(), ..Default::default() });
        st.save(&ws).unwrap();
        ws.clusters[0].name = "v2".into();
        st.save(&ws).unwrap();
        let (loaded, src) = st.load();
        assert_eq!(src, LoadSource::Main);
        assert_eq!(loaded.clusters[0].name, "v2");
        // corrupt main -> falls back to bak (previous version), quarantines main
        fs::write(d.path().join("workspace.json"), b"{\"clusters\": [ trunc").unwrap();
        let (loaded, src) = st.load();
        assert_eq!(src, LoadSource::Backup);
        assert_eq!(loaded.clusters[0].name, "Backend  ✨ (exact)");
        assert!(fs::read_dir(d.path()).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("corrupt")));
    }

    #[test]
    fn crash_before_rename_keeps_old() {
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path()).unwrap();
        let mut ws = Workspace::default();
        ws.sessions.push(SessionSpec { id: "s".into(), name: "tester".into(), ..Default::default() });
        st.save(&ws).unwrap();
        // simulate crash: half-written tmp left behind
        fs::write(d.path().join("workspace.json.tmp"), b"{\"sessi").unwrap();
        let (loaded, src) = st.load();
        assert_eq!(src, LoadSource::Main);
        assert_eq!(loaded.sessions[0].name, "tester");
    }

    #[test]
    fn missing_fields_load_with_defaults() {
        let d = tempfile::tempdir().unwrap();
        fs::write(
            d.path().join("workspace.json"),
            br#"{"sessions":[{"id":"a","name":"x","clusterId":"gone"}],"futureField":1}"#,
        )
        .unwrap();
        let (ws, _) = Store::new(d.path()).unwrap().load();
        assert_eq!(ws.sessions[0].cluster_id, None); // dangling cluster repaired
        assert!(ws.settings.token_saver.enabled);
    }
}
