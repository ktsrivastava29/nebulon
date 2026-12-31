// Main area: a single session, or every session of a cluster side by side.
import { api, SessionSpec } from "./api";
import { changeCount, toggleChanges } from "./changes";
import { toggleNotes } from "./notes";
import { importConversations, importOutside, outsideCount } from "./adopt";
import { pendingUpdate, showPendingUpdate, checkForUpdates } from "./update";
import { store } from "./state";
import { h, contextMenu, menuFrom, toast, errMsg, shortPath } from "./ui";
import { icon } from "./icons";
import { getTerm, scheduleFit, focusTerm, insertPaths, resyncScroll } from "./terminals";
import { toggleBtw } from "./btw";
import { toggleDictation, dictationPhase } from "./dictation";
import { copyLastResponse, copyResponseDialog } from "./copyresp";
import { open as openDialog } from "@tauri-apps/plugin-dialog";

/** Make a visible pane the focused one: highlight it, sync the sidebar, focus its terminal. */
export function focusPane(id: string, opts: { flash?: boolean; terminal?: boolean } = {}) {
  store.focused = id;
  store.attention.delete(id);
  document.querySelectorAll(".pane.focused").forEach((p) => p.classList.remove("focused"));
  const pane = document.querySelector<HTMLElement>(`[data-pane="${id}"]`);
  if (pane) {
    pane.classList.add("focused");
    if (opts.flash) { pane.classList.remove("flash"); void pane.offsetWidth; pane.classList.add("flash"); }
  }
  if (opts.terminal !== false) focusTerm(id);
  queueMicrotask(() => store.emit());
}
import { sessionMenu, statusDot, inlineRename, renameSession, clusterMenu, groupMenu } from "./sidebar";
import { forwardDialog, sessionSettingsDialog, newSessionDialog, templatesDialog } from "./dialogs";
import { comboFor, pretty } from "./keys";
import { modelMenu, claudeMenu, toggleUsage, defaultModelMenu, modelLabel } from "./models";

const run = (p: Promise<unknown>) => p.catch((e) => toast(errMsg(e), "error", 7000));
const panes = new Map<string, HTMLElement>();

function chips(s: SessionSpec) {
  const a = store.ws.settings.appearance;
  const r = store.snap.resolved[s.id];
  const out: (HTMLElement | null)[] = [];
  if (s.role && a.showRoleChip) out.push(h("span", { class: "chip role" }, s.role));
  if (s.kind === "claude" && r) {
    if (a.showModelChip) out.push(h("button", { class: "chip model", type: "button", "aria-label": "Switch model", onClick: (e: MouseEvent) => menuFrom(e, modelMenu(s)) },
      `${r.model ?? "default"}${r.effort ? ` · ${r.effort}` : ""}`, icon("chevron", 10)));
    if (r.mode === "dangerous") out.push(h("span", { class: "chip mode dangerous", title: `skip-permissions (${r.modeSource})` }, icon("warn", 11), "SKIP PERMISSIONS"));
    else if (a.showModeChip) out.push(h("span", { class: `chip mode ${r.mode}`, title: `permission mode (${r.modeSource})` }, r.mode));
  }
  return out;
}

function copyButton(b: HTMLElement, id: string) {
  b.addEventListener("contextmenu", (e) => { e.preventDefault(); e.stopPropagation(); void copyResponseDialog(id); });
  return b;
}

async function attachDialog(id: string) {
  const s = store.session(id);
  const picked = await openDialog({ multiple: true, directory: false, title: "Attach files", defaultPath: s?.cwd }).catch((e) => { toast(errMsg(e), "error"); return null; });
  const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
  insertPaths(id, paths.map(String));
}

function paneHead(s: SessionSpec, inCluster: boolean) {
  const a = store.ws.settings.appearance;
  const st = store.status(s.id);
  const conflicts = store.snap.conflicts[s.id];
  const name = h("span", { class: "name", title: "Double-click to rename" }, s.name);
  name.addEventListener("dblclick", () => inlineRename(name, s.name, (v) => renameSession(s, v)));
  const btn = (ic: string, title: string, fn: (e: MouseEvent) => unknown, cls = "") =>
    h("button", { class: `icon-btn ${cls}`, title, onClick: (e: MouseEvent) => { e.stopPropagation(); fn(e); } }, icon(ic, 14));
  const head = h("div", { class: "pane-head" },
    statusDot(s.id),
    name,
    ...chips(s),
    conflicts?.length ? h("span", { class: "chip conflict", title: "Another Claude session works in an overlapping folder. Consider isolating one in a git worktree." }, icon("overlap", 11), `overlaps ${conflicts.map((c) => store.session(c)?.name).join(", ")}`) : null,
    st.detail && (st.status === "waiting" || st.status === "errored") ? h("span", { class: `detail ${st.status}` }, st.detail) : null,
    h("span", { class: "spacer" }),
    changeCount(s.id) ? h("button", { class: "chip files", title: "Files this session changed. Click to see them live.",
      onClick: (e: MouseEvent) => { e.stopPropagation(); toggleChanges(true, s.id); } }, icon("files", 11), String(changeCount(s.id))) : null,
    a.showCwd ? h("span", { class: "cwd", title: s.cwd }, s.worktree ? h("span", {}, icon("branch", 11), ` ${s.worktree.branch}`) : shortPath(s.cwd)) : null,
    h("span", { class: "tools" },
      st.running ? btn("stop", "Stop", () => run(api.stop(s.id))) : btn("play", "Start", () => run(api.start(s.id)), "go"),
      btn("restart", s.kind === "claude" ? "Restart (resumes conversation)" : "Restart", () => run(api.restart(s.id, false))),
      s.kind === "claude" ? copyButton(btn("copy", `Copy Claude's last response, with formatting (${pretty(comboFor("copyResponse"))}) · right-click for older ones`, () => copyLastResponse(s.id)), s.id) : null,
      btn("mic", `Speak instead of typing, on this computer (${pretty(comboFor("dictate"))}). Click again when you're done.`, () => toggleDictation(s.id), dictationPhase(s.id) !== "idle" ? "rec" : ""),
      s.kind === "claude" ? btn("paperclip", "Attach files (or drop them on the terminal, or paste an image)", () => attachDialog(s.id)) : null,
      s.kind === "claude" ? btn("chat", `Side question, not added to the conversation (${pretty(comboFor("sideQuestion"))})`, () => toggleBtw(true, s.id), "opt") : null,
      s.kind === "claude" ? btn("gauge", "Usage & limits: click again to close", () => toggleUsage(s), "opt") : null,
      s.kind === "claude" ? btn("layers", "Claude commands", (e) => menuFrom(e, claudeMenu(s), "right"), "opt") : null,
      btn("send", `Forward output (${pretty(comboFor("forward"))})`, () => forwardDialog(s.id), "opt"),
      btn("settings", "Session settings", () => sessionSettingsDialog(s.id), "opt"),
      inCluster ? btn("maximize", "Focus this session", () => store.setView({ kind: "session", id: s.id }))
        : s.clusterId ? btn("grid", "Back to cluster view", () => store.setView({ kind: "cluster", id: s.clusterId! }))
        : s.groupId ? btn("grid", "Back to group view", () => store.setView({ kind: "group", id: s.groupId! })) : null,
      btn("more", "More", (e) => menuFrom(e, sessionMenu(s), "right"))),
  );
  head.addEventListener("contextmenu", (e) => { e.preventDefault(); contextMenu(e.clientX, e.clientY, sessionMenu(s), head); });
  return head;
}

function stoppedBar(s: SessionSpec) {
  const st = store.status(s.id);
  if (st.running) return null;
  const msg = st.status === "errored" ? (st.detail ?? "Error") : st.status === "exited" ? "Process exited" : "Not running";
  const resumable = s.kind === "claude" && !!s.claudeSessionId;
  return h("div", { class: `stopped-bar ${st.status}` },
    icon(st.status === "errored" ? "warn" : "info", 14),
    h("span", { class: "msg" }, msg),
    h("span", { class: "spacer" }),
    resumable ? h("button", { class: "btn small", onClick: () => run(api.restart(s.id, true)) }, "Fresh conversation") : null,
    h("button", { class: "btn small primary", onClick: () => run(api.start(s.id)) }, icon("play", 12), resumable ? "Resume" : "Start"));
}

function buildPane(s: SessionSpec, inCluster: boolean): HTMLElement {
  const r = store.snap.resolved[s.id];
  const t = getTerm(s.id);
  const danger = s.kind === "claude" && r?.mode === "dangerous";
  const pane = h("section", {
    class: `pane${danger ? " danger" : ""}${store.focused === s.id ? " focused" : ""}`,
    "data-pane": s.id,
    onMousedown: () => { if (store.focused !== s.id || !pane.classList.contains("focused")) focusPane(s.id, { terminal: false }); },
  }, paneHead(s, inCluster), h("div", { class: "pane-body" }, t.el), stoppedBar(s));
  return pane;
}

function welcome() {
  const p = store.snap.platform;
  const k = (id: Parameters<typeof comboFor>[0], label: string) => h("div", { class: "kbd-row" }, h("span", {}, label), h("kbd", {}, pretty(comboFor(id))));
  return h("div", { class: "welcome" },
    h("div", { class: "orb" }),
    h("h1", {}, "Nebulon"),
    h("p", { class: "muted lead" }, "Parallel Claude Code sessions — clustered, persistent and coordinated."),
    !p.claudePath ? h("p", { class: "warn-box" }, icon("warn", 14), " Claude Code CLI not found on PATH. Install it, or set its full path in Settings.") : null,
    h("div", { class: "row center" },
      h("button", { class: "btn primary lg", onClick: () => newSessionDialog() }, icon("plus", 15), "New session"),
      h("button", { class: "btn lg", onClick: () => newSessionDialog({ kind: "shell" }) }, icon("terminal", 15), "New terminal"),
      h("button", { class: "btn lg", onClick: () => templatesDialog() }, icon("templates", 15), "Start from a template")),
    h("button", { class: "linkish", onClick: () => importConversations() }, icon("terminal", 13), " Already using Claude Code in a terminal? Import those conversations"),
    h("div", { class: "shortcuts" },
      k("palette", "Command palette"), k("newSession", "New session"), k("nextSession", "Next session"), k("settings", "Settings")),
    h("p", { class: "muted small tip" }, "Double-click any name to rename it · right-click for actions · drag sessions between clusters"));
}

export function renderMain(root: HTMLElement) {
  const v = store.ws.ui.view;
  const ids = store.visibleSessions();
  panes.clear();
  if (!v || (v.kind === "session" && !ids.length) || (v.kind === "cluster" && !store.cluster(v.id)) || (v.kind === "group" && !store.group(v.id))) {
    root.replaceChildren(welcome());
    return;
  }
  if (v.kind === "cluster" || v.kind === "group") {
    const isGroup = v.kind === "group";
    const c = isGroup ? null : store.cluster(v.id)!;
    const g = isGroup ? store.group(v.id)! : null;
    const layout = (c ?? g)!.layout;
    const setLayout = (l: typeof layout) => run((c ? api.updateCluster({ ...c, layout: l }) : api.updateGroup({ ...g!, layout: l })).then(() => store.refresh()));
    const preset = c ? { clusterId: c.id } : { groupId: g!.id };
    const bar = h("div", { class: "cluster-bar" },
      icon(isGroup ? "folder" : "cluster", 15),
      h("b", {}, (c ?? g)!.name),
      h("span", { class: "muted small" }, `${isGroup ? "group · " : ""}${ids.length} session${ids.length === 1 ? "" : "s"}`),
      h("span", { class: "spacer" }),
      h("div", { class: "seg" }, ...(["columns", "rows", "grid"] as const).map((l) =>
        h("button", { class: layout === l ? "sel" : "", title: `Layout: ${l}`, onClick: () => setLayout(l) }, l[0].toUpperCase() + l.slice(1)))),
      h("button", { class: "btn small", onClick: () => newSessionDialog(preset) }, icon("plus", 13), "Session"),
      h("button", { class: "icon-btn", title: isGroup ? "Group actions" : "Cluster actions", onClick: (e: MouseEvent) => menuFrom(e, c ? clusterMenu(c) : groupMenu(g!), "right") }, icon("more", 15)));
    if (!ids.length) {
      root.replaceChildren(bar, h("div", { class: "welcome" }, h("h2", {}, `This ${isGroup ? "group" : "cluster"} is empty`),
        h("button", { class: "btn primary", onClick: () => newSessionDialog(preset) }, icon("plus", 14), "Add a session")));
      return;
    }
    const n = ids.length;
    const cols = layout === "columns" ? n : layout === "rows" ? 1 : Math.ceil(Math.sqrt(n));
    const rows = Math.ceil(n / cols);
    const grid = h("div", { class: "grid", style: `grid-template-columns: repeat(${cols}, minmax(0, 1fr)); grid-template-rows: repeat(${rows}, minmax(0, 1fr));` });
    for (const id of ids) {
      const pane = buildPane(store.session(id)!, true);
      panes.set(id, pane);
      grid.append(pane);
    }
    root.replaceChildren(bar, grid);
  } else {
    const s = store.session(ids[0])!;
    const pane = buildPane(s, false);
    panes.set(s.id, pane);
    root.replaceChildren(h("div", { class: "single" }, pane));
  }
  requestAnimationFrame(() => ids.forEach((id) => { scheduleFit(id); resyncScroll(id); }));
}

/** Update headers/status bars in place without touching terminals. */
export function refreshPaneChrome() {
  const inCluster = store.ws.ui.view?.kind === "cluster" || store.ws.ui.view?.kind === "group";
  for (const [id, pane] of panes) {
    const s = store.session(id);
    if (!s) continue;
    // Replace chrome only when it actually changed, so hover/open states,
    // open menus and in-flight clicks survive frequent status updates.
    const head = pane.querySelector(".pane-head");
    if (head && !head.querySelector("input") && !head.querySelector(".open") && !head.classList.contains("open")) {
      const fresh = paneHead(s, inCluster);
      if (fresh.outerHTML !== head.outerHTML) head.replaceWith(fresh);
    }
    const old = pane.querySelector(".stopped-bar");
    const bar = stoppedBar(s);
    if (!bar) old?.remove();
    else if (!old) pane.append(bar);
    else if (old.outerHTML !== bar.outerHTML) old.replaceWith(bar);
    pane.classList.toggle("focused", store.focused === id);
    const r = store.snap.resolved[id];
    pane.classList.toggle("danger", s.kind === "claude" && r?.mode === "dangerous");
  }
}

export function renderStatusBar(root: HTMLElement) {
  const ss = store.ws.sessions;
  let running = 0, working = 0, waiting = 0, errored = 0;
  for (const s of ss) {
    const st = store.status(s.id);
    if (st.running) running++;
    if (st.status === "working" || st.status === "starting") working++;
    if (st.status === "waiting") waiting++;
    if (st.status === "errored") errored++;
  }
  const item = (cls: string, text: string, show = true) => (show ? h("span", { class: `sb-item ${cls}` }, h("span", { class: `dot ${cls}` }), text) : "");
  const ts = store.ws.settings.tokenSaver.enabled;
  root.replaceChildren(
    h("span", { class: "sb-item" }, `${running}/${ss.length} running`),
    item("working", `${working} working`, working > 0),
    item("waiting", `${waiting} need${waiting === 1 ? "s" : ""} you`, waiting > 0),
    item("errored", `${errored} error${errored === 1 ? "" : "s"}`, errored > 0),
    h("span", { class: "spacer" }),
    outsideCount() ? h("button", { class: "sb-item sb-btn sb-outside", title: "Claude Code is being used outside Nebulon (in a terminal or editor). Click to bring those conversations in.", onClick: () => importOutside() },
      icon("terminal", 12), `${outsideCount()} Claude outside · Import`) : "",
    h("button", { class: "sb-item sb-btn", title: "Default model for new and restarted sessions. Click to change.", onClick: (e: MouseEvent) => menuFrom(e, defaultModelMenu(), "left", true) },
      icon("bolt", 12), `Default: ${modelLabel(store.ws.settings.defaults.model)}`),
    h("button", { class: `sb-item sb-btn${store.ws.ui.changesOpen ? " on" : ""}`, title: `Show which files sessions are changing (${pretty(comboFor("toggleChanges"))})`, onClick: () => toggleChanges() },
      icon("files", 12), "Changes"),
    h("button", { class: `sb-item sb-btn${store.ws.ui.notesOpen ? " on" : ""}`, title: `Notes: jot things down while you work (${pretty(comboFor("toggleNotes"))})`, onClick: () => toggleNotes() },
      icon("note", 12), "Notes"),
    h("span", { class: "sb-item sb-ts", title: "Token saver: role-based model routing" }, ts ? "Token saver on" : "Token saver off"),
    h("span", { class: "sb-item sb-hint" }, h("kbd", {}, pretty(comboFor("palette"))), "Commands"),
    pendingUpdate()
      ? h("button", { class: "sb-item sb-btn sb-update", title: "A new version of Nebulon is out. Click to see what's new and update.", onClick: () => showPendingUpdate() },
        icon("update", 12), `Update to ${pendingUpdate()!.latest}`)
      : h("button", { class: "sb-item sb-btn sb-version", title: "Check for updates", onClick: () => checkForUpdates() }, `v${store.snap.platform.version}`));
}

export function viewKey(): string {
  const v = store.ws.ui.view;
  const ids = store.visibleSessions();
  const layout = v?.kind === "cluster" ? store.cluster(v.id)?.layout : v?.kind === "group" ? store.group(v.id)?.layout : null;
  return JSON.stringify([v, ids, layout]);
}

export { focusTerm };
