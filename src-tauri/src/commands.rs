//! Tauri IPC commands: thin wrappers around [`Core`]. All are `async` so they
//! run on Tauri's thread pool instead of blocking the UI thread.

use crate::core::{Core, NewSession, Snapshot};
use crate::model::*;
use std::sync::Arc;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::State;

type Res<T> = Result<T, String>;
type C<'a> = State<'a, Arc<Core>>;

fn e(err: anyhow::Error) -> String {
    format!("{err:#}")
}

#[tauri::command]
pub async fn get_snapshot(core: C<'_>) -> Res<Snapshot> {
    Ok(core.snapshot())
}

#[tauri::command]
pub async fn create_cluster(core: C<'_>, name: String) -> Res<Cluster> {
    Ok(core.create_cluster(&name))
}

#[tauri::command]
pub async fn update_cluster(core: C<'_>, cluster: Cluster) -> Res<()> {
    core.update_cluster(cluster).map_err(e)
}

#[tauri::command]
pub async fn delete_cluster(core: C<'_>, id: String, with_sessions: bool) -> Res<()> {
    core.delete_cluster(&id, with_sessions);
    Ok(())
}

#[tauri::command]
pub async fn move_cluster(core: C<'_>, id: String, before: Option<String>) -> Res<()> {
    core.move_cluster(&id, before.as_deref());
    Ok(())
}

#[tauri::command]
pub async fn create_group(core: C<'_>, name: String) -> Res<Group> {
    Ok(core.create_group(&name))
}

#[tauri::command]
pub async fn update_group(core: C<'_>, group: Group) -> Res<()> {
    core.update_group(group).map_err(e)
}

#[tauri::command]
pub async fn delete_group(core: C<'_>, id: String) -> Res<()> {
    core.delete_group(&id);
    Ok(())
}

#[tauri::command]
pub async fn move_group(core: C<'_>, id: String, before: Option<String>) -> Res<()> {
    core.move_group(&id, before.as_deref());
    Ok(())
}

#[tauri::command]
pub async fn set_cluster_group(core: C<'_>, cluster_id: String, group_id: Option<String>) -> Res<()> {
    core.set_cluster_group(&cluster_id, group_id);
    Ok(())
}

#[tauri::command]
pub async fn set_session_group(core: C<'_>, session_id: String, group_id: Option<String>, before: Option<String>) -> Res<()> {
    core.set_session_group(&session_id, group_id, before.as_deref());
    Ok(())
}

#[tauri::command]
pub async fn create_session(core: C<'_>, input: NewSession) -> Res<SessionSpec> {
    core.inner().create_session(input).map_err(e)
}

#[tauri::command]
pub async fn update_session(core: C<'_>, spec: SessionSpec) -> Res<bool> {
    core.update_session(spec).map_err(e)
}

#[tauri::command]
pub async fn delete_session(core: C<'_>, id: String) -> Res<()> {
    core.delete_session(&id);
    Ok(())
}

#[tauri::command]
pub async fn move_session(core: C<'_>, id: String, cluster_id: Option<String>, before: Option<String>) -> Res<()> {
    core.move_session(&id, cluster_id, before.as_deref());
    Ok(())
}

#[tauri::command]
pub async fn start_session(core: C<'_>, id: String) -> Res<()> {
    core.inner().start_session(&id, false).map_err(e)
}

#[tauri::command]
pub async fn stop_session(core: C<'_>, id: String) -> Res<()> {
    core.stop_session(&id);
    Ok(())
}

#[tauri::command]
pub async fn restart_session(core: C<'_>, id: String, fresh: bool) -> Res<()> {
    core.inner().restart_session(&id, fresh).map_err(e)
}

// ---------------------------------------------------------------- file changes

#[tauri::command]
pub async fn session_changes(core: C<'_>, id: String) -> Res<crate::changes::SessionChanges> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.session_changes(&id)).await.map_err(|x| x.to_string())?.map_err(e)
}

#[tauri::command]
pub async fn file_diff(core: C<'_>, id: String, path: String) -> Res<crate::changes::FileDiff> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.file_diff(&id, &path)).await.map_err(|x| x.to_string())?.map_err(e)
}

#[tauri::command]
pub async fn open_changed_file(core: C<'_>, id: String, path: String, reveal: bool) -> Res<bool> {
    core.open_changed_file(&id, &path, reveal).map_err(e)
}

#[tauri::command]
pub async fn clear_changes(core: C<'_>, id: String) -> Res<()> {
    core.clear_changes(&id);
    Ok(())
}

// ---------------------------------------------------------------- shared skills

#[tauri::command]
pub async fn list_skills(core: C<'_>) -> Res<Vec<crate::skills::SkillInfo>> {
    Ok(crate::skills::list(&core.data_dir))
}

#[tauri::command]
pub async fn list_personal_skills(core: C<'_>) -> Res<Vec<crate::skills::SkillInfo>> {
    Ok(crate::skills::personal(&core.data_dir, &core.env.home))
}

#[tauri::command]
pub async fn read_skill(core: C<'_>, name: String) -> Res<crate::skills::SkillDoc> {
    crate::skills::read(&core.data_dir, &name).map_err(e)
}

#[tauri::command]
pub async fn save_skill(core: C<'_>, doc: crate::skills::SkillDoc, previous: Option<String>) -> Res<crate::skills::SkillInfo> {
    crate::skills::save(&core.data_dir, &doc, previous.as_deref()).map_err(e)
}

#[tauri::command]
pub async fn delete_skill(core: C<'_>, name: String) -> Res<()> {
    crate::skills::delete(&core.data_dir, &name).map_err(e)
}

#[tauri::command]
pub async fn import_skill(core: C<'_>, path: String, replace: bool) -> Res<crate::skills::SkillInfo> {
    crate::skills::import(&core.data_dir, std::path::Path::new(&path), replace).map_err(e)
}

/// Find skills in a folder, .zip, SKILL.md or https git link (may download).
#[tauri::command]
pub async fn scan_skill_source(core: C<'_>, source: String) -> Res<crate::skills::ImportScan> {
    let dir = core.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || crate::skills::scan_source(&dir, &source)).await.map_err(|x| x.to_string())?.map_err(e)
}

#[tauri::command]
pub async fn finish_skill_import(core: C<'_>, temp: String) -> Res<()> {
    crate::skills::finish_import(&core.data_dir, &temp);
    Ok(())
}

/// Claude Code conversations started outside Nebulon, to adopt as sessions.
#[tauri::command]
pub async fn list_claude_conversations(core: C<'_>) -> Res<Vec<crate::history::Conversation>> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.claude_conversations()).await.map_err(|x| x.to_string())
}

#[tauri::command]
pub async fn claude_outside(core: C<'_>, since: u64) -> Res<Vec<String>> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.claude_outside(since)).await.map_err(|x| x.to_string())
}

// ---------------------------------------------------------------- notes

#[tauri::command]
pub async fn list_notes(core: C<'_>) -> Res<Vec<crate::notes::NoteInfo>> {
    Ok(crate::notes::list(&core.data_dir))
}

#[tauri::command]
pub async fn read_note(core: C<'_>, id: String) -> Res<String> {
    crate::notes::read(&core.data_dir, &id).map_err(e)
}

#[tauri::command]
pub async fn save_note(core: C<'_>, id: Option<String>, text: String) -> Res<crate::notes::NoteInfo> {
    crate::notes::save(&core.data_dir, id.as_deref(), &text).map_err(e)
}

#[tauri::command]
pub async fn delete_note(core: C<'_>, id: String) -> Res<()> {
    crate::notes::delete(&core.data_dir, &id).map_err(e)
}

#[tauri::command]
pub async fn pin_note(core: C<'_>, id: String, pinned: bool) -> Res<()> {
    crate::notes::set_pinned(&core.data_dir, &id, pinned).map_err(e)
}

#[tauri::command]
pub async fn open_data_folder(core: C<'_>) -> Res<()> {
    crate::platform::open_folder(&core.data_dir).map_err(e)
}

#[tauri::command]
pub async fn open_notes_folder(core: C<'_>) -> Res<()> {
    let dir = crate::notes::dir(&core.data_dir);
    crate::store::make_private_dir(&dir).map_err(e)?;
    crate::platform::open_folder(&dir).map_err(e)
}

/// Show the shared skills folder in the file manager.
#[tauri::command]
pub async fn open_skills_folder(core: C<'_>) -> Res<()> {
    let dir = crate::skills::root(&core.data_dir).join("skills");
    std::fs::create_dir_all(&dir).map_err(|x| x.to_string())?;
    crate::platform::open_folder(&dir).map_err(e)
}

/// Open a web link from a terminal in the system browser. Only http(s) URLs
/// are accepted, and the URL is passed as a single argument (no shell).
#[tauri::command]
pub async fn open_url(core: C<'_>, url: String, app: Option<bool>) -> Res<()> {
    let s = core.workspace().settings;
    // Nebulon's own links use the system default unless the user chose otherwise.
    let choice = if app.unwrap_or(false) && !s.app_links_use_link_browser { None } else { s.link_browser };
    crate::browsers::open(&url, choice.as_ref()).map_err(e)
}

/// Installed browsers and their profiles, for "Open links with".
#[tauri::command]
pub async fn list_browsers() -> Res<Vec<crate::browsers::Browser>> {
    tauri::async_runtime::spawn_blocking(crate::browsers::list).await.map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn clear_history(core: C<'_>, id: String) -> Res<()> {
    core.clear_history(&id);
    Ok(())
}

#[tauri::command]
pub async fn attach(core: C<'_>, id: String, on_data: Channel<InvokeResponseBody>) -> Res<()> {
    core.attach(&id, Box::new(move |bytes: &[u8]| on_data.send(InvokeResponseBody::Raw(bytes.to_vec())).is_ok()))
        .map_err(e)
}

#[tauri::command]
pub async fn write_input(core: C<'_>, id: String, data: String) -> Res<()> {
    core.write_input(&id, data.as_bytes()).map_err(e)
}

#[tauri::command]
pub async fn resize(core: C<'_>, id: String, cols: u16, rows: u16) -> Res<()> {
    core.resize(&id, cols, rows);
    Ok(())
}

#[tauri::command]
pub async fn forward(
    core: C<'_>,
    from: String,
    to: String,
    text: Option<String>,
    lines: Option<usize>,
    prefix: Option<String>,
    submit: bool,
) -> Res<()> {
    core.forward(&from, &to, text, lines.unwrap_or(80), prefix, submit).map_err(e)
}

#[tauri::command]
pub async fn send_text(core: C<'_>, id: String, text: String, submit: bool) -> Res<()> {
    core.send_text(&id, &text, submit).map_err(e)
}

#[tauri::command]
pub async fn read_screen(core: C<'_>, id: String, lines: usize) -> Res<String> {
    core.read_screen(&id, lines).map_err(e)
}

#[tauri::command]
pub async fn set_ui(core: C<'_>, ui: UiState) -> Res<()> {
    core.set_ui(ui);
    Ok(())
}

#[tauri::command]
pub async fn update_settings(core: C<'_>, settings: Settings) -> Res<()> {
    core.update_settings(settings);
    Ok(())
}

#[tauri::command]
pub async fn list_templates(core: C<'_>) -> Res<Vec<Template>> {
    let mut t = crate::templates::builtin();
    t.extend(core.workspace().templates);
    Ok(t)
}

#[tauri::command]
pub async fn apply_template(core: C<'_>, id: String, base: String, cluster_name: Option<String>) -> Res<Cluster> {
    let mut all = crate::templates::builtin();
    all.extend(core.workspace().templates);
    let t = all.into_iter().find(|t| t.id == id).ok_or("template not found")?;
    core.inner().apply_template(&t, &base, cluster_name).map_err(e)
}

#[tauri::command]
pub async fn save_template(core: C<'_>, cluster_id: String, name: String) -> Res<Template> {
    core.save_cluster_as_template(&cluster_id, &name).map_err(e)
}

#[tauri::command]
pub async fn delete_template(core: C<'_>, id: String) -> Res<()> {
    core.delete_template(&id);
    Ok(())
}

// ---- updates

#[tauri::command]
pub async fn check_update() -> Res<crate::updater::UpdateInfo> {
    tauri::async_runtime::spawn_blocking(|| {
        let exe = std::env::current_exe().map_err(|err| err.to_string())?;
        crate::updater::check(&exe).map_err(e)
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Start the updater, then quit so it can replace this copy and start it again.
#[tauri::command]
pub async fn install_update(app: tauri::AppHandle, core: C<'_>, version: String) -> Res<()> {
    let exe = std::env::current_exe().map_err(|err| err.to_string())?;
    crate::updater::start_install(&exe, &core.data_dir, &version).map_err(e)?;
    crate::diag::info(format!("updating to {version}; quitting"));
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        app.exit(0);
    });
    Ok(())
}

/// After an update restart: `(wanted version, finished, log file)`, once.
#[tauri::command]
pub async fn update_result(core: C<'_>) -> Res<Option<(String, bool, String)>> {
    Ok(crate::updater::take_pending(&core.data_dir).map(|(wanted, log)| {
        let ok = !crate::updater::is_newer(&wanted, env!("CARGO_PKG_VERSION"));
        (wanted, ok, log)
    }))
}

// ---- side questions and attachments

/// Ask a "btw" question about a session without adding it to that conversation.
#[tauri::command]
pub async fn side_question(core: C<'_>, id: String, question: String, thread: crate::side::Thread) -> Res<String> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let ws = core.workspace();
        let spec = ws.sessions.iter().find(|s| s.id == id).cloned().ok_or("session not found")?;
        let cl = spec.cluster_id.as_ref().and_then(|c| ws.cluster(c));
        let model = crate::claude::resolve(&spec, cl, &ws.settings).model;
        crate::side::ask(&spec, &ws.settings, &core.env, model.as_deref(), &question, &thread).map_err(e)
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Save a pasted or dropped file so Claude can read it; returns its path.
#[tauri::command]
pub async fn save_attachment(core: C<'_>, name: String, data: Vec<u8>) -> Res<String> {
    crate::attachments::save(&core.data_dir, &name, &data).map(|p| p.to_string_lossy().into_owned()).map_err(e)
}

/// Claude's recent responses in a session, newest first, as Markdown.
#[tauri::command]
pub async fn session_responses(core: C<'_>, id: String, limit: Option<usize>) -> Res<Vec<crate::responses::Response>> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let spec = core.workspace().sessions.into_iter().find(|s| s.id == id).ok_or("session not found")?;
        let cid = spec.claude_session_id.ok_or("This session has no Claude conversation yet.")?;
        let path = crate::responses::transcript_path(&core.env.home, &spec.cwd, &cid)
            .ok_or("Claude hasn't saved this conversation yet. Send a prompt first.")?;
        Ok(crate::responses::recent(&path, limit.unwrap_or(1).clamp(1, 500)))
    })
    .await
    .map_err(|err| err.to_string())?
}

// ---- file paths in terminal output, saving

fn session_cwd(core: &crate::core::Core, id: &str) -> Res<String> {
    core.workspace().sessions.into_iter().find(|s| s.id == id).map(|s| s.cwd).ok_or_else(|| "session not found".to_string())
}

/// Which of these paths (from a session's output) are existing files.
#[tauri::command]
pub async fn existing_paths(core: C<'_>, id: String, paths: Vec<String>) -> Res<Vec<bool>> {
    let cwd = session_cwd(&core, &id)?;
    Ok(crate::files::existing(&cwd, &core.env.home, &paths))
}

/// Open a file path clicked in a session's output, at a line.
#[tauri::command]
pub async fn open_path(core: C<'_>, id: String, path: String, line: Option<u32>, col: Option<u32>) -> Res<String> {
    let cwd = session_cwd(&core, &id)?;
    let ed = core.workspace().settings.editor_command;
    crate::files::open_at(&cwd, &core.env.home, &core.env.path_env, ed.as_deref(), &path, line, col).map(String::from).map_err(e)
}

/// Write text to a file chosen in a save dialog.
#[tauri::command]
pub async fn save_text(path: String, text: String) -> Res<()> {
    crate::files::save_text(&path, &text).map_err(e)
}

// ---- speech to text (all on this computer)

type Dict<'a> = State<'a, Arc<crate::dictation::Dictation>>;

#[tauri::command]
pub async fn dictation_models(core: C<'_>) -> Res<Vec<crate::dictation::ModelInfo>> {
    Ok(crate::dictation::list(&core.data_dir))
}

/// Download a speech model; progress arrives as "dictation-download" events.
#[tauri::command]
pub async fn dictation_download(app: tauri::AppHandle, core: C<'_>, id: String) -> Res<()> {
    use tauri::Emitter;
    let dir = core.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::dictation::download(&dir, &id, |p| {
            let _ = app.emit("dictation-download", serde_json::json!({ "id": id, "progress": p }));
        })
        .map_err(e)
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
pub async fn dictation_delete(core: C<'_>, id: String) -> Res<()> {
    crate::dictation::delete(&core.data_dir, &id).map_err(e)
}

/// Start listening; loudness arrives as "dictation-level" events.
#[tauri::command]
pub async fn dictation_start(app: tauri::AppHandle, dict: Dict<'_>) -> Res<()> {
    use tauri::Emitter;
    let d = dict.inner().clone();
    tauri::async_runtime::spawn_blocking(move || d.start(move |l| { let _ = app.emit("dictation-level", l); }).map_err(e))
        .await
        .map_err(|err| err.to_string())?
}

/// Stop listening and return the text.
#[tauri::command]
pub async fn dictation_stop(core: C<'_>, dict: Dict<'_>) -> Res<String> {
    let d = dict.inner().clone();
    let dir = core.data_dir.clone();
    let s = core.workspace().settings;
    tauri::async_runtime::spawn_blocking(move || d.stop(&dir, &s.dictation_model, &s.dictation_language).map_err(e))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
pub async fn dictation_cancel(dict: Dict<'_>) -> Res<()> {
    dict.cancel();
    Ok(())
}
