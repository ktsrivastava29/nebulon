// "btw" side panel: ask Claude a quick question about the focused session
// without adding it to that session's conversation (Rust runs a throwaway,
// read-only fork). One thread per session, kept until Nebulon closes.
import { api } from "./api";
import { store } from "./state";
import { h, toast, errMsg } from "./ui";
import { icon } from "./icons";

type Entry = { q: string; a?: string; err?: string };
const threads = new Map<string, Entry[]>();
const busy = new Set<string>();
const drafts = new Map<string, string>();
let root: HTMLElement | null = null;
let onLayout: () => void = () => {};
let pinned: string | null = null; // session shown; follows focus unless null
let lastKey = "";
const OPEN = "nebulon.btwOpen";

export const isOpen = () => { try { return localStorage.getItem(OPEN) === "1"; } catch { return false; } };

export function initBtw(el: HTMLElement, layout: () => void) { root = el; onLayout = layout; renderBtw(); }

/** Open (for `sessionId`, or the focused session) or close the panel. */
export function toggleBtw(force?: boolean, sessionId?: string) {
  const next = force ?? !isOpen();
  try { localStorage.setItem(OPEN, next ? "1" : "0"); } catch { /* storage off */ }
  if (sessionId) pinned = sessionId;
  lastKey = "";
  onLayout();
  renderBtw();
  if (next) setTimeout(() => root?.querySelector<HTMLTextAreaElement>("textarea")?.focus(), 30);
}

function target(): string | null {
  const ok = (id: string | null) => !!id && store.session(id)?.kind === "claude";
  if (pinned && store.session(pinned) && store.focused && store.focused !== pinned && ok(store.focused)) pinned = store.focused;
  if (ok(pinned)) return pinned;
  if (ok(store.focused)) return (pinned = store.focused);
  return null;
}

async function ask(id: string, q: string) {
  const list = threads.get(id) ?? [];
  const history = list.filter((e) => e.a).map((e) => [e.q, e.a!] as [string, string]);
  const entry: Entry = { q };
  list.push(entry);
  threads.set(id, list);
  busy.add(id);
  drafts.delete(id);
  rerender();
  try { entry.a = await api.sideQuestion(id, q, history); }
  catch (e) { entry.err = errMsg(e); }
  busy.delete(id);
  rerender();
}

function rerender() { lastKey = ""; renderBtw(); }

/** Answer text → paragraphs and code blocks (no HTML from the model). */
function answerView(text: string): HTMLElement {
  const box = h("div", { class: "btw-a" });
  const parts = text.split(/```[^\n]*\n?/);
  parts.forEach((p, i) => {
    if (!p.trim()) return;
    box.append(i % 2 ? h("pre", { class: "btw-code" }, p.replace(/\n$/, "")) : h("div", { class: "btw-text" }, p.trim()));
  });
  return box;
}

export function renderBtw() {
  if (!root) return;
  if (!isOpen()) { if (root.childElementCount) root.replaceChildren(); return; }
  const id = target();
  const list = id ? threads.get(id) ?? [] : [];
  const key = JSON.stringify([id, list.length, list.map((e) => !!(e.a || e.err)), busy.has(id ?? "")]);
  if (key === lastKey && root.childElementCount) return;
  lastKey = key;
  const s = id ? store.session(id) : undefined;
  const top = h("div", { class: "chg-top" },
    icon("chat", 14), h("b", {}, "btw"), s ? h("span", { class: "muted small btw-for", title: "Side questions see this session's conversation but are never added to it." }, `· ${s.name}`) : null,
    h("span", { class: "spacer" }),
    list.length ? h("button", { class: "icon-btn", title: "Clear this thread", onClick: () => { threads.delete(id!); rerender(); } }, icon("trash", 13)) : null,
    h("button", { class: "icon-btn", title: "Close", onClick: () => toggleBtw(false) }, icon("x", 14)));
  if (!id || !s) {
    root.replaceChildren(top, h("div", { class: "btw-empty" }, h("p", {}, "Focus a Claude session to ask a side question about it.")));
    return;
  }
  const log = h("div", { class: "btw-log" },
    !list.length ? h("div", { class: "btw-empty" },
      h("p", {}, h("b", {}, "Ask without interrupting."), " Claude sees this session's conversation and can read its files, but nothing here is added to the session, and it never edits anything."),
      h("p", { class: "muted small" }, "Good for: “what does this function do?”, “why did it pick that approach?”, “what's left to do?”.")) : null,
    ...list.map((e) => h("div", { class: "btw-entry" },
      h("div", { class: "btw-q" }, e.q),
      e.a !== undefined ? answerView(e.a || "(no answer)")
        : e.err ? h("div", { class: "btw-err" }, icon("warn", 12), " ", e.err)
        : h("div", { class: "btw-wait" }, h("span", { class: "spin" }), " Thinking…"),
      e.a ? h("div", { class: "btw-tools" },
        h("button", { class: "btn small ghost", onClick: () => { navigator.clipboard.writeText(e.a!); toast("Copied", "ok"); } }, icon("copy", 12), " Copy")) : null)));
  const input = h("textarea", { rows: 3, placeholder: busy.has(id) ? "Waiting for the answer…" : "Ask a side question… (Enter to send, Shift+Enter for a new line)", spellcheck: true }) as HTMLTextAreaElement;
  input.value = drafts.get(id) ?? "";
  input.disabled = busy.has(id);
  const send = () => { const q = input.value.trim(); if (q && !busy.has(id)) void ask(id, q); };
  input.addEventListener("input", () => drafts.set(id, input.value));
  input.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); send(); }
    if (e.key === "Escape") toggleBtw(false);
  });
  const form = h("div", { class: "btw-input" }, input,
    h("button", { class: "btn primary small", disabled: busy.has(id), onClick: send }, icon("send", 12), " Ask"));
  const hadFocus = root.contains(document.activeElement);
  root.replaceChildren(top, log, form);
  log.scrollTop = log.scrollHeight;
  if (hadFocus || !list.length) setTimeout(() => input.focus(), 0);
}
