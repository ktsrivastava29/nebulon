//! Persistent data model. Everything here is serialized to `workspace.json`.
//!
//! Every struct uses `#[serde(default)]` so that files written by older or
//! newer versions of Nebulon (missing or extra fields) still load instead of
//! being rejected. Unknown fields are ignored by serde by default.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const WORKSPACE_VERSION: u32 = 1;

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// How Claude handles permission prompts.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Hash)]
#[serde(rename_all = "camelCase")]
pub enum PermissionMode {
    /// Standard interactive prompts (`--permission-mode manual`).
    #[default]
    Normal,
    /// Claude's automatic permission handling (`--permission-mode auto`).
    Auto,
    /// Unattended bypass (`--dangerously-skip-permissions`). Guarded.
    Dangerous,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum SessionKind {
    #[default]
    Claude,
    Shell,
}

/// Split layout used when a whole cluster is viewed at once.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Layout {
    #[default]
    Columns,
    Rows,
    Grid,
}

/// A named folder in the sidebar for one piece of work. Holds clusters and
/// sessions purely for organization: no model, mode or other settings.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub collapsed: bool,
    /// Layout used when every session in the group is viewed at once.
    pub layout: Layout,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Cluster {
    pub id: String,
    pub name: String,
    /// Group this cluster is filed under, if any.
    pub group_id: Option<String>,
    pub collapsed: bool,
    pub layout: Layout,
    /// Cluster-level model override (below session and role routing).
    pub model: Option<String>,
    pub permission_mode: Option<PermissionMode>,
    pub effort: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct WorktreeInfo {
    pub repo_root: String,
    pub branch: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionSpec {
    pub id: String,
    /// User-chosen name. Preserved verbatim; never auto-rewritten.
    pub name: String,
    pub cluster_id: Option<String>,
    /// Group for a session that is not in a cluster (a clustered session
    /// belongs to its cluster's group).
    pub group_id: Option<String>,
    pub cwd: String,
    pub kind: SessionKind,
    /// Free-form role (architect, builder, tester, reviewer, scout, ...).
    pub role: Option<String>,
    pub model: Option<String>,
    pub permission_mode: Option<PermissionMode>,
    pub effort: Option<String>,
    /// Claude Code conversation id, used for `--resume` after restart.
    pub claude_session_id: Option<String>,
    /// Shell override for shell sessions.
    pub shell: Option<String>,
    pub extra_args: Vec<String>,
    /// Prompt sent only on the very first (fresh) start.
    pub initial_prompt: Option<String>,
    pub worktree: Option<WorktreeInfo>,
    pub created_at: u64,
    /// True once the session was started at least once (controls restore).
    pub was_running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ViewRef {
    Session { id: String },
    Cluster { id: String },
    Group { id: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct UiState {
    pub view: Option<ViewRef>,
    pub sidebar_width: u32,
    pub sidebar_hidden: bool,
    pub changes_open: bool,
    pub changes_width: u32,
    pub notes_open: bool,
    pub notes_width: u32,
}

impl Default for UiState {
    fn default() -> Self {
        Self { view: None, sidebar_width: 290, sidebar_hidden: false, changes_open: false, changes_width: 340, notes_open: false, notes_width: 320 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Route {
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TokenSaver {
    /// Master switch. Off = role routes are ignored entirely.
    pub enabled: bool,
    pub roles: BTreeMap<String, Route>,
}

impl Default for TokenSaver {
    fn default() -> Self {
        let r = |m: &str, e: Option<&str>| Route { model: Some(m.into()), effort: e.map(Into::into) };
        let mut roles = BTreeMap::new();
        roles.insert("architect".into(), r("opus", Some("high")));
        roles.insert("builder".into(), r("opus", None));
        roles.insert("reviewer".into(), r("sonnet", None));
        roles.insert("tester".into(), r("haiku", Some("low")));
        roles.insert("scout".into(), r("haiku", Some("low")));
        Self { enabled: true, roles }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Defaults {
    pub model: Option<String>,
    pub permission_mode: PermissionMode,
    pub effort: Option<String>,
}

/// CLI arguments emitted per permission mode. Editable so Nebulon keeps
/// working if Claude Code renames flags.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PermissionArgs {
    pub normal: Vec<String>,
    pub auto: Vec<String>,
    pub dangerous: Vec<String>,
}

impl Default for PermissionArgs {
    fn default() -> Self {
        Self {
            // Explicit, so a user-level Claude default (e.g. auto) can't
            // silently override a session the user marked Normal.
            normal: vec!["--permission-mode".into(), "manual".into()],
            auto: vec!["--permission-mode".into(), "auto".into()],
            dangerous: vec!["--dangerously-skip-permissions".into()],
        }
    }
}

impl PermissionArgs {
    pub fn for_mode(&self, m: PermissionMode) -> &[String] {
        match m {
            PermissionMode::Normal => &self.normal,
            PermissionMode::Auto => &self.auto,
            PermissionMode::Dangerous => &self.dangerous,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum RestorePolicy {
    /// Restart every session that was running.
    All,
    /// Restart running sessions except skip-permission ones (safety default).
    #[default]
    SkipDangerous,
    /// Restore layout and history only; start nothing.
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub claude_command: String,
    pub default_shell: Option<String>,
    pub defaults: Defaults,
    pub token_saver: TokenSaver,
    pub permission_args: PermissionArgs,
    /// Dangerous mode must be explicitly unlocked here before any session can use it.
    pub allow_dangerous: bool,
    pub restore_policy: RestorePolicy,
    /// Tell Claude about the `nebulon` CLI so sessions can cooperate.
    pub peer_awareness: bool,
    /// Inject Claude Code hooks for exact status reporting.
    pub status_hooks: bool,
    pub conflict_warnings: bool,
    /// System notifications (Notification Center etc.) when Nebulon isn't in front.
    pub system_notifications: bool,
    /// Which events alert you (in-app and system notifications).
    pub notify: NotifyPrefs,
    /// Browser (and profile) for links clicked in terminals. None = ask on the next click.
    pub link_browser: Option<LinkBrowser>,
    /// Nebulon's own links (release notes, GitHub) use `link_browser` too;
    /// otherwise they open in the system default browser.
    pub app_links_use_link_browser: bool,
    /// Selecting text in a terminal copies it.
    pub copy_on_select: bool,
    /// When Claude finishes a turn, copy its answer (formatted).
    pub auto_copy_responses: bool,
    /// Clicking on the line you're typing moves the cursor there.
    pub click_to_move_cursor: bool,
    /// Speech-to-text model id (see dictation.rs) and language ("auto" or a code like "en").
    pub dictation_model: String,
    pub dictation_language: String,
    /// Shift+Enter inserts a new line instead of sending.
    pub shift_enter_newline: bool,
    /// Editor for Ctrl/⌘+clicked file paths: None = VS Code/Cursor if
    /// installed, "default" = the system's default app, or a command.
    pub editor_command: Option<String>,
    /// Draw terminals with the GPU (WebGL).
    pub gpu_rendering: bool,
    /// Lines each terminal keeps for scrolling back.
    pub scrollback_lines: u32,
    pub scrollback_max_bytes: u64,
    pub pass_session_name: bool,
    pub appearance: Appearance,
    /// Action id -> key combo (e.g. "newSession" -> "Mod+Shift+N"). Missing
    /// entries fall back to built-in defaults in the UI.
    pub keybindings: BTreeMap<String, String>,
    pub confirm_on_delete: bool,
    /// Load the shared skills folder into every Claude session (`--plugin-dir`).
    pub shared_skills: bool,
}

/// Everything about how the UI looks. Opaque to the backend except for
/// persistence; interpreted by `src/themes.ts`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Appearance {
    /// Theme preset id (see src/themes.ts).
    pub theme: String,
    /// Optional accent color override, `#rrggbb`.
    pub accent: Option<String>,
    /// compact | comfortable | spacious
    pub density: String,
    pub ui_font_size: u16,
    pub ui_font_family: Option<String>,
    pub terminal_font_family: Option<String>,
    pub terminal_font_size: u16,
    pub terminal_line_height: f32,
    /// block | bar | underline
    pub cursor_style: String,
    pub cursor_blink: bool,
    /// left | right
    pub sidebar_position: String,
    pub pane_gap: u16,
    pub corner_radius: u16,
    pub show_legend: bool,
    pub show_status_bar: bool,
    pub show_role_chip: bool,
    pub show_model_chip: bool,
    pub show_mode_chip: bool,
    pub show_cwd: bool,
    pub reduce_motion: bool,
    /// Extra CSS appended last, for power users.
    pub custom_css: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "nebula".into(),
            accent: None,
            density: "comfortable".into(),
            ui_font_size: 13,
            ui_font_family: None,
            terminal_font_family: None,
            terminal_font_size: 13,
            terminal_line_height: 1.15,
            cursor_style: "block".into(),
            cursor_blink: true,
            sidebar_position: "left".into(),
            pane_gap: 6,
            corner_radius: 8,
            show_legend: true,
            show_status_bar: true,
            show_role_chip: true,
            show_model_chip: true,
            show_mode_chip: true,
            show_cwd: true,
            reduce_motion: false,
            custom_css: String::new(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            claude_command: "claude".into(),
            default_shell: None,
            defaults: Defaults::default(),
            token_saver: TokenSaver::default(),
            permission_args: PermissionArgs::default(),
            allow_dangerous: false,
            restore_policy: RestorePolicy::default(),
            peer_awareness: true,
            status_hooks: true,
            conflict_warnings: true,
            system_notifications: true,
            notify: NotifyPrefs::default(),
            link_browser: None,
            app_links_use_link_browser: false,
            copy_on_select: false,
            auto_copy_responses: false,
            click_to_move_cursor: true,
            dictation_model: if cfg!(target_os = "macos") { "base".into() } else { "tiny".into() },
            dictation_language: "auto".into(),
            shift_enter_newline: true,
            editor_command: None,
            gpu_rendering: true,
            scrollback_lines: 10_000,
            scrollback_max_bytes: 4 * 1024 * 1024,
            pass_session_name: true,
            appearance: Appearance::default(),
            keybindings: BTreeMap::new(),
            confirm_on_delete: true,
            shared_skills: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TemplateSession {
    pub name: String,
    /// Relative to the base folder chosen when applying the template.
    pub rel_cwd: String,
    pub kind: SessionKind,
    pub role: Option<String>,
    pub model: Option<String>,
    pub permission_mode: Option<PermissionMode>,
    pub effort: Option<String>,
    pub initial_prompt: Option<String>,
    /// Put this session in its own git worktree.
    pub isolate: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub description: String,
    pub layout: Layout,
    pub sessions: Vec<TemplateSession>,
    pub builtin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Workspace {
    pub version: u32,
    /// Display order of groups.
    pub groups: Vec<Group>,
    /// Display order of clusters.
    pub clusters: Vec<Cluster>,
    /// Display order of sessions (within each cluster / ungrouped).
    pub sessions: Vec<SessionSpec>,
    pub ui: UiState,
    pub settings: Settings,
    pub templates: Vec<Template>,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            version: WORKSPACE_VERSION,
            groups: vec![],
            clusters: vec![],
            sessions: vec![],
            ui: UiState::default(),
            settings: Settings::default(),
            templates: vec![],
        }
    }
}

impl Workspace {
    pub fn session(&self, id: &str) -> Option<&SessionSpec> {
        self.sessions.iter().find(|s| s.id == id)
    }
    pub fn session_mut(&mut self, id: &str) -> Option<&mut SessionSpec> {
        self.sessions.iter_mut().find(|s| s.id == id)
    }
    pub fn cluster(&self, id: &str) -> Option<&Cluster> {
        self.clusters.iter().find(|c| c.id == id)
    }
    pub fn cluster_mut(&mut self, id: &str) -> Option<&mut Cluster> {
        self.clusters.iter_mut().find(|c| c.id == id)
    }

    /// Repair references after loading (deleted clusters, dangling view, dup ids).
    pub fn normalize(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.groups.retain(|g| !g.id.is_empty() && seen.insert(g.id.clone()));
        let group_ids: std::collections::HashSet<_> = self.groups.iter().map(|g| g.id.clone()).collect();
        let mut seen = std::collections::HashSet::new();
        self.clusters.retain(|c| !c.id.is_empty() && seen.insert(c.id.clone()));
        for c in &mut self.clusters {
            if c.group_id.as_ref().is_some_and(|g| !group_ids.contains(g)) {
                c.group_id = None;
            }
        }
        let cluster_ids: std::collections::HashSet<_> = self.clusters.iter().map(|c| c.id.clone()).collect();
        let mut seen = std::collections::HashSet::new();
        self.sessions.retain(|s| !s.id.is_empty() && seen.insert(s.id.clone()));
        for s in &mut self.sessions {
            if let Some(c) = &s.cluster_id {
                if !cluster_ids.contains(c) {
                    s.cluster_id = None;
                }
            }
            // A clustered session takes its group from the cluster.
            if s.cluster_id.is_some() || s.group_id.as_ref().is_some_and(|g| !group_ids.contains(g)) {
                s.group_id = None;
            }
        }
        let valid = match &self.ui.view {
            Some(ViewRef::Session { id }) => self.session(id).is_some(),
            Some(ViewRef::Cluster { id }) => self.cluster(id).is_some(),
            Some(ViewRef::Group { id }) => self.groups.iter().any(|g| &g.id == id),
            None => true,
        };
        if !valid {
            self.ui.view = None;
        }
        self.version = WORKSPACE_VERSION;
    }
}

/// Where terminal links open: a browser id from `browsers::list` ("system" for
/// the system default) and, for Chromium-family browsers, a profile folder.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LinkBrowser {
    pub browser: String,
    pub profile: Option<String>,
}

/// Which session events alert you.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct NotifyPrefs {
    /// Claude is waiting for your approval or an answer.
    pub needs_input: bool,
    /// Claude finished its turn.
    pub finished: bool,
    /// A session stopped with an error.
    pub errors: bool,
}

impl Default for NotifyPrefs {
    fn default() -> Self {
        Self { needs_input: true, finished: true, errors: true }
    }
}
