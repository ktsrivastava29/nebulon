// Notes: a scratchpad beside the terminals, independent of sessions.
// Plain text (Markdown files on disk), saved as you type. Not an editor.
import { api, NoteInfo } from "./api";
import { store } from "./state";
import { h, toast, errMsg, confirmDialog, contextMenu } from "./ui";
import { icon } from "./icons";

let root: HTMLElement | null = null;
let notes: NoteInfo[] = [];
let query = "";
/** The note being edited: undefined = list view, null = new unsaved note. */
let current: string | null | undefined;
let text = "";
let dirty = false;
let saveTimer = 0;
let saving: Promise<void> = Promise.resolve();
let status: HTMLElement | null = null;
let refreshBar: (() => void) | null = null;
let onLayout: () => void = () => {};
const LAST = "nebulon.lastNote";

export const isOpen = () => !!store.ws.ui.notesOpen;

export function initNotes(el: HTMLElement, layout: () => void) {
  root = el;
  onLayout = layout;
  window.addEventListener("beforeunload", () => { if (dirty) void flush(); });
  if (isOpen()) void open();
}

export function toggleNotes(force?: boolean) {
  const next = force ?? !isOpen();
  if (!next) void flush();
  store.ws.ui.notesOpen = next;
  store.saveUi();
  onLayout();
  if (next) void open();
  else root?.replaceChildren();
}

async function open() {
  await reload();
  const last = localStorage.getItem(LAST);
  if (current === undefined && last && notes.some((n) => n.id === last)) await edit(last);
  else if (current === undefined && !notes.length) await edit(null);
  else render();
}

async function reload() {
  try { notes = await api.listNotes(); } catch (e) { toast(errMsg(e), "error"); }
}

/** Save now if there are unsaved changes. */
function flush(): Promise<void> {
  clearTimeout(saveTimer);
  if (!dirty) return saving;
  dirty = false;
  const body = text;
  const id = current;
  saving = saving.then(async () => {
    // A brand-new note that is still empty is never written.
    if (id === null && !body.trim()) return;
    try {
      const info = await api.saveNote(id ?? null, body);
      notes = [info, ...notes.filter((n) => n.id !== info.id)];
      if (current === null && id === null) { current = info.id; localStorage.setItem(LAST, info.id); refreshBar?.(); }
      setStatus("Saved");
    } catch (e) {
      dirty = true;
      setStatus("Not saved");
      toast(`Note not saved: ${errMsg(e)}`, "error", 7000);
    }
  });
  return saving;
}

function setStatus(s: string) { if (status) status.textContent = s; }

async function edit(id: string | null) {
  await flush();
  if (id) {
    try { text = await api.readNote(id); }
    catch (e) { toast(errMsg(e), "error"); await reload(); current = undefined; render(); return; }
    localStorage.setItem(LAST, id);
  } else {
    text = "";
  }
  current = id;
  render();
}

async function backToList() {
  await flush();
  // Leaving an existing note that was emptied out: delete it.
  if (current && !text.trim()) await api.deleteNote(current).catch(() => {});
  current = undefined;
  localStorage.removeItem(LAST);
  await reload();
  render();
}

async function remove(n: { id: string; title: string }) {
  if (!(await confirmDialog("Delete note?", `"${n.title || "Untitled"}" will be deleted.`, "Delete", "danger"))) return;
  try {
    await api.deleteNote(n.id);
    if (current === n.id) { dirty = false; current = undefined; localStorage.removeItem(LAST); }
    await reload();
    render();
  } catch (e) { toast(errMsg(e), "error"); }
}

async function togglePin(n: NoteInfo) {
  await api.pinNote(n.id, !n.pinned).catch((e) => toast(errMsg(e), "error"));
  await reload();
  render();
}

function ago(ms: number): string {
  const s = Math.max(0, (Date.now() - ms) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  const d = new Date(ms);
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

function topBar(...extra: (Node | null)[]) {
  return h("div", { class: "chg-top" },
    icon("note", 14), h("b", {}, "Notes"),
    h("span", { class: "spacer" }),
    ...extra,
    h("button", { class: "icon-btn", title: "Close", onClick: () => toggleNotes(false) }, icon("x", 14)));
}

function render() {
  if (!root || !isOpen()) return;
  status = null;
  refreshBar = null;
  if (current === undefined) renderList();
  else renderEditor();
}

function renderList() {
  const q = query.trim().toLowerCase();
  const shown = q ? notes.filter((n) => `${n.title} ${n.preview}`.toLowerCase().includes(q)) : notes;
  const search = h("input", { class: "note-search", type: "search", placeholder: "Search notes", value: query, spellcheck: false }) as HTMLInputElement;
  const list = h("div", { class: "note-list" });
  const fill = (items: NoteInfo[]) => list.replaceChildren(...(items.length ? items.map(row) : [
    h("div", { class: "chg-empty muted" }, notes.length ? "No note matches." : "No notes yet. Jot down anything you want to remember while you work."),
  ]));
  search.addEventListener("input", () => {
    query = search.value;
    const v = query.trim().toLowerCase();
    fill(v ? notes.filter((n) => `${n.title} ${n.preview}`.toLowerCase().includes(v)) : notes);
  });
  fill(shown);
  root!.replaceChildren(
    topBar(
      h("button", { class: "icon-btn", title: "Open notes folder", onClick: () => api.openNotesFolder().catch((e) => toast(errMsg(e), "error")) }, icon("folder", 13)),
      h("button", { class: "icon-btn", title: "New note", onClick: () => edit(null) }, icon("plus", 14))),
    h("div", { class: "note-searchbar" }, search),
    list);
}

function row(n: NoteInfo) {
  const el = h("div", { class: "note-row", tabindex: 0, onClick: () => edit(n.id) },
    h("div", { class: "note-row-top" },
      n.pinned ? h("span", { class: "note-pin", title: "Pinned" }, "●") : null,
      h("b", {}, n.title || "Untitled"),
      h("span", { class: "spacer" }),
      h("span", { class: "muted small" }, ago(n.updated))),
    n.preview ? h("div", { class: "note-preview muted" }, n.preview) : null);
  el.addEventListener("keydown", (e) => { if (e.key === "Enter") void edit(n.id); });
  el.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    contextMenu(e.clientX, e.clientY, [
      { label: "Open", onClick: () => edit(n.id) },
      { label: n.pinned ? "Unpin" : "Pin to top", onClick: () => togglePin(n) },
      { sep: true },
      { label: "Delete", danger: true, icon: "trash", onClick: () => remove(n) },
    ]);
  });
  return el;
}

function renderEditor() {
  const info = notes.find((n) => n.id === current);
  const area = h("textarea", { class: "note-text", spellcheck: true, placeholder: "Write anything…\n\nThe first line is the note's title. Saved as you type." }) as HTMLTextAreaElement;
  area.value = text;
  status = h("span", { class: "muted small" }, current ? `Edited ${ago(info?.updated ?? Date.now())}` : "New note");
  area.addEventListener("input", () => {
    text = area.value;
    dirty = true;
    setStatus("Saving…");
    clearTimeout(saveTimer);
    saveTimer = window.setTimeout(() => void flush(), 500);
  });
  area.addEventListener("blur", () => void flush());
  area.addEventListener("keydown", (e) => {
    // Tab indents instead of leaving the box; Esc goes back to the list.
    if (e.key === "Tab" && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      document.execCommand("insertText", false, "  ");
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      void backToList();
    }
  });
  const bar = () => {
    const n = notes.find((x) => x.id === current);
    const pinned = !!n?.pinned;
    return topBar(
      n ? h("button", { class: `icon-btn${pinned ? " open" : ""}`, title: pinned ? "Unpin" : "Pin to top", onClick: () => togglePin(n).then(() => edit(n.id)) }, icon("pin", 13)) : null,
      n ? h("button", { class: "icon-btn", title: "Delete note", onClick: () => remove({ id: n.id, title: n.title }) }, icon("trash", 13)) : null,
      h("button", { class: "icon-btn", title: "New note", onClick: () => edit(null) }, icon("plus", 14)));
  };
  let top = bar();
  refreshBar = () => { const next = bar(); top.replaceWith(next); top = next; };
  root!.replaceChildren(
    top,
    h("div", { class: "note-bar" },
      h("button", { class: "btn small", type: "button", title: "All notes (Esc)", onClick: () => backToList() }, icon("back", 12), " All notes"),
      h("span", { class: "spacer" }),
      status),
    area);
  setTimeout(() => { area.focus(); if (!current) area.setSelectionRange(0, 0); }, 30);
}
