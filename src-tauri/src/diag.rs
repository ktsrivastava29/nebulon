//! Minimal diagnostics log: `<data>/logs/nebulon.log`, rotated at 1 MiB to
//! `nebulon.log.1`. Includes panics. Attach it to bug reports.

use parking_lot::Mutex;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

const MAX: u64 = 1024 * 1024;

struct Log {
    path: PathBuf,
    file: Option<File>,
}

static LOG: OnceLock<Mutex<Log>> = OnceLock::new();

pub fn init(data_dir: &std::path::Path) {
    let dir = data_dir.join("logs");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("nebulon.log");
    let _ = LOG.set(Mutex::new(Log { path, file: None }));
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        error(format!("panic: {info}"));
        prev(info);
    }));
    info(format!("nebulon {} starting on {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS));
}

pub fn path() -> Option<PathBuf> {
    LOG.get().map(|l| l.lock().path.clone())
}

fn write(level: &str, msg: &str) {
    let Some(l) = LOG.get() else { return };
    let mut l = l.lock();
    if fs::metadata(&l.path).map(|m| m.len() > MAX).unwrap_or(false) {
        l.file = None;
        let _ = fs::rename(&l.path, l.path.with_extension("log.1"));
    }
    if l.file.is_none() {
        l.file = OpenOptions::new().create(true).append(true).open(&l.path).ok();
    }
    if let Some(f) = l.file.as_mut() {
        let _ = writeln!(f, "{} {level:5} {msg}", crate::model::now_ms());
    }
}

pub fn info(msg: impl AsRef<str>) {
    write("INFO", msg.as_ref());
}
pub fn warn(msg: impl AsRef<str>) {
    write("WARN", msg.as_ref());
}
pub fn error(msg: impl AsRef<str>) {
    write("ERROR", msg.as_ref());
}
