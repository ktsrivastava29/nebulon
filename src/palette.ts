// Command palette: fuzzy jump to any session/cluster or run any action.
import { store } from "./state";
import { h } from "./ui";
import { icon } from "./icons";
import { ACTIONS, ActionId, comboFor, pretty } from "./keys";
import { THEMES } from "./themes";
import { api } from "./api";
import { checkForUpdates } from "./update";

type Item = { label: string; detail?: string; icon: string; hint?: string; run: () => unknown };

let handlers: Partial<Record<ActionId, () => unknown>> = {};
export function registerActions(h: Partial<Record<ActionId, () => unknown>>) { handlers = h; }
export function runAction(id: ActionId) { handlers[id]?.(); }

function score(q: string, text: string): number {
  if (!q) return 1;
  const t = text.toLowerCase();
  const i = t.indexOf(q);
  if (i >= 0) return 100 - i;
  let ti = 0, s = 0;
  for (const ch of q) {
    const f = t.indexOf(ch, ti);
    if (f < 0) return 0;
    s += f === ti ? 3 : 1;
    ti = f + 1;
  }
  return s;
}

function items(): Item[] {
  const out: Item[] = [];
  for (const s of store.ws.sessions) {
    const gid = store.groupOf(s);
    const c = [gid ? store.group(gid)?.name : undefined, s.clusterId ? store.cluster(s.clusterId)?.name : undefined].filter(Boolean).join(" › ") || undefined;
    out.push({ label: s.name, detail: [c, s.role, store.status(s.id).status].filter(Boolean).join(" · "), icon: s.kind === "shell" ? "terminal" : "bolt", run: () => store.setView({ kind: "session", id: s.id }) });
  }
  for (const g of store.ws.groups ?? []) out.push({ label: g.name, detail: `group · ${store.sessionsInGroup(g.id).length} sessions`, icon: "folder", run: () => store.setView({ kind: "group", id: g.id }) });
  for (const c of store.ws.clusters) out.push({ label: c.name, detail: `cluster · ${store.sessionsIn(c.id).length} sessions`, icon: "cluster", run: () => store.setView({ kind: "cluster", id: c.id }) });
  for (const id of Object.keys(ACTIONS) as ActionId[]) {
    if (id === "palette") continue;
    out.push({ label: ACTIONS[id].label, detail: "action", icon: "command", hint: pretty(comboFor(id)), run: () => runAction(id) });
  }
  out.push({ label: "Check for updates", detail: "action", icon: "update", run: () => checkForUpdates() });
  for (const t of THEMES) {
    out.push({ label: `Theme: ${t.name}`, detail: "appearance", icon: "palette", run: () => {
      const s = structuredClone(store.ws.settings);
      s.appearance.theme = t.id;
      api.updateSettings(s).then(() => store.refresh());
    } });
  }
  return out;
}

export function openPalette() {
  if (document.querySelector(".palette")) return;
  const all = items();
  const input = h("input", { type: "text", placeholder: "Jump to a session, cluster or action…", spellcheck: false });
  const list = h("div", { class: "palette-list" });
  let sel = 0;
  let shown: Item[] = [];
  const close = () => back.remove();
  const render = () => {
    const q = input.value.trim().toLowerCase();
    shown = all.map((it) => ({ it, s: score(q, `${it.label} ${it.detail ?? ""}`) })).filter((x) => x.s > 0).sort((a, b) => b.s - a.s).slice(0, 50).map((x) => x.it);
    sel = Math.min(sel, Math.max(0, shown.length - 1));
    list.replaceChildren(...shown.map((it, i) => {
      const row = h("div", { class: `palette-item${i === sel ? " sel" : ""}`, onMousemove: () => { if (sel !== i) { sel = i; render(); } }, onClick: () => { close(); it.run(); } },
        icon(it.icon, 15), h("span", { class: "pl-label" }, it.label), h("span", { class: "pl-detail" }, it.detail ?? ""), it.hint ? h("kbd", {}, it.hint) : null);
      return row;
    }), ...(shown.length ? [] : [h("div", { class: "palette-empty" }, "No matches")]));
    list.querySelector(".sel")?.scrollIntoView({ block: "nearest" });
  };
  input.addEventListener("input", () => { sel = 0; render(); });
  input.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") { sel = Math.min(sel + 1, shown.length - 1); render(); e.preventDefault(); }
    else if (e.key === "ArrowUp") { sel = Math.max(sel - 1, 0); render(); e.preventDefault(); }
    else if (e.key === "Enter") { const it = shown[sel]; close(); it?.run(); }
    else if (e.key === "Escape") close();
    e.stopPropagation();
  });
  const back = h("div", { class: "backdrop palette-backdrop", onMousedown: (e: Event) => { if (e.target === back) close(); } },
    h("div", { class: "palette" }, h("div", { class: "palette-input" }, icon("search", 16), input), list));
  document.body.append(back);
  render();
  input.focus();
}
