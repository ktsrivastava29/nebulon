//! Shared skills: one folder of Claude Code skills that Nebulon loads into
//! every Claude session it starts (`--plugin-dir`), whatever account, config
//! dir or project folder the session uses.
//!
//! Layout (a regular Claude Code plugin named `nebulon`):
//!   <data>/shared-skills/.claude-plugin/plugin.json
//!   <data>/shared-skills/skills/<name>/SKILL.md   (+ any extra files)
//! In Claude a skill is available as `/nebulon:<name>`, and Claude can pick
//! it on its own when the description matches.

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const PLUGIN_NAME: &str = "nebulon";
const MAX_IMPORT_FILES: usize = 1000;
const MAX_IMPORT_BYTES: u64 = 50 * 1024 * 1024;
const MAX_SKILL_MD: usize = 512 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    /// Folder holding SKILL.md.
    pub path: String,
    /// Files in the skill folder besides SKILL.md.
    pub extra_files: usize,
    /// For personal skills: a shared skill with the same name already exists.
    pub shared: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SkillDoc {
    pub name: String,
    pub description: String,
    /// The instructions (everything after the frontmatter).
    pub body: String,
    /// Other frontmatter lines (allowed-tools, model, ...), kept verbatim.
    pub extra_frontmatter: String,
}

pub fn root(data_dir: &Path) -> PathBuf {
    data_dir.join("shared-skills")
}

fn skills_dir(data_dir: &Path) -> PathBuf {
    root(data_dir).join("skills")
}

/// Skill names as Claude Code accepts them: lowercase letters, digits and
/// hyphens, at most 64 characters. Also guarantees a safe folder name.
pub fn valid_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 64
        && !n.starts_with('-')
        && !n.ends_with('-')
        && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Best-effort conversion of any folder or skill name into a valid one.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(64).collect();
    out.trim_end_matches('-').to_string()
}

fn ensure_manifest(data_dir: &Path) -> Result<()> {
    let r = root(data_dir);
    fs::create_dir_all(r.join(".claude-plugin"))?;
    fs::create_dir_all(r.join("skills"))?;
    let manifest = serde_json::json!({
        "name": PLUGIN_NAME,
        "description": "Skills shared by Nebulon with every Claude session",
        "version": "1.0.0"
    });
    let path = r.join(".claude-plugin").join("plugin.json");
    let want = serde_json::to_vec_pretty(&manifest)?;
    if fs::read(&path).ok().as_deref() != Some(&want[..]) {
        crate::store::write_atomic(&path, &want)?;
    }
    Ok(())
}

/// The plugin folder to pass to Claude, or None when there are no skills.
pub fn plugin_dir(data_dir: &Path) -> Option<PathBuf> {
    let any = fs::read_dir(skills_dir(data_dir)).ok()?.flatten().any(|e| e.path().join("SKILL.md").is_file());
    if !any {
        return None;
    }
    ensure_manifest(data_dir).ok()?;
    Some(root(data_dir))
}

/// Split SKILL.md into (frontmatter lines, body).
fn split_frontmatter(text: &str) -> (Vec<String>, String) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return (vec![], text.to_string());
    }
    let mut fm = vec![];
    let mut consumed = text.find('\n').map(|i| i + 1).unwrap_or(text.len());
    for line in lines {
        consumed += line.len() + 1;
        if line.trim_end() == "---" {
            let body = text.get(consumed.min(text.len())..).unwrap_or("");
            return (fm, body.trim_start_matches(['\r', '\n']).to_string());
        }
        fm.push(line.trim_end_matches('\r').to_string());
    }
    (vec![], text.to_string())
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        let inner = &v[1..v.len() - 1];
        let mut out = String::new();
        let mut it = inner.chars();
        while let Some(c) = it.next() {
            if c == '\\' {
                match it.next() {
                    Some('n') => out.push(' '),
                    Some(o) => out.push(o),
                    None => {}
                }
            } else {
                out.push(c);
            }
        }
        out
    } else if v.len() >= 2 && v.starts_with('\'') && v.ends_with('\'') {
        v[1..v.len() - 1].replace("''", "'")
    } else {
        v.to_string()
    }
}

pub fn parse(text: &str) -> SkillDoc {
    let (fm, body) = split_frontmatter(text);
    let mut doc = SkillDoc { body, ..Default::default() };
    let mut extra: Vec<String> = vec![];
    let mut i = 0;
    while i < fm.len() {
        let line = &fm[i];
        // Gather indented continuation lines belonging to this key.
        let mut j = i + 1;
        while j < fm.len() && (fm[j].starts_with(' ') || fm[j].starts_with('\t') || fm[j].trim().is_empty()) {
            j += 1;
        }
        let key = line.split(':').next().unwrap_or("").trim();
        let value = line.split_once(':').map(|(_, v)| v.trim()).unwrap_or("");
        match key {
            "name" => doc.name = unquote(value),
            "description" => {
                doc.description = if matches!(value, ">" | "|" | ">-" | "|-" | "") && j > i + 1 {
                    fm[i + 1..j].iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
                } else {
                    unquote(value)
                };
            }
            _ => extra.extend(fm[i..j].iter().cloned()),
        }
        i = j;
    }
    doc.extra_frontmatter = extra.join("\n");
    doc
}

fn quote(s: &str) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("\"{}\"", flat.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn render(doc: &SkillDoc) -> String {
    let mut out = format!("---\nname: {}\ndescription: {}\n", doc.name, quote(&doc.description));
    let extra = doc.extra_frontmatter.trim_matches('\n');
    if !extra.trim().is_empty() {
        // Never let extra lines close the frontmatter early or redefine the keys we own.
        for l in extra.lines() {
            let k = l.split(':').next().unwrap_or("").trim();
            if l.trim_end() == "---" || ((k == "name" || k == "description") && !l.starts_with([' ', '\t'])) {
                continue;
            }
            out.push_str(l);
            out.push('\n');
        }
    }
    out.push_str("---\n\n");
    out.push_str(doc.body.trim_matches('\n'));
    out.push('\n');
    out
}

fn info(dir: &Path) -> Option<SkillInfo> {
    let md = dir.join("SKILL.md");
    let text = fs::read_to_string(&md).ok()?;
    let doc = parse(&text);
    let folder = dir.file_name()?.to_string_lossy().into_owned();
    let extra_files = walk_count(dir).saturating_sub(1);
    Some(SkillInfo {
        name: if doc.name.is_empty() { folder } else { doc.name },
        description: doc.description,
        path: dir.to_string_lossy().into_owned(),
        extra_files,
        shared: false,
    })
}

fn walk_count(dir: &Path) -> usize {
    let mut n = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                stack.push(e.path());
            } else if ft.is_file() {
                n += 1;
            }
            if n > MAX_IMPORT_FILES {
                return n;
            }
        }
    }
    n
}

fn list_in(dir: &Path) -> Vec<SkillInfo> {
    let mut v: Vec<SkillInfo> = fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false)).filter_map(|e| info(&e.path())).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

pub fn list(data_dir: &Path) -> Vec<SkillInfo> {
    list_in(&skills_dir(data_dir))
}

/// Skills in the user's own Claude config (`~/.claude/skills`), offered for import.
pub fn personal(data_dir: &Path, home: &Path) -> Vec<SkillInfo> {
    let shared: Vec<String> = list(data_dir).into_iter().map(|s| s.name).collect();
    let mut v = list_in(&crate::claude::claude_config_dir(home).join("skills"));
    for s in &mut v {
        s.shared = shared.contains(&slug(&s.name));
    }
    v
}

fn skill_path(data_dir: &Path, name: &str) -> Result<PathBuf> {
    if !valid_name(name) {
        bail!("invalid skill name {name:?}: use lowercase letters, digits and hyphens (max 64)");
    }
    Ok(skills_dir(data_dir).join(name))
}

pub fn read(data_dir: &Path, name: &str) -> Result<SkillDoc> {
    let p = skill_path(data_dir, name)?.join("SKILL.md");
    let text = fs::read_to_string(&p).with_context(|| format!("read {}", p.display()))?;
    let mut doc = parse(&text);
    doc.name = name.to_string();
    Ok(doc)
}

/// Create or update a skill. `previous` renames an existing skill.
pub fn save(data_dir: &Path, doc: &SkillDoc, previous: Option<&str>) -> Result<SkillInfo> {
    let name = doc.name.trim();
    let dir = skill_path(data_dir, name)?;
    if doc.description.trim().is_empty() {
        bail!("add a description: Claude uses it to decide when the skill applies");
    }
    if doc.body.trim().is_empty() {
        bail!("add instructions for the skill");
    }
    let doc = SkillDoc { name: name.to_string(), ..doc.clone() };
    let text = render(&doc);
    if text.len() > MAX_SKILL_MD {
        bail!("skill is too large (max {} KB)", MAX_SKILL_MD / 1024);
    }
    ensure_manifest(data_dir)?;
    match previous.filter(|p| *p != name) {
        Some(prev) => {
            let old = skill_path(data_dir, prev)?;
            if dir.exists() {
                bail!("a skill named \"{name}\" already exists");
            }
            if old.is_dir() {
                fs::rename(&old, &dir).with_context(|| format!("rename skill {prev} to {name}"))?;
            }
        }
        None => {
            if previous.is_none() && dir.join("SKILL.md").exists() {
                bail!("a skill named \"{name}\" already exists");
            }
        }
    }
    fs::create_dir_all(&dir)?;
    crate::store::write_atomic(&dir.join("SKILL.md"), text.as_bytes())?;
    info(&dir).ok_or_else(|| anyhow!("skill saved but could not be read back"))
}

pub fn delete(data_dir: &Path, name: &str) -> Result<()> {
    let dir = skill_path(data_dir, name)?;
    if dir.is_dir() {
        fs::remove_dir_all(&dir).with_context(|| format!("delete {}", dir.display()))?;
    }
    Ok(())
}

/// Copy a skill folder (one containing SKILL.md, or the SKILL.md file itself)
/// into the shared skills. Symlinks are skipped; size and file count are capped.
pub fn import(data_dir: &Path, src: &Path, replace: bool) -> Result<SkillInfo> {
    let src = if src.is_file() && src.file_name().map(|n| n.eq_ignore_ascii_case("SKILL.md")).unwrap_or(false) {
        src.parent().ok_or_else(|| anyhow!("bad path"))?.to_path_buf()
    } else {
        src.to_path_buf()
    };
    let md = src.join("SKILL.md");
    let text = fs::read_to_string(&md).map_err(|_| anyhow!("{} has no SKILL.md, so it isn't a skill folder", src.display()))?;
    let doc = parse(&text);
    let folder = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = if valid_name(&doc.name) { doc.name.clone() } else { slug(if doc.name.is_empty() { &folder } else { &doc.name }) };
    let dest = skill_path(data_dir, &name)?;
    let skills = skills_dir(data_dir);
    if crate::platform::canon(&src).starts_with(&crate::platform::canon(&skills)) {
        bail!("that skill is already in the shared skills");
    }
    if dest.exists() && !replace {
        bail!("EXISTS:{name}");
    }
    ensure_manifest(data_dir)?;
    let tmp = skills.join(format!(".import-{}", crate::model::new_id()));
    let res = copy_tree(&src, &tmp).and_then(|_| {
        // Make sure the copied SKILL.md carries the (possibly cleaned) name.
        if doc.name != name {
            let fixed = render(&SkillDoc { name: name.clone(), ..doc.clone() });
            fs::write(tmp.join("SKILL.md"), fixed)?;
        }
        if dest.exists() {
            fs::remove_dir_all(&dest)?;
        }
        fs::rename(&tmp, &dest)?;
        Ok(())
    });
    if res.is_err() {
        let _ = fs::remove_dir_all(&tmp);
    }
    res?;
    info(&dest).ok_or_else(|| anyhow!("imported, but SKILL.md could not be read"))
}

fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    let (mut files, mut bytes) = (0usize, 0u64);
    let mut stack = vec![(src.to_path_buf(), dst.to_path_buf())];
    while let Some((s, d)) = stack.pop() {
        fs::create_dir_all(&d)?;
        for e in fs::read_dir(&s)?.flatten() {
            let ft = e.file_type()?;
            let target = d.join(e.file_name());
            if ft.is_symlink() {
                continue;
            } else if ft.is_dir() {
                if e.file_name() == ".git" {
                    continue;
                }
                stack.push((e.path(), target));
            } else if ft.is_file() {
                files += 1;
                bytes += e.metadata()?.len();
                if files > MAX_IMPORT_FILES || bytes > MAX_IMPORT_BYTES {
                    bail!("skill folder is too big (max {MAX_IMPORT_FILES} files / {} MB)", MAX_IMPORT_BYTES / 1024 / 1024);
                }
                fs::copy(e.path(), &target)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(valid_name("code-review") && valid_name("a1"));
        for bad in ["", "-x", "x-", "Up", "a b", "../x", "a/b", "a\\b", ".."] {
            assert!(!valid_name(bad), "{bad}");
        }
        assert_eq!(slug("My Cool Skill!"), "my-cool-skill");
        assert_eq!(slug("../../etc"), "etc");
    }

    #[test]
    fn parse_and_render_roundtrip() {
        let text = "---\nname: deploy\ndescription: >\n  Use when deploying\n  to prod.\nallowed-tools: Bash(git *)\nmetadata:\n  owner: me\n---\n\n# Steps\n1. go\n";
        let d = parse(text);
        assert_eq!(d.name, "deploy");
        assert_eq!(d.description, "Use when deploying to prod.");
        assert!(d.extra_frontmatter.contains("allowed-tools: Bash(git *)"));
        assert!(d.extra_frontmatter.contains("  owner: me"));
        assert_eq!(d.body.trim(), "# Steps\n1. go");
        let again = parse(&render(&d));
        assert_eq!(again, d);
    }

    #[test]
    fn render_escapes_and_cannot_break_frontmatter() {
        let d = SkillDoc {
            name: "x".into(),
            description: "say \"hi\"\n---\nname: evil".into(),
            body: "body".into(),
            extra_frontmatter: "---\nname: evil\nmodel: haiku".into(),
        };
        let text = render(&d);
        let back = parse(&text);
        assert_eq!(back.name, "x");
        assert_eq!(back.description, "say \"hi\" --- name: evil");
        assert_eq!(back.extra_frontmatter, "model: haiku");
        assert_eq!(back.body.trim(), "body");
    }

    #[test]
    fn save_list_rename_delete_import() {
        let data = tempfile::tempdir().unwrap();
        let d = data.path();
        assert!(plugin_dir(d).is_none(), "no skills -> no plugin dir");
        let doc = SkillDoc { name: "review".into(), description: "Use for reviews".into(), body: "Check tests.".into(), ..Default::default() };
        save(d, &doc, None).unwrap();
        assert!(save(d, &doc, None).is_err(), "duplicate refused");
        assert!(save(d, &SkillDoc { name: "../evil".into(), ..doc.clone() }, None).is_err());
        let p = plugin_dir(d).unwrap();
        assert!(p.join(".claude-plugin/plugin.json").is_file());
        assert_eq!(list(d).len(), 1);
        save(d, &SkillDoc { name: "code-review".into(), ..doc.clone() }, Some("review")).unwrap();
        assert_eq!(list(d).iter().map(|s| s.name.clone()).collect::<Vec<_>>(), vec!["code-review"]);
        assert_eq!(read(d, "code-review").unwrap().body.trim(), "Check tests.");

        // import a folder with an extra file and a messy name
        let src = tempfile::tempdir().unwrap();
        let sk = src.path().join("My Helper");
        fs::create_dir_all(sk.join("scripts")).unwrap();
        fs::write(sk.join("SKILL.md"), "---\ndescription: helps\n---\nDo it.\n").unwrap();
        fs::write(sk.join("scripts/run.sh"), "echo hi").unwrap();
        let info = import(d, &sk, false).unwrap();
        assert_eq!(info.name, "my-helper");
        assert_eq!(info.extra_files, 1);
        assert_eq!(read(d, "my-helper").unwrap().name, "my-helper");
        let err = import(d, &sk, false).unwrap_err().to_string();
        assert!(err.starts_with("EXISTS:my-helper"), "{err}");
        import(d, &sk, true).unwrap();
        assert!(import(d, src.path(), false).is_err(), "folder without SKILL.md");

        delete(d, "code-review").unwrap();
        delete(d, "my-helper").unwrap();
        assert!(delete(d, "..").is_err());
        assert!(plugin_dir(d).is_none());
    }
}
