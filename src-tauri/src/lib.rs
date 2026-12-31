//! Nebulon — a lightweight desktop orchestrator for parallel Claude Code sessions.
//!
//! Layout:
//! - [`model`]      persistent data model (workspace.json)
//! - [`store`]      crash-safe atomic persistence
//! - [`scrollback`] append-only per-session terminal history
//! - [`core`]       session runtime: PTYs, status, forwarding (GUI-agnostic)
//! - [`claude`]     Claude Code command lines, routing, resume, hooks
//! - [`conflict`]   overlapping-folder detection and git worktree isolation
//! - [`control`]    localhost control server for the CLI and hooks
//! - [`cli`]        `nebulon <subcommand>` client
//! - [`platform`]   OS differences (PATH, shells, privileges)

pub mod attachments;
pub mod browsers;
pub mod changes;
pub mod claude;
pub mod cli;
mod commands;
pub mod conflict;
pub mod control;
pub mod core;
pub mod diag;
pub mod dictation;
pub mod files;
pub mod history;
pub mod model;
pub mod notes;
pub mod osnotify;
pub mod platform;
pub mod scrollback;
pub mod responses;
pub mod screen;
pub mod side;
pub mod skills;
pub mod store;
pub mod templates;
pub mod updater;

use crate::core::{Core, CoreEvent, EventSink};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{Emitter, Manager};

/// Private per-user data folder. Override with `NEBULON_DATA_DIR` (portable
/// installs, tests).
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("NEBULON_DATA_DIR") {
        return PathBuf::from(d);
    }
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("nebulon")
}

struct TauriSink(tauri::AppHandle, Arc<osnotify::Notifier>);

impl EventSink for TauriSink {
    fn emit(&self, ev: CoreEvent) {
        let _ = match ev {
            CoreEvent::Status { id, info } => {
                self.1.on_status(&self.0, id.clone(), info.clone());
                self.0.emit("session-status", serde_json::json!({ "id": id, "info": info }))
            }
            CoreEvent::WorkspaceChanged => self.0.emit("workspace-changed", ()),
            CoreEvent::Files { id, path } => self.0.emit("session-files", serde_json::json!({ "id": id, "path": path })),
        };
    }
}

pub fn run() {
    let mut builder = tauri::Builder::default();
    // A second launch focuses the existing window instead of fighting over the
    // same workspace file. A copy started with its own NEBULON_DATA_DIR
    // (portable install, testing) has a separate workspace, so it may run
    // alongside. Must be the first plugin.
    if std::env::var_os("NEBULON_DATA_DIR").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }));
    }
    let app = builder
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            diag::init(&data_dir());
            app.manage(Arc::new(dictation::Dictation::default()));
            let notifier = Arc::new(osnotify::Notifier::default());
            app.manage(notifier.clone());
            let sink = Arc::new(TauriSink(app.handle().clone(), notifier));
            let core = Core::new(data_dir(), sink)?;
            control::start(core.clone())?;
            app.manage(core.clone());
            // Restore after the control server is up so children get its port.
            std::thread::spawn(move || core.restore());
            Ok(())
        })
        .on_window_event(|win, ev| {
            if let tauri::WindowEvent::Focused(true) = ev {
                if let Some(n) = win.app_handle().try_state::<Arc<osnotify::Notifier>>() {
                    n.seen(win.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::create_cluster,
            commands::update_cluster,
            commands::delete_cluster,
            commands::move_cluster,
            commands::open_url,
            commands::session_changes,
            commands::file_diff,
            commands::open_changed_file,
            commands::clear_changes,
            commands::list_skills,
            commands::list_personal_skills,
            commands::read_skill,
            commands::save_skill,
            commands::delete_skill,
            commands::import_skill,
            commands::scan_skill_source,
            commands::finish_skill_import,
            commands::list_claude_conversations,
            commands::claude_outside,
            commands::list_notes,
            commands::read_note,
            commands::save_note,
            commands::delete_note,
            commands::pin_note,
            commands::open_notes_folder,
            commands::open_data_folder,
            commands::open_skills_folder,
            commands::create_group,
            commands::update_group,
            commands::delete_group,
            commands::move_group,
            commands::set_cluster_group,
            commands::set_session_group,
            commands::create_session,
            commands::update_session,
            commands::delete_session,
            commands::move_session,
            commands::start_session,
            commands::stop_session,
            commands::restart_session,
            commands::clear_history,
            commands::attach,
            commands::write_input,
            commands::resize,
            commands::forward,
            commands::read_screen,
            commands::send_text,
            commands::set_ui,
            commands::update_settings,
            commands::list_templates,
            commands::apply_template,
            commands::save_template,
            commands::delete_template,
            commands::check_update,
            commands::list_browsers,
            commands::existing_paths,
            commands::open_path,
            commands::save_text,
            commands::session_responses,
            commands::dictation_models,
            commands::dictation_download,
            commands::dictation_delete,
            commands::dictation_start,
            commands::dictation_stop,
            commands::dictation_cancel,
            commands::side_question,
            commands::save_attachment,
            commands::install_update,
            commands::update_result,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Nebulon");

    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(core) = handle.try_state::<Arc<Core>>() {
                diag::info("shutting down");
                core.shutdown();
            }
        }
    });
}
