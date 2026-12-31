// Settings: tabbed panel. Appearance changes preview live and revert on Cancel.
import { api, Settings, Appearance } from "./api";
import { store } from "./state";
import { h, modal, field, select, toast, confirmDialog, errMsg } from "./ui";
import { icon } from "./icons";
import { modelPicker } from "./models";
import { skillsPanel } from "./skills";
import { THEMES, applyAppearance, DEFAULT_APPEARANCE } from "./themes";
import { configureTerminals } from "./terminals";
import { checkForUpdates } from "./update";
import { linkOptions, currentKey, openAppLink } from "./links";
import { modelChooser } from "./dictation";
import { ACTIONS, ActionId, comboFor, comboFromEvent, pretty, setOverrides } from "./keys";

const EFFORTS: [string, string][] = [["", "Inherit"], ["low", "Low"], ["medium", "Medium"], ["high", "High"], ["xhigh", "Extra high"], ["max", "Max"]];
const nn = (s: string) => (s.trim() === "" ? null : s.trim());
const split = (v: string) => (v.trim() ? v.trim().split(/\s+/) : []);

const check = (v: boolean, label: string, hint: string, onChange?: (v: boolean) => void) => {
  const input = h("input", { type: "checkbox", checked: v });
  if (onChange) input.addEventListener("change", () => onChange(input.checked));
  return { el: h("label", { class: "check" }, input, h("span", {}, label, h("small", {}, hint))), input };
};
const section = (title: string, ...kids: (Node | null)[]) => h("section", { class: "settings-sec" }, h("h3", {}, title), ...kids.filter(Boolean) as Node[]);

export function settingsDialog(startTab = "general") {
  const saved: Settings = structuredClone(store.ws.settings);
  const s: Settings = structuredClone(saved);
  s.appearance = { ...DEFAULT_APPEARANCE, ...(s.appearance ?? {}) };
  s.keybindings = { ...(s.keybindings ?? {}) };
  const a: Appearance = s.appearance;
  const p = store.snap.platform;
  const preview = () => configureTerminals(a, applyAppearance(a));

  // ---- General
  const claudeCmd = h("input", { type: "text", value: s.claudeCommand, spellcheck: false });
  const shell = h("input", { type: "text", value: s.defaultShell ?? "", placeholder: "auto-detect", spellcheck: false });
  const sb = h("input", { type: "number", min: 1, max: 256, value: String(Math.round(s.scrollbackMaxBytes / 1048576)) });
  const restore = select([["skipDangerous", "Restart running sessions, keep skip-permission ones paused"], ["all", "Restart all running sessions"], ["none", "Restore layout & history only"]], s.restorePolicy);
  const confirmDel = check(s.confirmOnDelete, "Confirm before deleting", "Ask before deleting sessions and clusters.");
  const gpu = check(s.gpuRendering ?? true, "Draw terminals with the GPU", "Smoother with lots of output. Turn off if text looks wrong; applies to terminals opened after saving (or restart Nebulon).");
  const lines = h("input", { type: "number", min: 1000, max: 200000, step: 1000, value: String(s.scrollbackLines ?? 10000) }) as HTMLInputElement;
  const shiftNl = check(s.shiftEnterNewline ?? true, "Shift+Enter adds a new line", "In Claude's prompt and in terminals (PowerShell, zsh, fish): write several lines, then press Enter to send.");
  const clickMove = check(s.clickToMoveCursor ?? true, "Click to move the cursor", "Clicking on the line you're typing moves the cursor there, in shells and in Claude's prompt.");
  const copySel = check(s.copyOnSelect ?? false, "Copy on select", `Selecting text in a shell copies it right away, without ${store.snap.platform.os === "macos" ? "⌘C" : "Ctrl+Shift+C"}. (In Claude sessions, dragging uses Claude's own selection, which is always copied.)`);
  const autoCopy = check(s.autoCopyResponses ?? false, "Auto-copy Claude's answers", "When Claude finishes, its answer goes to the clipboard with formatting, as with the copy button. This replaces whatever you had copied, also when Nebulon is in the background.");
  const linkSel = select([["", "Ask on the next link"], [currentKey(), "Loading browsers…"]], currentKey());
  api.listBrowsers().then((bs) => {
    const opts = linkOptions(bs);
    const cur = linkSel.value;
    linkSel.replaceChildren(h("option", { value: "" }, "Ask on the next link"), ...opts.map((o) => h("option", { value: o.key }, o.label)));
    if (cur && !opts.some((o) => o.key === cur)) linkSel.append(h("option", { value: cur }, "Saved browser (not found)"));
    linkSel.value = cur;
  }).catch(() => {});
  const general = h("div", { class: "form" },
    section("Claude Code",
      h("div", { class: "grid2" }, field("Claude command", claudeCmd, p.claudePath ? `Found: ${p.claudePath}` : "⚠ not found on PATH — set a full path"), field("Default shell", shell)),
      field("After restart / reboot", restore)),
    section("Behavior", field("Scrollback kept on disk (MB per session)", sb), confirmDel.el, shiftNl.el, clickMove.el, gpu.el,
      field("Lines kept for scrolling back, per terminal", lines, "Between 1,000 and 200,000. More lines use more memory.")),
    section("Copying", copySel.el, autoCopy.el));

  // ---- Links
  const appLinks = select([["system", "System default browser"], ["same", "Same as links in sessions"]], s.appLinksUseLinkBrowser ? "same" : "system");
  const ed = s.editorCommand ?? null;
  const known = ed === null || ["code", "cursor", "default"].includes(ed);
  const editorSel = select([["auto", "VS Code or Cursor, whichever is installed"], ["code", "VS Code"], ["cursor", "Cursor"], ["default", "The file's default app"], ["custom", "Another editor…"]], ed === null ? "auto" : known ? ed : "custom");
  const editorCustom = h("input", { type: "text", placeholder: "command that accepts -g file:line, e.g. codium", spellcheck: false, value: known ? "" : ed ?? "" }) as HTMLInputElement;
  const syncEd = () => editorCustom.classList.toggle("hidden", editorSel.value !== "custom");
  editorSel.addEventListener("change", syncEd);
  syncEd();
  const links = h("div", { class: "form" },
    section("Links in sessions",
      field("Open with", linkSel, "Links Claude or a shell prints, when you click them. Pick a Chrome, Edge or Brave profile to keep work and personal browsing apart. “Ask on the next link” shows the choice again."),
    ),
    section("Nebulon's own links",
      field("Open with", appLinks, "What's new, GitHub and the download page. These never ask.")),
    section("File paths in output",
      field("Open with", editorSel, `${store.snap.platform.os === "macos" ? "⌘" : "Ctrl"}+click a path like src/app.ts:42 in a session to open it at that line. Scripts and programs are only shown in the file manager, never run.`),
      editorCustom));

  // ---- Appearance (live)
  const themeGrid = h("div", { class: "theme-grid" });
  const renderThemes = () => themeGrid.replaceChildren(...THEMES.map((t) => h("button", {
    type: "button", class: `theme-card${a.theme === t.id ? " sel" : ""}`, onClick: () => { a.theme = t.id; renderThemes(); preview(); },
  }, h("span", { class: "swatch", style: `background:${t.ui.bg};border-color:${t.ui.border2}` },
      h("span", { style: `background:${t.ui.panel}` }), h("span", { style: `background:${t.ui.accent}` }), h("span", { style: `background:${t.ui.accent2}` }), h("span", { style: `background:${t.ui.ok}` })),
    h("span", {}, t.name))));
  renderThemes();
  const accentOn = h("input", { type: "checkbox", checked: !!a.accent });
  const accent = h("input", { type: "color", value: a.accent ?? "#9b87f5" });
  const syncAccent = () => { a.accent = accentOn.checked ? accent.value : null; preview(); };
  accentOn.addEventListener("change", syncAccent);
  accent.addEventListener("input", () => { accentOn.checked = true; syncAccent(); });
  const bind = <K extends keyof Appearance>(key: K, el: HTMLInputElement | HTMLSelectElement, conv: (v: string) => Appearance[K]) => {
    el.addEventListener(el instanceof HTMLSelectElement ? "change" : "input", () => { a[key] = conv(el.value); preview(); });
    return el;
  };
  const num = (v: number, min: number, max: number, step = 1) => h("input", { type: "number", min, max, step, value: String(v) });
  const density = bind("density", select([["compact", "Compact"], ["comfortable", "Comfortable"], ["spacious", "Spacious"]], a.density), (v) => v);
  const uiSize = bind("uiFontSize", num(a.uiFontSize, 10, 20), Number);
  const uiFont = bind("uiFontFamily", h("input", { type: "text", value: a.uiFontFamily ?? "", placeholder: "System default", spellcheck: false }), (v) => nn(v));
  const tFont = bind("terminalFontFamily", h("input", { type: "text", value: a.terminalFontFamily ?? "", placeholder: "JetBrains Mono, Cascadia Mono, Menlo…", spellcheck: false }), (v) => nn(v));
  const tSize = bind("terminalFontSize", num(a.terminalFontSize, 8, 32), Number);
  const tLine = bind("terminalLineHeight", num(a.terminalLineHeight, 1, 2, 0.05), Number);
  const cursor = bind("cursorStyle", select([["block", "Block"], ["bar", "Bar"], ["underline", "Underline"]], a.cursorStyle), (v) => v);
  const sidePos = bind("sidebarPosition", select([["left", "Left"], ["right", "Right"]], a.sidebarPosition), (v) => v);
  const gap = bind("paneGap", num(a.paneGap, 0, 24), Number);
  const radius = bind("cornerRadius", num(a.cornerRadius, 0, 16), Number);
  const flag = (key: keyof Appearance, label: string, hint: string) =>
    check(a[key] as boolean, label, hint, (v) => { (a as any)[key] = v; preview(); store.emit(); }).el;
  const css = h("textarea", { rows: 5, spellcheck: false, placeholder: "/* e.g. */\n.pane-head { font-weight: 500 }\n:root { --accent: #ff7ab6 }" }, a.customCss);
  css.addEventListener("input", () => { a.customCss = css.value; preview(); });
  const appearance = h("div", { class: "form" },
    section("Theme", themeGrid,
      h("label", { class: "check" }, accentOn, h("span", {}, "Custom accent color", h("small", {}, "Overrides the theme's accent.")), accent)),
    section("Layout",
      h("div", { class: "grid3" }, field("Density", density), field("Sidebar", sidePos), field("UI text size", uiSize)),
      h("div", { class: "grid3" }, field("Pane gap (px)", gap), field("Corner radius (px)", radius), field("UI font", uiFont))),
    section("Terminal",
      field("Font family", tFont, "Comma-separated; falls back to a monospace stack."),
      h("div", { class: "grid3" }, field("Font size", tSize), field("Line height", tLine), field("Cursor", cursor)),
      flag("cursorBlink", "Blinking cursor", "")),
    section("Show",
      h("div", { class: "grid2" },
        flag("showRoleChip", "Role chip", "In pane headers and the sidebar."),
        flag("showModelChip", "Model chip", "Resolved model and effort."),
        flag("showModeChip", "Permission-mode chip", "Skip-permissions always shows a warning."),
        flag("showCwd", "Folder path", "In pane headers."),
        flag("showLegend", "Status legend", "At the bottom of the sidebar."),
        flag("showStatusBar", "Status bar", "Session counts at the bottom of the window."),
        flag("reduceMotion", "Reduce motion", "No pulsing/blinking indicators."))),
    section("Custom CSS (advanced)", css, h("small", { class: "muted" }, "Applied last. All colors are CSS variables (--bg, --panel, --accent, …). See docs/THEMING.md.")),
    h("div", { class: "row" }, h("button", { class: "btn small", type: "button", onClick: () => {
      Object.assign(a, structuredClone(DEFAULT_APPEARANCE));
      m.close(); preview(); api.updateSettings(s).then(() => { store.refresh(); settingsDialog("appearance"); });
    } }, "Reset appearance to defaults")));

  // ---- Models & tokens
  const dModel = modelPicker(s.defaults.model, "Claude's default");
  const dEffort = select([["", "Claude's default"], ...EFFORTS.slice(1)], s.defaults.effort ?? "");
  const dMode = select([["normal", "Normal"], ["auto", "Auto"], ...(s.allowDangerous ? [["dangerous", "Skip permissions"] as [string, string]] : [])], s.defaults.permissionMode);
  const tsOn = check(s.tokenSaver.enabled, "Enable role-based routing", "Sessions with a role use that role's model/effort unless they set their own.");
  const roleRows = h("div", { class: "roles" });
  const addRole = (name: string, model: string | null, effort: string | null) => {
    const n = h("input", { type: "text", value: name, placeholder: "role", spellcheck: false });
    const mm = modelPicker(model);
    const e = select(EFFORTS, effort ?? "");
    const row = h("div", { class: "role-row" }, n, mm.el, e, h("button", { class: "icon-btn", title: "Remove", type: "button", onClick: () => row.remove() }, icon("x", 14)));
    (row as any)._get = () => [n.value.trim().toLowerCase(), { model: mm.get(), effort: nn(e.value) }];
    roleRows.append(row);
  };
  for (const [k, v] of Object.entries(s.tokenSaver.roles)) addRole(k, v.model, v.effort);
  const models = h("div", { class: "form" },
    section("Defaults", h("div", { class: "grid3" }, field("Model", dModel.el), field("Effort", dEffort), field("Permission mode", dMode)),
      h("small", { class: "muted" }, "Precedence: session › role (if routing on) › cluster › default › Claude's default")),
    section("Token saver · role routing", tsOn.el,
      h("div", { class: "role-row head" }, h("span", {}, "role"), h("span", {}, "model"), h("span", {}, "effort"), h("span")),
      roleRows, h("button", { class: "btn small", type: "button", onClick: () => addRole("", null, null) }, icon("plus", 13), " Add role")));

  // ---- Safety
  const allowD = check(s.allowDangerous, "Allow skip-permissions mode", p.isRoot ? "Unavailable: Nebulon is running as root." : "Off = no session can use --dangerously-skip-permissions.");
  allowD.input.disabled = p.isRoot;
  allowD.input.addEventListener("change", async () => {
    if (allowD.input.checked && !(await confirmDialog("Unlock skip-permissions mode?", "Sessions you explicitly mark as \"Skip permissions\" will run every tool without asking. You still confirm per session.", "Unlock", "danger"))) allowD.input.checked = false;
  });
  const argN = h("input", { type: "text", value: s.permissionArgs.normal.join(" "), spellcheck: false, placeholder: "(none)" });
  const argA = h("input", { type: "text", value: s.permissionArgs.auto.join(" "), spellcheck: false });
  const argD = h("input", { type: "text", value: s.permissionArgs.dangerous.join(" "), spellcheck: false });
  const safety = h("div", { class: "form" },
    section("Skip-permissions", allowD.el),
    section("Permission flags (advanced)", h("small", { class: "muted" }, "Arguments passed to claude per mode. Edit if Claude Code renames its flags."),
      h("div", { class: "grid3" }, field("Normal", argN), field("Auto", argA), field("Skip permissions", argD))));

  // ---- Integration
  const hooks = check(s.statusHooks, "Exact status via Claude Code hooks", "Working / needs-input / finished. Injected per session; your own settings are untouched.");
  const peers = check(s.peerAwareness, "Peer awareness", "Tell Claude about the `nebulon` CLI so sessions can read, message, wait for and spawn each other.");
  const names = check(s.passSessionName, "Pass session name to Claude (--name)", "Shows your tab name inside Claude's prompt box and /resume list.");
  const conflicts = check(s.conflictWarnings, "Warn on overlapping folders", "Flags Claude sessions that can edit the same files.");
  const integration = h("div", { class: "form" }, section("Claude Code integration", hooks.el, peers.el, names.el, conflicts.el));

  // ---- Notifications
  const np = s.notify ?? { needsInput: true, finished: true, errors: true };
  const nInput = check(np.needsInput, "Claude needs your approval or an answer", "A permission prompt (run a command, edit a file) or a question. Shown the moment it appears.");
  const nDone = check(np.finished, "Claude finished", "The end of a turn. Not when you interrupt it with Esc.");
  const nErr = check(np.errors, "A session stopped with an error", "Claude or a shell exited unexpectedly.");
  const sysNotify = check(s.systemNotifications ?? true, "Also notify outside Nebulon", "When another app is in front or Nebulon is minimised: a system notification, a bounce of the Dock icon (taskbar flash on Windows) for approvals and errors, and a count on the icon.");
  const notifications = h("div", { class: "form" },
    section("Alert me when", nInput.el, nDone.el, nErr.el,
      h("small", { class: "muted" }, "Alerts show for sessions you aren't looking at. Sessions on screen don't interrupt you.")),
    section("Outside Nebulon", sysNotify.el,
      h("small", { class: "muted" }, "Sent to your computer's own notification system (Notification Center on macOS). Nothing goes to any server.")));

  // ---- Skills (skill edits save immediately; the toggle saves with Settings)
  const sharedOn = check(s.sharedSkills ?? true, "Share these skills with every Claude session", "Loaded with --plugin-dir; your own Claude settings and skills are untouched.");
  const skills = skillsPanel(sharedOn.el);

  // ---- Voice (speech to text)
  let pickedModel = s.dictationModel ?? "tiny";
  const chooser = modelChooser(pickedModel, (id) => { pickedModel = id; });
  const langSel = select([["auto", "Detect automatically"], ["en", "English"], ["hi", "Hindi"], ["es", "Spanish"], ["fr", "French"], ["de", "German"], ["pt", "Portuguese"], ["it", "Italian"], ["nl", "Dutch"], ["ru", "Russian"], ["ja", "Japanese"], ["zh", "Chinese"], ["ko", "Korean"], ["ar", "Arabic"]], s.dictationLanguage ?? "auto");
  const voice = h("div", { class: "form" },
    section("Speech to text",
      h("p", { class: "muted small" }, `Click the mic on a session, or press ${pretty(comboFor("dictate"))}, and talk. Click again when you're done: the words go into the prompt for you to check, nothing is sent until you press Enter. Esc cancels.`),
      h("p", { class: "muted small" }, "Everything happens on this computer with the open-source Whisper model. No audio or text leaves it; the only download is the model itself, once."),
      field("Language", langSel, "“Detect automatically” works for most people. Pick yours if short phrases come out in the wrong language.")),
    section("Model", chooser.el,
      h("button", { class: "btn small", type: "button", onClick: () => void chooser.ensure() }, icon("import", 12), "Download the selected model")));

  // ---- Keyboard
  const kbRows = h("div", { class: "kb" });
  const renderKb = () => {
    setOverrides(s.keybindings);
    kbRows.replaceChildren(...(Object.keys(ACTIONS) as ActionId[]).map((id) => {
      const btn = h("button", { type: "button", class: "kbd-btn", title: "Click, then press a new shortcut" }, pretty(comboFor(id)));
      btn.addEventListener("click", () => {
        btn.textContent = "Press keys…";
        btn.classList.add("rec");
        const onKey = (e: KeyboardEvent) => {
          e.preventDefault(); e.stopPropagation();
          if (e.key === "Escape") { done(); return; }
          const c = comboFromEvent(e);
          if (!c) return;
          if (!c.startsWith("Mod")) { toast(`Shortcuts must include ${pretty("Mod")} so terminal keys keep working.`, "warn"); return; }
          s.keybindings[id] = c;
          done();
        };
        const done = () => { document.removeEventListener("keydown", onKey, true); renderKb(); };
        document.addEventListener("keydown", onKey, true);
      });
      const custom = !!s.keybindings[id] && s.keybindings[id] !== ACTIONS[id].combo;
      return h("div", { class: "kb-row" }, h("span", {}, ACTIONS[id].label), btn,
        custom ? h("button", { type: "button", class: "icon-btn", title: "Reset to default", onClick: () => { delete s.keybindings[id]; renderKb(); } }, icon("restart", 13)) : h("span"));
    }));
  };
  renderKb();
  const keyboard = h("div", { class: "form" }, section("Shortcuts", h("small", { class: "muted" }, "Every app shortcut needs Ctrl (⌘ on macOS) so normal terminal keys reach your shell and Claude."), kbRows));

  // ---- About
  const copy = (text: string) => { navigator.clipboard.writeText(text); toast("Path copied", "ok"); };
  const osName = ({ macos: "macOS", windows: "Windows", linux: "Linux" } as Record<string, string>)[p.os] ?? p.os;
  const pathRow = (label: string, path: string, open?: () => unknown) => h("div", { class: "about-row" },
    h("div", { class: "about-row-text" }, h("span", { class: "about-label" }, label), h("code", { class: "about-path", title: path }, path)),
    h("div", { class: "about-row-actions" },
      h("button", { class: "btn small", type: "button", title: "Copy path", onClick: () => copy(path) }, icon("copy", 12), "Copy"),
      open ? h("button", { class: "btn small", type: "button", title: "Show in file manager", onClick: () => open() }, icon("folder", 12), "Open") : null));
  const about = h("div", { class: "form" },
    h("section", { class: "settings-sec about-hero" },
      h("div", { class: "about-orb" }),
      h("div", { class: "about-id" },
        h("div", { class: "about-name" }, "Nebulon"),
        h("div", { class: "about-meta" }, h("span", { class: "about-ver" }, `v${p.version}`), h("span", {}, osName))),
      h("button", { class: "btn", type: "button", onClick: () => checkForUpdates() }, icon("update", 14), "Check for updates")),
    section("Files on this computer",
      pathRow("Data folder", p.dataDir, () => api.openDataFolder().catch((e) => toast(errMsg(e), "error"))),
      p.logFile ? pathRow("Diagnostics log", p.logFile) : null,
      h("small", { class: "muted" }, "Sessions, notes and settings live in the data folder. Nothing is uploaded anywhere; the only network request is the update check to GitHub.")),
    section("Project",
      h("div", { class: "about-links" },
        h("button", { class: "btn small", type: "button", onClick: () => openAppLink("https://github.com/ktsrivastava29/nebulon") }, icon("github", 12), "GitHub"),
        h("button", { class: "btn small", type: "button", onClick: () => openAppLink("https://github.com/ktsrivastava29/nebulon/blob/main/CHANGELOG.md") }, icon("note", 12), "What's new"),
        h("button", { class: "btn small", type: "button", onClick: () => openAppLink("https://github.com/ktsrivastava29/nebulon/issues") }, icon("info", 12), "Report a problem")),
      h("small", { class: "muted" }, "Open source under the MIT license.")));

  // ---- Shell
  const tabs: [string, string, string, HTMLElement][] = [
    ["general", "General", "settings", general], ["appearance", "Appearance", "palette", appearance], ["models", "Models & tokens", "bolt", models],
    ["safety", "Safety", "shield", safety], ["links", "Links", "link", links], ["integration", "Integration", "plug", integration], ["notifications", "Notifications", "bell", notifications], ["voice", "Voice", "mic", voice], ["skills", "Skills", "sparkle", skills], ["keyboard", "Keyboard", "keyboard", keyboard], ["about", "About", "info", about],
  ];
  const nav = h("nav", { class: "settings-nav" });
  const pane = h("div", { class: "settings-pane" });
  const show = (id: string) => {
    nav.querySelectorAll("button").forEach((b) => b.classList.toggle("sel", b.dataset.tab === id));
    pane.replaceChildren(tabs.find((t) => t[0] === id)?.[3] ?? general);
  };
  for (const [id, label, ic] of tabs) nav.append(h("button", { type: "button", "data-tab": id, onClick: () => show(id) }, icon(ic, 15), h("span", {}, label)));
  show(startTab);

  let committed = false;
  const m = modal("Settings", h("div", { class: "settings" }, nav, pane), [
    { label: "Cancel", onClick: (c) => c() },
    { label: "Save", kind: "primary", onClick: async (close) => {
      const roles: Settings["tokenSaver"]["roles"] = {};
      roleRows.querySelectorAll(".role-row:not(.head)").forEach((r) => { const [k, v] = (r as any)._get(); if (k) roles[k] = v; });
      const next: Settings = {
        ...s,
        claudeCommand: claudeCmd.value.trim() || "claude",
        defaultShell: nn(shell.value),
        scrollbackMaxBytes: Math.max(1, Number(sb.value) || 4) * 1048576,
        restorePolicy: restore.value as Settings["restorePolicy"],
        confirmOnDelete: confirmDel.input.checked,
        defaults: { model: dModel.get(), effort: nn(dEffort.value), permissionMode: dMode.value as Settings["defaults"]["permissionMode"] },
        tokenSaver: { enabled: tsOn.input.checked, roles },
        permissionArgs: { normal: split(argN.value), auto: split(argA.value), dangerous: split(argD.value) },
        allowDangerous: allowD.input.checked,
        sharedSkills: sharedOn.input.checked,
        statusHooks: hooks.input.checked, peerAwareness: peers.input.checked, passSessionName: names.input.checked, conflictWarnings: conflicts.input.checked, systemNotifications: sysNotify.input.checked,
        notify: { needsInput: nInput.input.checked, finished: nDone.input.checked, errors: nErr.input.checked },
        appearance: a,
        appLinksUseLinkBrowser: appLinks.value === "same",
        copyOnSelect: copySel.input.checked,
        clickToMoveCursor: clickMove.input.checked,
        dictationModel: pickedModel,
        dictationLanguage: langSel.value,
        shiftEnterNewline: shiftNl.input.checked,
        gpuRendering: gpu.input.checked,
        scrollbackLines: Math.max(1000, Math.min(200000, Number(lines.value) || 10000)),
        editorCommand: editorSel.value === "auto" ? null : editorSel.value === "custom" ? (editorCustom.value.trim() || null) : editorSel.value,
        autoCopyResponses: autoCopy.input.checked,
        linkBrowser: linkSel.value ? (() => { const [browser, profile] = linkSel.value.split("|"); return { browser, profile: profile || null }; })() : null,
      };
      await api.updateSettings(next);
      committed = true;
      close();
      await store.refresh();
      toast("Settings saved", "ok");
    } },
  ], { wide: true });
  // Revert live preview if closed without saving.
  const obs = new MutationObserver(() => {
    if (m.el.isConnected) return;
    obs.disconnect();
    if (!committed) {
      setOverrides(saved.keybindings ?? {});
      const sa = { ...DEFAULT_APPEARANCE, ...(saved.appearance ?? {}) };
      configureTerminals(sa, applyAppearance(sa));
      store.emit();
    }
  });
  obs.observe(document.body, { childList: true });
}
