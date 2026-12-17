// Forms: new/edit session, cluster settings, app settings, templates, forwarding.
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { api, Cluster, PermissionMode, SessionSpec, Template, Layout } from "./api";
import { store } from "./state";
import { h, modal, field, select, toast, confirmDialog, errMsg, ModalHandle } from "./ui";
import { selection } from "./terminals";
import { icon } from "./icons";
import { importConversations } from "./adopt";
import { modelPicker } from "./models";

const EFFORTS: [string, string][] = [["", "Inherit"], ["low", "Low"], ["medium", "Medium"], ["high", "High"], ["xhigh", "Extra high"], ["max", "Max"]];
const nn = (s: string) => (s.trim() === "" ? null : s.trim());

function roleInput(value: string | null) {
  const id = "roles-" + Math.random().toString(36).slice(2);
  const roles = Object.keys(store.ws.settings.tokenSaver.roles);
  const wrap = h("span", { class: "combo" },
    h("input", { type: "text", value: value ?? "", placeholder: "none", list: id, spellcheck: false }),
    h("datalist", { id }, ...roles.map((m) => h("option", { value: m }))));
  return { el: wrap, get: () => nn((wrap.firstChild as HTMLInputElement).value)?.toLowerCase() ?? null };
}

function folderInput(value: string) {
  const input = h("input", { type: "text", value, placeholder: "home folder", spellcheck: false });
  const btn = h("button", { class: "btn", type: "button", onClick: async () => {
    const dir = await openDialog({ directory: true, defaultPath: input.value || undefined });
    if (typeof dir === "string") input.value = dir;
  } }, "Browse…");
  return { el: h("span", { class: "row" }, input, btn), get: () => input.value.trim(), input };
}

/** Requires typing "skip" before a dangerous mode is accepted. */
export async function confirmDangerous(): Promise<boolean> {
  const st = store.ws.settings;
  if (!st.allowDangerous) {
    toast("Skip-permissions mode is locked. Unlock it in Settings → Safety.", "warn", 6000);
    return false;
  }
  if (store.snap.platform.isRoot) {
    toast("Skip-permissions mode is not allowed while running as root.", "error", 6000);
    return false;
  }
  const input = h("input", { type: "text", placeholder: "type skip to confirm", spellcheck: false });
  const body = h("div", { class: "danger-box" },
    h("p", {}, h("strong", {}, "Claude will run every tool — shell commands, file edits, network — without asking."), ),
    h("ul", {},
      h("li", {}, "Use it only in a disposable or version-controlled folder; prefer an isolated git worktree."),
      h("li", {}, "Never point it at folders with secrets or production credentials."),
      h("li", {}, "On restore after reboot these sessions stay paused by default (Settings → Safety)."),
    ),
    field("Confirm", input));
  const ok = await confirmDialog("Enable skip-permissions?", body, "Enable", "danger");
  return ok && input.value.trim().toLowerCase() === "skip";
}

function modeRadios(value: PermissionMode | null, allowInherit: boolean) {
  const name = "mode-" + Math.random().toString(36).slice(2);
  const opts: [string, string, string][] = [
    ...(allowInherit ? [["", "Inherit", "cluster or default"] as [string, string, string]] : []),
    ["normal", "Normal", "asks before risky actions"],
    ["auto", "Auto", "Claude's automatic permission handling"],
    ["dangerous", "Skip permissions", "unattended — no prompts"],
  ];
  const wrap = h("div", { class: "radios" }, ...opts.map(([v, l, d]) =>
    h("label", { class: `radio${v === "dangerous" ? " danger" : ""}` },
      h("input", { type: "radio", name, value: v, checked: (value ?? "") === v }),
      h("span", {}, h("b", {}, l), h("small", {}, d)))));
  let last = value ?? "";
  wrap.addEventListener("change", async (e) => {
    const t = e.target as HTMLInputElement;
    if (t.value === "dangerous" && last !== "dangerous" && !(await confirmDangerous())) {
      (wrap.querySelector(`input[value="${last}"]`) as HTMLInputElement).checked = true;
      return;
    }
    last = t.value;
  });
  return { el: wrap, get: () => (nn((wrap.querySelector("input:checked") as HTMLInputElement)?.value ?? "") as PermissionMode | null) };
}

/** Where a session lives: top level, directly in a group, or in a cluster. */
function placeSelect(clusterId: string | null, groupId: string | null) {
  const opts: [string, string][] = [["", "Top level (no group or cluster)"]];
  for (const g of store.ws.groups ?? []) {
    opts.push([`g:${g.id}`, `📁 ${g.name}`]);
    for (const c of store.clustersIn(g.id)) opts.push([`c:${c.id}`, `      ${c.name}  (cluster)`]);
  }
  for (const c of store.clustersIn(null)) opts.push([`c:${c.id}`, `${c.name}  (cluster)`]);
  const sel = select(opts, clusterId ? `c:${clusterId}` : groupId ? `g:${groupId}` : "");
  const part = (k: "c" | "g") => (sel.value.startsWith(k + ":") ? sel.value.slice(2) : null);
  return { el: sel, clusterId: () => part("c"), groupId: () => part("g") };
}

export function newSessionDialog(preset: { clusterId?: string | null; groupId?: string | null; cwd?: string; kind?: "claude" | "shell" } = {}) {
  const siblings = preset.clusterId ? store.sessionsIn(preset.clusterId) : preset.groupId ? store.sessionsInGroup(preset.groupId) : [];
  const name = h("input", { type: "text", placeholder: "e.g. builder, tester, api-refactor", spellcheck: false });
  const folder = folderInput(preset.cwd ?? siblings[0]?.cwd ?? "");
  // Claude Code or a plain terminal, chosen up front.
  const kind = { value: preset.kind ?? "claude" } as { value: "claude" | "shell" };
  const kindSeg = h("div", { class: "kind-pick" },
    ...([["claude", "bolt", "Claude Code", "An AI coding session"], ["shell", "terminal", "Terminal", "A normal shell: bash, zsh, PowerShell…"]] as const).map(([v, ic, title, sub]) => {
      const b = h("button", { type: "button", class: `kind-opt${kind.value === v ? " sel" : ""}`, "data-kind": v },
        icon(ic, 18), h("span", { class: "kind-text" }, h("b", {}, title), h("small", {}, sub)));
      b.addEventListener("click", () => { kind.value = v; kindSeg.querySelectorAll(".kind-opt").forEach((x) => x.classList.toggle("sel", x === b)); applyKind(); });
      return b;
    }));
  const shellIn = h("input", { type: "text", placeholder: "default (your login shell)", spellcheck: false });
  const place = placeSelect(preset.clusterId ?? null, preset.groupId ?? null);
  const role = roleInput(null);
  const model = modelPicker(null);
  const effort = select(EFFORTS, "");
  const mode = modeRadios(null, true);
  const prompt = h("textarea", { rows: 3, placeholder: "Optional first prompt, sent once on the first start" });
  const isolate = h("input", { type: "checkbox" });
  const start = h("input", { type: "checkbox", checked: true });
  const claudeOnly = h("div", { class: "form claude-only" },
    h("div", { class: "grid3" },
      field("Role", role.el),
      field("Model", model.el),
      field("Effort", effort)),
    h("small", { class: "form-hint" }, "Inherit falls back to role routing, then cluster, then Settings → Models. You can also switch a running session's model from its model chip."),
    field("Permission mode", mode.el),
    field("Initial prompt", prompt));
  const shellOnly = h("div", { class: "form shell-only" },
    field("Shell", shellIn, "Leave empty for your usual shell, or type one: bash -l, zsh, pwsh, cmd…"));
  const importLink = h("button", { class: "linkish", type: "button", onClick: () => { nsModal?.close(); importConversations(); } },
    icon("terminal", 13), " Continue a Claude conversation you started outside Nebulon…");
  const applyKind = () => {
    const claude = kind.value === "claude";
    claudeOnly.classList.toggle("hidden", !claude);
    shellOnly.classList.toggle("hidden", claude);
    importLink.classList.toggle("hidden", !claude);
    name.placeholder = claude ? "e.g. builder, tester, api-refactor" : "e.g. server, tests, git";
    const t = nsModal?.el.querySelector(".modal-head h2");
    if (t) t.textContent = claude ? "New session" : "New terminal";
  };

  const body = h("div", { class: "form" },
    kindSeg,
    field("Name", name),
    field("Folder", folder.el, "Tip: pick the exact project folder: Claude stays focused on it, and a terminal opens there."),
    field("Put in", place.el),
    claudeOnly,
    shellOnly,
    h("label", { class: "check" }, isolate, h("span", {}, "Isolate in a new git worktree", h("small", {}, "Own branch + checkout under .nebulon/worktrees — parallel sessions can't clobber each other's edits"))),
    h("label", { class: "check" }, start, h("span", {}, "Start now")));

  body.prepend(importLink);
  const nsModal: ModalHandle | undefined = modal(kind.value === "claude" ? "New session" : "New terminal", body, [
    { label: "Cancel", onClick: (c) => c() },
    { label: "Create", kind: "primary", onClick: async (close) => {
      const s = await api.createSession({
        name: name.value, cwd: folder.get(), clusterId: place.clusterId(), groupId: place.groupId(), kind: kind.value as "claude" | "shell",
        role: role.get(), model: model.get(), permissionMode: mode.get(), effort: nn(effort.value),
        initialPrompt: nn(prompt.value), shell: kind.value === "shell" ? nn(shellIn.value) : null, isolate: isolate.checked, start: start.checked,
      });
      close();
      await store.refresh();
      const v = store.ws.ui.view;
      const stays = (v?.kind === "cluster" && v.id === s.clusterId) || (v?.kind === "group" && v.id === store.groupOf(s));
      store.setView(stays ? v : { kind: "session", id: s.id });
    } },
  ]);
  applyKind();
  setTimeout(() => name.focus(), 30);
}

export function sessionSettingsDialog(id: string) {
  const s = store.session(id);
  if (!s) return;
  const r = store.snap.resolved[id];
  const name = h("input", { type: "text", value: s.name, spellcheck: false });
  const folder = folderInput(s.cwd);
  const place = placeSelect(s.clusterId, s.groupId);
  const role = roleInput(s.role);
  const model = modelPicker(s.model, r?.model && !s.model ? `Inherit (${r.model} · ${r.modelSource})` : "Inherit");
  const effort = select(EFFORTS, s.effort ?? "");
  const mode = modeRadios(s.permissionMode, true);
  const shell = h("input", { type: "text", value: s.shell ?? "", placeholder: "default shell", spellcheck: false });
  const extra = h("input", { type: "text", value: s.extraArgs.join(" "), placeholder: "e.g. --add-dir ../shared", spellcheck: false });
  const prompt = h("textarea", { rows: 2 }, s.initialPrompt ?? "");
  const isClaude = s.kind === "claude";
  const body = h("div", { class: "form" },
    field("Name", name),
    field("Folder", folder.el, s.worktree ? `Worktree on branch ${s.worktree.branch}` : undefined),
    field("Put in", place.el),
    isClaude ? h("div", { class: "form" },
      h("div", { class: "grid3" }, field("Role", role.el), field("Model", model.el), field("Effort", effort)),
      field("Extra claude args", extra),
      field("Permission mode", mode.el),
      field("Initial prompt", prompt, "Only used for a brand-new conversation"),
      h("p", { class: "muted small" }, `Conversation: ${s.claudeSessionId ?? "not started yet"}`))
      : field("Shell", shell, "Command line, e.g. bash -l, pwsh, zsh"),
  );
  modal(`Session · ${s.name}`, body, [
    { label: "Cancel", onClick: (c) => c() },
    { label: "Save", kind: "primary", onClick: async (close) => {
      const spec: SessionSpec = {
        ...s, name: name.value, cwd: folder.get() || s.cwd, clusterId: place.clusterId(), role: role.get(), model: model.get(),
        effort: nn(effort.value), permissionMode: isClaude ? mode.get() : s.permissionMode, shell: nn(shell.value),
        extraArgs: extra.value.trim() ? extra.value.trim().split(/\s+/) : [], initialPrompt: nn(prompt.value),
      };
      const needsRestart = await api.updateSession(spec);
      if (!spec.clusterId && place.groupId() !== (s.clusterId ? null : s.groupId)) await api.setSessionGroup(id, place.groupId(), null);
      else if (!spec.clusterId && s.clusterId && !place.groupId()) await api.setSessionGroup(id, null, null);
      close();
      await store.refresh();
      if (needsRestart && (await confirmDialog("Restart to apply?", "Model, mode or folder changes apply on the next start. Restart now? The conversation is resumed.", "Restart"))) {
        await api.restart(id, false);
      }
    } },
  ]);
}

export function clusterSettingsDialog(id: string) {
  const c = store.cluster(id);
  if (!c) return;
  const name = h("input", { type: "text", value: c.name, spellcheck: false });
  const layout = select([["columns", "Side by side (columns)"], ["rows", "Stacked (rows)"], ["grid", "Grid"]], c.layout);
  const model = modelPicker(c.model);
  const effort = select(EFFORTS, c.effort ?? "");
  const mode = modeRadios(c.permissionMode, true);
  const body = h("div", { class: "form" },
    field("Name", name), field("Cluster view layout", layout),
    h("div", { class: "grid2" }, field("Cluster model", model.el, "Below session & role routing"), field("Cluster effort", effort)),
    field("Cluster permission mode", mode.el));
  modal(`Cluster · ${c.name}`, body, [
    { label: "Cancel", onClick: (cl) => cl() },
    { label: "Save", kind: "primary", onClick: async (close) => {
      const next: Cluster = { ...c, name: name.value, layout: layout.value as Layout, model: model.get(), effort: nn(effort.value), permissionMode: mode.get() };
      await api.updateCluster(next);
      close();
      await store.refresh();
      toast("Saved. Running sessions pick up model/mode changes on restart.", "ok");
    } },
  ]);
}

export async function templatesDialog() {
  const list = await api.listTemplates();
  const render = (t: Template) => h("div", { class: "tpl" },
    h("div", { class: "tpl-head" }, h("b", {}, t.name), t.builtin ? h("span", { class: "chip" }, "built-in") : h("button", { class: "icon-btn", title: "Delete template", onClick: async (e: Event) => {
      await api.deleteTemplate(t.id); (e.target as HTMLElement).closest(".tpl")?.remove();
    } }, icon("trash", 14))),
    h("p", { class: "muted small" }, t.description),
    h("div", { class: "tpl-sessions" }, ...t.sessions.map((s) => h("span", { class: "chip" }, `${s.name}${s.role ? " · " + s.role : ""}${s.isolate ? " · worktree" : ""}`))),
    h("button", { class: "btn primary small", onClick: () => applyTemplate(t) }, "Use…"));
  const m = modal("Workspace templates", h("div", { class: "tpls" }, ...list.map(render),
    h("p", { class: "muted small" }, "Tip: right-click a cluster → “Save as template” to capture your own.")), [{ label: "Close", onClick: (c) => c() }], { wide: true });
  function applyTemplate(t: Template) {
    m.close();
    const folder = folderInput("");
    const cname = h("input", { type: "text", value: t.name });
    modal(`Use “${t.name}”`, h("div", { class: "form" }, field("Project folder", folder.el, t.sessions.some((s) => s.isolate) ? "Must be a git repository (worktrees are created)" : undefined), field("Cluster name", cname)), [
      { label: "Cancel", onClick: (c) => c() },
      { label: "Create cluster", kind: "primary", onClick: async (close) => {
        if (!folder.get()) throw new Error("Pick a project folder first");
        await api.applyTemplate(t.id, folder.get(), nn(cname.value));
        close();
        await store.refresh();
      } },
    ]);
  }
}

export function forwardDialog(fromId: string) {
  const from = store.session(fromId);
  if (!from) return;
  const others = store.ws.sessions.filter((s) => s.id !== fromId);
  if (!others.length) { toast("Create another session to forward to.", "warn"); return; }
  const sel = selection(fromId);
  const target = select(others.map((s) => [s.id, `${s.name}${s.clusterId ? "  ·  " + (store.cluster(s.clusterId)?.name ?? "") : ""}`]), others.find((o) => o.clusterId === from.clusterId)?.id ?? others[0].id);
  const source = select([...(sel ? [["sel", `Current selection (${sel.split("\n").length} lines)`] as [string, string]] : []), ["lines", "Recent screen output"]], sel ? "sel" : "lines");
  const lines = h("input", { type: "number", min: 5, max: 2000, value: "80" });
  const prefix = h("textarea", { rows: 2, placeholder: `Output from session "${from.name}":` });
  const submit = h("input", { type: "checkbox", checked: true });
  const preview = h("pre", { class: "preview" });
  const updatePreview = async () => {
    preview.textContent = source.value === "sel" ? sel : await api.readScreen(fromId, Number(lines.value) || 80).catch((e) => errMsg(e));
  };
  source.addEventListener("change", updatePreview);
  lines.addEventListener("change", updatePreview);
  updatePreview();
  modal(`Forward from “${from.name}”`, h("div", { class: "form" },
    h("div", { class: "grid2" }, field("To session", target), field("Content", source)),
    field("Lines", lines), field("Message prefix", prefix), field("Preview", preview),
    h("label", { class: "check" }, submit, h("span", {}, "Press Enter after pasting (submit to Claude)"))), [
    { label: "Cancel", onClick: (c) => c() },
    { label: "Forward", kind: "primary", onClick: async (close) => {
      await api.forward({ from: fromId, to: target.value, text: source.value === "sel" ? sel : null, lines: Number(lines.value) || 80, prefix: nn(prefix.value), submit: submit.checked });
      close();
      toast(`Forwarded to ${store.session(target.value)?.name}`, "ok");
    } },
  ], { wide: true });
}

export function broadcastDialog(clusterId: string) {
  const c = store.cluster(clusterId);
  const targets = store.sessionsIn(clusterId).filter((s) => store.status(s.id).running);
  if (!targets.length) { toast("No running sessions in this cluster.", "warn"); return; }
  const text = h("textarea", { rows: 5, placeholder: "Message to type into every selected session" });
  const boxes = targets.map((s) => ({ s, box: h("input", { type: "checkbox", checked: s.kind === "claude" }) }));
  modal(`Broadcast to ${c?.name}`, h("div", { class: "form" }, field("Message", text),
    h("div", { class: "checks" }, ...boxes.map(({ s, box }) => h("label", { class: "check inline" }, box, h("span", {}, s.name))))), [
    { label: "Cancel", onClick: (cl) => cl() },
    { label: "Send", kind: "primary", onClick: async (close) => {
      if (!text.value.trim()) throw new Error("Message is empty");
      await Promise.all(boxes.filter((b) => b.box.checked).map((b) => api.sendText(b.s.id, text.value, true)));
      close();
      toast("Sent", "ok");
    } },
  ]);
}
