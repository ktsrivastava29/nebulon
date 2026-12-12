// Bring Claude Code conversations started elsewhere (a terminal, an IDE...)
// into Nebulon as sessions that resume them. Transcripts are only read.
import { api, ClaudeConversation } from "./api";
import { store } from "./state";
import { h, modal, toast, errMsg, confirmDialog, shortPath } from "./ui";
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
  const search = h("input", { type: "search", placeholder: "Search by title, prompt or folder", spellcheck: false }) as HTMLInputElement;
  const showAllBox = h("input", { type: "checkbox" }) as HTMLInputElement;
  const list = h("div", { class: "adopt-list" });
  const count = h("span", { class: "muted small" });
  const folders = new Set(all.filter(usable).map((c) => c.cwd));
  const groupBox = h("input", { type: "checkbox", checked: folders.size > 1 }) as HTMLInputElement;
  const startBox = h("input", { type: "checkbox" }) as HTMLInputElement;
  const hidden = all.filter((c) => !usable(c)).length;

  const visible = () => {
    const q = query.trim().toLowerCase();
    return all.filter((c) => (showAll || usable(c)) &&
      (!q || `${c.title} ${c.firstPrompt} ${c.lastPrompt} ${c.cwd} ${c.branch}`.toLowerCase().includes(q)));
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

  function render() {
    const rows = visible();
    const byFolder = new Map<string, ClaudeConversation[]>();
    for (const c of rows) byFolder.set(c.cwd, [...(byFolder.get(c.cwd) ?? []), c]);
    list.replaceChildren(...(rows.length ? [...byFolder].map(([cwd, cs]) => {
      const ok = cs.filter(usable);
      const all = ok.length > 0 && ok.every((c) => picked.has(c.id));
      const box = h("input", { type: "checkbox", checked: all, disabled: !ok.length, title: "Select all in this folder" }) as HTMLInputElement;
      box.addEventListener("change", () => { ok.forEach((c) => (box.checked ? picked.add(c.id) : picked.delete(c.id))); render(); });
      return h("div", { class: "adopt-folder" },
        h("label", { class: "adopt-folder-head" }, box, icon("folder", 13), h("b", {}, base(cwd)), h("span", { class: "muted small" }, shortPath(cwd)), h("span", { class: "spacer" }), h("span", { class: "muted small" }, String(cs.length))),
        ...cs.map(row));
    }) : [h("div", { class: "chg-empty muted" }, "Nothing matches.")]));
    sync();
  }
  search.addEventListener("input", () => { query = search.value; render(); });
  showAllBox.addEventListener("change", () => { showAll = showAllBox.checked; render(); });
  render();

  modal(`Import Claude Code conversations (${all.filter(usable).length})`, h("div", { class: "form" },
    h("small", { class: "muted" }, "Conversations you started with Claude Code outside Nebulon, in a terminal or an editor. Each one you pick becomes a Nebulon session that resumes it, with its full history."),
    h("div", { class: "row" }, search, count),
    list,
    hidden ? h("label", { class: "check" }, showAllBox, h("span", {}, `Also show ${hidden} that can't be imported`, h("small", {}, "Already in Nebulon, or their folder no longer exists."))) : null,
    h("label", { class: "check" }, groupBox, h("span", {}, "Put each project folder in its own group")),
    h("label", { class: "check" }, startBox, h("span", {}, "Start them now", h("small", {}, "Otherwise they wait, stopped, until you start them. Starting resumes the conversation.")))), [
    { label: "Cancel", onClick: (c) => c() },
    { label: "Import", kind: "primary", onClick: async (close) => {
      const chosen = all.filter((c) => picked.has(c.id) && usable(c));
      if (!chosen.length) { toast("Select at least one conversation", "warn"); return; }
      const active = chosen.filter((c) => c.active);
      if (active.length && !(await confirmDialog("Still open somewhere else?",
        `${active.length === 1 ? "One conversation was" : `${active.length} conversations were`} changed in the last few minutes, so ${active.length === 1 ? "it" : "they"} may still be open in another terminal. Close ${active.length === 1 ? "it" : "them"} there first: two copies of one conversation would both write to it.`, "Import anyway"))) return;
      close();
      const groups = new Map<string, string>();
      let ok = 0;
      const failed: string[] = [];
      for (const c of chosen) {
        try {
          let groupId: string | null = null;
          if (groupBox.checked) {
            groupId = groups.get(c.cwd) ?? null;
            if (!groupId) {
              const name = base(c.cwd);
              groupId = store.ws.groups.find((g) => g.name === name)?.id ?? (await api.createGroup(name)).id;
              groups.set(c.cwd, groupId);
            }
          }
          const name = (c.title || base(c.cwd)).slice(0, 48);
          await api.createSession({
            name, cwd: c.cwd, clusterId: null, groupId, kind: "claude", role: null, model: null, permissionMode: null,
            effort: null, initialPrompt: null, shell: null, isolate: false, start: startBox.checked, resumeId: c.id,
          });
          ok++;
        } catch (e) { failed.push(`${c.title || c.id.slice(0, 8)}: ${errMsg(e)}`); }
      }
      if (failed.length) toast(`Imported ${ok}. Failed: ${failed.join("; ")}`, "error", 10000);
      else toast(`Imported ${ok} conversation${ok === 1 ? "" : "s"}${startBox.checked ? "" : ". Start one to resume it."}`, "ok", 6000);
    } },
  ], { wide: true });
  setTimeout(() => search.focus(), 40);
}
