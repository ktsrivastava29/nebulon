// One xterm.js instance per session, created lazily on first view and kept
// alive afterwards. Its DOM node is re-parented between layouts, so switching
// views never re-attaches or replays history.
import { Terminal, ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { SearchAddon } from "@xterm/addon-search";
import { WebglAddon } from "@xterm/addon-webgl";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { api, Appearance } from "./api";
import { toast, errMsg } from "./ui";
import { TERMINAL_FONT_FALLBACK, DEFAULT_APPEARANCE } from "./themes";
import { actionFor, isMac } from "./keys";
import { openLink } from "./links";
import { store } from "./state";

interface Term {
  term: Terminal;
  fit: FitAddon;
  search: SearchAddon;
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
  const term = new Terminal({
    ...options(), scrollback: scrollbackLines(), allowTransparency: false, macOptionIsMeta: true,
    // When a program uses the mouse (Claude Code does), holding Option (macOS)
    // or Shift (elsewhere) while dragging still selects text.
    macOptionClickForcesSelection: true,
    // Needed for find (Ctrl+F) to highlight every match.
    allowProposedApi: true,
    // Real hyperlinks (OSC 8), which Claude Code prints. xterm's default asks
    // with confirm() and calls window.open, which Nebulon blocks, so clicks did nothing.
    linkHandler: { activate: (e, uri) => { e.preventDefault(); void openLink(uri); }, allowNonHttpProtocols: false },
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  const search = new SearchAddon();
  term.loadAddon(search);
  // Links open in the system browser (http/https only, checked again in Rust).
  term.loadAddon(new WebLinksAddon((e, uri) => { e.preventDefault(); void openLink(uri); }));
  const el = document.createElement("div");
  el.className = "term-host";
  term.open(el);
  // Emoji and other wide characters take the right number of cells.
  term.loadAddon(new Unicode11Addon());
  term.unicode.activeVersion = "11";
  // Draw with the GPU; fall back to the normal renderer if WebGL is missing or lost.
  if (store.ws.settings.gpuRendering !== false) {
    try {
      const gl = new WebglAddon();
      gl.onContextLoss(() => gl.dispose());
      term.loadAddon(gl);
    } catch { /* no WebGL: the DOM renderer keeps working */ }
  }
  registerFileLinks(id, term);

  term.attachCustomKeyEventHandler((e) => {
    // Shift+Enter: a new line instead of sending (Settings → General → Behavior).
    // Terminals send Enter and Shift+Enter alike, so send what each program
    // reads as "new line": ESC+Enter for Claude (its Alt+Enter) and for
    // zsh/fish; on Windows shells a real Shift+Enter key event in ConPTY's
    // win32-input-mode, which PowerShell treats as "add line".
    if (e.key === "Enter" && e.shiftKey && !e.ctrlKey && !e.altKey && !e.metaKey && store.ws.settings.shiftEnterNewline !== false) {
      if (e.type === "keydown" && !replaying) {
        const winShell = store.snap.platform.os === "windows" && store.session(id)?.kind !== "claude";
        api.write(id, winShell ? "\x1b[13;28;13;1;16;1_\x1b[13;28;13;0;16;1_" : "\x1b\r").catch(() => {});
      }
      return false; // also keeps xterm from sending its own Enter
    }
    if (e.type !== "keydown") return true;
    const k = e.key.toLowerCase();
    const copyPaste = isMac ? e.metaKey : e.ctrlKey && e.shiftKey;
    if (copyPaste && k === "c" && term.hasSelection()) {
      navigator.clipboard.writeText(term.getSelection());
      return false;
    }
    // macOS: Cmd+V is left to the browser's own paste event, which is instant.
    // (Reading the clipboard from script makes WebKit stop and ask first.)
    // The paste listener below picks images out of that event.
    if (isMac && copyPaste && k === "v") return true;
    // Windows/Linux: Ctrl+V / Ctrl+Shift+V. An image on the clipboard is saved
    // and its path typed in. Otherwise Ctrl+Shift+V pastes text and plain
    // Ctrl+V reaches the program as before.
    const plainCtrlV = !isMac && e.ctrlKey && !e.shiftKey && !e.altKey && k === "v";
    if ((copyPaste && k === "v") || plainCtrlV) {
      void (async () => {
        const img = await clipboardImage();
        if (img) return insertFiles(id, [img]);
        if (plainCtrlV) { if (!replaying) api.write(id, "\x16").catch(() => {}); return; }
        const txt = await navigator.clipboard.readText().catch(() => "");
        if (txt) term.paste(txt);
      })();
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
  term.onData((d) => {
    if (replaying) return;
    // Typing (not mouse reports, which Claude gets on every move) means the
    // usage panel may have been closed or left behind.
    if (!/^\x1b\[(<|M)/.test(d)) usageOpen.delete(id);
    api.write(id, d).catch(() => {});
  });
  term.onBinary((d) => { if (!replaying) api.write(id, d).catch(() => {}); });

  // Pasted images and dropped files go to the prompt as file paths.
  el.addEventListener("paste", (e) => {
    const cd = e.clipboardData;
    const files = cd?.files?.length ? [...cd.files]
      : [...(cd?.items ?? [])].filter((i) => i.kind === "file").map((i) => i.getAsFile()).filter((f): f is File => !!f);
    if (!files.length) return;
    e.preventDefault();
    e.stopPropagation();
    void insertFiles(id, files);
  }, true);
  const hasFiles = (e: DragEvent) => !!e.dataTransfer?.types.includes("Files");
  const pane = () => el.closest(".pane");
  el.addEventListener("dragover", (e) => { if (!hasFiles(e)) return; e.preventDefault(); e.dataTransfer!.dropEffect = "copy"; pane()?.classList.add("file-drop"); });
  el.addEventListener("dragleave", () => pane()?.classList.remove("file-drop"));
  el.addEventListener("drop", (e) => {
    pane()?.classList.remove("file-drop");
    if (!hasFiles(e)) return;
    e.preventDefault();
    void insertFiles(id, [...e.dataTransfer!.files]);
  });

  // Claude Code often turns on mouse tracking while still on the normal screen.
  // xterm would then send the wheel to Claude, which can't scroll the
  // terminal's history, so the output looked stuck. On the normal screen the
  // wheel always scrolls history; on the alternate (fullscreen) screen Claude
  // scrolls itself, so it still gets the wheel there.
  let wheelRest = 0;
  term.attachCustomWheelEventHandler((e) => {
    if (term.modes.mouseTrackingMode === "none" || term.buffer.active.type !== "normal" || e.ctrlKey) return true;
    const rowPx = rowHeight(term);
    const px = e.deltaMode === 1 ? e.deltaY * rowPx : e.deltaMode === 2 ? e.deltaY * rowPx * term.rows : e.deltaY;
    wheelRest += px / rowPx;
    const lines = Math.trunc(wheelRest);
    if (lines) { wheelRest -= lines; term.scrollLines(lines); }
    e.preventDefault();
    return false;
  });

  // Native selection while a program uses the mouse (Claude's full-screen
  // mode selects by itself on a plain drag; see OSC 52 below). macOS: xterm
  // only accepts Option+drag, so Shift+drag (what people try first) becomes it.
  const mouseApp = () => term.modes.mouseTrackingMode !== "none";
  el.addEventListener("mousedown", (e) => {
    if (!isMac || !e.isTrusted || e.button !== 0 || !e.shiftKey || e.altKey || !mouseApp()) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    e.target?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true, composed: true, view: window, detail: e.detail,
      screenX: e.screenX, screenY: e.screenY, clientX: e.clientX, clientY: e.clientY, button: 0, buttons: e.buttons, altKey: true, shiftKey: false, metaKey: e.metaKey, ctrlKey: e.ctrlKey }));
  }, true);
  // Click to move the cursor on the line you're typing. Programs that use the
  // mouse (Claude's full-screen mode) place the cursor themselves; for the
  // rest (shells, Claude's normal mode) a plain click on the input line is
  // turned into ←/→ presses, like iTerm and VS Code do.
  let clickFrom: { x: number; y: number } | null = null;
  el.addEventListener("mousedown", (e) => {
    clickFrom = e.button === 0 && !e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey && !mouseApp() ? { x: e.clientX, y: e.clientY } : null;
  }, true);
  el.addEventListener("mouseup", (e) => {
    const from = clickFrom;
    clickFrom = null;
    if (!from || e.button !== 0 || replaying || mouseApp() || store.ws.settings.clickToMoveCursor === false) return;
    if (Math.hypot(e.clientX - from.x, e.clientY - from.y) > 4 || term.hasSelection()) return; // a drag or selection
    const buf = term.buffer.active;
    if (buf.type !== "normal" || buf.viewportY !== buf.baseY) return; // scrolled back: not the input line
    const screen = term.element?.querySelector(".xterm-screen") as HTMLElement | null;
    if (!screen) return;
    const r = screen.getBoundingClientRect();
    const col = Math.floor((e.clientX - r.left) / (r.width / term.cols));
    const row = Math.floor((e.clientY - r.top) / (r.height / term.rows));
    if (col < 0 || row < 0 || col >= term.cols || row >= term.rows) return;
    const cy = buf.cursorY, cx = buf.cursorX;
    // Only within the logical line holding the cursor (soft-wrapped rows count).
    const lineOf = (y: number) => buf.getLine(buf.baseY + y);
    let top = cy, bottom = cy;
    while (top > 0 && lineOf(top)?.isWrapped) top--;
    while (bottom + 1 < term.rows && lineOf(bottom + 1)?.isWrapped) bottom++;
    if (row < top || row > bottom) return;
    // Don't move past the end of what's typed.
    const text = (y: number) => lineOf(y)?.translateToString(true) ?? "";
    const lastCol = row === bottom ? Math.max(text(row).length, row === cy ? cx : 0) : term.cols;
    const target = Math.min(col, lastCol);
    const delta = (row - cy) * term.cols + (target - cx);
    if (!delta || Math.abs(delta) > 2000) return;
    const key = term.modes.applicationCursorKeysMode ? (delta > 0 ? "\x1bOC" : "\x1bOD") : (delta > 0 ? "\x1b[C" : "\x1b[D");
    api.write(id, key.repeat(Math.abs(delta))).catch(() => {});
  });

  // Copy on select (Settings → General → Copying): copy once the selection settles.
  let selTimer = 0;
  term.onSelectionChange(() => {
    if (!store.ws.settings.copyOnSelect) return;
    clearTimeout(selTimer);
    selTimer = window.setTimeout(() => {
      const text = term.getSelection();
      if (text.trim()) navigator.clipboard.writeText(text).catch(() => {});
    }, 250);
  });

  // OSC 52 "set clipboard": Claude Code copies what you drag-select this way.
  // Writes only (a "?" read request is ignored), capped, and never from saved
  // history being replayed.
  term.parser.registerOscHandler(52, (data) => {
    if (replaying) return true;
    const b64 = data.slice(data.indexOf(";") + 1);
    if (!b64 || b64 === "?" || b64.length > 4 * 1024 * 1024) return true;
    try {
      const text = new TextDecoder().decode(Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)));
      if (text) navigator.clipboard.writeText(text).catch(() => {});
    } catch { /* not base64 */ }
    return true;
  });

  t = { term, fit, search, el, lastSize: "" };
  terms.set(id, t);
  api.attach(id, (bytes) => {
    if (bytes.length === 0) term.write("", () => { replaying = false; }); // end-of-history marker
    else term.write(bytes);
  }).catch((e) => { replaying = false; toast(`attach failed: ${errMsg(e)}`, "error"); });
  new ResizeObserver(() => scheduleFit(id)).observe(el);
  return t;
}

/** Type file paths into a session's prompt (quoted when needed). Claude Code
 *  reads them; image paths become attached images. */
/** Type text into a session's prompt as a paste (never runs it by itself). */
export function pasteText(id: string, text: string) {
  const t = terms.get(id);
  if (!t || !text) return;
  t.term.paste(text);
  t.term.focus();
}

export function insertPaths(id: string, paths: string[]) {
  const t = terms.get(id);
  if (!t || !paths.length) return;
  const q = (p: string) => (/[\s"'&()\[\]{};$`!]/.test(p) ? `"${p.replace(/"/g, '\\"')}"` : p);
  t.term.paste(paths.map(q).join(" ") + " ");
  t.term.focus();
}

/** An image on the system clipboard, if there is one. */
async function clipboardImage(): Promise<File | null> {
  try {
    for (const item of await navigator.clipboard.read()) {
      const type = item.types.find((t) => t.startsWith("image/"));
      if (type) return new File([await item.getType(type)], `pasted-${Date.now()}.${type.split("/")[1].replace(/[^a-z0-9]/gi, "") || "png"}`, { type });
    }
  } catch { /* no permission or nothing readable */ }
  return null;
}

/** Save pasted/dropped files (the webview has no path for them) and insert their paths. */
async function insertFiles(id: string, files: File[]) {
  const paths: string[] = [];
  for (const f of files) {
    try {
      const name = f.name || `pasted-${Date.now()}.${(f.type.split("/")[1] || "bin").replace(/[^a-z0-9]/gi, "")}`;
      paths.push(await api.saveAttachment(name, Array.from(new Uint8Array(await f.arrayBuffer()))));
    } catch (e) { toast(`${f.name || "file"}: ${errMsg(e)}`, "error"); }
  }
  insertPaths(id, paths);
}

function rowHeight(term: Terminal): number {
  const screen = term.element?.querySelector(".xterm-screen") as HTMLElement | null;
  const h = screen && term.rows ? screen.clientHeight / term.rows : 0;
  return h > 1 ? h : Math.max(8, term.options.fontSize ?? 13) * (term.options.lineHeight ?? 1) * 1.2;
}

/** After a terminal's element is moved to another layout, the browser resets
 *  its scroll position to 0 but xterm still thinks it's where it was, so the
 *  next wheel jumped to the top. Nudge xterm so it puts the position back. */
export function resyncScroll(id: string) {
  const t = terms.get(id);
  if (!t || !t.el.isConnected) return;
  const buf = t.term.buffer.active;
  if (buf.baseY === 0) return; // nothing to scroll
  const y = buf.viewportY;
  t.term.scrollToLine(y > 0 ? y - 1 : y + 1);
  t.term.scrollToLine(y);
}

function scrollbackLines(): number {
  const n = Number(store.ws.settings.scrollbackLines ?? 10000);
  return Number.isFinite(n) ? Math.max(1000, Math.min(200000, Math.round(n))) : 10000;
}

/** Apply settings that live terminals can change on the fly. */
export function applyTerminalSettings() {
  const lines = scrollbackLines();
  for (const t of terms.values()) if (t.term.options.scrollback !== lines) t.term.options.scrollback = lines;
}

/** All text a terminal holds (scrollback and screen). */
export function terminalText(id: string): string {
  const t = terms.get(id);
  if (!t) return "";
  const buf = t.term.buffer.active;
  const out: string[] = [];
  for (let y = 0; y < buf.length; y++) {
    const line = buf.getLine(y);
    if (!line) continue;
    const s = line.translateToString(true);
    if (line.isWrapped && out.length) out[out.length - 1] += s; else out.push(s);
  }
  while (out.length && !out[out.length - 1].trim()) out.pop();
  return out.join("\n") + "\n";
}

// File paths in output: "src/views.ts:42", "C:\\x\\y.rs:10:5", "~/notes.md".
// Ctrl+click (⌘+click on macOS) opens the file in the editor at that line.
// Only paths that exist (relative to the session's folder) become links.
const PATH_RE = /(?<![\w/\\.:@-])((?:[A-Za-z]:[\\/]|~[\\/]|\.{1,2}[\\/]|\/)?(?:[\w.@+-]+[\\/])*[\w@+-][\w.@+-]*\.[A-Za-z][A-Za-z0-9]{0,7})(?::(\d+))?(?::(\d+))?/g;
const existsCache = new Map<string, { ok: boolean; at: number }>();

/** The file path (and line/col) at a cell of a buffer line, if any. */
function pathAt(text: string, col: number): { path: string; line: number | null; col: number | null } | null {
  for (const m of text.matchAll(PATH_RE)) {
    const start = m.index ?? 0;
    if (col < start || col >= start + m[0].length) continue;
    if (text.slice(Math.max(0, start - 3), start).endsWith("://")) return null;
    return { path: m[1], line: m[2] ? Number(m[2]) : null, col: m[3] ? Number(m[3]) : null };
  }
  return null;
}

function registerFileLinks(id: string, term: Terminal) {
  // Ctrl+click (⌘+click on macOS) a path to open it in the editor.
  term.element?.addEventListener("mouseup", (e) => {
    if (e.button !== 0 || !(isMac ? e.metaKey : e.ctrlKey)) return;
    const screen = term.element?.querySelector(".xterm-screen") as HTMLElement | null;
    if (!screen) return;
    const r = screen.getBoundingClientRect();
    const col = Math.floor((e.clientX - r.left) / (r.width / term.cols));
    const row = Math.floor((e.clientY - r.top) / (r.height / term.rows));
    if (col < 0 || row < 0 || col >= term.cols || row >= term.rows) return;
    const buf = term.buffer.active;
    const text = buf.getLine(buf.viewportY + row)?.translateToString(true) ?? "";
    const hit = pathAt(text, col);
    if (!hit) return;
    e.preventDefault();
    api.openPath(id, hit.path, hit.line, hit.col).catch((err) => toast(errMsg(err), "warn"));
  }, true);

  term.registerLinkProvider({
    provideLinks(y, callback) {
      const line = term.buffer.active.getLine(y - 1)?.translateToString(true) ?? "";
      const found = [...line.matchAll(PATH_RE)].filter((m) => !line.slice(Math.max(0, (m.index ?? 0) - 3), m.index).endsWith("://")).slice(0, 20);
      if (!found.length) { callback(undefined); return; }
      const now = Date.now();
      const unknown = [...new Set(found.map((m) => m[1]).filter((p) => { const c = existsCache.get(id + "\0" + p); return !c || now - c.at > 30000; }))];
      const build = () => callback(found.filter((m) => existsCache.get(id + "\0" + m[1])?.ok).map((m) => {
        const start = (m.index ?? 0) + 1;
        return {
          range: { start: { x: start, y }, end: { x: start + m[0].length - 1, y } },
          text: m[0],
          decorations: { underline: true, pointerCursor: true },
          // Opening is done by the Ctrl/⌘+click listener below, which reads the
          // text under the pointer itself (xterm only activates a link that
          // it had already looked up before the click).
          activate: () => {},
        };
      }));
      if (!unknown.length) { build(); return; }
      api.existingPaths(id, unknown).then((oks) => {
        unknown.forEach((p, i) => existsCache.set(id + "\0" + p, { ok: !!oks[i], at: now }));
        build();
      }).catch(() => callback(undefined));
    },
  });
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

export function getSearch(id: string): SearchAddon | undefined { return terms.get(id)?.search; }

/** The rows the terminal shows right now, as text. */
export function visibleText(id: string): string[] {
  const t = terms.get(id);
  if (!t) return [];
  const buf = t.term.buffer.active;
  const out: string[] = [];
  for (let y = 0; y < t.term.rows; y++) out.push(buf.getLine(buf.viewportY + y)?.translateToString(true) ?? "");
  return out;
}

// Sessions where Nebulon opened Claude's usage panel and you haven't typed
// since, so the usage button knows to close it.
const usageOpen = new Set<string>();
export const markUsage = (id: string, open: boolean) => { if (open) usageOpen.add(id); else usageOpen.delete(id); };
export const usageMarked = (id: string) => usageOpen.has(id);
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
