//! Detects Claude sessions that can edit the same files, and isolates a
//! session into its own git worktree on request.
//!
//! Two sessions overlap when they share a git worktree root, or when one
//! working directory contains the other. Separate worktrees of one repo are
//! isolated (different checkouts), which is exactly what "isolate" creates.

use crate::model::{SessionKind, SessionSpec, WorktreeInfo};
use crate::platform::{canon, git, git_checked};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct RootCache {
    roots: Mutex<HashMap<String, Option<String>>>,
}

impl RootCache {
    /// Canonical worktree root for a directory (cached; git is spawned once per dir).
    pub fn root(&self, cwd: &str) -> Option<String> {
        if let Some(v) = self.roots.lock().get(cwd) {
            return v.clone();
        }
        let v = git(Path::new(cwd), &["rev-parse", "--show-toplevel"]).map(|r| canon(Path::new(&r)));
        self.roots.lock().insert(cwd.to_string(), v.clone());
        v
    }
    pub fn invalidate(&self) {
        self.roots.lock().clear();
    }
}

fn contains(a: &str, b: &str) -> bool {
    a == b || b.starts_with(&format!("{a}/"))
}

/// Map of session id -> ids of the other Claude sessions it overlaps with.
pub fn find(sessions: &[SessionSpec], cache: &RootCache) -> HashMap<String, Vec<String>> {
    let items: Vec<(String, String, Option<String>)> = sessions
        .iter()
        .filter(|s| s.kind == SessionKind::Claude && !s.cwd.is_empty())
        .map(|s| (s.id.clone(), canon(Path::new(&s.cwd)), cache.root(&s.cwd)))
        .collect();
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for i in 0..items.len() {
        for j in (i + 1)..items.len() {
            let (a, b) = (&items[i], &items[j]);
            let overlap = match (&a.2, &b.2) {
                (Some(ra), Some(rb)) => ra == rb,
                _ => contains(&a.1, &b.1) || contains(&b.1, &a.1),
            };
            if overlap {
                out.entry(a.0.clone()).or_default().push(b.0.clone());
                out.entry(b.0.clone()).or_default().push(a.0.clone());
            }
        }
    }
    out
}

pub fn slug(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() { "session".into() } else { s.chars().take(40).collect() }
}

/// Create (or reuse) `<repo>/.nebulon/worktrees/<slug>` on branch
/// `nebulon/<slug>`, keeping the same sub-directory as `cwd`.
/// `.nebulon/` is added to `.git/info/exclude` (local-only, no tracked change).
pub fn create_worktree(cwd: &str, name: &str) -> Result<(String, WorktreeInfo), String> {
    let cwdp = Path::new(cwd);
    let root = git_checked(cwdp, &["rev-parse", "--show-toplevel"]).map_err(|e| format!("not a git repository: {e}"))?;
    let rootp = PathBuf::from(&root);
    let rel = canon_rel(&rootp, cwdp);
    let base = slug(name);
    let mut n = 0;
    let (slug, path) = loop {
        let s = if n == 0 { base.clone() } else { format!("{base}-{n}") };
        let p = rootp.join(".nebulon").join("worktrees").join(&s);
        if !p.exists() {
            break (s, p);
        }
        n += 1;
    };
    let branch = format!("nebulon/{slug}");
    let path_s = path.to_string_lossy().into_owned();
    let branch_exists = git(&rootp, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_some();
    let res = if branch_exists {
        git_checked(&rootp, &["worktree", "add", &path_s, &branch])
    } else {
        git_checked(&rootp, &["worktree", "add", "-b", &branch, &path_s])
    };
    res.map_err(|e| format!("git worktree add failed: {e}"))?;

    if let Some(common) = git(&rootp, &["rev-parse", "--git-common-dir"]) {
        let common = if Path::new(&common).is_absolute() { PathBuf::from(common) } else { rootp.join(common) };
        let excl = common.join("info").join("exclude");
        let cur = std::fs::read_to_string(&excl).unwrap_or_default();
        if !cur.lines().any(|l| l.trim() == ".nebulon/") {
            let _ = std::fs::create_dir_all(excl.parent().unwrap());
            let _ = std::fs::write(&excl, format!("{cur}{}.nebulon/\n", if cur.is_empty() || cur.ends_with('\n') { "" } else { "\n" }));
        }
    }
    let new_cwd = match rel {
        Some(r) if !r.is_empty() => path.join(r),
        _ => path.clone(),
    };
    Ok((
        new_cwd.to_string_lossy().into_owned(),
        WorktreeInfo { repo_root: root, branch, path: path_s },
    ))
}

fn canon_rel(root: &Path, cwd: &Path) -> Option<String> {
    let r = canon(root);
    let c = canon(cwd);
    c.strip_prefix(&r).map(|s| s.trim_start_matches('/').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(id: &str, cwd: &Path) -> SessionSpec {
        SessionSpec { id: id.into(), cwd: cwd.to_string_lossy().into(), ..Default::default() }
    }

    #[test]
    fn nested_dirs_overlap_siblings_dont() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a");
        let b = d.path().join("b");
        std::fs::create_dir_all(a.join("sub")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let cache = RootCache::default();
        let mut shell = spec("sh", &a);
        shell.kind = SessionKind::Shell;
        let c = find(&[spec("1", &a), spec("2", &a.join("sub")), spec("3", &b), shell], &cache);
        assert_eq!(c.get("1").unwrap(), &vec!["2".to_string()]);
        assert!(!c.contains_key("3"));
        assert!(!c.contains_key("sh"), "shell sessions ignored");
    }

    #[test]
    fn slugify() {
        assert_eq!(slug("Tester #2 (API)"), "tester-2-api");
        assert_eq!(slug("✨"), "session");
    }

    #[test]
    fn worktree_isolation() {
        if git(Path::new("."), &["--version"]).is_none() {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        git_checked(r, &["init", "-q"]).unwrap();
        git_checked(r, &["-c", "user.email=a@b", "-c", "user.name=n", "commit", "-q", "--allow-empty", "-m", "i"]).unwrap();
        std::fs::create_dir_all(r.join("pkg")).unwrap();
        let (cwd, info) = create_worktree(&r.join("pkg").to_string_lossy(), "Builder A").unwrap();
        assert!(info.branch == "nebulon/builder-a");
        assert!(cwd.replace('\\', "/").ends_with(".nebulon/worktrees/builder-a/pkg"));
        let cache = RootCache::default();
        let c = find(&[spec("main", r), spec("iso", Path::new(&info.path))], &cache);
        assert!(c.is_empty(), "separate worktrees don't conflict: {c:?}");
        let excl = std::fs::read_to_string(r.join(".git/info/exclude")).unwrap();
        assert!(excl.contains(".nebulon/"));
    }
}
