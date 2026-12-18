//! Live file changes per session.
//!
//! Two sources, combined:
//! - Claude Code `PostToolUse` hooks report every Edit/Write/MultiEdit/
//!   NotebookEdit with its file path, so we know exactly which session
//!   touched which file and when.
//! - `git status` / `git diff --numstat` in the session's folder add the
//!   change kind and line counts, and catch changes made by shell commands.
//!
//! Read-only: Nebulon never writes to the files it shows.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Most files remembered per session (most recent first).
pub const MAX_TOUCHED: usize = 300;
const MAX_FOLDER: usize = 500;
const MAX_DIFF: usize = 400 * 1024;
const MAX_PREVIEW: u64 = 256 * 1024;

/// Tools whose `file_path` / `notebook_path` is a file Claude changed.
pub fn is_edit_tool(tool: &str) -> bool {
    matches!(tool, "Edit" | "Write" | "MultiEdit" | "NotebookEdit")
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Touch {
    pub path: String,
    pub tool: String,
    pub at: u64,
    pub edits: u32,
}

/// Remember that a session edited `path` (most recent first, deduplicated).
pub fn record(list: &mut Vec<Touch>, path: &str, tool: &str, at: u64) {
    let key = norm(path);
    let edits = match list.iter().position(|t| norm(&t.path) == key) {
        Some(i) => list.remove(i).edits + 1,
        None => 1,
    };
    list.insert(0, Touch { path: path.to_string(), tool: tool.to_string(), at, edits });
    list.truncate(MAX_TOUCHED);
}

fn store_path(data_dir: &Path, id: &str) -> PathBuf {
    let safe: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(80).collect();
    data_dir.join("changes").join(format!("{safe}.json"))
}

/// The list saved for a session (empty when none or unreadable).
pub fn load(data_dir: &Path, id: &str) -> Vec<Touch> {
    std::fs::read(store_path(data_dir, id)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(data_dir: &Path, id: &str, list: &[Touch]) {
    let p = store_path(data_dir, id);
    if list.is_empty() {
        let _ = std::fs::remove_file(&p);
        return;
    }
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(bytes) = serde_json::to_vec(list) {
        let _ = crate::store::write_atomic(&p, &bytes);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    /// Relative to the session folder (or the repo root when outside it).
    pub rel: String,
    /// M modified, A added, D deleted, R renamed, ? untracked, U conflict,
    /// "clean" (edited, but no uncommitted change now), "" (not a git repo).
    pub status: String,
    pub added: Option<u32>,
    pub removed: Option<u32>,
    pub at: Option<u64>,
    pub edits: u32,
    pub tool: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionChanges {
    pub cwd: String,
    pub repo_root: Option<String>,
    /// Files this session edited (from hooks), most recent first.
    pub files: Vec<ChangedFile>,
    /// Other uncommitted changes in the session's folder (git).
    pub folder: Vec<ChangedFile>,
    pub folder_truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    /// diff | new | text | binary | missing | unchanged
    pub kind: String,
    pub text: String,
    pub truncated: bool,
}

/// Comparison key for paths (case-insensitive on Windows and macOS).
fn norm(p: &str) -> String {
    let s = p.replace('\\', "/");
    let s = s.trim_end_matches('/').to_string();
    if cfg!(any(windows, target_os = "macos")) { s.to_lowercase() } else { s }
}

fn abs(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).map(strip_unc).unwrap_or_else(|_| p.to_path_buf())
}

fn strip_unc(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p,
    }
}

/// git with settings that keep it read-only and side-effect free in a repo
/// we don't control: no index lock, no fsmonitor hook, no pager, no prompts.
fn git(cwd: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let mut cmd = Command::new("git");
    cmd.arg("--no-optional-locks")
        .args(["-c", "core.fsmonitor=false", "-c", "core.quotepath=false", "-c", "color.ui=false"])
        .arg("-C")
        .arg(cwd)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    out.status.success().then_some(out.stdout)
}

fn repo_root(cwd: &Path) -> Option<PathBuf> {
    let out = git(cwd, &["rev-parse", "--show-toplevel"])?;
    let s = String::from_utf8_lossy(&out).trim().to_string();
    (!s.is_empty()).then(|| abs(Path::new(&s)))
}

struct GitEntry {
    status: String,
    added: Option<u32>,
    removed: Option<u32>,
}

/// Uncommitted changes under `cwd`, keyed by normalized absolute path.
fn git_changes(root: &Path, cwd: &Path) -> HashMap<String, (PathBuf, GitEntry)> {
    let mut map = HashMap::new();
    let Some(out) = git(cwd, &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--", "."]) else { return map };
    let mut parts = out.split(|b| *b == 0).filter(|p| !p.is_empty());
    while let Some(rec) = parts.next() {
        if rec.len() < 4 {
            continue;
        }
        let (x, y) = (rec[0] as char, rec[1] as char);
        let rel = String::from_utf8_lossy(&rec[3..]).into_owned();
        // Renames/copies carry the original path as the next record.
        if x == 'R' || x == 'C' {
            parts.next();
        }
        let status = match (x, y) {
            ('?', '?') => "?",
            ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D') => "U",
            ('R', _) => "R",
            ('A', _) => "A",
            ('D', _) | (_, 'D') => "D",
            _ => "M",
        };
        let p = root.join(&rel);
        map.insert(norm(&p.to_string_lossy()), (p, GitEntry { status: status.into(), added: None, removed: None }));
    }
    // Line counts against HEAD (staged + unstaged). A repo without commits has no HEAD.
    let numstat = git(cwd, &["diff", "HEAD", "--numstat", "-z", "--no-ext-diff", "--no-textconv", "--", "."]);
    if let Some(out) = numstat {
        let text = String::from_utf8_lossy(&out);
        let mut it = text.split('\0');
        while let Some(rec) = it.next() {
            let mut f = rec.splitn(3, '\t');
            let (Some(a), Some(r), Some(path)) = (f.next(), f.next(), f.next()) else { continue };
            // Renames: "a\tr\t" followed by two NUL-separated paths.
            let path = if path.is_empty() {
                it.next();
                it.next().unwrap_or("")
            } else {
                path
            };
            if let Some((_, e)) = map.get_mut(&norm(&root.join(path).to_string_lossy())) {
                e.added = a.parse().ok();
                e.removed = r.parse().ok();
            }
        }
    }
    // New files: count their lines (small text files only).
    for (p, e) in map.values_mut() {
        if e.status == "?" || (e.status == "A" && e.added.is_none()) {
            if let Ok(meta) = std::fs::metadata(&*p) {
                if meta.is_file() && meta.len() <= MAX_PREVIEW {
                    if let Ok(bytes) = std::fs::read(&*p) {
                        if !bytes.contains(&0) {
                            e.added = Some(bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()).count() as u32);
                            e.removed = Some(0);
                        }
                    }
                }
            }
        }
    }
    map
}

fn rel_to(path: &Path, cwd: &Path, root: Option<&Path>) -> String {
    let p = norm(&path.to_string_lossy());
    for base in [Some(cwd), root].into_iter().flatten() {
        let b = norm(&base.to_string_lossy());
        if let Some(rest) = p.strip_prefix(&format!("{b}/")) {
            // Keep the original casing from the real path.
            let orig = path.to_string_lossy().replace('\\', "/");
            return orig[orig.len() - rest.len()..].to_string();
        }
    }
    path.to_string_lossy().replace('\\', "/")
}

pub fn snapshot(cwd: &str, touched: &[Touch]) -> SessionChanges {
    let cwd_p = abs(Path::new(cwd));
    let root = repo_root(&cwd_p);
    let mut git_map = root.as_deref().map(|r| git_changes(r, &cwd_p)).unwrap_or_default();
    let mut files = Vec::with_capacity(touched.len());
    for t in touched {
        let p = PathBuf::from(&t.path);
        let key = norm(&abs(&p).to_string_lossy());
        let key = if git_map.contains_key(&key) { key } else { norm(&t.path) };
        let (status, added, removed) = match git_map.remove(&key) {
            Some((_, e)) => (e.status, e.added, e.removed),
            None if !p.exists() => ("D".to_string(), None, None),
            None if root.as_deref().map(|r| norm(&abs(&p).to_string_lossy()).starts_with(&norm(&r.to_string_lossy()))).unwrap_or(false) => ("clean".to_string(), None, None),
            None => (String::new(), None, None),
        };
        files.push(ChangedFile {
            rel: rel_to(&p, &cwd_p, root.as_deref()),
            path: t.path.clone(),
            status,
            added,
            removed,
            at: Some(t.at),
            edits: t.edits,
            tool: Some(t.tool.clone()),
        });
    }
    let mut folder: Vec<ChangedFile> = git_map
        .into_values()
        .map(|(p, e)| ChangedFile {
            rel: rel_to(&p, &cwd_p, root.as_deref()),
            path: p.to_string_lossy().into_owned(),
            status: e.status,
            added: e.added,
            removed: e.removed,
            ..Default::default()
        })
        .collect();
    folder.sort_by(|a, b| a.rel.cmp(&b.rel));
    let folder_truncated = folder.len() > MAX_FOLDER;
    folder.truncate(MAX_FOLDER);
    SessionChanges {
        cwd: cwd_p.to_string_lossy().into_owned(),
        repo_root: root.map(|r| r.to_string_lossy().into_owned()),
        files,
        folder,
        folder_truncated,
    }
}

/// Only files inside the session's folder or its repo, or files the session
/// itself edited, may be read or opened.
pub fn allowed(path: &str, cwd: &str, touched: &[Touch]) -> bool {
    let p = norm(&abs(Path::new(path)).to_string_lossy());
    if touched.iter().any(|t| norm(&t.path) == norm(path) || norm(&abs(Path::new(&t.path)).to_string_lossy()) == p) {
        return true;
    }
    let cwd_p = abs(Path::new(cwd));
    let mut bases = vec![norm(&cwd_p.to_string_lossy())];
    if let Some(r) = repo_root(&cwd_p) {
        bases.push(norm(&r.to_string_lossy()));
    }
    bases.iter().any(|b| p.starts_with(&format!("{b}/")))
}

fn cap(mut s: String, max: usize) -> (String, bool) {
    if s.len() <= max {
        return (s, false);
    }
    let mut cut = max;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    s.truncate(cut);
    (s, true)
}

fn preview(p: &Path, kind: &str) -> FileDiff {
    let Ok(meta) = std::fs::metadata(p) else { return FileDiff { kind: "missing".into(), ..Default::default() } };
    if !meta.is_file() {
        return FileDiff { kind: "missing".into(), ..Default::default() };
    }
    let mut buf = Vec::new();
    use std::io::Read;
    if let Ok(f) = std::fs::File::open(p) {
        let _ = f.take(MAX_PREVIEW).read_to_end(&mut buf);
    }
    if buf.contains(&0) {
        return FileDiff { kind: "binary".into(), text: format!("Binary file, {} bytes", meta.len()), truncated: false };
    }
    FileDiff { kind: kind.into(), text: String::from_utf8_lossy(&buf).into_owned(), truncated: meta.len() > MAX_PREVIEW }
}

/// Diff of one file against HEAD, or its content when it's new or not in git.
pub fn diff(path: &str, cwd: &str) -> FileDiff {
    let p = PathBuf::from(path);
    let cwd_p = abs(Path::new(cwd));
    let Some(root) = repo_root(&cwd_p) else { return preview(&p, "text") };
    let dir = p.parent().filter(|d| d.is_dir()).map(Path::to_path_buf).unwrap_or(root.clone());
    let tracked = git(&dir, &["ls-files", "--error-unmatch", "--", &p.to_string_lossy()]).is_some();
    if !tracked {
        return preview(&p, "new");
    }
    let out = git(&dir, &["diff", "HEAD", "--no-ext-diff", "--no-textconv", "--no-color", "-M", "--", &p.to_string_lossy()])
        .or_else(|| git(&dir, &["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--", &p.to_string_lossy()]))
        .unwrap_or_default();
    let text = String::from_utf8_lossy(&out).into_owned();
    if text.trim().is_empty() {
        return FileDiff { kind: if p.exists() { "unchanged" } else { "missing" }.into(), ..Default::default() };
    }
    let (text, truncated) = cap(text, MAX_DIFF);
    FileDiff { kind: "diff".into(), text, truncated }
}

/// Opening these with the default app would run them, so we only reveal them.
pub fn is_executable(path: &str) -> bool {
    let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(
        ext.as_str(),
        "exe" | "com" | "bat" | "cmd" | "ps1" | "psm1" | "vbs" | "vbe" | "js" | "jse" | "wsf" | "wsh" | "msi" | "msp" | "scr"
            | "lnk" | "pif" | "cpl" | "hta" | "jar" | "reg" | "app" | "command" | "sh" | "desktop" | "appimage" | "run" | "url"
            | "py" | "pyw" | "pyz" | "pl" | "rb" | "tcl" | "applescript" | "scpt" | "workflow" | "action" | "bash" | "zsh" | "fish" | "csh"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn run(dir: &Path, args: &[&str]) {
        let ok = Command::new("git").arg("-C").arg(dir).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success();
        assert!(ok, "git {args:?}");
    }

    #[test]
    fn record_dedups_and_orders() {
        let mut v = vec![];
        record(&mut v, "/a/x.rs", "Edit", 1);
        record(&mut v, "/a/y.rs", "Write", 2);
        record(&mut v, "/a/x.rs", "Edit", 3);
        assert_eq!(v.iter().map(|t| t.path.as_str()).collect::<Vec<_>>(), vec!["/a/x.rs", "/a/y.rs"]);
        assert_eq!(v[0].edits, 2);
        for i in 0..400 {
            record(&mut v, &format!("/f{i}"), "Edit", i);
        }
        assert_eq!(v.len(), MAX_TOUCHED);
    }

    #[test]
    fn git_snapshot_and_diff() {
        let d = tempfile::tempdir().unwrap();
        let r = abs(d.path());
        run(&r, &["init", "-q"]);
        run(&r, &["config", "user.email", "t@example.com"]);
        run(&r, &["config", "user.name", "t"]);
        fs::create_dir_all(r.join("app")).unwrap();
        fs::write(r.join("app/a.txt"), "one\ntwo\n").unwrap();
        fs::write(r.join("app/keep.txt"), "k\n").unwrap();
        fs::write(r.join("other.txt"), "o\n").unwrap();
        run(&r, &["add", "."]);
        run(&r, &["commit", "-q", "-m", "init"]);

        fs::write(r.join("app/a.txt"), "one\nTWO\nthree\n").unwrap(); // edited by the session
        fs::write(r.join("app/new.txt"), "n1\nn2\n").unwrap(); // created by a shell command
        fs::write(r.join("other.txt"), "changed\n").unwrap(); // outside the session folder
        let cwd = r.join("app");
        let a = cwd.join("a.txt").to_string_lossy().into_owned();
        let mut touched = vec![];
        record(&mut touched, &a, "Edit", 5);
        record(&mut touched, &cwd.join("keep.txt").to_string_lossy(), "Edit", 6); // edited back to original

        let s = snapshot(&cwd.to_string_lossy(), &touched);
        assert!(s.repo_root.is_some());
        let fa = s.files.iter().find(|f| f.rel == "a.txt").unwrap();
        assert_eq!((fa.status.as_str(), fa.added, fa.removed), ("M", Some(2), Some(1)));
        assert_eq!(s.files.iter().find(|f| f.rel == "keep.txt").unwrap().status, "clean");
        assert_eq!(s.folder.len(), 1, "only changes under the session folder: {:?}", s.folder);
        assert_eq!((s.folder[0].rel.as_str(), s.folder[0].status.as_str(), s.folder[0].added), ("new.txt", "?", Some(2)));

        let d1 = diff(&a, &cwd.to_string_lossy());
        assert_eq!(d1.kind, "diff");
        assert!(d1.text.contains("-two") && d1.text.contains("+TWO") && d1.text.contains("+three"));
        let d2 = diff(&cwd.join("new.txt").to_string_lossy(), &cwd.to_string_lossy());
        assert_eq!((d2.kind.as_str(), d2.text.as_str()), ("new", "n1\nn2\n"));
        assert_eq!(diff(&cwd.join("keep.txt").to_string_lossy(), &cwd.to_string_lossy()).kind, "unchanged");

        // access rules
        assert!(allowed(&a, &cwd.to_string_lossy(), &[]));
        assert!(allowed(&r.join("other.txt").to_string_lossy(), &cwd.to_string_lossy(), &[]), "same repo");
        let outside = tempfile::tempdir().unwrap();
        let o = outside.path().join("secret.txt");
        fs::write(&o, "s").unwrap();
        assert!(!allowed(&o.to_string_lossy(), &cwd.to_string_lossy(), &[]));
        let mut t2 = vec![];
        record(&mut t2, &o.to_string_lossy(), "Write", 1);
        assert!(allowed(&o.to_string_lossy(), &cwd.to_string_lossy(), &t2), "files the session edited");
    }

    #[test]
    fn non_git_folder() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("x.md");
        fs::write(&f, "hello").unwrap();
        let mut t = vec![];
        record(&mut t, &f.to_string_lossy(), "Write", 1);
        let s = snapshot(&d.path().to_string_lossy(), &t);
        assert!(s.repo_root.is_none() || !s.repo_root.as_ref().unwrap().is_empty());
        let df = diff(&f.to_string_lossy(), &d.path().to_string_lossy());
        assert!(matches!(df.kind.as_str(), "text" | "new"));
        assert_eq!(df.text, "hello");
    }

    #[test]
    fn saved_list_survives_restart() {
        let d = tempfile::tempdir().unwrap();
        let mut v = vec![];
        record(&mut v, "/p/a.rs", "Edit", 1);
        save(d.path(), "abc-1", &v);
        assert_eq!(load(d.path(), "abc-1"), v);
        assert!(load(d.path(), "missing").is_empty());
        assert!(store_path(d.path(), "../../evil").starts_with(d.path().join("changes")));
        save(d.path(), "abc-1", &[]);
        assert!(load(d.path(), "abc-1").is_empty());
    }

    #[test]
    fn executables_are_not_opened() {
        assert!(is_executable("C:/x/evil.BAT") && is_executable("/x/run.sh") && is_executable("a.ps1"));
        assert!(!is_executable("main.rs") && !is_executable("README.md") && !is_executable("noext"));
    }
}
