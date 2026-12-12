// Bring Claude Code conversations started elsewhere (a terminal, an IDE...)
// into Nebulon as sessions that resume them. Transcripts are only read.
import { api, ClaudeConversation } from "./api";
import { store } from "./state";
import { h, modal, toast, errMsg, confirmDialog, shortPath } from "./ui";
import { confirmDangerous } from "./dialogs";
import { icon } from "./icons";

function ago(ms: number): string {
  const s = Math.max(0, (Date.now() - ms) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  if (s < 86400 * 30) return `${Math.floor(s / 86400)}d ago`;
  return new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
}

const base = (p: string) => p.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || p;
const usable = (c: ClaudeConversation) => !c.inNebulon && c.cwdExists;

// ---- Notice Claude Code conversations active outside Nebulon while it runs.
let outside: string[] = [];
const seen = new Set<string>();
let notify: () => void = () => {};

/** Conversations active outside Nebulon since it started, not yet looked at. */
export const outsideCount = () => outside.length;

async function pollOutside(since: number) {
  try {
    const ids = (await api.claudeOutside(since)).filter((id) => !seen.has(id));
    if (ids.join() !== outside.join()) { outside = ids; notify(); }
  } catch { /* Claude folder missing: nothing to show */ }
}

export function watchOutside(onChange: () => void) {
  notify = onChange;
  const since = Date.now();
  setInterval(() => void pollOutside(since), 45_000);
}

/** Open the importer from the notice: what's there now counts as seen. */
export function importOutside() {
  outside.forEach((id) => seen.add(id));
  outside = [];
  notify();
  void importConversations();
}

type Mode = "normal" | "auto" | "dangerous";
const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/i;

/** Read a pasted `claude --resume <id> …` command (or a bare id): the
 *  conversation id plus the options Nebulon understands. */
export function parseClaudeCommand(text: string): { id: string; mode: Mode | null; model: string | null; effort: string | null } | null {
  const id = text.match(UUID)?.[0].toLowerCase();
  if (!id) return null;
  const words = text.trim().split(/\s+/).map((w) => w.replace(/^["']|["']$/g, ""));
  const value = (name: string) => {
    for (let i = 0; i < words.length; i++) {
      if (words[i] === name) return words[i + 1] ?? null;
      if (words[i].startsWith(name + "=")) return words[i].slice(name.length + 1);
    }
    return null;
  };
  let mode: Mode | null = null;
  const pm = value("--permission-mode");
  if (words.includes("--dangerously-skip-permissions") || pm === "bypassPermissions") mode = "dangerous";
  else if (pm === "auto") mode = "auto";
  else if (pm === "manual" || pm === "default") mode = "normal";
  return { id, mode, model: value("--model"), effort: value("--effort") };
}

type Opts = { group: boolean; start: boolean; mode?: Mode | null; model?: string | null; effort?: string | null };

/** Create one resuming session per conversation; returns the new session ids. */
async function adopt(chosen: ClaudeConversation[], o: Opts): Promise<string[]> {
  const groups = new Map<string, string>();
  const made: string[] = [];
  const failed: string[] = [];
  for (const c of chosen) {
    try {
      let groupId: string | null = null;
      if (o.group) {
        groupId = groups.get(c.cwd) ?? null;
        if (!groupId) {
          const name = base(c.cwd);
          groupId = store.ws.groups.find((g) => g.name === name)?.id ?? (await api.createGroup(name)).id;
          groups.set(c.cwd, groupId);
        }
      }
      const s = await api.createSession({
        name: (c.title || base(c.cwd)).slice(0, 48), cwd: c.cwd, clusterId: null, groupId, kind: "claude", role: null,
        model: o.model ?? null, permissionMode: o.mode ?? null, effort: o.effort ?? null, initialPrompt: null, shell: null,
        isolate: false, start: o.start, resumeId: c.id,
      });
      made.push(s.id);
    } catch (e) { failed.push(`${c.title || c.id.slice(0, 8)}: ${errMsg(e)}`); }
  }
  const ok = made.length;
  if (failed.length) toast(`Imported ${ok}. Failed: ${failed.join("; ")}`, "error", 10000);
  else toast(`Imported ${ok} conversation${ok === 1 ? "" : "s"}${o.start ? "" : ". Start one to resume it."}`, "ok", 6000);
  await store.refresh();
  return made;
}

async function stillOpen(chosen: ClaudeConversation[]) {
  const active = chosen.filter((c) => c.active);
  if (!active.length) return true;
  const one = active.length === 1;
  return confirmDialog("Still open somewhere else?",
    `${one ? "One conversation was" : `${active.length} conversations were`} changed in the last few minutes, so ${one ? "it" : "they"} may still be open in another terminal. Close ${one ? "it" : "them"} there first: two copies of one conversation would both write to it.`, "Import anyway");
}

export async function importConversations() {
  const busy = toast("Looking for Claude Code conversations…", "info", 30000);
  let all: ClaudeConversation[];
  try { all = await api.listClaudeConversations(); }
  catch (e) { busy.remove(); toast(errMsg(e), "error"); return; }
  busy.remove();
  if (!all.length) { toast("No Claude Code conversations found on this computer.", "info", 6000); return; }

  const picked = new Set<string>();
  let query = "";
  let showAll = false;
  const search = h("input", { type: "search", placeholder: "Search by title, prompt, folder or id", spellcheck: false }) as HTMLInputElement;
  const showAllBox = h("input", { type: "checkbox" }) as HTMLInputElement;
  const list = h("div", { class: "adopt-list" });
  const count = h("span", { class: "muted small" });
  const folders = new Set(all.filter(usable).map((c) => c.cwd));
  const groupBox = h("input", { type: "checkbox", checked: folders.size > 1 }) as HTMLInputElement;
  const startBox = h("input", { type: "checkbox" }) as HTMLInputElement;
  const hidden = all.filter((c) => !usable(c)).length;
  // Many conversations: start with every folder but the most recent one folded.
  const folded = new Set<string>(all.filter(usable).length > 8 ? [...folders].slice(1) : []);
  let closeModal: () => void = () => {};

  // ---- Paste a `claude --resume <id>` command to import that one directly.
  const cmd = h("input", { type: "text", placeholder: "claude --resume 0cbb5f4f-55cd-…   or just the conversation id", spellcheck: false }) as HTMLInputElement;
  const runCmd = async () => {
    const p = parseClaudeCommand(cmd.value);
    if (!p) { toast("No conversation id found. Paste a command like: claude --resume <id>", "warn", 6000); return; }
    const c = all.find((x) => x.id === p.id);
    if (!c) { toast(`No Claude Code conversation ${p.id.slice(0, 8)}… on this computer.`, "error", 7000); return; }
    const existing = store.ws.sessions.find((s) => s.claudeSessionId === c.id);
    if (existing) { closeModal(); store.setView({ kind: "session", id: existing.id }); toast(`Already in Nebulon as “${existing.name}”`, "info", 5000); return; }
    if (!c.cwdExists) { toast(`Its folder no longer exists: ${c.cwd}`, "error", 7000); return; }
    if (p.mode === "dangerous" && !(await confirmDangerous())) return;
    if (!(await stillOpen([c]))) return;
    closeModal();
    const [id] = await adopt([c], { group: groupBox.checked, start: true, mode: p.mode, model: p.model, effort: p.effort });
    if (id) store.setView({ kind: "session", id });
  };
  cmd.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); void runCmd(); } });

  const visible = () => {
    const q = query.trim().toLowerCase();
    return all.filter((c) => (showAll || usable(c)) &&
      (!q || `${c.title} ${c.firstPrompt} ${c.lastPrompt} ${c.cwd} ${c.branch} ${c.id}`.toLowerCase().includes(q)));
  };
  const sync = () => { count.textContent = `${picked.size} selected`; };

  const row = (c: ClaudeConversation) => {
    const box = h("input", { type: "checkbox", checked: picked.has(c.id), disabled: !usable(c) }) as HTMLInputElement;
    box.addEventListener("change", () => { if (box.checked) picked.add(c.id); else picked.delete(c.id); render(); });
    const prompt = c.lastPrompt && c.lastPrompt !== c.title ? c.lastPrompt : c.firstPrompt !== c.title ? c.firstPrompt : "";
    return h("label", { class: `adopt-row${usable(c) ? "" : " off"}` }, box,
      h("div", { class: "adopt-main" },
        h("div", { class: "adopt-title" },
          h("b", {}, c.title || "Untitled conversation"),
          c.active && usable(c) ? h("span", { class: "chip warn", title: "Changed in the last few minutes: it may still be open in another terminal" }, "active now") : null,
          c.inNebulon ? h("span", { class: "chip" }, "already in Nebulon") : null,
          !c.cwdExists ? h("span", { class: "chip conflict", title: c.cwd }, "folder missing") : null),
        prompt ? h("div", { class: "adopt-prompt muted" }, `“${prompt}”`) : null),
      h("div", { class: "adopt-meta muted small" }, h("span", {}, ago(c.updated)), c.branch ? h("span", {}, icon("branch", 11), c.branch) : null));
  };

  const foldAll = h("button", { class: "btn small", type: "button" });
  foldAll.addEventListener("click", () => {
    const shown = new Set(visible().map((c) => c.cwd));
    if ([...shown].every((f) => folded.has(f))) shown.forEach((f) => folded.delete(f));
    else shown.forEach((f) => folded.add(f));
    render();
  });

  function render() {
    const rows = visible();
    const searching = query.trim() !== "";
    const byFolder = new Map<string, ClaudeConversation[]>();
    for (const c of rows) byFolder.set(c.cwd, [...(byFolder.get(c.cwd) ?? []), c]);
    list.replaceChildren(...(rows.length ? [...byFolder].map(([cwd, cs]) => {
      const ok = cs.filter(usable);
      const chosen = ok.filter((c) => picked.has(c.id)).length;
      const isFolded = folded.has(cwd) && !searching;
      const box = h("input", { type: "checkbox", checked: ok.length > 0 && chosen === ok.length, disabled: !ok.length, title: "Select all in this folder" }) as HTMLInputElement;
      box.indeterminate = chosen > 0 && chosen < ok.length;
      box.addEventListener("change", () => { ok.forEach((c) => (box.checked ? picked.add(c.id) : picked.delete(c.id))); render(); });
      box.addEventListener("click", (e) => e.stopPropagation());
      const head = h("div", { class: "adopt-folder-head", title: isFolded ? "Show conversations" : "Hide conversations" },
        h("span", { class: `caret${isFolded ? " collapsed" : ""}` }, icon("chevron", 13)), box, icon("folder", 13), h("b", {}, base(cwd)),
        h("span", { class: "muted small" }, shortPath(cwd)), h("span", { class: "spacer" }),
        h("span", { class: "muted small" }, chosen ? `${chosen} of ${cs.length}` : String(cs.length)));
      head.addEventListener("click", () => { if (folded.has(cwd)) folded.delete(cwd); else folded.add(cwd); render(); });
      return h("div", { class: "adopt-folder" }, head, ...(isFolded ? [] : cs.map(row)));
    }) : [h("div", { class: "chg-empty muted" }, "Nothing matches.")]));
    const shown = [...byFolder.keys()];
    foldAll.textContent = shown.length && shown.every((f) => folded.has(f)) ? "Expand all" : "Collapse all";
    foldAll.hidden = searching || shown.length < 2;
    sync();
  }
  search.addEventListener("input", () => { query = search.value; render(); });
  showAllBox.addEventListener("change", () => { showAll = showAllBox.checked; render(); });
  render();

  const m = modal(`Import Claude Code conversations (${all.filter(usable).length})`, h("div", { class: "form" },
    h("small", { class: "muted" }, "Conversations you started with Claude Code outside Nebulon, in a terminal or an editor. Each one you pick becomes a Nebulon session that resumes it, with its full history."),
    h("div", { class: "adopt-cmd" },
      h("b", { class: "small" }, "Have the command? Paste it"),
      h("div", { class: "row" }, cmd, h("button", { class: "btn", type: "button", onClick: () => void runCmd() }, "Import and open")),
      h("small", { class: "muted" }, "Options in it are kept: --dangerously-skip-permissions, --permission-mode, --model, --effort.")),
    h("div", { class: "row" }, search, foldAll, count),
    list,
    hidden ? h("label", { class: "check" }, showAllBox, h("span", {}, `Also show ${hidden} that can't be imported`, h("small", {}, "Already in Nebulon, or their folder no longer exists."))) : null,
    h("label", { class: "check" }, groupBox, h("span", {}, "Put each project folder in its own group")),
    h("label", { class: "check" }, startBox, h("span", {}, "Start them now", h("small", {}, "Otherwise they wait, stopped, until you start them. Starting resumes the conversation.")))), [
    { label: "Cancel", onClick: (c) => c() },
    { label: "Import selected", kind: "primary", onClick: async (close) => {
      const chosen = all.filter((c) => picked.has(c.id) && usable(c));
      if (!chosen.length) { toast("Select at least one conversation", "warn"); return; }
      if (!(await stillOpen(chosen))) return;
      close();
      await adopt(chosen, { group: groupBox.checked, start: startBox.checked });
    } },
  ], { wide: true });
  closeModal = m.close;
  setTimeout(() => cmd.focus(), 40);
}
