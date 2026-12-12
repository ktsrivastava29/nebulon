//! Per-session terminal history as an append-only raw byte log.
//!
//! Append-only means an abrupt kill can at worst lose the last unflushed
//! buffer (flushed every ~300ms) or leave a truncated final escape sequence;
//! it can never corrupt earlier history. When the file exceeds `max` bytes it
//! is compacted to its most recent half (atomic tmp + rename).

use anyhow::Result;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub struct Scrollback {
    path: PathBuf,
    file: Option<BufWriter<File>>,
    size: u64,
    max: u64,
    dirty: bool,
}

impl Scrollback {
    pub fn open(path: PathBuf, max: u64) -> Self {
        if let Some(p) = path.parent() {
            let _ = fs::create_dir_all(p);
        }
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Self { path, file: None, size, max: max.max(64 * 1024), dirty: false }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn set_max(&mut self, max: u64) {
        self.max = max.max(64 * 1024);
    }

    fn writer(&mut self) -> Option<&mut BufWriter<File>> {
        if self.file.is_none() {
            let f = OpenOptions::new().create(true).append(true).open(&self.path).ok()?;
            self.file = Some(BufWriter::with_capacity(64 * 1024, f));
        }
        self.file.as_mut()
    }

    pub fn append(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        if let Some(w) = self.writer() {
            if w.write_all(data).is_ok() {
                self.size += data.len() as u64;
                self.dirty = true;
            }
        }
        if self.size > self.max {
            let _ = self.compact();
        }
    }

    pub fn flush(&mut self) {
        if self.dirty {
            if let Some(w) = self.file.as_mut() {
                let _ = w.flush();
            }
            self.dirty = false;
        }
    }

    /// Last `n` bytes of history, starting at a line boundary when possible.
    pub fn tail(&mut self, n: u64) -> Result<Vec<u8>> {
        self.flush();
        let mut f = match File::open(&self.path) {
            Ok(f) => f,
            Err(_) => return Ok(vec![]),
        };
        let len = f.metadata()?.len();
        let start = len.saturating_sub(n);
        f.seek(SeekFrom::Start(start))?;
        let mut buf = Vec::with_capacity((len - start) as usize);
        f.read_to_end(&mut buf)?;
        if start > 0 {
            if let Some(i) = buf.iter().position(|&b| b == b'\n') {
                buf.drain(..=i);
            }
        }
        Ok(buf)
    }

    fn compact(&mut self) -> Result<()> {
        let keep = self.tail(self.max / 2)?;
        self.file = None; // close before rename (required on Windows)
        let tmp = self.path.with_extension("log.tmp");
        fs::write(&tmp, &keep)?;
        fs::rename(&tmp, &self.path)?;
        self.size = keep.len() as u64;
        Ok(())
    }

    pub fn clear(&mut self) {
        self.file = None;
        let _ = fs::remove_file(&self.path);
        self.size = 0;
    }
}

impl Drop for Scrollback {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_tail_compact() {
        let d = tempfile::tempdir().unwrap();
        let mut sb = Scrollback::open(d.path().join("a.log"), 64 * 1024);
        for i in 0..5000 {
            sb.append(format!("line {i}\r\n").as_bytes());
        }
        sb.flush();
        let size = fs::metadata(sb.path()).unwrap().len();
        assert!(size <= 64 * 1024, "compacted, got {size}");
        let t = sb.tail(1 << 20).unwrap();
        let s = String::from_utf8(t).unwrap();
        assert!(s.starts_with("line "), "starts on a line boundary");
        assert!(s.trim_end().ends_with("line 4999"));
        // reopen keeps history (restart / reboot)
        drop(sb);
        let mut sb2 = Scrollback::open(d.path().join("a.log"), 64 * 1024);
        assert!(String::from_utf8(sb2.tail(100).unwrap()).unwrap().contains("4999"));
    }
}
