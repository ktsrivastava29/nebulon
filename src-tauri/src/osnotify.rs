//! System notifications (macOS Notification Center, Windows action center,
//! Linux desktop notifications) when a session needs you, finishes or fails
//! while Nebulon's window isn't in front. Runs in the Rust core, not the page:
//! a minimised webview may pause its scripts, which is exactly when these
//! matter. Also bounces the Dock icon / flashes the taskbar for urgent ones and
//! keeps a count on the icon until the window is focused again.

use crate::core::{Core, Status, StatusInfo, APPROVAL_DETAIL, FINISHED_DETAIL};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tauri::{AppHandle, Manager, UserAttentionType};
use tauri_plugin_notification::NotificationExt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    NeedsInput,
    Finished,
    Failed,
}

/// What a status change is worth telling the user about (same rules as the
/// in-app toasts).
pub fn classify(prev: Option<&StatusInfo>, now: &StatusInfo) -> Option<Kind> {
    let was = prev.map(|p| p.status);
    let finished = |s: &StatusInfo| s.status == Status::Idle && s.detail.as_deref() == Some(FINISHED_DETAIL);
    match now.status {
        Status::Waiting if was != Some(Status::Waiting) => Some(Kind::NeedsInput),
        // Only Claude's real end of turn (Stop hook). The ✳ title usually marks
        // the session ready a moment before; resuming and Esc never get here.
        Status::Idle if finished(now) && !prev.is_some_and(finished) && matches!(was, Some(Status::Working | Status::Idle)) => {
            Some(Kind::Finished)
        }
        Status::Errored if was != Some(Status::Errored) => Some(Kind::Failed),
        _ => None,
    }
}

pub fn text(kind: &Kind, name: &str, detail: Option<&str>) -> (String, String) {
    match kind {
        Kind::NeedsInput if detail == Some(APPROVAL_DETAIL) || detail.is_some_and(|d| d.contains("permission")) => {
            (format!("{name} needs your approval"), detail.filter(|d| *d != APPROVAL_DETAIL).unwrap_or("Claude is waiting for you to allow a step.").to_string())
        }
        Kind::NeedsInput => (format!("{name} needs your input"), detail.unwrap_or("Claude is waiting for you.").to_string()),
        Kind::Finished => (format!("{name} finished"), "Ready for your next prompt.".to_string()),
        Kind::Failed => (format!("{name} stopped with an error"), detail.unwrap_or("Open Nebulon to see what happened.").to_string()),
    }
}

#[derive(Default)]
pub struct Notifier {
    last: Mutex<HashMap<String, StatusInfo>>,
    pending: Mutex<HashSet<String>>,
}

impl Notifier {
    /// Called for every status event. Never blocks the caller (which may hold
    /// core locks): the work happens on another thread.
    pub fn on_status(self: &Arc<Self>, app: &AppHandle, id: String, info: StatusInfo) {
        let prev = self.last.lock().insert(id.clone(), info.clone());
        let Some(kind) = classify(prev.as_ref(), &info) else { return };
        let (app, me) = (app.clone(), self.clone());
        std::thread::spawn(move || {
            if kind == Kind::Finished {
                auto_copy(&app, &id);
            }
            me.notify(&app, &id, kind, info.detail.as_deref());
        });
    }

    fn notify(&self, app: &AppHandle, id: &str, kind: Kind, detail: Option<&str>) {
        let Some(win) = app.get_webview_window("main") else { return };
        let in_front = win.is_focused().unwrap_or(false) && !win.is_minimized().unwrap_or(false);
        if in_front {
            return; // the in-app toast covers it
        }
        let Some(core) = app.try_state::<Arc<Core>>() else { return };
        let ws = core.workspace();
        let prefs = &ws.settings.notify;
        let wanted = match kind {
            Kind::NeedsInput => prefs.needs_input,
            Kind::Finished => prefs.finished,
            Kind::Failed => prefs.errors,
        };
        if !ws.settings.system_notifications || !wanted {
            return;
        }
        let Some(name) = ws.sessions.iter().find(|s| s.id == id).map(|s| s.name.clone()) else { return };
        let (title, body) = text(&kind, &name, detail);
        if let Err(e) = app.notification().builder().title(&title).body(&body).show() {
            crate::diag::info(format!("system notification failed: {e}"));
        }
        if kind != Kind::Finished {
            let _ = win.request_user_attention(Some(UserAttentionType::Informational));
        }
        let n = {
            let mut p = self.pending.lock();
            p.insert(id.to_string());
            p.len() as i64
        };
        let _ = win.set_badge_count(Some(n));
    }

    /// The window came to the front: clear the icon count.
    pub fn seen(&self, app: &AppHandle) {
        let had = !std::mem::take(&mut *self.pending.lock()).is_empty();
        if had {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_badge_count(None);
                let _ = win.request_user_attention(None);
            }
        }
    }
}

/// "Auto-copy Claude's answer": put the response that just finished on the
/// clipboard (HTML plus Markdown). Done here rather than in the page, which
/// may not write to the clipboard while another app is in front, and is
/// paused while minimised.
fn auto_copy(app: &AppHandle, id: &str) {
    use tauri::Emitter;
    use tauri_plugin_clipboard_manager::ClipboardExt;
    let Some(core) = app.try_state::<Arc<Core>>() else { return };
    let ws = core.workspace();
    if !ws.settings.auto_copy_responses {
        return;
    }
    let Some(spec) = ws.sessions.iter().find(|s| s.id == id) else { return };
    let Some(cid) = spec.claude_session_id.as_deref() else { return };
    let Some(path) = crate::responses::transcript_path(&core.env.home, &spec.cwd, cid) else { return };
    // The Stop hook can arrive a moment before Claude's last line is on disk.
    std::thread::sleep(std::time::Duration::from_millis(400));
    let Some(r) = crate::responses::recent(&path, 1).into_iter().next() else { return };
    let html = crate::responses::to_html(&r.text);
    match app.clipboard().write_html(html, Some(r.text.clone())) {
        Ok(()) => {
            let _ = app.emit("response-copied", serde_json::json!({ "id": id, "lines": r.text.lines().count() }));
        }
        Err(e) => crate::diag::info(format!("auto-copy failed: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(status: Status, hook: bool) -> StatusInfo {
        let detail = (status == Status::Idle && hook).then(|| FINISHED_DETAIL.to_string());
        StatusInfo { status, hook_driven: hook, detail, ..Default::default() }
    }

    #[test]
    fn transitions() {
        assert_eq!(classify(Some(&st(Status::Working, true)), &st(Status::Waiting, true)), Some(Kind::NeedsInput));
        assert_eq!(classify(Some(&st(Status::Waiting, true)), &st(Status::Waiting, true)), None);
        assert_eq!(classify(Some(&st(Status::Working, true)), &st(Status::Idle, true)), Some(Kind::Finished));
        assert_eq!(classify(Some(&st(Status::Working, false)), &st(Status::Idle, false)), None);
        assert_eq!(classify(Some(&st(Status::Starting, true)), &st(Status::Idle, true)), None);
        let ready = StatusInfo { status: Status::Idle, hook_driven: true, detail: Some("ready".into()), ..Default::default() };
        assert_eq!(classify(Some(&st(Status::Working, true)), &ready), None);
        // ✳ title first, Stop hook a moment later: still one "finished".
        assert_eq!(classify(Some(&ready), &st(Status::Idle, true)), Some(Kind::Finished));
        assert_eq!(classify(Some(&st(Status::Idle, true)), &st(Status::Idle, true)), None);
        assert_eq!(classify(None, &st(Status::Errored, false)), Some(Kind::Failed));
        assert_eq!(classify(Some(&st(Status::Errored, false)), &st(Status::Errored, false)), None);
    }

    #[test]
    fn texts() {
        assert_eq!(text(&Kind::Finished, "api", None).0, "api finished");
        assert_eq!(text(&Kind::NeedsInput, "api", Some("Allow Bash?")).1, "Allow Bash?");
        assert_eq!(text(&Kind::NeedsInput, "api", Some(APPROVAL_DETAIL)).0, "api needs your approval");
    }
}
