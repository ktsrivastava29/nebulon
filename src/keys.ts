// Configurable keybindings. Combos are strings like "Mod+Shift+N" where Mod
// is Cmd on macOS and Ctrl elsewhere.

export const isMac = navigator.platform.toLowerCase().includes("mac");

export const ACTIONS = {
  palette: { label: "Command palette", combo: "Mod+Shift+P" },
  newSession: { label: "New session", combo: "Mod+Shift+N" },
  newTerminal: { label: "New terminal", combo: "Mod+Shift+T" },
  newCluster: { label: "New cluster", combo: "Mod+Shift+G" },
  templates: { label: "Templates", combo: "Mod+Shift+K" },
  settings: { label: "Settings", combo: "Mod+," },
  toggleSidebar: { label: "Toggle sidebar", combo: "Mod+Shift+B" },
  toggleChanges: { label: "Show file changes", combo: "Mod+Shift+E" },
  toggleNotes: { label: "Show notes", combo: "Mod+Shift+O" },
  sideQuestion: { label: "Side question (btw)", combo: "Mod+Shift+Y" },
  copyResponse: { label: "Copy Claude's last response", combo: "Mod+Alt+C" },
  find: { label: "Find in session", combo: "Mod+F" },
  dictate: { label: "Speak (speech to text)", combo: "Mod+Shift+D" },
  // Plain Ctrl+K deletes to the end of the line in shells and Claude, so only macOS uses ⌘K.
  clearScreen: { label: "Clear the screen", combo: navigator.platform.toLowerCase().includes("mac") ? "Mod+K" : "Mod+Alt+K" },
  importConversations: { label: "Import Claude Code conversations", combo: "Mod+Shift+H" },
  nextSession: { label: "Next session", combo: "Mod+Shift+ArrowDown" },
  prevSession: { label: "Previous session", combo: "Mod+Shift+ArrowUp" },
  toggleClusterView: { label: "Toggle cluster / focus view", combo: "Mod+Shift+L" },
  forward: { label: "Forward output", combo: "Mod+Shift+F" },
  restartSession: { label: "Restart focused session", combo: "Mod+Shift+R" },
  zoomIn: { label: "Terminal font bigger", combo: "Mod+=" },
  zoomOut: { label: "Terminal font smaller", combo: "Mod+-" },
  zoomReset: { label: "Terminal font reset", combo: "Mod+0" },
} as const;
export type ActionId = keyof typeof ACTIONS;

let overrides: Record<string, string> = {};
export function setOverrides(o: Record<string, string>) { overrides = o ?? {}; }
export function comboFor(id: ActionId): string { return overrides[id] ?? ACTIONS[id].combo; }

const norm = (k: string) => (k.length === 1 ? k.toUpperCase() : k === "+" ? "=" : k);

export function comboFromEvent(e: KeyboardEvent): string | null {
  if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return null;
  const parts: string[] = [];
  if (isMac ? e.metaKey : e.ctrlKey) parts.push("Mod");
  if (isMac && e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  parts.push(norm(e.key));
  return parts.join("+");
}

/** Action matching this key event, if any. */
export function actionFor(e: KeyboardEvent): ActionId | null {
  const c = comboFromEvent(e);
  if (!c || !c.startsWith("Mod")) return null;
  for (const id of Object.keys(ACTIONS) as ActionId[]) if (comboFor(id).toUpperCase() === c.toUpperCase()) return id;
  return null;
}

export function pretty(combo: string): string {
  return combo.split("+").map((p) => (p === "Mod" ? (isMac ? "⌘" : "Ctrl") : p === "Shift" ? (isMac ? "⇧" : "Shift") : p === "Alt" ? (isMac ? "⌥" : "Alt")
    : p === "ArrowUp" ? "↑" : p === "ArrowDown" ? "↓" : p)).join(isMac ? "" : "+");
}
