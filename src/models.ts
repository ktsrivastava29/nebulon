// Model picking and live Claude controls: a select-based model picker used by
// every form, the per-pane model menu (restarts the session on the new model
// and resumes its conversation) and quick slash commands like `/usage`.
import { api, SessionSpec } from "./api";
import { store } from "./state";
import { h, toast, errMsg, MenuItem, confirmDialog } from "./ui";
import { focusTerm, visibleText, markUsage, usageMarked } from "./terminals";

export const MODEL_PRESETS: [string, string][] = [
  ["opus", "Opus"],
  ["sonnet", "Sonnet"],
  ["haiku", "Haiku"],
  ["opusplan", "Opus plan · Sonnet build"],
];
const CUSTOM = "__custom";

/** Select with the common models plus "Custom…" for any model id Claude accepts. */
export function modelPicker(value: string | null, inheritLabel = "Inherit") {
  const known = MODEL_PRESETS.some(([v]) => v === value);
  const sel = h("select", {},
    h("option", { value: "" }, inheritLabel),
    ...MODEL_PRESETS.map(([v, l]) => h("option", { value: v, selected: v === value }, l)),
    h("option", { value: CUSTOM, selected: !!value && !known }, "Custom…"));
  if (!value) sel.value = "";
  const custom = h("input", { type: "text", value: value && !known ? value : "", placeholder: "model id, e.g. claude-sonnet-5-5", spellcheck: false });
  const wrap = h("span", { class: "model-picker" }, sel, custom);
  const sync = () => wrap.classList.toggle("custom", sel.value === CUSTOM);
  sel.addEventListener("change", () => { sync(); if (sel.value === CUSTOM) custom.focus(); });
  sync();
  return {
    el: wrap,
    get: (): string | null => (sel.value === CUSTOM ? custom.value.trim() || null : sel.value || null),
  };
}

const label = (m: string | null) => MODEL_PRESETS.find(([v]) => v === m)?.[1] ?? m ?? "Claude's default";

/** Type a slash command into a running Claude session. True if it was sent. */
export async function claudeCommand(s: SessionSpec, cmd: string): Promise<boolean> {
  const st = store.status(s.id);
  if (!st.running) { toast(`“${s.name}” is not running. Start it first.`, "warn"); return false; }
  if (st.status === "waiting") { toast(`“${s.name}” is waiting for your answer. Reply first, then try again.`, "warn"); return false; }
  if (st.status === "working") { toast(`“${s.name}” is busy. Try again when it's ready.`, "warn"); return false; }
  let sent = true;
  try {
    await api.sendText(s.id, cmd, true);
  } catch (e) { sent = false; toast(errMsg(e), "error"); }
  focusTerm(s.id);
  return sent;
}

/** True when Claude's usage panel is on screen, judged from what the terminal
 *  shows (its prompt is hidden behind the panel). */
function usagePanelVisible(id: string): boolean {
  const lines = visibleText(id).filter((l) => l.trim());
  if (!lines.length) return false;
  const promptVisible = /❯|for shortcuts/.test(lines.slice(-8).join("\n"));
  return !promptVisible && /Current (session|week)|Usage credits|What's contributing|Settings\s+Status\s+Config/.test(lines.join("\n"));
}

/** Usage button: opens `/usage`, or closes the panel if it is open. Nebulon
 *  remembers that it opened the panel (until you type), so closing doesn't
 *  depend on recognising Claude's screen. */
export async function toggleUsage(s: SessionSpec) {
  const running = store.status(s.id).running;
  if (running && (usageMarked(s.id) || usagePanelVisible(s.id))) {
    markUsage(s.id, false);
    await api.write(s.id, "\x1b").catch((e) => toast(errMsg(e), "error"));
    focusTerm(s.id);
    return;
  }
  if (await claudeCommand(s, "/usage")) markUsage(s.id, true);
}

/**
 * Pin a session to a model, then restart it with `--model` and resume the same
 * conversation. Claude's own `/model` is deliberately not used: it also saves
 * the choice as the user's global default in ~/.claude/settings.json.
 */
export async function setSessionModel(s: SessionSpec, model: string | null) {
  try {
    await api.updateSession({ ...s, model });
    await store.refresh();
    const effective = label(store.snap.resolved[s.id]?.model ?? null);
    const st = store.status(s.id);
    if (s.kind !== "claude" || !st.running) {
      toast(`${s.name}: ${effective} from the next start`, "ok");
      return;
    }
    if (st.status === "working" || st.status === "waiting") {
      const ok = await confirmDialog(`Switch ${s.name} to ${effective} now?`,
        `“${s.name}” is ${st.status === "working" ? "in the middle of a turn" : "waiting for your answer"}. Switching restarts Claude and resumes the same conversation, which interrupts it. Cancel keeps it for the next restart.`,
        "Switch now");
      if (!ok) { toast(`${s.name}: ${effective} on the next restart`, "info"); return; }
    }
    await api.restart(s.id, false);
    toast(`${s.name} → ${effective} (conversation resumed)`, "ok");
  } catch (e) { toast(errMsg(e), "error"); }
}

export function modelMenu(s: SessionSpec): MenuItem[] {
  const r = store.snap.resolved[s.id];
  const inherited = s.model ? null : r?.model ?? null;
  const tick = (on: boolean) => (on ? "✓" : "");
  return [
    { label: `Inherit${inherited ? ` (${label(inherited)} · ${r?.modelSource})` : " (Claude's default)"}`, hint: tick(!s.model), onClick: () => setSessionModel(s, null) },
    { sep: true },
    ...MODEL_PRESETS.map(([v, l]) => ({ label: l, hint: tick(s.model === v), onClick: () => setSessionModel(s, v) })),
    ...(s.model && !MODEL_PRESETS.some(([v]) => v === s.model) ? [{ label: s.model, hint: "✓" }] : []),
  ];
}

export function claudeMenu(s: SessionSpec): MenuItem[] {
  return [
    { label: "Usage & limits", icon: "gauge", hint: "/usage", onClick: () => toggleUsage(s) },
    { label: "Context window", icon: "layers", hint: "/context", onClick: () => claudeCommand(s, "/context") },
    { label: "Status", icon: "info", hint: "/status", onClick: () => claudeCommand(s, "/status") },
    { label: "Compact conversation", icon: "restart", hint: "/compact", onClick: () => claudeCommand(s, "/compact") },
  ];
}

/** Status-bar menu for the global default model. */
export function defaultModelMenu(): MenuItem[] {
  const cur = store.ws.settings.defaults.model;
  const set = async (model: string | null) => {
    const st = store.ws.settings;
    await api.updateSettings({ ...st, defaults: { ...st.defaults, model } });
    await store.refresh();
    toast(`Default model: ${label(model)}. New and restarted sessions use it unless a session, role or cluster overrides it.`, "ok", 6000);
  };
  return [
    { label: "Claude's default", hint: cur ? "" : "✓", onClick: () => set(null) },
    { sep: true },
    ...MODEL_PRESETS.map(([v, l]) => ({ label: l, hint: cur === v ? "✓" : "", onClick: () => set(v) })),
  ];
}

export { label as modelLabel };
