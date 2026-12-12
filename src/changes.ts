// Changes panel: which files each visible session is changing, live.
// Read-only: a list per session, a colored diff on click, and "open in your
// own editor". No editor is bundled.
import { api, ChangedFile, FileDiff, SessionChanges } from "./api";
import { store } from "./state";
import { h, modal, toast, errMsg, contextMenu } from "./ui";
import { icon } from "./icons";
import { statusDot } from "./sidebar";

const snaps = new Map<string, SessionChanges>();
const pending = new Map<string, number>();
const flashUntil = new Map<string, number>(); // normalized path -> time
const showFolder = new Set<string>(); // sessions whose "other changes" list is expanded
let root: HTMLElement | null = null;
let onCountsChanged: () => void = () => {};

const key = (p: string) => p.replace(/\\/g, "/").toLowerCase();

/** Files edited by a session (for the pane header chip). */
export function changeCount(id: string): number {
  return snaps.get(id)?.files.filter((f) => f.status !== "clean").length ?? 0;
}

// Never rebuild the list while the mouse is pressed on it, or the click is lost.
let pressed = false;
let deferred = false;

export function initChanges(el: HTMLElement, countsChanged: () => void) {
  root = el;
  el.addEventListener("pointerdown", () => { pressed = true; });
  window.addEventListener("pointerup", () => {
    if (!pressed) return;
    pressed = false;
    if (deferred) { deferred = false; setTimeout(render, 0); }
  }, true);
  onCountsChanged = countsChanged;
  api.onFiles((id, path) => {
    if (path) flashUntil.set(key(path), Date.now() + 2500);
    refresh(id);
  });
  // A finished turn may have changed files through shell commands.
  store.onStatus((id, prev, info) => {
    if (prev?.status === "working" && info.status !== "working") refresh(id);
  });
  for (const s of store.ws.sessions) refresh(s.id, 0);
}

/** Re-read one session's changes (debounced, coalesces bursts of edits). */
export function refresh(id: string, delay = 350) {
  if (pending.has(id)) return;
  pending.set(id, window.setTimeout(async () => {
    pending.delete(id);
    if (!store.session(id)) { snaps.delete(id); return; }
    try {
      const before = changeCount(id);
      snaps.set(id, await api.sessionChanges(id));
      if (changeCount(id) !== before) onCountsChanged();
      if (isOpen() && store.visibleSessions().includes(id)) render();
      openDiffs.get(id)?.();
    } catch { /* session gone or folder missing: keep the last snapshot */ }
  }, delay));
}

export const isOpen = () => !!store.ws.ui.changesOpen;

export function toggleChanges(force?: boolean, scrollTo?: string) {
  store.ws.ui.changesOpen = force ?? !store.ws.ui.changesOpen;
  store.saveUi();
  store.emit();
  if (store.ws.ui.changesOpen) {
    for (const id of store.visibleSessions()) refresh(id, 0);
    if (scrollTo) setTimeout(() => root?.querySelector(`[data-sid="${scrollTo}"]`)?.scrollIntoView({ block: "start", behavior: "smooth" }), 80);
  }
}

const ago = (ms?: number | null) => {
  if (!ms) return "";
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  return s < 10 ? "just now" : s < 60 ? `${s}s ago` : s < 3600 ? `${Math.floor(s / 60)}m ago` : `${Math.floor(s / 3600)}h ago`;
};

const STATUS: Record<string, [string, string]> = {
  M: ["M", "Modified"], A: ["A", "Added"], "?": ["N", "New file"], D: ["D", "Deleted"], R: ["R", "Renamed"], U: ["!", "Conflict"],
  clean: ["✓", "No uncommitted change (committed or reverted)"], "": ["•", "Edited (folder is not a git repository)"],
};

function fileRow(sid: string, f: ChangedFile) {
  const [letter, label] = STATUS[f.status] ?? ["•", f.status];
  const slash = f.rel.lastIndexOf("/");
  const name = slash >= 0 ? f.rel.slice(slash + 1) : f.rel;
  const dir = slash >= 0 ? f.rel.slice(0, slash) : "";
  const fresh = (flashUntil.get(key(f.path)) ?? 0) > Date.now();
  const row = h("button", { type: "button", class: `chg-row st-${f.status === "?" ? "N" : f.status || "x"}${fresh ? " fresh" : ""}`, title: `${f.path}\n${label}${f.edits > 1 ? ` · ${f.edits} edits` : ""}\nClick for the diff · right-click for more`,
    onClick: () => showDiff(sid, f) },
    h("span", { class: "chg-st", title: label }, letter),
    h("span", { class: "chg-name" }, h("span", { class: "chg-file" }, name), dir ? h("span", { class: "chg-dir" }, dir) : null),
    f.added != null || f.removed != null ? h("span", { class: "chg-num" },
      f.added ? h("span", { class: "add" }, `+${f.added}`) : null, f.removed ? h("span", { class: "del" }, `−${f.removed}`) : null) : null,
    f.at ? h("span", { class: "chg-at" }, ago(f.at)) : null);
  row.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    contextMenu(e.clientX, e.clientY, [
      { label: "Show diff", icon: "search", onClick: () => showDiff(sid, f) },
      { label: "Open file", icon: "play", onClick: () => openFile(sid, f.path, false) },
      { label: "Show in folder", icon: "folder", onClick: () => openFile(sid, f.path, true) },
      { label: "Copy path", icon: "copy", onClick: () => { navigator.clipboard.writeText(f.path); toast("Path copied", "ok"); } },
    ], row);
  });
  return row;
}

async function openFile(sid: string, path: string, reveal: boolean) {
  try {
    const revealed = await api.openChangedFile(sid, path, reveal);
    if (revealed && !reveal) toast("Shown in its folder instead of opening it (it could run as a program).", "info");
  } catch (e) { toast(errMsg(e), "error"); }
}

function sessionBlock(sid: string) {
  const s = store.session(sid)!;
  const snap = snaps.get(sid);
  const files = snap?.files ?? [];
  const folder = snap?.folder ?? [];
  const open = showFolder.has(sid);
  const head = h("div", { class: "chg-head" },
    statusDot(sid),
    h("b", {}, s.name),
    h("span", { class: "muted small" }, files.length ? `${files.length} file${files.length > 1 ? "s" : ""}` : ""),
    h("span", { class: "spacer" }),
    files.length ? h("button", { class: "icon-btn", title: "Clear this list (files are not touched)", onClick: () => api.clearChanges(sid).then(() => refresh(sid, 0)) }, icon("x", 12)) : null);
  const body: (Node | null)[] = [];
  if (!snap) body.push(h("div", { class: "chg-empty muted" }, "Loading…"));
  else if (!files.length) body.push(h("div", { class: "chg-empty muted" }, s.kind === "claude" ? "No edits yet. Files appear here the moment Claude changes them." : "Shell session: see folder changes below."));
  else body.push(...files.map((f) => fileRow(sid, f)));
  if (snap?.repoRoot && folder.length) {
    body.push(h("button", { type: "button", class: "chg-more", onClick: () => { open ? showFolder.delete(sid) : showFolder.add(sid); render(); } },
      icon("chevron", 12), `${open ? "Hide" : "Show"} ${folder.length}${snap.folderTruncated ? "+" : ""} other uncommitted change${folder.length > 1 ? "s" : ""} in this folder`));
    if (open) body.push(h("div", { class: "chg-folder" }, ...folder.map((f) => fileRow(sid, f))));
  } else if (snap && !snap.repoRoot && files.length) {
    body.push(h("div", { class: "chg-note muted" }, "Not a git folder: line counts and diffs need git."));
  }
  return h("section", { class: "chg-sess", "data-sid": sid }, head, ...body.filter(Boolean) as Node[]);
}

let lastHtml = "";
export function render() {
  if (!root) return;
  if (!isOpen()) { root.replaceChildren(); lastHtml = ""; return; }
  if (pressed) { deferred = true; return; }
  const ids = store.visibleSessions();
  const content = h("div", { class: "chg-body" },
    ...(ids.length ? ids.map(sessionBlock) : [h("div", { class: "chg-empty muted" }, "Open a session, cluster or group to see its changes.")]));
  const bar = h("div", { class: "chg-top" },
    icon("files", 14), h("b", {}, "Changes"), h("span", { class: "muted small" }, "live"),
    h("span", { class: "spacer" }),
    h("button", { class: "icon-btn", title: "Refresh", onClick: () => ids.forEach((id) => refresh(id, 0)) }, icon("restart", 13)),
    h("button", { class: "icon-btn", title: "Close", onClick: () => toggleChanges(false) }, icon("x", 14)));
  const html = bar.outerHTML + content.outerHTML;
  if (html === lastHtml) return; // keep scroll position and hover when nothing changed
  lastHtml = html;
  const scroll = root.querySelector(".chg-body")?.scrollTop ?? 0;
  root.replaceChildren(bar, content);
  content.scrollTop = scroll;
}
// Keep "2m ago" labels fresh.
setInterval(() => { if (isOpen()) { lastHtml = ""; render(); } }, 30_000);

// ---- Diff viewer (read-only)
const openDiffs = new Map<string, () => void>();

function diffView(d: FileDiff) {
  if (d.kind === "missing") return h("div", { class: "chg-empty muted" }, "The file no longer exists.");
  if (d.kind === "unchanged") return h("div", { class: "chg-empty muted" }, "No uncommitted change: the edit was committed or reverted.");
  if (d.kind === "binary") return h("div", { class: "chg-empty muted" }, d.text);
  const pre = h("pre", { class: "diff" });
  const lines = d.text.split("\n");
  if (lines.length && lines[lines.length - 1] === "") lines.pop();
  const frag = document.createDocumentFragment();
  let started = d.kind !== "diff";
  for (const l of lines) {
    if (d.kind === "diff" && !started) { if (l.startsWith("@@")) started = true; else continue; } // skip git headers
    const cls = d.kind === "new" ? "add" : l.startsWith("@@") ? "hunk" : l.startsWith("+") ? "add" : l.startsWith("-") ? "del" : l.startsWith("\\") ? "meta" : "";
    const span = document.createElement("span");
    span.className = `dl ${cls}`;
    span.textContent = (d.kind === "new" ? "+" : "") + l + "\n";
    frag.append(span);
  }
  pre.append(frag);
  return h("div", {}, d.kind === "text" ? h("div", { class: "chg-note muted" }, "Not in git: showing the current file.") : d.kind === "new" ? h("div", { class: "chg-note muted" }, "New file: every line is added.") : null,
    pre, d.truncated ? h("div", { class: "chg-note muted" }, "Large file: only the first part is shown. Open it to see everything.") : null);
}

async function showDiff(sid: string, f: ChangedFile) {
  const body = h("div", { class: "diff-wrap" }, h("div", { class: "chg-empty muted" }, "Loading…"));
  const load = async () => {
    try {
      const d = await api.fileDiff(sid, f.path);
      const scroll = body.querySelector("pre")?.scrollTop ?? 0;
      body.replaceChildren(diffView(d));
      const pre = body.querySelector("pre");
      if (pre) pre.scrollTop = scroll;
    } catch (e) { body.replaceChildren(h("div", { class: "chg-empty" }, errMsg(e))); }
  };
  const title = f.rel.length > 70 ? "…" + f.rel.slice(-68) : f.rel;
  const m = modal(title, body, [
    { label: "Copy path", onClick: () => { navigator.clipboard.writeText(f.path); toast("Path copied", "ok"); } },
    { label: "Show in folder", onClick: () => openFile(sid, f.path, true) },
    { label: "Open file", kind: "primary", onClick: () => openFile(sid, f.path, false) },
  ], { wide: true });
  m.el.classList.add("diff-modal");
  // Live: re-load while open when this session changes files.
  openDiffs.set(sid, load);
  const obs = new MutationObserver(() => { if (!m.el.isConnected) { obs.disconnect(); if (openDiffs.get(sid) === load) openDiffs.delete(sid); } });
  obs.observe(document.body, { childList: true });
  load();
}
