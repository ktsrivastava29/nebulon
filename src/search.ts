// Find (Ctrl+F / ⌘F) in a session.
// "Terminal" searches the terminal's text with xterm's search add-on: every
// match highlighted, "3 of 12", Enter / Shift+Enter to move. In Claude's
// full-screen mode the terminal only holds what is on screen (Claude keeps the
// history itself), so Claude sessions also get "Whole conversation": every
// response Claude wrote, from its conversation file.
import { api, ClaudeResponse } from "./api";
import { store } from "./state";
import { h, modal, toast, errMsg } from "./ui";
import { icon } from "./icons";
import { getSearch, focusTerm } from "./terminals";
import { copyFormatted } from "./copyresp";

type Mode = "terminal" | "conversation";
let mode: Mode = "terminal";
let caseSensitive = false;
let lastQuery = "";

const DECOR = {
  matchBackground: "#6d5bd066", matchBorder: "#8b7cf6", matchOverviewRuler: "#8b7cf6",
  activeMatchBackground: "#f5c24299", activeMatchBorder: "#f5c242", activeMatchColorOverviewRuler: "#f5c242",
};

function esc(s: string) { return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"); }

/** Text with every match wrapped in <mark>, built from text nodes (never HTML from the response). */
function marked(text: string, q: string, cs: boolean): HTMLElement {
  const out = h("span", {});
  if (!q) { out.append(text); return out; }
  const re = new RegExp(esc(q), cs ? "g" : "gi");
  let last = 0;
  for (const m of text.matchAll(re)) {
    out.append(text.slice(last, m.index), h("mark", {}, m[0]));
    last = (m.index ?? 0) + m[0].length;
  }
  out.append(text.slice(last));
  return out;
}

function viewResponse(r: ClaudeResponse, q: string, cs: boolean) {
  const body = h("pre", { class: "resp-full" }, marked(r.text, q, cs));
  const m = modal(r.prompt ? `“${r.prompt}”` : "Claude's response", h("div", { class: "form" }, body), [
    { label: "Plain text", onClick: () => copyFormatted(r.text, "plain").then(() => toast("Copied", "ok")).catch((e) => toast(errMsg(e), "error")) },
    { label: "Copy", kind: "primary", onClick: () => copyFormatted(r.text).then(() => toast("Copied with formatting", "ok")).catch((e) => toast(errMsg(e), "error")) },
    { label: "Close", onClick: (c) => c() },
  ], { wide: true });
  setTimeout(() => m.el.querySelector("mark")?.scrollIntoView({ block: "center" }), 30);
}

/** Open (or focus) the find bar in a session's pane. */
export function openFind(id: string | null) {
  if (!id) return;
  const pane = document.querySelector<HTMLElement>(`[data-pane="${id}"]`);
  const body = pane?.querySelector<HTMLElement>(".pane-body");
  if (!pane || !body) return;
  const existing = body.querySelector<HTMLInputElement>(".find-bar input");
  if (existing) { existing.focus(); existing.select(); return; }

  const isClaude = store.session(id)?.kind === "claude";
  if (!isClaude) mode = "terminal";
  const search = getSearch(id);
  let responses: ClaudeResponse[] | null = null;

  const input = h("input", { type: "text", placeholder: "Find", spellcheck: false, value: lastQuery }) as HTMLInputElement;
  const count = h("span", { class: "find-count" }, "");
  const results = h("div", { class: "find-results" });
  const caseBtn = h("button", { class: `find-opt${caseSensitive ? " on" : ""}`, type: "button", title: "Match case" }, "Aa") as HTMLButtonElement;
  const modeSel = isClaude ? h("div", { class: "seg find-mode" },
    ...(["terminal", "conversation"] as Mode[]).map((m) => {
      const b = h("button", { type: "button", class: mode === m ? "sel" : "", title: m === "terminal" ? "What's in the terminal (in Claude's full-screen mode, only what's on screen)" : "Every prompt and response in this session" }, m === "terminal" ? "Terminal" : "Whole conversation");
      b.addEventListener("click", () => { mode = m; modeSel!.querySelectorAll("button").forEach((x) => x.classList.toggle("sel", x === b)); run(); input.focus(); });
      return b;
    })) : null;
  const prev = h("button", { class: "icon-btn", type: "button", title: "Previous match (Shift+Enter)" }, icon("chevron", 13)) as HTMLButtonElement;
  const next = h("button", { class: "icon-btn", type: "button", title: "Next match (Enter)" }, icon("chevron", 13)) as HTMLButtonElement;
  prev.classList.add("up");
  const closeBtn = h("button", { class: "icon-btn", type: "button", title: "Close (Esc)" }, icon("x", 13));
  const bar = h("div", { class: "find-bar", onMousedown: (e: Event) => e.stopPropagation() },
    h("div", { class: "find-row" }, icon("search", 13), input, count, caseBtn, prev, next, closeBtn),
    modeSel, results);

  const opts = () => ({ caseSensitive, decorations: DECOR });
  const sub = search?.onDidChangeResults(({ resultIndex, resultCount }) => {
    if (mode !== "terminal") return;
    count.textContent = !input.value ? "" : resultCount === 0 ? "No matches" : resultIndex < 0 ? `${resultCount}+ matches` : `${resultIndex + 1} of ${resultCount}`;
  });

  const showConversation = async () => {
    const q = input.value;
    results.replaceChildren();
    if (!q) { count.textContent = ""; return; }
    if (!responses) {
      count.textContent = "Searching…";
      try { responses = await api.sessionResponses(id, 500); }
      catch (e) { count.textContent = ""; results.append(h("p", { class: "muted small" }, errMsg(e))); return; }
      if (input.value !== q) return; // typed on meanwhile; that run will render
    }
    const re = new RegExp(esc(q), caseSensitive ? "g" : "gi");
    const n = (t: string | null) => (t ? (t.match(re) ?? []).length : 0);
    let total = 0;
    // Your prompts count too: "the answer about X" is often found by the question.
    const hits = responses.filter((r) => { const k = n(r.text) + n(r.prompt); total += k; return k > 0; });
    count.textContent = hits.length ? `${total} in ${hits.length} turn${hits.length === 1 ? "" : "s"}` : "No matches";
    for (const r of hits.slice(0, 40)) {
      const i = r.text.search(re);
      const from = Math.max(0, i - 60);
      const snippet = i < 0 ? r.text.slice(0, 150).replace(/\s+/g, " ") + (r.text.length > 150 ? "…" : "")
        : (from > 0 ? "…" : "") + r.text.slice(from, i + q.length + 90).replace(/\s+/g, " ") + "…";
      results.append(h("button", { class: "find-hit", type: "button", onClick: () => viewResponse(r, q, caseSensitive) },
        h("span", { class: "find-hit-prompt" }, r.prompt ? marked(`You: “${r.prompt}”`, q, caseSensitive) : "Response"),
        h("span", { class: "find-hit-text" }, marked(snippet, q, caseSensitive))));
    }
  };

  const run = (dir: 1 | -1 | 0 = 0) => {
    lastQuery = input.value;
    if (mode === "conversation") { search?.clearDecorations(); void showConversation(); return; }
    results.replaceChildren();
    if (!search) { count.textContent = ""; return; }
    if (!input.value) { search.clearDecorations(); count.textContent = ""; return; }
    if (dir < 0) search.findPrevious(input.value, opts());
    else search.findNext(input.value, { ...opts(), incremental: dir === 0 });
  };

  const close = () => {
    sub?.dispose();
    search?.clearDecorations();
    bar.remove();
    focusTerm(id);
  };
  input.addEventListener("input", () => run(0));
  input.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Escape") { e.preventDefault(); close(); }
    else if (e.key === "Enter" || e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (mode === "conversation") { if (e.key === "Enter") results.querySelector<HTMLButtonElement>(".find-hit")?.click(); return; }
      run(e.shiftKey || e.key === "ArrowUp" ? -1 : 1);
    }
  });
  caseBtn.addEventListener("click", () => { caseSensitive = !caseSensitive; caseBtn.classList.toggle("on", caseSensitive); run(0); input.focus(); });
  prev.addEventListener("click", () => { run(-1); input.focus(); });
  next.addEventListener("click", () => { run(1); input.focus(); });
  closeBtn.addEventListener("click", close);

  body.append(bar);
  input.focus();
  input.select();
  if (input.value) run(0);
}
