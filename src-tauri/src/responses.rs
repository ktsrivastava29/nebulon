//! Claude's responses, exactly as written (Markdown), for "Copy response".
//! Read from the session's Claude Code transcript, not the terminal: the
//! screen has wrapped lines, box drawing and colours; the transcript has the
//! text Claude actually wrote. Read-only, and only the end of the file.

use serde::Serialize;
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// How much of the end of a transcript to read (recent responses live there).
const TAIL: u64 = 12 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    /// The prompt it answered (one line, shortened), if known.
    pub prompt: Option<String>,
    /// The whole prompt, for exporting the conversation.
    pub prompt_full: Option<String>,
    /// Everything Claude wrote in that turn, in Markdown.
    pub text: String,
    /// ISO timestamp of the last part.
    pub at: Option<String>,
}

/// The transcript file of a Claude conversation, wherever Claude filed it.
pub fn transcript_path(home: &Path, cwd: &str, id: &str) -> Option<PathBuf> {
    uuid::Uuid::parse_str(id).ok()?;
    let projects = crate::claude::claude_config_dir(home).join("projects");
    let file = format!("{id}.jsonl");
    let direct = projects.join(crate::claude::project_dir_name(cwd)).join(&file);
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(&projects).ok()?.flatten().map(|e| e.path().join(&file)).find(|p| p.is_file())
}

fn read_tail(path: &Path) -> String {
    let Ok(mut f) = std::fs::File::open(path) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(TAIL);
    let mut buf = Vec::new();
    if f.seek(SeekFrom::Start(start)).is_ok() {
        let _ = f.read_to_end(&mut buf);
    }
    let s = String::from_utf8_lossy(&buf).into_owned();
    // Drop a partial first line when starting mid-file.
    if start > 0 {
        s.split_once('\n').map(|(_, rest)| rest.to_string()).unwrap_or_default()
    } else {
        s
    }
}

/// A real prompt typed by the user (not a tool result, command or system
/// note): (one shortened line, the whole text).
fn prompt_of(o: &Value) -> Option<(String, String)> {
    if o.get("type").and_then(Value::as_str) != Some("user") || o.get("isSidechain").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if o.get("isMeta").and_then(Value::as_bool) == Some(true) || o.get("isCompactSummary").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let c = o.get("message")?.get("content")?;
    let text = match c {
        Value::String(s) => s.clone(),
        Value::Array(parts) => {
            if parts.iter().any(|p| p.get("type").and_then(Value::as_str) == Some("tool_result")) {
                return None;
            }
            parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join(" ")
        }
        _ => return None,
    };
    let t = text.trim();
    if t.is_empty() || t.starts_with('<') || t.starts_with("Caveat:") {
        return None;
    }
    let line: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let short = if line.chars().count() > 140 { format!("{}…", line.chars().take(140).collect::<String>()) } else { line };
    Some((short, t.to_string()))
}

fn assistant_text(o: &Value) -> Option<String> {
    if o.get("type").and_then(Value::as_str) != Some("assistant") || o.get("isSidechain").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let parts = o.get("message")?.get("content")?.as_array()?;
    let text: Vec<&str> = parts
        .iter()
        .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .filter(|t| !t.trim().is_empty())
        .collect();
    (!text.is_empty()).then(|| text.join("\n\n"))
}

/// Responses in transcript text, oldest first. A response is everything
/// Claude wrote between one prompt and the next (tool calls in between are
/// skipped, the text around them is kept).
pub fn parse(jsonl: &str) -> Vec<Response> {
    let mut out: Vec<Response> = vec![];
    let mut prompt: Option<(String, String)> = None;
    let mut cur: Option<Response> = None;
    for line in jsonl.lines() {
        let Ok(o) = serde_json::from_str::<Value>(line) else { continue };
        if let Some(p) = prompt_of(&o) {
            out.extend(cur.take());
            prompt = Some(p);
            continue;
        }
        if let Some(t) = assistant_text(&o) {
            let at = o.get("timestamp").and_then(Value::as_str).map(String::from);
            match cur.as_mut() {
                Some(r) => {
                    r.text.push_str("\n\n");
                    r.text.push_str(&t);
                    r.at = at.or(r.at.take());
                }
                None => cur = Some(Response { prompt: prompt.as_ref().map(|p| p.0.clone()), prompt_full: prompt.as_ref().map(|p| p.1.clone()), text: t, at }),
            }
        }
    }
    out.extend(cur);
    out
}

/// Markdown → HTML for pasting into Docs, Notion or email.
pub fn to_html(md: &str) -> String {
    use pulldown_cmark::{html, Options, Parser};
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut out = String::from("<meta charset=\"utf-8\">");
    html::push_html(&mut out, Parser::new_ext(md, opts));
    out
}

/// The most recent `limit` responses, newest first.
pub fn recent(path: &Path, limit: usize) -> Vec<Response> {
    let mut all = parse(&read_tail(path));
    all.reverse();
    all.truncate(limit);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_text_by_prompt() {
        let lines = [
            r#"{"type":"user","message":{"content":"first question"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"hmm"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Let me check."}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read"}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"file"}]}}"#,
            r###"{"type":"assistant","timestamp":"T2","message":{"content":[{"type":"text","text":"## Answer\n```rust\nfn x() {}\n```"}]}}"###,
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"subagent"}]}}"#,
            r#"{"type":"user","isMeta":true,"message":{"content":"<system note>"}}"#,
            r#"{"type":"user","message":{"content":[{"type":"text","text":"second   one"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Done."}]}}"#,
            "not json",
        ];
        let r = parse(&lines.join("\n"));
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].prompt.as_deref(), Some("first question"));
        assert_eq!(r[0].text, "Let me check.\n\n## Answer\n```rust\nfn x() {}\n```");
        assert_eq!(r[0].at.as_deref(), Some("T2"));
        assert_eq!(r[1].prompt.as_deref(), Some("second one"));
        assert_eq!(r[1].prompt_full.as_deref(), Some("second   one"));
        assert_eq!(r[1].text, "Done.");
    }

    #[test]
    fn html_keeps_structure() {
        let h = to_html("## Setup\n\n- a\n- `b`\n\n```python\nprint(1)\n```\n\n| x | y |\n|---|---|\n| 1 | 2 |\n");
        for part in ["<h2>Setup</h2>", "<li>a</li>", "<code>b</code>", "<pre><code class=\"language-python\">print(1)", "<table>"] {
            assert!(h.contains(part), "missing {part} in {h}");
        }
    }

    #[test]
    fn recent_is_newest_first() {
        let dir = std::env::temp_dir().join(format!("nebulon-resp-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("t.jsonl");
        let body = (1..=5)
            .map(|i| format!("{{\"type\":\"user\",\"message\":{{\"content\":\"q{i}\"}}}}\n{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"a{i}\"}}]}}}}"))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&f, body).unwrap();
        let r = recent(&f, 2);
        assert_eq!(r.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["a5", "a4"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

