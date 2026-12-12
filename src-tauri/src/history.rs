//! Claude Code conversations started outside Nebulon (in a terminal, an IDE...).
//! Claude Code keeps each one as `<config>/projects/<folder>/<uuid>.jsonl`;
//! Nebulon lists them so they can be adopted as sessions that `--resume`.
//! Read-only: transcripts are never modified.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const HEAD: u64 = 256 * 1024;
const TAIL: u64 = 256 * 1024;
const MAX_LISTED: usize = 1000;
/// Changed this recently: probably still open in another terminal.
const ACTIVE_MS: u64 = 3 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    /// Claude Code session id (file name).
    pub id: String,
    pub cwd: String,
    /// The /rename title, else Claude's own title, else the first prompt.
    pub title: String,
    pub first_prompt: String,
    pub last_prompt: String,
    pub branch: String,
    /// Last change, ms since epoch.
    pub updated: u64,
    pub bytes: u64,
    pub cwd_exists: bool,
    /// Already a Nebulon session.
    pub in_nebulon: bool,
    /// Written to in the last few minutes (maybe open elsewhere).
    pub active: bool,
}

fn read_range(f: &mut fs::File, start: u64, len: u64) -> String {
    let mut buf = Vec::new();
    if f.seek(SeekFrom::Start(start)).is_ok() {
        let _ = f.take(len).read_to_end(&mut buf);
    }
    String::from_utf8_lossy(&buf).into_owned()
}

/// Text of a user message, or None for tool results / meta / commands.
fn user_text(o: &Value) -> Option<String> {
    if o.get("isMeta").and_then(Value::as_bool) == Some(true) || o.get("isCompactSummary").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let c = o.get("message")?.get("content")?;
    let text = match c {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(" "),
        _ => return None,
    };
    let t = text.trim();
    if t.is_empty() || t.starts_with('<') || t.starts_with("Caveat:") || t.starts_with("[Request interrupted") {
        return None;
    }
    Some(one_line(t, 200))
}

fn one_line(s: &str, max: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > max {
        format!("{}…", flat.chars().take(max).collect::<String>())
    } else {
        flat
    }
}

fn str_of<'a>(o: &'a Value, k: &str) -> Option<&'a str> {
    o.get(k).and_then(Value::as_str).filter(|s| !s.trim().is_empty())
}

/// Summarize one transcript from its first and last 256 KB.
pub fn summarize(path: &Path) -> Option<Conversation> {
    let id = path.file_stem()?.to_str()?.to_string();
    uuid::Uuid::parse_str(&id).ok()?;
    let meta = fs::metadata(path).ok()?;
    let len = meta.len();
    let updated = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
    let mut f = fs::File::open(path).ok()?;
    let head = read_range(&mut f, 0, HEAD);
    let tail = if len > HEAD { read_range(&mut f, len.saturating_sub(TAIL), TAIL) } else { String::new() };

    let mut c = Conversation { id, updated, bytes: len, ..Default::default() };
    let (mut custom, mut ai, mut summary) = (String::new(), String::new(), String::new());
    let mut has_user = false;
    // Head first (oldest), then tail (newest): later values win.
    for (i, chunk) in [head.as_str(), tail.as_str()].into_iter().enumerate() {
        let mut lines: Vec<&str> = chunk.lines().collect();
        if i == 1 && !lines.is_empty() {
            lines.remove(0); // probably cut in the middle
        }
        for line in lines {
            let Ok(o) = serde_json::from_str::<Value>(line) else { continue };
            match o.get("type").and_then(Value::as_str).unwrap_or("") {
                "user" => {
                    if o.get("isSidechain").and_then(Value::as_bool) == Some(true) {
                        continue;
                    }
                    if let Some(cwd) = str_of(&o, "cwd") {
                        c.cwd = cwd.to_string();
                    }
                    if let Some(b) = str_of(&o, "gitBranch") {
                        c.branch = b.to_string();
                    }
                    if let Some(t) = user_text(&o) {
                        has_user = true;
                        if c.first_prompt.is_empty() {
                            c.first_prompt = t.clone();
                        }
                        c.last_prompt = t;
                    }
                }
                "assistant" | "system" if c.cwd.is_empty() => {
                    if let Some(cwd) = str_of(&o, "cwd") {
                        c.cwd = cwd.to_string();
                    }
                }
                "custom-title" => custom = str_of(&o, "customTitle").unwrap_or_default().to_string(),
                "ai-title" => ai = str_of(&o, "aiTitle").unwrap_or_default().to_string(),
                "summary" => summary = str_of(&o, "summary").unwrap_or_default().to_string(),
                "last-prompt" => {
                    if let Some(p) = str_of(&o, "lastPrompt") {
                        if !p.trim_start().starts_with('<') {
                            c.last_prompt = one_line(p, 200);
                            has_user = true;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if !has_user || c.cwd.is_empty() {
        return None; // empty or unreadable conversation: nothing to resume
    }
    c.title = one_line([custom, ai, summary, c.first_prompt.clone()].into_iter().find(|s| !s.trim().is_empty()).unwrap_or_default().as_str(), 90);
    c.cwd_exists = Path::new(&c.cwd).is_dir();
    Some(c)
}

/// Every resumable conversation, newest first.
pub fn list(home: &Path, in_nebulon: &HashSet<String>) -> Vec<Conversation> {
    list_in(&crate::claude::claude_config_dir(home).join("projects"), in_nebulon)
}

fn list_in(projects: &Path, in_nebulon: &HashSet<String>) -> Vec<Conversation> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let mut files: Vec<(u64, std::path::PathBuf)> = vec![];
    for dir in fs::read_dir(projects).into_iter().flatten().flatten() {
        if !dir.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        for e in fs::read_dir(dir.path()).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("jsonl") && e.file_type().map(|t| t.is_file()).unwrap_or(false) {
                let m = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
                files.push((m, p));
            }
        }
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files
        .into_iter()
        .filter_map(|(_, p)| summarize(&p))
        .take(MAX_LISTED)
        .map(|mut c| {
            c.in_nebulon = in_nebulon.contains(&c.id);
            c.active = now.saturating_sub(c.updated) < ACTIVE_MS;
            c
        })
        .collect()
}

/// Ids of conversations changed after `since_ms` that Nebulon doesn't run.
/// Only file names and timestamps are read, so this is cheap to poll.
pub fn changed_outside(home: &Path, in_nebulon: &HashSet<String>, since_ms: u64) -> Vec<String> {
    changed_outside_in(&crate::claude::claude_config_dir(home).join("projects"), in_nebulon, since_ms)
}

fn changed_outside_in(projects: &Path, in_nebulon: &HashSet<String>, since_ms: u64) -> Vec<String> {
    let mut out = vec![];
    for dir in fs::read_dir(projects).into_iter().flatten().flatten() {
        for e in fs::read_dir(dir.path()).into_iter().flatten().flatten() {
            let p = e.path();
            let Some(id) = p.file_stem().and_then(|s| s.to_str()) else { continue };
            if p.extension().and_then(|x| x.to_str()) != Some("jsonl") || in_nebulon.contains(id) || uuid::Uuid::parse_str(id).is_err() {
                continue;
            }
            let m = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
            if m > since_ms {
                out.push(id.to_string());
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_transcripts() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        let work = home.join("work");
        fs::create_dir_all(&work).unwrap();
        let proj = home.join(".claude/projects/some-folder");
        fs::create_dir_all(&proj).unwrap();
        let cwd = work.to_string_lossy().replace('\\', "\\\\");
        let id = "0b5d3f6e-1111-4c4c-9a9a-123456789abc";
        let lines = [
            format!(r#"{{"type":"user","cwd":"{cwd}","gitBranch":"main","message":{{"role":"user","content":"<command-name>/clear</command-name>"}}}}"#),
            format!(r#"{{"type":"user","cwd":"{cwd}","message":{{"role":"user","content":[{{"type":"text","text":"Fix the   login\nbug"}}]}}}}"#),
            format!(r#"{{"type":"assistant","cwd":"{cwd}","message":{{"role":"assistant","content":[]}}}}"#),
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"ok"}]}}"#.to_string(),
            r#"{"type":"ai-title","aiTitle":"Login bug fix"}"#.to_string(),
            r#"{"type":"last-prompt","lastPrompt":"now add tests"}"#.to_string(),
            "not json".to_string(),
        ];
        fs::write(proj.join(format!("{id}.jsonl")), lines.join("\n")).unwrap();
        // empty and non-uuid files are skipped
        fs::write(proj.join("0b5d3f6e-2222-4c4c-9a9a-123456789abc.jsonl"), r#"{"type":"summary","summary":"x"}"#).unwrap();
        fs::write(proj.join("notes.jsonl"), lines.join("\n")).unwrap();

        let projects = home.join(".claude/projects");
        let all = list_in(&projects, &HashSet::new());
        assert_eq!(all.len(), 1);
        let c = &all[0];
        assert_eq!(c.id, id);
        assert_eq!(c.title, "Login bug fix");
        assert_eq!(c.first_prompt, "Fix the login bug");
        assert_eq!(c.last_prompt, "now add tests");
        assert_eq!(c.branch, "main");
        assert!(c.cwd_exists && c.active && !c.in_nebulon);

        // a /rename title wins
        let mut more = lines.join("\n");
        more.push_str("\n{\"type\":\"custom-title\",\"customTitle\":\"payments\"}");
        fs::write(proj.join(format!("{id}.jsonl")), more).unwrap();
        let mut set = HashSet::new();
        set.insert(id.to_string());
        let c = &list_in(&projects, &set)[0];
        assert_eq!(c.title, "payments");
        assert!(c.in_nebulon);

        // cheap watcher: by timestamp, minus Nebulon's own
        assert_eq!(changed_outside_in(&projects, &HashSet::new(), 0).len(), 2); // incl. the empty one
        assert!(!changed_outside_in(&projects, &set, 0).contains(&id.to_string()));
        assert!(changed_outside_in(&projects, &HashSet::new(), u64::MAX).is_empty());
    }
}
