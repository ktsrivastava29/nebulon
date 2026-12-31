import "@xterm/xterm/css/xterm.css";
import "./styles.css";
import { api } from "./api";
import { store } from "./state";
import { h, toast, errMsg } from "./ui";
import { renderSidebar, newClusterPrompt } from "./sidebar";
import { renderMain, refreshPaneChrome, viewKey, focusTerm, renderStatusBar } from "./views";
import { newSessionDialog, forwardDialog, templatesDialog } from "./dialogs";
import { settingsDialog } from "./settings";
import { configureTerminals, clearTerm, applyTerminalSettings } from "./terminals";
import { applyAppearance, DEFAULT_APPEARANCE } from "./themes";
import { actionFor, setOverrides } from "./keys";
import { openPalette, registerActions, runAction } from "./palette";
import { initChanges, render as renderChanges, toggleChanges } from "./changes";
import { initNotes, toggleNotes } from "./notes";
import { importConversations, watchOutside } from "./adopt";
import { watchUpdates } from "./update";
import { initFocus, appFocused } from "./osnotify";
import { initBtw, renderBtw, toggleBtw, isOpen as btwOpen } from "./btw";
import { copyLastResponse } from "./copyresp";
import { openFind } from "./search";
import { initDictation, toggleDictation } from "./dictation";

// Never open in-app popup windows; links go through api.openUrl instead.
window.open = () => null;

async function boot() {
  const app = document.getElementById("app")!;
  try {
    await store.init();
  } catch (e) {
    app.replaceChildren(h("div", { class: "welcome" }, h("h2", {}, "Nebulon failed to start"), h("pre", {}, errMsg(e))));
    return;
  }

  const sidebar = h("aside", { id: "sidebar" });
  const resizer = h("div", { id: "resizer", title: "Drag to resize · double-click to hide" });
  const main = h("main", { id: "main" });
  const statusbar = h("footer", { id: "statusbar" });
  const changesResizer = h("div", { id: "changes-resizer", title: "Drag to resize" });
  const changes = h("aside", { id: "changes" });
  const notesResizer = h("div", { id: "notes-resizer", title: "Drag to resize" });
  const notesEl = h("aside", { id: "notes" });
  const btwEl = h("aside", { id: "btw" });
  const shell = h("div", { id: "shell" }, sidebar, resizer, main, changesResizer, changes, notesResizer, notesEl, btwEl);
  app.replaceChildren(shell, statusbar);

  const appearance = () => ({ ...DEFAULT_APPEARANCE, ...(store.ws.settings.appearance ?? {}) });
  let lastAppearance = "";
  const syncAppearance = () => {
    const a = appearance();
    const key = JSON.stringify(a);
    if (key === lastAppearance) return;
    lastAppearance = key;
    configureTerminals(a, applyAppearance(a));
  };

  const applySidebar = () => {
    const ui = store.ws.ui;
    sidebar.style.width = `${ui.sidebarWidth}px`;
    app.classList.toggle("sidebar-hidden", ui.sidebarHidden);
    app.classList.toggle("changes-open", !!ui.changesOpen);
    changes.style.width = `${ui.changesWidth ?? 340}px`;
    app.classList.toggle("notes-open", !!ui.notesOpen);
    notesEl.style.width = `${ui.notesWidth ?? 320}px`;
    app.classList.toggle("btw-open", btwOpen());
  };

  let lastKey = "";
  const render = () => {
    setOverrides(store.ws.settings.keybindings ?? {});
    applyTerminalSettings();
    syncAppearance();
    applySidebar();
    renderSidebar(sidebar);
    const key = viewKey();
    if (key !== lastKey) {
      lastKey = key;
      renderMain(main);
      const v = store.ws.ui.view;
      if (v?.kind === "session") setTimeout(() => focusTerm(v.id), 30);
      else if (store.focused && store.visibleSessions().includes(store.focused)) { const f = store.focused; setTimeout(() => focusTerm(f), 30); }
    } else {
      refreshPaneChrome();
    }
    statusbar.classList.toggle("hidden", !appearance().showStatusBar);
    if (appearance().showStatusBar) renderStatusBar(statusbar);
    renderChanges();
    renderBtw();
    const n = store.attention.size;
    document.title = n ? `Nebulon (${n})` : "Nebulon";
  };
  store.on(render);
  initChanges(changes, () => refreshPaneChrome());
  watchOutside(() => render());
  watchUpdates(() => render());
  initDictation(() => refreshPaneChrome());
  api.onResponseCopied((id, lines) => {
    const s = store.session(id);
    toast(`Copied ${s ? s.name + "'s" : "Claude's"} answer (${lines} line${lines === 1 ? "" : "s"})`, "ok", 3000);
  }).catch(() => {});
  initBtw(btwEl, () => { applySidebar(); refreshPaneChrome(); });
  initNotes(notesEl, () => { applySidebar(); renderStatusBar(statusbar); });

  // Notes panel resize (right edge, like Changes).
  notesResizer.addEventListener("mousedown", (e) => {
    e.preventDefault();
    const startX = e.clientX, startW = store.ws.ui.notesWidth ?? 320;
    const move = (ev: MouseEvent) => {
      store.ws.ui.notesWidth = Math.max(220, Math.min(720, startW - (ev.clientX - startX)));
      applySidebar();
    };
    const up = () => {
      document.removeEventListener("mousemove", move);
      document.removeEventListener("mouseup", up);
      store.saveUi();
    };
    document.addEventListener("mousemove", move);
    document.addEventListener("mouseup", up);
  });

  // Changes panel resize (it sits on the right edge).
  changesResizer.addEventListener("mousedown", (e) => {
    e.preventDefault();
    const startX = e.clientX, startW = store.ws.ui.changesWidth ?? 340;
    const move = (ev: MouseEvent) => {
      store.ws.ui.changesWidth = Math.max(240, Math.min(720, startW - (ev.clientX - startX)));
      applySidebar();
    };
    const up = () => {
      document.removeEventListener("mousemove", move);
      document.removeEventListener("mouseup", up);
      store.saveUi();
    };
    document.addEventListener("mousemove", move);
    document.addEventListener("mouseup", up);
  });

  // Attention: a session that needs input or just finished while not on screen.
  store.onStatus((id, prev, info) => {
    const visible = store.visibleSessions().includes(id) && appFocused();
    const s = store.session(id);
    if (!s || visible) return;
    const want = store.ws.settings.notify ?? { needsInput: true, finished: true, errors: true };
    const finished = (x?: typeof info) => x?.status === "idle" && !!x.detail?.startsWith("finished");
    if (info.status === "waiting" && prev?.status !== "waiting") {
      if (!want.needsInput) return;
      store.attention.add(id);
      toast(info.detail === "waiting for your approval" ? `${s.name} needs your approval` : `${s.name} needs your input${info.detail ? ": " + info.detail : ""}`, "warn");
    } else if (finished(info) && !finished(prev) && (prev?.status === "working" || prev?.status === "idle")) {
      if (!want.finished) return;
      store.attention.add(id);
      toast(`${s.name} finished`, "ok", 2500);
    } else if (info.status === "errored" && prev?.status !== "errored") {
      if (!want.errors) return;
      store.attention.add(id);
      toast(`${s.name}: ${info.detail ?? "error"}`, "error");
    }
  });
  const clearSeen = () => {
    for (const id of store.visibleSessions()) store.attention.delete(id);
    store.emit();
  };
  window.addEventListener("focus", clearSeen);
  initFocus(clearSeen);

  // Sidebar resize (mirrored when the sidebar is on the right).
  resizer.addEventListener("mousedown", (e) => {
    e.preventDefault();
    const right = document.documentElement.dataset.sidebar === "right";
    const startX = e.clientX, startW = store.ws.ui.sidebarWidth;
    const move = (ev: MouseEvent) => {
      const dx = (ev.clientX - startX) * (right ? -1 : 1);
      store.ws.ui.sidebarWidth = Math.max(190, Math.min(560, startW + dx));
      applySidebar();
    };
    const up = () => {
      document.removeEventListener("mousemove", move);
      document.removeEventListener("mouseup", up);
      store.saveUi();
    };
    document.addEventListener("mousemove", move);
    document.addEventListener("mouseup", up);
  });
  const toggleSidebar = () => {
    store.ws.ui.sidebarHidden = !store.ws.ui.sidebarHidden;
    store.saveUi();
    render();
  };
  resizer.addEventListener("dblclick", toggleSidebar);

  const focusedId = () => store.focused ?? (store.ws.ui.view?.kind === "session" ? store.ws.ui.view.id : null);
  const zoom = (delta: number | null) => {
    const s = structuredClone(store.ws.settings);
    s.appearance = { ...appearance(), terminalFontSize: delta === null ? DEFAULT_APPEARANCE.terminalFontSize : Math.max(8, Math.min(32, appearance().terminalFontSize + delta)) };
    api.updateSettings(s).then(() => store.refresh());
  };
  registerActions({
    palette: openPalette,
    newSession: () => { const v = store.ws.ui.view; newSessionDialog({ clusterId: v?.kind === "cluster" ? v.id : null, groupId: v?.kind === "group" ? v.id : null }); },
    newTerminal: () => {
      const v = store.ws.ui.view;
      const f = focusedId() ? store.session(focusedId()!) : undefined;
      newSessionDialog({ kind: "shell", cwd: f?.cwd, clusterId: v?.kind === "cluster" ? v.id : null, groupId: v?.kind === "group" ? v.id : null });
    },
    newCluster: () => newClusterPrompt(),
    templates: templatesDialog,
    settings: () => settingsDialog(),
    toggleSidebar,
    toggleChanges: () => toggleChanges(),
    toggleNotes: () => toggleNotes(),
    sideQuestion: () => toggleBtw(),
    find: () => openFind(focusedId()),
    dictate: () => void toggleDictation(focusedId()),
    clearScreen: () => { const c = focusedId(); if (c) clearTerm(c); },
    copyResponse: () => { const c = focusedId(); if (c && store.session(c)?.kind === "claude") void copyLastResponse(c); },
    importConversations: () => importConversations(),
    nextSession: () => cycle(1),
    prevSession: () => cycle(-1),
    toggleClusterView: () => {
      const v = store.ws.ui.view;
      const cur = focusedId();
      const s = cur ? store.session(cur) : undefined;
      if ((v?.kind === "cluster" || v?.kind === "group") && s) store.setView({ kind: "session", id: s.id });
      else if (s?.clusterId) store.setView({ kind: "cluster", id: s.clusterId });
      else if (s?.groupId) store.setView({ kind: "group", id: s.groupId });
    },
    forward: () => { const c = focusedId(); if (c) forwardDialog(c); },
    restartSession: () => { const c = focusedId(); if (c) api.restart(c, false).catch((e) => toast(errMsg(e), "error")); },
    zoomIn: () => zoom(1),
    zoomOut: () => zoom(-1),
    zoomReset: () => zoom(null),
  });
  const cycle = (dir: number) => {
    const all = store.ws.sessions.map((s) => s.id);
    if (!all.length) return;
    const cur = focusedId();
    const i = cur ? all.indexOf(cur) : -1;
    store.setView({ kind: "session", id: all[(i + dir + all.length) % all.length] });
  };

  document.addEventListener("keydown", (e) => {
    if (document.querySelector(".backdrop")) return;
    const id = actionFor(e);
    if (!id) return;
    e.preventDefault();
    e.stopPropagation();
    runAction(id);
  }, true);

  window.addEventListener("contextmenu", (e) => {
    if (!(e.target as HTMLElement).closest("input,textarea")) e.preventDefault();
  });

  if (store.snap.loadSource === "backup" || store.snap.loadSource === "temp") {
    toast("Workspace restored from backup (the main file was damaged).", "warn", 8000);
  }
  if (!store.ws.ui.view && store.ws.sessions.length) store.setView({ kind: "session", id: store.ws.sessions[0].id });
  render();
}

boot();
