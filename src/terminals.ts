// One xterm.js instance per session, created lazily on first view and kept
// alive afterwards. Its DOM node is re-parented between layouts, so switching
// views never re-attaches or replays history.
import { Terminal, ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { api, Appearance } from "./api";
import { toast, errMsg } from "./ui";
import { TERMINAL_FONT_FALLBACK, DEFAULT_APPEARANCE } from "./themes";
import { actionFor, isMac } from "./keys";

interface Term {
  term: Terminal;
  fit: FitAddon;
  el: HTMLElement;
  lastSize: string;
  resizeTimer?: number;
}

const terms = new Map<string, Term>();
let appearance: Appearance = DEFAULT_APPEARANCE;
let xtheme: ITheme = {};

function options() {
  return {
    fontFamily: appearance.terminalFontFamily ? `${appearance.terminalFontFamily}, ${TERMINAL_FONT_FALLBACK}` : TERMINAL_FONT_FALLBACK,
    fontSize: appearance.terminalFontSize,
    lineHeight: appearance.terminalLineHeight,
    cursorStyle: (["block", "bar", "underline"].includes(appearance.cursorStyle) ? appearance.cursorStyle : "block") as "block" | "bar" | "underline",
    cursorBlink: appearance.cursorBlink,
    theme: xtheme,
  };
}

/** Apply appearance to existing and future terminals. */
export function configureTerminals(a: Appearance, theme: ITheme) {
  appearance = a;
  xtheme = theme;
  const o = options();
  for (const [id, t] of terms) {
    Object.assign(t.term.options, o);
    scheduleFit(id);
  }
}

export function getTerm(id: string): Term {
  let t = terms.get(id);
  if (t) return t;
  const term = new Terminal({ ...options(), scrollback: 10000, allowTransparency: false, macOptionIsMeta: true });
  const fit = new FitAddon();
  term.loadAddon(fit);
  // Links open in the system browser (http/https only, checked again in Rust).
  term.loadAddon(new WebLinksAddon((e, uri) => { e.preventDefault(); api.openUrl(uri).catch((err) => toast(errMsg(err), "warn")); }));
  const el = document.createElement("div");
  el.className = "term-host";
  term.open(el);

  term.attachCustomKeyEventHandler((e) => {
    if (e.type !== "keydown") return true;
    const k = e.key.toLowerCase();
    const copyPaste = isMac ? e.metaKey : e.ctrlKey && e.shiftKey;
    if (copyPaste && k === "c" && term.hasSelection()) {
      navigator.clipboard.writeText(term.getSelection());
      return false;
    }
    if (copyPaste && k === "v") {
      navigator.clipboard.readText().then((txt) => txt && term.paste(txt)).catch(() => {});
      return false;
    }
    // Configured app shortcuts are handled by main.ts, not sent to the shell.
    if (actionFor(e)) return false;
    return true;
  });
  // While saved history is replayed, xterm answers queries found in it
  // (cursor position, device attributes, focus). Those answers must not reach
  // the live process as input, so drop everything until replay has finished.
  let replaying = true;
  term.onData((d) => { if (!replaying) api.write(id, d).catch(() => {}); });
  term.onBinary((d) => { if (!replaying) api.write(id, d).catch(() => {}); });

  t = { term, fit, el, lastSize: "" };
  terms.set(id, t);
  api.attach(id, (bytes) => {
    if (bytes.length === 0) term.write("", () => { replaying = false; }); // end-of-history marker
    else term.write(bytes);
  }).catch((e) => { replaying = false; toast(`attach failed: ${errMsg(e)}`, "error"); });
  new ResizeObserver(() => scheduleFit(id)).observe(el);
  return t;
}

export function scheduleFit(id: string) {
  const t = terms.get(id);
  if (!t) return;
  clearTimeout(t.resizeTimer);
  t.resizeTimer = window.setTimeout(() => fitNow(id), 60);
}

function fitNow(id: string) {
  const t = terms.get(id);
  if (!t || !t.el.isConnected || t.el.clientWidth < 20 || t.el.clientHeight < 20) return;
  try { t.fit.fit(); } catch { return; }
  const size = `${t.term.cols}x${t.term.rows}`;
  if (size !== t.lastSize) {
    t.lastSize = size;
    api.resize(id, t.term.cols, t.term.rows).catch(() => {});
  }
}

export function focusTerm(id: string) { terms.get(id)?.term.focus(); }
export function selection(id: string): string { return terms.get(id)?.term.getSelection() ?? ""; }
export function clearTerm(id: string) { terms.get(id)?.term.clear(); }

export function disposeTerm(id: string) {
  const t = terms.get(id);
  if (!t) return;
  t.term.dispose();
  t.el.remove();
  terms.delete(id);
}
