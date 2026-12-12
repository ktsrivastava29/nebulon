// Theme presets + the function that applies an Appearance to the document.
//
// Adding a theme = adding one object to THEMES. See docs/THEMING.md.
import type { ITheme } from "@xterm/xterm";
import type { Appearance } from "./api";

export interface ThemeUi {
  bg: string; panel: string; panel2: string; raise: string; border: string; border2: string;
  text: string; muted: string; accent: string; accent2: string; ok: string; warn: string; danger: string; work: string;
}
export interface Theme { id: string; name: string; dark: boolean; ui: ThemeUi; term: ITheme }

const ansi = (o: Partial<ITheme>): Partial<ITheme> => o;

export const THEMES: Theme[] = [
  {
    id: "nebula", name: "Nebula", dark: true,
    ui: { bg: "#0b0a10", panel: "#111018", panel2: "#17151f", raise: "#1f1c2a", border: "#262234", border2: "#353048",
      text: "#e8e6f0", muted: "#8e89a3", accent: "#9b87f5", accent2: "#5ad1e6", ok: "#3ecf8e", warn: "#f5b544", danger: "#f2557a", work: "#6f9cff" },
    term: { background: "#0b0a10", foreground: "#e8e6f0", cursor: "#c4b5fd", selectionBackground: "#9b87f555",
      ...ansi({ black: "#1b1828", red: "#ff6b8b", green: "#4ade80", yellow: "#fbbf24", blue: "#7aa2ff", magenta: "#c084fc", cyan: "#67e8f9", white: "#d4d0e4",
        brightBlack: "#5d5775", brightRed: "#ff8fa8", brightGreen: "#86efac", brightYellow: "#fcd34d", brightBlue: "#a5c0ff", brightMagenta: "#d8b4fe", brightCyan: "#a5f3fc", brightWhite: "#ffffff" }) },
  },
  {
    id: "graphite", name: "Graphite", dark: true,
    ui: { bg: "#0f1012", panel: "#151618", panel2: "#1b1c1f", raise: "#232428", border: "#2a2c30", border2: "#3a3c42",
      text: "#e6e7ea", muted: "#8b8e96", accent: "#7c9cff", accent2: "#5ec4b6", ok: "#4cc38a", warn: "#e5a93b", danger: "#ef5b5b", work: "#6aa8ff" },
    term: { background: "#0f1012", foreground: "#e6e7ea", cursor: "#e6e7ea", selectionBackground: "#7c9cff44",
      black: "#1e1f22", red: "#ef6b6b", green: "#5ccf8f", yellow: "#e8b54a", blue: "#6aa8ff", magenta: "#b392f0", cyan: "#5ec4b6", white: "#d0d2d6",
      brightBlack: "#5c5f66", brightRed: "#ff8a8a", brightGreen: "#7ee2a8", brightYellow: "#f5cc6b", brightBlue: "#94c1ff", brightMagenta: "#cdb4ff", brightCyan: "#86ded2", brightWhite: "#ffffff" },
  },
  {
    id: "midnight", name: "Midnight", dark: true,
    ui: { bg: "#070b14", panel: "#0c1220", panel2: "#111a2b", raise: "#172236", border: "#1d2a42", border2: "#2a3b5c",
      text: "#dfe7f5", muted: "#7f8ba3", accent: "#4f8cff", accent2: "#38d1c8", ok: "#34c98b", warn: "#f0b43c", danger: "#f0566b", work: "#5aa0ff" },
    term: { background: "#070b14", foreground: "#dfe7f5", cursor: "#8ab4ff", selectionBackground: "#4f8cff44",
      black: "#111a2b", red: "#f26d7f", green: "#46d39a", yellow: "#f2c14e", blue: "#5aa0ff", magenta: "#a78bfa", cyan: "#38d1c8", white: "#cdd6e6",
      brightBlack: "#4a5878", brightRed: "#ff8b9b", brightGreen: "#6fe3b3", brightYellow: "#f8d477", brightBlue: "#8abcff", brightMagenta: "#c4b5fd", brightCyan: "#6ee6df", brightWhite: "#ffffff" },
  },
  {
    id: "ember", name: "Ember", dark: true,
    ui: { bg: "#100c0a", panel: "#16110e", panel2: "#1d1713", raise: "#261e18", border: "#2e241d", border2: "#40332a",
      text: "#efe6df", muted: "#a08f82", accent: "#ff8a4c", accent2: "#e8c35a", ok: "#7ccf6e", warn: "#f2b13d", danger: "#f05a4f", work: "#f5a35c" },
    term: { background: "#100c0a", foreground: "#efe6df", cursor: "#ffb07c", selectionBackground: "#ff8a4c44",
      black: "#1d1713", red: "#f2665c", green: "#8fd67f", yellow: "#efc35e", blue: "#79a8e8", magenta: "#d79ad9", cyan: "#7fcfc4", white: "#ddd2c9",
      brightBlack: "#6b5a4e", brightRed: "#ff8a80", brightGreen: "#a9e69b", brightYellow: "#f8d684", brightBlue: "#9fc2f2", brightMagenta: "#e8b8ea", brightCyan: "#a2e2d9", brightWhite: "#ffffff" },
  },
  {
    id: "daylight", name: "Daylight", dark: false,
    ui: { bg: "#ffffff", panel: "#f6f6f8", panel2: "#efeff3", raise: "#e7e7ee", border: "#e1e1e8", border2: "#cfcfd9",
      text: "#1d1c23", muted: "#6b6979", accent: "#6d4ee8", accent2: "#0e8fa8", ok: "#12985f", warn: "#b7790b", danger: "#d2334f", work: "#2f6fe4" },
    term: { background: "#ffffff", foreground: "#1d1c23", cursor: "#6d4ee8", cursorAccent: "#ffffff", selectionBackground: "#6d4ee833",
      black: "#1d1c23", red: "#c8283f", green: "#0f8a52", yellow: "#a06a00", blue: "#2a62d4", magenta: "#8a3fd1", cyan: "#0a7f96", white: "#d8d8e0",
      brightBlack: "#6b6979", brightRed: "#e0425a", brightGreen: "#18a565", brightYellow: "#c08a10", brightBlue: "#4a7fe8", brightMagenta: "#a35ee6", brightCyan: "#1597b0", brightWhite: "#f6f6f8" },
  },
  {
    id: "contrast", name: "High contrast", dark: true,
    ui: { bg: "#000000", panel: "#0a0a0a", panel2: "#141414", raise: "#1f1f1f", border: "#5a5a5a", border2: "#8a8a8a",
      text: "#ffffff", muted: "#c8c8c8", accent: "#ffd400", accent2: "#00e5ff", ok: "#00ff7f", warn: "#ffb000", danger: "#ff3b5c", work: "#4da3ff" },
    term: { background: "#000000", foreground: "#ffffff", cursor: "#ffd400", selectionBackground: "#ffd40066",
      black: "#000000", red: "#ff4d4d", green: "#00ff7f", yellow: "#ffd400", blue: "#4da3ff", magenta: "#ff6bff", cyan: "#00e5ff", white: "#ffffff",
      brightBlack: "#8a8a8a", brightRed: "#ff8080", brightGreen: "#80ffbf", brightYellow: "#ffe866", brightBlue: "#99caff", brightMagenta: "#ffb3ff", brightCyan: "#80f2ff", brightWhite: "#ffffff" },
  },
];

export const DEFAULT_APPEARANCE: Appearance = {
  theme: "nebula", accent: null, density: "comfortable", uiFontSize: 13, uiFontFamily: null,
  terminalFontFamily: null, terminalFontSize: 13, terminalLineHeight: 1.15, cursorStyle: "block", cursorBlink: true,
  sidebarPosition: "left", paneGap: 6, cornerRadius: 8, showLegend: true, showStatusBar: true,
  showRoleChip: true, showModelChip: true, showModeChip: true, showCwd: true, reduceMotion: false, customCss: "",
};

export const TERMINAL_FONT_FALLBACK = '"JetBrains Mono", "Cascadia Mono", "Cascadia Code", "SF Mono", Menlo, Consolas, "DejaVu Sans Mono", monospace';
export const UI_FONT_FALLBACK = '-apple-system, BlinkMacSystemFont, "Segoe UI Variable Text", "Segoe UI", Inter, Roboto, Ubuntu, Cantarell, sans-serif';

export function themeById(id: string): Theme {
  return THEMES.find((t) => t.id === id) ?? THEMES[0];
}

const isHex = (s: string | null | undefined): s is string => !!s && /^#[0-9a-f]{6}$/i.test(s);
const DENSITY: Record<string, [number, number, number]> = { compact: [24, 4, 30], comfortable: [28, 6, 34], spacious: [32, 8, 40] };

/** Apply an appearance to the document and return the matching xterm theme. */
export function applyAppearance(a: Appearance): ITheme {
  const t = themeById(a.theme);
  const ui = { ...t.ui, ...(isHex(a.accent) ? { accent: a.accent } : {}) };
  const r = document.documentElement;
  for (const [k, v] of Object.entries(ui)) r.style.setProperty(`--${k === "panel2" ? "panel2" : k}`, v);
  const [row, pad, head] = DENSITY[a.density] ?? DENSITY.comfortable;
  r.style.setProperty("--row-h", `${row}px`);
  r.style.setProperty("--pad", `${pad}px`);
  r.style.setProperty("--head-h", `${head}px`);
  r.style.setProperty("--ui-size", `${clamp(a.uiFontSize, 10, 20)}px`);
  r.style.setProperty("--font", a.uiFontFamily ? `${a.uiFontFamily}, ${UI_FONT_FALLBACK}` : UI_FONT_FALLBACK);
  r.style.setProperty("--mono", a.terminalFontFamily ? `${a.terminalFontFamily}, ${TERMINAL_FONT_FALLBACK}` : TERMINAL_FONT_FALLBACK);
  r.style.setProperty("--gap", `${clamp(a.paneGap, 0, 24)}px`);
  r.style.setProperty("--radius", `${clamp(a.cornerRadius, 0, 16)}px`);
  r.style.colorScheme = t.dark ? "dark" : "light";
  r.dataset.theme = t.id;
  r.dataset.sidebar = a.sidebarPosition === "right" ? "right" : "left";
  r.dataset.motion = a.reduceMotion ? "reduce" : "full";
  r.dataset.legend = a.showLegend ? "on" : "off";
  let style = document.getElementById("custom-css") as HTMLStyleElement | null;
  if (!style) { style = document.createElement("style"); style.id = "custom-css"; document.head.append(style); }
  style.textContent = a.customCss ?? "";
  return {
    ...t.term,
    cursor: isHex(a.accent) && t.dark ? a.accent : t.term.cursor,
    cursorAccent: t.term.cursorAccent ?? t.term.background,
  };
}

const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, Number(v) || lo));
