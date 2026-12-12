//! Notes: a plain scratchpad independent of sessions. Each note is one
//! Markdown file in `<data>/notes/<id>.md`; the first line is its title.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// A note can hold a lot, but not unbounded data.
pub const MAX_NOTE: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NoteInfo {
    pub id: String,
    pub title: String,
    /// Start of the text after the title, for the list.
    pub preview: String,
    /// Last change, ms since epoch.
    pub updated: u64,
    pub pinned: bool,
}

pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("notes")
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn path(data_dir: &Path, id: &str) -> Result<PathBuf> {
    if !valid_id(id) {
        bail!("bad note id");
    }
    Ok(dir(data_dir).join(format!("{id}.md")))
}

fn pins_file(data_dir: &Path) -> PathBuf {
    dir(data_dir).join(".pinned")
}

fn pins(data_dir: &Path) -> Vec<String> {
    fs::read_to_string(pins_file(data_dir)).unwrap_or_default().lines().filter(|l| valid_id(l)).map(String::from).collect()
}

fn mtime(p: &Path) -> u64 {
    fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn clean_line(s: &str) -> String {
    s.trim().trim_start_matches('#').trim().chars().take(120).collect()
}

fn summarize(id: &str, text: &str, updated: u64, pinned: bool) -> NoteInfo {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let title = lines.next().map(clean_line).unwrap_or_default();
    let preview: String = lines.collect::<Vec<_>>().join(" ").chars().take(140).collect();
    NoteInfo { id: id.into(), title, preview, updated, pinned }
}

/// All notes: pinned first, then most recently changed.
pub fn list(data_dir: &Path) -> Vec<NoteInfo> {
    let pinned = pins(data_dir);
    let Ok(rd) = fs::read_dir(dir(data_dir)) else { return vec![] };
    let mut out: Vec<NoteInfo> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("md") {
                return None;
            }
            let id = p.file_stem()?.to_str()?.to_string();
            if !valid_id(&id) {
                return None;
            }
            let text = fs::read_to_string(&p).unwrap_or_default();
            Some(summarize(&id, &text, mtime(&p), pinned.contains(&id)))
        })
        .collect();
    out.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.updated.cmp(&a.updated)));
    out
}

pub fn read(data_dir: &Path, id: &str) -> Result<String> {
    Ok(fs::read_to_string(path(data_dir, id)?)?)
}

/// Write a note (creating it when `id` is None). Returns its id.
pub fn save(data_dir: &Path, id: Option<&str>, text: &str) -> Result<NoteInfo> {
    if text.len() > MAX_NOTE {
        bail!("note is too long (max {} MB)", MAX_NOTE / 1024 / 1024);
    }
    let d = dir(data_dir);
    crate::store::make_private_dir(&d)?;
    let id = match id {
        Some(i) => i.to_string(),
        None => crate::model::new_id(),
    };
    let p = path(data_dir, &id)?;
    // Write then rename, so a crash never leaves half a note.
    let tmp = d.join(format!(".{id}.tmp"));
    fs::write(&tmp, text)?;
    fs::rename(&tmp, &p)?;
    Ok(summarize(&id, text, mtime(&p), pins(data_dir).contains(&id)))
}

pub fn delete(data_dir: &Path, id: &str) -> Result<()> {
    let p = path(data_dir, id)?;
    if p.exists() {
        fs::remove_file(p)?;
    }
    set_pinned(data_dir, id, false)
}

pub fn set_pinned(data_dir: &Path, id: &str, pinned: bool) -> Result<()> {
    if !valid_id(id) {
        bail!("bad note id");
    }
    let mut ids: Vec<String> = pins(data_dir).into_iter().filter(|p| p != id).collect();
    if pinned {
        ids.push(id.into());
    }
    if ids.is_empty() && !pins_file(data_dir).exists() {
        return Ok(());
    }
    crate::store::make_private_dir(&dir(data_dir))?;
    fs::write(pins_file(data_dir), ids.join("\n"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_list_pin_delete() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        assert!(list(d).is_empty());
        let a = save(d, None, "# Groceries\n\nmilk\neggs").unwrap();
        assert_eq!(a.title, "Groceries");
        assert_eq!(a.preview, "milk eggs");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let b = save(d, None, "call bob").unwrap();
        assert_eq!(list(d).iter().map(|n| n.id.clone()).collect::<Vec<_>>(), vec![b.id.clone(), a.id.clone()]);
        set_pinned(d, &a.id, true).unwrap();
        assert_eq!(list(d)[0].id, a.id);
        assert!(list(d)[0].pinned);
        save(d, Some(&b.id), "call bob\nre: deploy").unwrap();
        assert_eq!(read(d, &b.id).unwrap(), "call bob\nre: deploy");
        delete(d, &a.id).unwrap();
        assert_eq!(list(d).len(), 1);
        assert!(pins(d).is_empty());
        // ids can't escape the notes folder
        for bad in ["../x", "a/b", "", "..", "a.b"] {
            assert!(read(d, bad).is_err());
            assert!(save(d, Some(bad), "x").is_err());
            assert!(delete(d, bad).is_err());
        }
        assert!(save(d, None, &"x".repeat(MAX_NOTE + 1)).is_err());
    }
}
