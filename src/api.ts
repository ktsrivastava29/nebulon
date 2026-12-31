// Typed bridge to the Rust core. Types mirror src-tauri/src/model.rs and core.rs.
import { invoke, Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type PermissionMode = "normal" | "auto" | "dangerous";
export type SessionKind = "claude" | "shell";
export type Layout = "columns" | "rows" | "grid";
export type Status = "stopped" | "starting" | "working" | "waiting" | "idle" | "exited" | "errored";
export type RestorePolicy = "all" | "skipDangerous" | "none";

export interface Group { id: string; name: string; collapsed: boolean; layout: Layout }

export interface Cluster {
  id: string;
  name: string;
  groupId: string | null;
  collapsed: boolean;
  layout: Layout;
  model: string | null;
  permissionMode: PermissionMode | null;
  effort: string | null;
  color: string | null;
}

export interface WorktreeInfo { repoRoot: string; branch: string; path: string }

export interface SessionSpec {
  id: string;
  name: string;
  clusterId: string | null;
  groupId: string | null;
  cwd: string;
  kind: SessionKind;
  role: string | null;
  model: string | null;
  permissionMode: PermissionMode | null;
  effort: string | null;
  claudeSessionId: string | null;
  shell: string | null;
  extraArgs: string[];
  initialPrompt: string | null;
  worktree: WorktreeInfo | null;
  createdAt: number;
  wasRunning: boolean;
}

export type ViewRef = { kind: "session"; id: string } | { kind: "cluster"; id: string } | { kind: "group"; id: string };
export interface UiState { view: ViewRef | null; sidebarWidth: number; sidebarHidden: boolean; changesOpen?: boolean; changesWidth?: number; notesOpen?: boolean; notesWidth?: number }
export interface ChangedFile { path: string; rel: string; status: string; added: number | null; removed: number | null; at: number | null; edits: number; tool: string | null }
export interface SessionChanges { cwd: string; repoRoot: string | null; files: ChangedFile[]; folder: ChangedFile[]; folderTruncated: boolean }
export interface FileDiff { kind: "diff" | "new" | "text" | "binary" | "missing" | "unchanged"; text: string; truncated: boolean }
export interface Route { model: string | null; effort: string | null }

export interface SkillInfo { name: string; description: string; path: string; extraFiles: number; shared: boolean }
export interface ClaudeConversation {
  id: string; cwd: string; title: string; firstPrompt: string; lastPrompt: string; branch: string;
  updated: number; bytes: number; cwdExists: boolean; inNebulon: boolean; active: boolean;
}
export interface NoteInfo { id: string; title: string; preview: string; updated: number; pinned: boolean }
export interface FoundSkill { name: string; description: string; path: string; rel: string; exists: boolean }
export interface SkillDoc { name: string; description: string; body: string; extraFrontmatter: string }

export interface Settings {
  claudeCommand: string;
  defaultShell: string | null;
  defaults: { model: string | null; permissionMode: PermissionMode; effort: string | null };
  tokenSaver: { enabled: boolean; roles: Record<string, Route> };
  permissionArgs: { normal: string[]; auto: string[]; dangerous: string[] };
  allowDangerous: boolean;
  restorePolicy: RestorePolicy;
  peerAwareness: boolean;
  statusHooks: boolean;
  conflictWarnings: boolean;
  systemNotifications?: boolean;
  linkBrowser?: LinkBrowser | null;
  appLinksUseLinkBrowser?: boolean;
  copyOnSelect?: boolean;
  autoCopyResponses?: boolean;
  clickToMoveCursor?: boolean;
  dictationModel?: string;
  dictationLanguage?: string;
  shiftEnterNewline?: boolean;
  editorCommand?: string | null;
  gpuRendering?: boolean;
  scrollbackLines?: number;
  notify?: { needsInput: boolean; finished: boolean; errors: boolean };
  scrollbackMaxBytes: number;
  passSessionName: boolean;
  appearance: Appearance;
  keybindings: Record<string, string>;
  confirmOnDelete: boolean;
  sharedSkills: boolean;
}

export interface Appearance {
  theme: string;
  accent: string | null;
  density: "compact" | "comfortable" | "spacious" | string;
  uiFontSize: number;
  uiFontFamily: string | null;
  terminalFontFamily: string | null;
  terminalFontSize: number;
  terminalLineHeight: number;
  cursorStyle: "block" | "bar" | "underline" | string;
  cursorBlink: boolean;
  sidebarPosition: "left" | "right" | string;
  paneGap: number;
  cornerRadius: number;
  showLegend: boolean;
  showStatusBar: boolean;
  showRoleChip: boolean;
  showModelChip: boolean;
  showModeChip: boolean;
  showCwd: boolean;
  reduceMotion: boolean;
  customCss: string;
}

export interface TemplateSession {
  name: string; relCwd: string; kind: SessionKind; role: string | null; model: string | null;
  permissionMode: PermissionMode | null; effort: string | null; initialPrompt: string | null; isolate: boolean;
}
export interface Template { id: string; name: string; description: string; layout: Layout; sessions: TemplateSession[]; builtin: boolean }

export interface Workspace {
  version: number;
  groups: Group[];
  clusters: Cluster[];
  sessions: SessionSpec[];
  ui: UiState;
  settings: Settings;
  templates: Template[];
}

export interface StatusInfo {
  status: Status; detail: string | null; exitCode: number | null; since: number; running: boolean; hookDriven: boolean;
}
export interface Resolved {
  model: string | null; modelSource: string; effort: string | null; effortSource: string; mode: PermissionMode; modeSource: string;
}
export interface PlatformInfo {
  os: string; isRoot: boolean; isAdmin: boolean; claudePath: string | null; exe: string; dataDir: string; logFile: string | null; version: string;
}
export interface Snapshot {
  workspace: Workspace;
  statuses: Record<string, StatusInfo>;
  resolved: Record<string, Resolved>;
  conflicts: Record<string, string[]>;
  platform: PlatformInfo;
  loadSource: string;
}

export interface NewSession {
  name: string; cwd: string; clusterId: string | null; groupId?: string | null; kind: SessionKind; role: string | null; model: string | null;
  permissionMode: PermissionMode | null; effort: string | null; initialPrompt: string | null; shell: string | null;
  isolate: boolean; start: boolean;
  /** Adopt an existing Claude Code conversation (started outside Nebulon). */
  resumeId?: string | null;
}

export interface DictationModel { id: string; name: string; mb: number; note: string; downloaded: boolean }
export interface ClaudeResponse { prompt: string | null; promptFull?: string | null; text: string; at: string | null }
export interface LinkBrowser { browser: string; profile: string | null }
export interface BrowserInfo { id: string; name: string; profiles: { dir: string; name: string }[] }
export interface UpdateInfo { current: string; latest: string; available: boolean; notes: string; url: string; canInstall: boolean }

export const api = {
  snapshot: () => invoke<Snapshot>("get_snapshot"),
  createCluster: (name: string) => invoke<Cluster>("create_cluster", { name }),
  updateCluster: (cluster: Cluster) => invoke<void>("update_cluster", { cluster }),
  deleteCluster: (id: string, withSessions: boolean) => invoke<void>("delete_cluster", { id, withSessions }),
  moveCluster: (id: string, before: string | null) => invoke<void>("move_cluster", { id, before }),
  createGroup: (name: string) => invoke<Group>("create_group", { name }),
  updateGroup: (group: Group) => invoke<void>("update_group", { group }),
  deleteGroup: (id: string) => invoke<void>("delete_group", { id }),
  moveGroup: (id: string, before: string | null) => invoke<void>("move_group", { id, before }),
  setClusterGroup: (clusterId: string, groupId: string | null) => invoke<void>("set_cluster_group", { clusterId, groupId }),
  setSessionGroup: (sessionId: string, groupId: string | null, before: string | null) => invoke<void>("set_session_group", { sessionId, groupId, before }),
  createSession: (input: NewSession) => invoke<SessionSpec>("create_session", { input }),
  updateSession: (spec: SessionSpec) => invoke<boolean>("update_session", { spec }),
  deleteSession: (id: string) => invoke<void>("delete_session", { id }),
  moveSession: (id: string, clusterId: string | null, before: string | null) => invoke<void>("move_session", { id, clusterId, before }),
  start: (id: string) => invoke<void>("start_session", { id }),
  stop: (id: string) => invoke<void>("stop_session", { id }),
  restart: (id: string, fresh: boolean) => invoke<void>("restart_session", { id, fresh }),
  clearHistory: (id: string) => invoke<void>("clear_history", { id }),
  attach: (id: string, onData: (bytes: Uint8Array) => void) => {
    const ch = new Channel<ArrayBuffer | number[]>();
    ch.onmessage = (m) => onData(m instanceof ArrayBuffer ? new Uint8Array(m) : Uint8Array.from(m));
    return invoke<void>("attach", { id, onData: ch });
  },
  openUrl: (url: string, app = false) => invoke<void>("open_url", { url, app }),
  listBrowsers: () => invoke<BrowserInfo[]>("list_browsers"),
  dictationModels: () => invoke<DictationModel[]>("dictation_models"),
  dictationDownload: (id: string) => invoke<void>("dictation_download", { id }),
  dictationDelete: (id: string) => invoke<void>("dictation_delete", { id }),
  dictationStart: () => invoke<void>("dictation_start"),
  dictationStop: () => invoke<string>("dictation_stop"),
  dictationCancel: () => invoke<void>("dictation_cancel"),
  existingPaths: (id: string, paths: string[]) => invoke<boolean[]>("existing_paths", { id, paths }),
  openPath: (id: string, path: string, line: number | null, col: number | null) => invoke<string>("open_path", { id, path, line, col }),
  saveText: (path: string, text: string) => invoke<void>("save_text", { path, text }),
  sessionResponses: (id: string, limit = 1) => invoke<ClaudeResponse[]>("session_responses", { id, limit }),
  sessionChanges: (id: string) => invoke<SessionChanges>("session_changes", { id }),
  fileDiff: (id: string, path: string) => invoke<FileDiff>("file_diff", { id, path }),
  openChangedFile: (id: string, path: string, reveal: boolean) => invoke<boolean>("open_changed_file", { id, path, reveal }),
  clearChanges: (id: string) => invoke<void>("clear_changes", { id }),
  onResponseCopied: (cb: (id: string, lines: number) => void) => listen<{ id: string; lines: number }>("response-copied", (e) => cb(e.payload.id, e.payload.lines)),
  onFiles: (cb: (id: string, path: string | null) => void) => listen<{ id: string; path: string | null }>("session-files", (e) => cb(e.payload.id, e.payload.path)),
  listSkills: () => invoke<SkillInfo[]>("list_skills"),
  listPersonalSkills: () => invoke<SkillInfo[]>("list_personal_skills"),
  readSkill: (name: string) => invoke<SkillDoc>("read_skill", { name }),
  saveSkill: (doc: SkillDoc, previous: string | null) => invoke<SkillInfo>("save_skill", { doc, previous }),
  deleteSkill: (name: string) => invoke<void>("delete_skill", { name }),
  importSkill: (path: string, replace: boolean) => invoke<SkillInfo>("import_skill", { path, replace }),
  scanSkillSource: (source: string) => invoke<{ skills: FoundSkill[]; temp: string | null }>("scan_skill_source", { source }),
  finishSkillImport: (temp: string) => invoke<void>("finish_skill_import", { temp }),
  claudeOutside: (since: number) => invoke<string[]>("claude_outside", { since }),
  listClaudeConversations: () => invoke<ClaudeConversation[]>("list_claude_conversations"),
  listNotes: () => invoke<NoteInfo[]>("list_notes"),
  readNote: (id: string) => invoke<string>("read_note", { id }),
  saveNote: (id: string | null, text: string) => invoke<NoteInfo>("save_note", { id, text }),
  deleteNote: (id: string) => invoke<void>("delete_note", { id }),
  pinNote: (id: string, pinned: boolean) => invoke<void>("pin_note", { id, pinned }),
  openNotesFolder: () => invoke<void>("open_notes_folder"),
  openDataFolder: () => invoke<void>("open_data_folder"),
  openSkillsFolder: () => invoke<void>("open_skills_folder"),
  write: (id: string, data: string) => invoke<void>("write_input", { id, data }),
  resize: (id: string, cols: number, rows: number) => invoke<void>("resize", { id, cols, rows }),
  forward: (a: { from: string; to: string; text: string | null; lines: number; prefix: string | null; submit: boolean }) =>
    invoke<void>("forward", a),
  sendText: (id: string, text: string, submit: boolean) => invoke<void>("send_text", { id, text, submit }),
  readScreen: (id: string, lines: number) => invoke<string>("read_screen", { id, lines }),
  setUi: (ui: UiState) => invoke<void>("set_ui", { ui }),
  updateSettings: (settings: Settings) => invoke<void>("update_settings", { settings }),
  listTemplates: () => invoke<Template[]>("list_templates"),
  applyTemplate: (id: string, base: string, clusterName: string | null) => invoke<Cluster>("apply_template", { id, base, clusterName }),
  saveTemplate: (clusterId: string, name: string) => invoke<Template>("save_template", { clusterId, name }),
  deleteTemplate: (id: string) => invoke<void>("delete_template", { id }),
  checkUpdate: () => invoke<UpdateInfo>("check_update"),
  sideQuestion: (id: string, question: string, thread: [string, string][]) => invoke<string>("side_question", { id, question, thread }),
  saveAttachment: (name: string, data: number[]) => invoke<string>("save_attachment", { name, data }),
  installUpdate: (version: string) => invoke<void>("install_update", { version }),
  updateResult: () => invoke<[string, boolean, string] | null>("update_result"),
  onStatus: (cb: (id: string, info: StatusInfo) => void) =>
    listen<{ id: string; info: StatusInfo }>("session-status", (e) => cb(e.payload.id, e.payload.info)),
  onWorkspaceChanged: (cb: () => void) => listen("workspace-changed", () => cb()),
};
