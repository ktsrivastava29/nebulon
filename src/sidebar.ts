// Sidebar: collapsible clusters + ungrouped sessions, filter, inline rename,
// drag & drop reordering, context menus, live status dots.
import { api, Cluster, Group, SessionSpec, Layout } from "./api";
import { store } from "./state";
import { h, contextMenu, MenuItem, toast, errMsg, confirmDialog, promptDialog, modal } from "./ui";
import { icon } from "./icons";
import { newSessionDialog, sessionSettingsDialog, clusterSettingsDialog, forwardDialog, broadcastDialog, templatesDialog } from "./dialogs";
import { importConversations } from "./adopt";
import { settingsDialog } from "./settings";
import { openPalette, runAction } from "./palette";
import { clearTerm, disposeTerm } from "./terminals";
import { comboFor, pretty } from "./keys";
import { modelMenu, claudeMenu } from "./models";
import { copyLastResponse, copyResponseDialog } from "./copyresp";
import { saveOutput, exportConversation } from "./saving";
import { focusPane } from "./views";

const run = (p: Promise<unknown>) => p.catch((e) => toast(errMsg(e), "error", 7000));
let filter = "";
let lastSidebar = "";

// ---- Multi-select: Ctrl/Cmd+click toggles a session, Shift+click selects a range.
const selected = new Set<string>();
let anchor: string | null = null;
const clearSelection = () => { if (selected.size) { selected.clear(); store.emit(); } };
document.addEventListener("keydown", (e) => {
  const t = e.target as HTMLElement | null;
  if (e.key === "Escape" && selected.size && !document.querySelector(".backdrop") && !t?.closest("input,textarea,.xterm")) clearSelection();
});

/** Sessions in the order the sidebar shows them. */
const shownOrder = () => [...document.querySelectorAll<HTMLElement>(".tree [data-sid]")].map((el) => el.dataset.sid!);

function pick(s: SessionSpec, e: MouseEvent): boolean {
  if (e.shiftKey && anchor) {
    const order = shownOrder();
    const a = order.indexOf(anchor), b = order.indexOf(s.id);
    if (a < 0 || b < 0) return false;
    if (!(e.ctrlKey || e.metaKey)) selected.clear();
    order.slice(Math.min(a, b), Math.max(a, b) + 1).forEach((id) => selected.add(id));
  } else if (e.ctrlKey || e.metaKey) {
    if (!selected.size && anchor && anchor !== s.id && store.session(anchor)) selected.add(anchor);
    if (selected.has(s.id)) selected.delete(s.id); else selected.add(s.id);
    anchor = s.id;
  } else return false;
  store.emit();
  return true;
}

async function deleteSessions(ids: string[]) {
  const list = ids.map((id) => store.session(id)).filter(Boolean) as SessionSpec[];
  if (!list.length) return;
  const names = list.slice(0, 6).map((s) => `“${s.name}”`).join(", ") + (list.length > 6 ? ` and ${list.length - 6} more` : "");
  const one = list.length === 1;
  if (!(await confirmDialog(one ? "Delete session?" : `Delete ${list.length} sessions?`, `${names} will be stopped and ${one ? "its" : "their"} saved history removed. The Claude ${one ? "conversation itself is" : "conversations themselves are"} kept by Claude Code.`, one ? "Delete" : `Delete ${list.length}`, "danger"))) return;
  for (const s of list) {
    await run(api.deleteSession(s.id));
    disposeTerm(s.id);
  }
  selected.clear();
  await store.refresh();
  toast(one ? `Deleted “${list[0].name}”` : `Deleted ${list.length} sessions`, "ok");
}

function multiMenu(ids: string[]): MenuItem[] {
  const list = ids.map((id) => store.session(id)).filter(Boolean) as SessionSpec[];
  const moveAll = (f: (s: SessionSpec) => Promise<unknown>) => async () => { for (const s of list) await run(f(s)); clearSelection(); };
  return [
    { label: `Start ${list.length}`, icon: "play", onClick: () => list.forEach((s) => run(api.start(s.id))) },
    { label: `Stop ${list.length}`, icon: "stop", onClick: () => list.forEach((s) => run(api.stop(s.id))) },
    { label: `Move ${list.length} to`, icon: "folder", submenu: [
      { label: "Top level (no group or cluster)", icon: "x", onClick: moveAll((s) => api.setSessionGroup(s.id, null, null)) },
      ...((store.ws.groups ?? []).length ? [{ sep: true }] : []),
      ...(store.ws.groups ?? []).map((g) => ({ label: g.name, icon: "folder", onClick: moveAll((s) => api.setSessionGroup(s.id, g.id, null)) })),
      ...(store.ws.clusters.length ? [{ sep: true }] : []),
      ...store.ws.clusters.map((c) => ({ label: c.name, icon: "cluster", onClick: moveAll((s) => api.moveSession(s.id, c.id, null)) })),
    ] },
    { sep: true },
    { label: "Clear selection", icon: "x", hint: "Esc", onClick: clearSelection },
    { label: `Delete ${list.length} sessions…`, icon: "trash", danger: true, onClick: () => deleteSessions(list.map((s) => s.id)) },
  ];
}

const STATUS_LABEL: Record<string, string> = {
  stopped: "Stopped", starting: "Starting", working: "Working", waiting: "Needs input", idle: "Ready", exited: "Exited", errored: "Error",
};

export function statusDot(id: string) {
  const st = store.status(id);
  return h("span", { class: `dot ${st.status}`, title: `${STATUS_LABEL[st.status] ?? st.status}${st.detail ? " — " + st.detail : ""}` });
}

async function confirmIfEnabled(title: string, msg: string, ok: string) {
  return !store.ws.settings.confirmOnDelete || confirmDialog(title, msg, ok, "danger");
}

/** Turn a label into an input in place; commits on Enter/blur, Esc cancels. Preserves text exactly. */
export function inlineRename(label: HTMLElement, current: string, commit: (v: string) => Promise<unknown>) {
  const input = h("input", { class: "inline-rename", value: current, spellcheck: false });
  label.replaceWith(input);
  input.focus();
  input.select();
  let done = false;
  const finish = async (save: boolean) => {
    if (done) return;
    done = true;
    const value = input.value;
    if (input.isConnected) input.replaceWith(label);
    if (save && value !== current && value.trim() !== "") await run(commit(value));
    store.emit();
  };
  input.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Enter") finish(true);
    if (e.key === "Escape") finish(false);
  });
  input.addEventListener("blur", () => finish(true));
  input.addEventListener("mousedown", (e) => e.stopPropagation());
  input.addEventListener("click", (e) => e.stopPropagation());
}

export const renameSession = (s: SessionSpec, v: string) => api.updateSession({ ...s, name: v }).then(() => store.refresh());
export const renameCluster = (c: Cluster, v: string) => api.updateCluster({ ...c, name: v }).then(() => store.refresh());
export const renameGroup = (g: Group, v: string) => api.updateGroup({ ...g, name: v }).then(() => store.refresh());

/** "Move to" choices for a session: top level, any group, any cluster. */
function moveTargets(s: SessionSpec): MenuItem[] {
  const groups = store.ws.groups ?? [];
  const here = (g: string | null) => !s.clusterId && (s.groupId ?? null) === g;
  return [
    { label: "Top level (no group or cluster)", icon: "x", disabled: here(null), onClick: () => run(api.setSessionGroup(s.id, null, null)) },
    ...(groups.length ? [{ sep: true }] : []),
    ...groups.map((g) => ({ label: g.name, icon: "folder", disabled: here(g.id), onClick: () => run(api.setSessionGroup(s.id, g.id, null)) })),
    ...(store.ws.clusters.length ? [{ sep: true }] : []),
    ...store.ws.clusters.map((c) => ({ label: c.name, icon: "cluster", hint: c.groupId ? store.group(c.groupId)?.name ?? "" : "", disabled: c.id === s.clusterId, onClick: () => run(api.moveSession(s.id, c.id, null)) })),
  ];
}

export function sessionMenu(s: SessionSpec): MenuItem[] {
  const st = store.status(s.id);
  return [
    { label: "Rename", icon: "sliders", onClick: () => {
      const el = document.querySelector(`[data-sid="${s.id}"] .name`) as HTMLElement | null;
      if (el) inlineRename(el, s.name, (v) => renameSession(s, v));
      else promptDialog("Rename session", "Name", s.name).then((v) => v && run(renameSession(s, v)));
    } },
    { label: "Session settings…", icon: "settings", onClick: () => sessionSettingsDialog(s.id) },
    ...(s.kind === "claude" ? [
      { label: "Model", icon: "bolt", submenu: modelMenu(s) },
      { label: "Claude", icon: "layers", submenu: claudeMenu(s) },
      { label: "Copy last response", icon: "copy", hint: pretty(comboFor("copyResponse")), onClick: () => copyLastResponse(s.id) },
      { label: "Copy a response…", icon: "copy", onClick: () => copyResponseDialog(s.id) },
      { label: "Export conversation…", icon: "note", onClick: () => exportConversation(s.id) },
    ] : []),
    { label: "Save output to a file…", icon: "import", onClick: () => saveOutput(s.id) },
    { sep: true },
    st.running ? { label: "Stop", icon: "stop", onClick: () => run(api.stop(s.id)) } : { label: "Start", icon: "play", onClick: () => run(api.start(s.id)) },
    { label: s.kind === "claude" ? "Restart (resume conversation)" : "Restart", icon: "restart", onClick: () => run(api.restart(s.id, false)) },
    ...(s.kind === "claude" ? [{ label: "Restart with a fresh conversation", icon: "bolt", onClick: () => run(api.restart(s.id, true)) }] : []),
    { sep: true },
    { label: "Forward output to…", icon: "send", hint: pretty(comboFor("forward")), onClick: () => forwardDialog(s.id) },
    { label: "Open terminal here", icon: "terminal", onClick: () => newSessionDialog({ clusterId: s.clusterId, cwd: s.cwd, kind: "shell" }) },
    { label: "Copy folder path", icon: "copy", onClick: () => navigator.clipboard.writeText(s.cwd) },
    { label: "Move to", icon: "folder", submenu: moveTargets(s) },
    { label: "Clear history", icon: "x", onClick: async () => { await api.clearHistory(s.id); clearTerm(s.id); } },
    { sep: true },
    { label: "Delete session…", icon: "trash", danger: true, onClick: async () => {
      const ok = await confirmIfEnabled("Delete session?", `“${s.name}” will be stopped and its saved history removed.${s.worktree ? " Its git worktree stays on disk." : ""} The Claude conversation itself is kept by Claude Code.`, "Delete");
      if (!ok) return;
      await run(api.deleteSession(s.id));
      disposeTerm(s.id);
      await store.refresh();
    } },
  ];
}

export function clusterMenu(c: Cluster): MenuItem[] {
  const sessions = store.sessionsIn(c.id);
  const setLayout = (layout: Layout) => run(api.updateCluster({ ...c, layout }).then(() => store.refresh()));
  return [
    { label: "View side by side", icon: "grid", onClick: () => store.setView({ kind: "cluster", id: c.id }) },
    { label: "New session here…", icon: "plus", onClick: () => newSessionDialog({ clusterId: c.id }) },
    { label: "Rename", icon: "sliders", onClick: () => {
      const el = document.querySelector(`[data-cid="${c.id}"] .name`) as HTMLElement | null;
      if (el) inlineRename(el, c.name, (v) => renameCluster(c, v));
    } },
    { label: "Layout", icon: "templates", submenu: (["columns", "rows", "grid"] as Layout[]).map((l) => ({ label: l[0].toUpperCase() + l.slice(1), hint: c.layout === l ? "✓" : "", onClick: () => setLayout(l) })) },
    { label: "Move to group", icon: "folder", submenu: [
      { label: "No group", disabled: !c.groupId, onClick: () => run(api.setClusterGroup(c.id, null)) },
      ...(store.ws.groups ?? []).map((g) => ({ label: g.name, icon: "folder", disabled: c.groupId === g.id, onClick: () => run(api.setClusterGroup(c.id, g.id)) })),
      { sep: true },
      { label: "New group…", icon: "plus", onClick: async () => {
        const name = await promptDialog("New group", "Group name", "");
        if (name !== null) run(api.createGroup(name).then((g) => api.setClusterGroup(c.id, g.id)).then(() => store.refresh()));
      } },
    ] },
    { label: "Cluster settings…", icon: "settings", onClick: () => clusterSettingsDialog(c.id) },
    { sep: true },
    { label: "Start all", icon: "play", disabled: !sessions.length, onClick: () => sessions.forEach((s) => run(api.start(s.id))) },
    { label: "Stop all", icon: "stop", disabled: !sessions.length, onClick: () => sessions.forEach((s) => run(api.stop(s.id))) },
    { label: "Broadcast message…", icon: "broadcast", disabled: !sessions.length, onClick: () => broadcastDialog(c.id) },
    { label: "Save as template…", icon: "templates", disabled: !sessions.length, onClick: async () => {
      const name = await promptDialog("Save as template", "Template name", c.name);
      if (name !== null) run(api.saveTemplate(c.id, name).then(() => toast("Template saved", "ok")));
    } },
    { sep: true },
    { label: "Delete cluster (keep sessions)", icon: "x", onClick: () => run(api.deleteCluster(c.id, false).then(() => store.refresh())) },
    { label: "Delete cluster and its sessions…", icon: "trash", danger: true, disabled: !sessions.length, onClick: async () => {
      if (!(await confirmIfEnabled("Delete cluster and sessions?", `${sessions.length} session(s) will be stopped and their history removed.`, "Delete all"))) return;
      await deleteClusterWithSessions(c);
    } },
  ];
}

export function groupMenu(g: Group): MenuItem[] {
  const all = store.sessionsInGroup(g.id);
  const setLayout = (layout: Layout) => run(api.updateGroup({ ...g, layout }).then(() => store.refresh()));
  return [
    { label: "View all side by side", icon: "grid", disabled: !all.length, onClick: () => store.setView({ kind: "group", id: g.id }) },
    { label: "New session here…", icon: "plus", onClick: () => newSessionDialog({ groupId: g.id }) },
    { label: "New cluster here…", icon: "cluster", onClick: () => newClusterPrompt(g.id) },
    { label: "Rename", icon: "sliders", onClick: () => {
      const el = document.querySelector(`[data-gid="${g.id}"] .name`) as HTMLElement | null;
      if (el) inlineRename(el, g.name, (v) => renameGroup(g, v));
    } },
    { label: "Layout", icon: "templates", submenu: (["columns", "rows", "grid"] as Layout[]).map((l) => ({ label: l[0].toUpperCase() + l.slice(1), hint: g.layout === l ? "✓" : "", onClick: () => setLayout(l) })) },
    { sep: true },
    { label: "Start all", icon: "play", disabled: !all.length, onClick: () => all.forEach((s) => run(api.start(s.id))) },
    { label: "Stop all", icon: "stop", disabled: !all.length, onClick: () => all.forEach((s) => run(api.stop(s.id))) },
    { sep: true },
    { label: "Delete group (keep what's inside)", icon: "x", onClick: () => run(api.deleteGroup(g.id).then(() => store.refresh())) },
    { label: "Delete group and everything in it…", icon: "trash", danger: true, disabled: !all.length && !store.clustersIn(g.id).length, onClick: async () => {
      const n = all.length, k = store.clustersIn(g.id).length;
      if (!(await confirmDialog(`Delete “${g.name}” and everything in it?`, `${k ? `${k} cluster${k === 1 ? "" : "s"} and ` : ""}${n} session${n === 1 ? "" : "s"} will be stopped and their saved history removed. The Claude conversations themselves are kept by Claude Code.`, "Delete everything", "danger"))) return;
      await deleteGroupWithContents(g);
    } },
  ];
}

async function deleteClusterWithSessions(c: Cluster) {
  const sessions = store.sessionsIn(c.id);
  await run(api.deleteCluster(c.id, true));
  sessions.forEach((s) => disposeTerm(s.id));
  await store.refresh();
}

async function deleteGroupWithContents(g: Group) {
  const sessions = store.sessionsInGroup(g.id);
  for (const c of store.clustersIn(g.id)) await run(api.deleteCluster(c.id, true));
  for (const s of store.looseIn(g.id)) await run(api.deleteSession(s.id));
  await run(api.deleteGroup(g.id));
  sessions.forEach((s) => disposeTerm(s.id));
  await store.refresh();
  toast(`Deleted “${g.name}”`, "ok");
}

/** Three-way question for dropping a cluster or group on the trash. */
function askDelete(title: string, msg: string, keepLabel: string, allLabel: string, keep: () => Promise<unknown>, everything: () => Promise<unknown>, hasContent: boolean) {
  modal(title, h("p", {}, msg), [
    { label: "Cancel", onClick: (c) => c() },
    { label: keepLabel, onClick: async (c) => { c(); await run(keep().then(() => store.refresh())); } },
    ...(hasContent ? [{ label: allLabel, kind: "danger", onClick: async (c: () => void) => { c(); await everything(); } }] : []),
  ]);
}

/** Something was dropped on the trash. */
function trashDrop(d: Drag) {
  if (d.kind === "session") return void deleteSessions(dragIds(d));
  if (d.kind === "cluster") {
    const c = store.cluster(d.id);
    if (!c) return;
    const n = store.sessionsIn(c.id).length;
    return askDelete(`Delete cluster “${c.name}”?`, n ? `It has ${n} session${n === 1 ? "" : "s"}. Keep them (they move out of the cluster), or delete them too?` : "The cluster is empty.",
      n ? "Delete cluster, keep sessions" : "Delete cluster", "Delete cluster and sessions", () => api.deleteCluster(c.id, false), () => deleteClusterWithSessions(c), n > 0);
  }
  const g = store.group(d.id);
  if (!g) return;
  const n = store.sessionsInGroup(g.id).length, k = store.clustersIn(g.id).length;
  askDelete(`Delete group “${g.name}”?`, n || k ? `It holds ${k ? `${k} cluster${k === 1 ? "" : "s"} and ` : ""}${n} session${n === 1 ? "" : "s"}. Keep them (they move out of the group), or delete everything?` : "The group is empty.",
    n || k ? "Delete group, keep contents" : "Delete group", "Delete everything", () => api.deleteGroup(g.id), () => deleteGroupWithContents(g), n + k > 0);
}

type Drag = { kind: "session" | "cluster" | "group"; id: string };
let dragging: Drag | null = null;

/** Dragging one of several selected sessions carries all of them. */
const dragIds = (d: Drag) => (d.kind === "session" && selected.size > 1 && selected.has(d.id) ? [...selected] : [d.id]);
async function moveEach(d: Drag, f: (id: string) => Promise<unknown>) {
  const ids = dragIds(d);
  for (const id of ids) await run(f(id));
  if (ids.length > 1) clearSelection();
}
// While dragging, show the trash area and don't rebuild the sidebar (that would cancel the drag).
document.addEventListener("dragstart", () => { if (dragging) document.body.classList.add("sb-dragging"); });
const dragOver = () => { document.body.classList.remove("sb-dragging"); setTimeout(() => store.emit(), 0); };
document.addEventListener("dragend", dragOver);
document.addEventListener("drop", dragOver);

function dropTarget(el: HTMLElement, onDrop: (d: Drag) => void, accept: Drag["kind"][] = ["session"]) {
  el.addEventListener("dragover", (e) => { if (dragging && accept.includes(dragging.kind)) { e.preventDefault(); el.classList.add("drop"); } });
  el.addEventListener("dragleave", () => el.classList.remove("drop"));
  el.addEventListener("drop", (e) => { e.preventDefault(); el.classList.remove("drop"); if (dragging) onDrop(dragging); dragging = null; });
}

const matches = (s: SessionSpec) => !filter || `${s.name} ${s.role ?? ""} ${s.cwd}`.toLowerCase().includes(filter);

function sessionRow(s: SessionSpec): HTMLElement {
  const a = store.ws.settings.appearance;
  const r = store.snap.resolved[s.id];
  const v = store.ws.ui.view;
  const inView = v && v.kind !== "session" && store.visibleSessions().includes(s.id);
  const active = (v?.kind === "session" && v.id === s.id) || (store.focused === s.id && !!inView);
  const conflicts = store.snap.conflicts[s.id];
  const name = h("span", { class: "name" }, s.name);
  // In a side-by-side view that already shows this session, just focus its pane.
  const openRow = () => (v && v.kind !== "session" && store.visibleSessions().includes(s.id) ? focusPane(s.id, { flash: true }) : store.setView({ kind: "session", id: s.id }));
  const row = h("div", {
    class: `srow${selected.has(s.id) ? " selected" : ""}${active ? " active" : ""}${inView && !active ? " in-view" : ""}${store.attention.has(s.id) ? " attention" : ""}`,
    "data-sid": s.id,
    draggable: true,
    title: `${s.cwd}${r?.model ? `\nmodel: ${r.model} (${r.modelSource})` : ""}\nCtrl+click or Shift+click to select several`,
    onClick: (e: MouseEvent) => {
      if (pick(s, e)) return;
      anchor = s.id;
      if (selected.size) { selected.clear(); store.emit(); }
      openRow();
    },
    onDblclick: () => store.setView({ kind: "session", id: s.id }),
    onContextmenu: (e: MouseEvent) => {
      e.preventDefault();
      if (selected.size > 1 && selected.has(s.id)) { contextMenu(e.clientX, e.clientY, multiMenu([...selected]), e.currentTarget as HTMLElement); return; }
      if (selected.size) { selected.clear(); store.emit(); }
      contextMenu(e.clientX, e.clientY, sessionMenu(s), e.currentTarget as HTMLElement);
    },
    onDragstart: (e: DragEvent) => { dragging = { kind: "session", id: s.id }; e.dataTransfer!.effectAllowed = "move"; e.dataTransfer!.setData("text/plain", s.id); },
    onDragend: () => { dragging = null; },
  },
    statusDot(s.id),
    h("span", { class: "kind", title: s.kind === "shell" ? "Shell" : "Claude Code" }, icon(s.kind === "shell" ? "terminal" : "bolt", 13)),
    name,
    s.role && a.showRoleChip ? h("span", { class: "chip role" }, s.role) : null,
    r?.mode === "dangerous" && s.kind === "claude" ? h("span", { class: "flag danger", title: "Skip-permissions mode" }, icon("warn", 13)) : null,
    conflicts?.length ? h("span", { class: "flag warn", title: `Can edit the same files as: ${conflicts.map((c) => store.session(c)?.name).join(", ")}` }, icon("overlap", 13)) : null,
    s.worktree ? h("span", { class: "flag wt", title: `Isolated worktree · ${s.worktree.branch}` }, icon("branch", 13)) : null,
  );
  name.addEventListener("dblclick", (e) => { e.stopPropagation(); inlineRename(name, s.name, (val) => renameSession(s, val)); });
  dropTarget(row, (d) => {
    if (d.kind !== "session" || d.id === s.id) return;
    void moveEach(d, (id) => (id === s.id ? Promise.resolve() : s.clusterId ? api.moveSession(id, s.clusterId, s.id) : api.setSessionGroup(id, s.groupId ?? null, s.id)));
  });
  return row;
}

function clusterBlock(c: Cluster): HTMLElement | null {
  const all = store.sessionsIn(c.id);
  const sessions = all.filter(matches);
  if (filter && !sessions.length && !c.name.toLowerCase().includes(filter)) return null;
  let working = 0, waiting = 0, attention = 0;
  for (const s of all) {
    const st = store.status(s.id).status;
    if (st === "working" || st === "starting") working++;
    if (st === "waiting") waiting++;
    if (store.attention.has(s.id)) attention++;
  }
  const v = store.ws.ui.view;
  const active = v?.kind === "cluster" && v.id === c.id;
  const name = h("span", { class: "name" }, c.name);
  const collapsed = c.collapsed && !filter;
  const toggle = () => run(api.updateCluster({ ...c, collapsed: !c.collapsed }).then(() => store.refresh()));
  const head = h("div", {
    class: `crow${active ? " active" : ""}`,
    "data-cid": c.id,
    draggable: true,
    onClick: () => store.setView({ kind: "cluster", id: c.id }),
    onContextmenu: (e: MouseEvent) => { e.preventDefault(); contextMenu(e.clientX, e.clientY, clusterMenu(c), e.currentTarget as HTMLElement); },
    onDragstart: (e: DragEvent) => { dragging = { kind: "cluster", id: c.id }; e.dataTransfer!.setData("text/plain", c.id); },
    onDragend: () => { dragging = null; },
  },
    h("button", { class: `caret${collapsed ? " collapsed" : ""}`, title: collapsed ? "Expand" : "Collapse", onClick: (e: Event) => { e.stopPropagation(); toggle(); } }, icon("chevron", 13)),
    name,
    h("span", { class: "counts" },
      waiting ? h("span", { class: "badge waiting", title: "needs input" }, String(waiting)) : null,
      working ? h("span", { class: "badge working", title: "working" }, String(working)) : null,
      attention && collapsed ? h("span", { class: "badge attention", title: "updates" }, "•") : null,
      h("span", { class: "count" }, String(all.length))),
    h("button", { class: "icon-btn add", title: "New session in cluster", onClick: (e: Event) => { e.stopPropagation(); newSessionDialog({ clusterId: c.id }); } }, icon("plus", 14)),
  );
  name.addEventListener("dblclick", (e) => { e.stopPropagation(); inlineRename(name, c.name, (val) => renameCluster(c, val)); });
  dropTarget(head, (d) => {
    if (d.kind === "session") void moveEach(d, (id) => api.moveSession(id, c.id, null));
    else if (d.kind === "cluster" && d.id !== c.id) run(api.moveCluster(d.id, c.id).then(() => api.setClusterGroup(d.id, c.groupId ?? null)));
  }, ["session", "cluster"]);
  return h("div", { class: "cluster" }, head, collapsed ? null : h("div", { class: "children" }, ...sessions.map(sessionRow)));
}

function groupBlock(g: Group): HTMLElement | null {
  const clusters = store.clustersIn(g.id).map(clusterBlock).filter(Boolean) as HTMLElement[];
  const loose = store.looseIn(g.id).filter(matches);
  const all = store.sessionsInGroup(g.id);
  if (filter && !clusters.length && !loose.length && !g.name.toLowerCase().includes(filter)) return null;
  let working = 0, waiting = 0, attention = 0;
  for (const s of all) {
    const st = store.status(s.id).status;
    if (st === "working" || st === "starting") working++;
    if (st === "waiting") waiting++;
    if (store.attention.has(s.id)) attention++;
  }
  const v = store.ws.ui.view;
  const active = v?.kind === "group" && v.id === g.id;
  const collapsed = g.collapsed && !filter;
  const name = h("span", { class: "name" }, g.name);
  const toggle = () => run(api.updateGroup({ ...g, collapsed: !g.collapsed }).then(() => store.refresh()));
  const head = h("div", {
    class: `grow${active ? " active" : ""}`,
    "data-gid": g.id,
    draggable: true,
    title: all.length ? "Click to see every session in this group side by side" : "Drag sessions or clusters here",
    onClick: () => (all.length ? store.setView({ kind: "group", id: g.id }) : toggle()),
    onContextmenu: (e: MouseEvent) => { e.preventDefault(); contextMenu(e.clientX, e.clientY, groupMenu(g), e.currentTarget as HTMLElement); },
    onDragstart: (e: DragEvent) => { dragging = { kind: "group", id: g.id }; e.dataTransfer!.setData("text/plain", g.id); },
    onDragend: () => { dragging = null; },
  },
    h("button", { class: `caret${collapsed ? " collapsed" : ""}`, title: collapsed ? "Expand" : "Collapse", onClick: (e: Event) => { e.stopPropagation(); toggle(); } }, icon("chevron", 13)),
    h("span", { class: "gicon" }, icon("folder", 14)),
    name,
    h("span", { class: "counts" },
      waiting ? h("span", { class: "badge waiting", title: "needs input" }, String(waiting)) : null,
      working ? h("span", { class: "badge working", title: "working" }, String(working)) : null,
      attention && collapsed ? h("span", { class: "badge attention", title: "updates" }, "•") : null,
      h("span", { class: "count" }, String(all.length))),
    h("button", { class: "icon-btn add", title: "New session in this group", onClick: (e: Event) => { e.stopPropagation(); newSessionDialog({ groupId: g.id }); } }, icon("plus", 14)),
  );
  name.addEventListener("dblclick", (e) => { e.stopPropagation(); inlineRename(name, g.name, (val) => renameGroup(g, val)); });
  dropTarget(head, (d) => {
    if (d.kind === "session") void moveEach(d, (id) => api.setSessionGroup(id, g.id, null));
    else if (d.kind === "cluster") run(api.setClusterGroup(d.id, g.id));
    else if (d.id !== g.id) run(api.moveGroup(d.id, g.id));
  }, ["session", "cluster", "group"]);
  const empty = !clusters.length && !loose.length;
  return h("div", { class: "group" }, head, collapsed ? null : h("div", { class: "gchildren" },
    ...clusters, ...loose.map(sessionRow),
    empty ? h("p", { class: "hint" }, "Empty. Drag sessions or clusters here, or press +.") : null));
}

export function renderSidebar(root: HTMLElement) {
  const ws = store.ws;
  for (const id of [...selected]) if (!store.session(id)) selected.delete(id);
  const selBar = selected.size ? h("div", { class: "sel-bar" },
    h("span", {}, `${selected.size} selected`), h("span", { class: "spacer" }),
    h("button", { class: "icon-btn", title: "More actions", onClick: (e: MouseEvent) => contextMenu(e.clientX, e.clientY, multiMenu([...selected]), e.currentTarget as HTMLElement) }, icon("more", 14)),
    h("button", { class: "btn small danger", title: "Delete the selected sessions", onClick: () => deleteSessions([...selected]) }, icon("trash", 13), h("span", {}, "Delete")),
    h("button", { class: "icon-btn", title: "Clear selection (Esc)", onClick: clearSelection }, icon("x", 14))) : null;
  const ungrouped = store.looseIn(null).filter(matches);
  const ungHead = h("div", { class: "section-head" }, h("span", {}, "Sessions"),
    h("button", { class: "icon-btn add", title: "New session", onClick: () => newSessionDialog() }, icon("plus", 14)));
  dropTarget(ungHead, (d) => void moveEach(d, (id) => api.setSessionGroup(id, null, null)));
  const trash = h("div", { class: "trash-zone" }, icon("trash", 16), h("span", {}, "Drop here to delete"));
  dropTarget(trash, trashDrop, ["session", "cluster", "group"]);
  const groupsHead = h("div", { class: "section-head" }, h("span", {}, "Groups"),
    h("button", { class: "icon-btn add", title: "New group", onClick: () => newGroupPrompt() }, icon("plus", 14)));
  const clustersHead = h("div", { class: "section-head" }, h("span", {}, "Clusters"),
    h("button", { class: "icon-btn add", title: "New cluster", onClick: () => newClusterPrompt() }, icon("plus", 14)));
  dropTarget(clustersHead, (d) => run(api.setClusterGroup(d.id, null)), ["cluster"]);
  const groups = (ws.groups ?? []).map(groupBlock).filter(Boolean) as HTMLElement[];
  const prevTree = root.querySelector(".tree");
  const scroll = prevTree?.scrollTop ?? 0;
  const hadFocus = document.activeElement?.classList.contains("filter-input");
  const filterInput = h("input", { class: "filter-input", type: "text", placeholder: "Filter sessions", value: filter, spellcheck: false });
  filterInput.addEventListener("input", () => { filter = filterInput.value.trim().toLowerCase(); store.emit(); });
  filterInput.addEventListener("keydown", (e) => { if (e.key === "Escape") { filter = ""; filterInput.value = ""; store.emit(); } });
  const clusters = store.clustersIn(null).map(clusterBlock).filter(Boolean) as HTMLElement[];
  const next = h("div", {},
    h("header", { class: "brand" },
      h("span", { class: "logo" }), h("span", { class: "title" }, "Nebulon"),
      h("span", { class: "spacer" }),
      h("button", { class: "icon-btn", title: `New terminal (${pretty(comboFor("newTerminal"))})`, onClick: () => runAction("newTerminal") }, icon("terminal", 15)),
      h("button", { class: "icon-btn", title: `Command palette (${pretty(comboFor("palette"))})`, onClick: () => openPalette() }, icon("command", 15)),
      h("button", { class: "icon-btn", title: `Import Claude Code conversations from terminals and editors (${pretty(comboFor("importConversations"))})`, onClick: () => importConversations() }, icon("import", 15)),
      h("button", { class: "icon-btn", title: `Templates (${pretty(comboFor("templates"))})`, onClick: () => templatesDialog() }, icon("templates", 15)),
      h("button", { class: "icon-btn", title: `Settings (${pretty(comboFor("settings"))})`, onClick: () => settingsDialog() }, icon("settings", 15))),
    h("div", { class: "actions" },
      h("button", { class: "btn primary", onClick: () => newSessionDialog(), title: `New session (${pretty(comboFor("newSession"))})` }, icon("plus", 14), h("span", {}, "Session")),
      h("button", { class: "btn", title: "New group: a named folder to keep related sessions and clusters together", onClick: () => newGroupPrompt() }, icon("folder", 14), h("span", {}, "Group")),
      h("button", { class: "btn", title: `New cluster: sessions that run together, with shared model/mode (${pretty(comboFor("newCluster"))})`, onClick: () => newClusterPrompt() }, icon("cluster", 14), h("span", {}, "Cluster"))),
    ws.sessions.length > 4 ? h("div", { class: "filter" }, icon("search", 13), filterInput) : "",
    h("div", { class: "tree" },
      groupsHead,
      ...groups,
      !(ws.groups ?? []).length ? h("p", { class: "hint" }, "Groups are named folders for your work. Put sessions and clusters in one to find them fast.") : null,
      clusters.length || !(ws.groups ?? []).length ? clustersHead : null,
      ...clusters,
      ws.clusters.length === 0 ? h("p", { class: "hint" }, "Clusters run related sessions together (builder + tester…) with shared model and mode.") : null,
      ungHead,
      ...ungrouped.map(sessionRow),
      !ws.sessions.length ? h("p", { class: "hint" }, "No sessions yet.") : null),
    trash,
    h("footer", { class: "legend-wrap" }, selBar ?? legend()),
  );
  if (dragging) return;
  // Skip the swap when nothing changed (keeps hover, open menus, rename inputs).
  if (next.innerHTML === lastSidebar && root.childElementCount) return;
  if (root.querySelector(".inline-rename:focus")) return;
  lastSidebar = next.innerHTML;
  root.replaceChildren(...next.childNodes);
  const tree = root.querySelector(".tree");
  if (tree) tree.scrollTop = scroll;
  if (hadFocus) { filterInput.focus(); filterInput.setSelectionRange(filterInput.value.length, filterInput.value.length); }
}

export async function newClusterPrompt(groupId: string | null = null) {
  const name = await promptDialog("New cluster", "Cluster name", "");
  if (name === null) return;
  run(api.createCluster(name).then((c) => (groupId ? api.setClusterGroup(c.id, groupId) : undefined)).then(() => store.refresh()));
}

export async function newGroupPrompt() {
  const name = await promptDialog("New group", "Group name (e.g. a task or project)", "");
  if (name !== null) run(api.createGroup(name).then(() => store.refresh()));
}

function legend() {
  const item = (cls: string, label: string) => h("span", { class: "lg" }, h("span", { class: `dot ${cls}` }), label);
  return h("div", { class: "legend" }, item("working", "Working"), item("waiting", "Needs you"), item("idle", "Ready"), item("errored", "Error"));
}
