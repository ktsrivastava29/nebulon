// Shared skills: one folder of Claude Code skills loaded into every Claude
// session Nebulon starts (as the plugin "nebulon"), whatever account or folder
// the session uses. Shown as a tab in Settings.
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { api, SkillDoc, SkillInfo } from "./api";
import { store } from "./state";
import { h, modal, field, toast, errMsg, confirmDialog, menuFrom } from "./ui";
import { icon } from "./icons";

const NAME_RE = /^[a-z0-9]+(-[a-z0-9]+)*$/;
const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 64);

/** Claude sessions that can pick up skill changes by restarting (idle, not mid-task). */
function idleClaudeSessions() {
  return store.ws.sessions.filter((s) => s.kind === "claude" && store.status(s.id).status === "idle");
}

async function offerReload() {
  const idle = idleClaudeSessions();
  if (!idle.length) { toast("Saved. New and restarted Claude sessions get the change.", "ok"); return; }
  const ok = await confirmDialog("Load the change into open sessions?",
    h("div", {}, h("p", {}, `Claude reads skills when it starts. Restart ${idle.length} idle Claude session${idle.length > 1 ? "s" : ""} now? Each one resumes the same conversation.`),
      h("p", { class: "muted small" }, "Sessions that are working or waiting for you are left alone; they get the change next time they restart.")),
    "Restart idle sessions");
  if (!ok) return;
  for (const s of idle) await api.restart(s.id, false).catch((e) => toast(`${s.name}: ${errMsg(e)}`, "warn"));
  toast(`Restarted ${idle.length} session${idle.length > 1 ? "s" : ""}`, "ok");
}

/** Create or edit one shared skill. Resolves true when saved. */
export function skillEditor(existing?: SkillDoc): Promise<boolean> {
  return new Promise((resolve) => {
    let saved = false;
    const name = h("input", { type: "text", value: existing?.name ?? "", placeholder: "e.g. code-review", spellcheck: false, maxlength: 64 });
    const desc = h("textarea", { rows: 2, class: "prose", placeholder: "e.g. Use when reviewing a pull request or a diff before merging." }, existing?.description ?? "");
    const body = h("textarea", { rows: 12, class: "mono", spellcheck: false,
      placeholder: "# Code review\n\n1. Read the diff and the tests.\n2. Look for bugs first, then readability.\n3. Reply with a short list: file:line, problem, fix." }, existing?.body ?? "");
    const extra = h("textarea", { rows: 3, class: "mono", spellcheck: false, placeholder: "allowed-tools: Read, Grep\nmodel: haiku" }, existing?.extraFrontmatter ?? "");
    const nameHint = h("small", { class: "muted" }, "");
    const syncHint = () => {
      const v = name.value.trim();
      nameHint.textContent = !v ? "Lowercase letters, digits and hyphens." : NAME_RE.test(v) ? `Use it in Claude as /nebulon:${v}` : `Will be saved as “${slug(v) || "?"}”`;
    };
    name.addEventListener("input", syncHint);
    syncHint();
    const body_ = h("div", { class: "form" },
      field("Name", h("div", { class: "stack" }, name, nameHint)),
      field("When should Claude use it?", desc, "Claude reads this to decide when the skill applies. Be specific."),
      field("Instructions", body, "Markdown. What Claude should do when the skill is used."),
      h("details", { class: "adv" }, h("summary", {}, "Advanced: extra frontmatter"),
        h("div", { class: "stack" }, extra, h("small", { class: "muted" }, "Extra SKILL.md settings, one per line, such as allowed-tools or model."))));
    const m = modal(existing ? `Edit skill · ${existing.name}` : "New shared skill", body_, [
      { label: "Cancel", onClick: (c) => c() },
      { label: existing ? "Save" : "Create skill", kind: "primary", onClick: async (close) => {
        const n = NAME_RE.test(name.value.trim()) ? name.value.trim() : slug(name.value);
        if (!n) { toast("Give the skill a name", "warn"); name.focus(); return; }
        await api.saveSkill({ name: n, description: desc.value.trim(), body: body.value, extraFrontmatter: extra.value }, existing?.name ?? null);
        saved = true;
        close();
        resolve(true);
        offerReload();
      } },
    ], { wide: true });
    const obs = new MutationObserver(() => { if (!m.el.isConnected) { obs.disconnect(); if (!saved) resolve(false); } });
    obs.observe(document.body, { childList: true });
  });
}

async function importFrom(path: string, render: () => void) {
  try {
    await api.importSkill(path, false);
  } catch (e) {
    const msg = errMsg(e);
    const m = /EXISTS:([a-z0-9-]+)/.exec(msg);
    if (!m) throw e;
    if (!(await confirmDialog(`Replace “${m[1]}”?`, `A shared skill named “${m[1]}” already exists. Replace it with the imported one?`, "Replace", "danger"))) return;
    await api.importSkill(path, true);
  }
  render();
  offerReload();
}

// ---- Import from a folder (one skill or many), a .zip, a .md file or a GitHub link

/** Ask for a GitHub link. */
function linkDialog(): Promise<string | null> {
  return new Promise((res) => {
    let done = false;
    const input = h("input", { type: "text", placeholder: "https://github.com/owner/repo", spellcheck: false });
    const go = () => { const v = input.value.trim(); if (!v) { input.focus(); return; } done = true; res(v); m.close(); };
    const m = modal("Import skills from a link", h("div", { class: "form" },
      field("GitHub link", input, "A repository, or a folder inside one (…/tree/main/skills/pdf). Needs git installed."),
      h("small", { class: "muted" }, "Nebulon downloads it, shows the skills it finds, and imports only the ones you pick.")), [
      { label: "Cancel", onClick: (c) => { done = true; res(null); c(); } },
      { label: "Find skills", kind: "primary", onClick: () => go() },
    ]);
    input.addEventListener("keydown", (e) => { if (e.key === "Enter") go(); });
    const obs = new MutationObserver(() => { if (!m.el.isConnected) { obs.disconnect(); if (!done) res(null); } });
    obs.observe(document.body, { childList: true });
  });
}

/** Scan a source, let the user pick skills, import them. */
async function importSource(source: string, render: () => void) {
  const busy = toast(/^https?:/i.test(source) ? "Downloading and looking for skills…" : "Looking for skills…", "info", 60000);
  let scan;
  try { scan = await api.scanSkillSource(source); }
  catch (e) { busy.remove(); toast(errMsg(e), "error", 8000); return; }
  busy.remove();
  const temp = scan.temp;
  const cleanup = () => { if (temp) api.finishSkillImport(temp).catch(() => {}); };

  const boxes = scan.skills.map((s) => ({ s, box: h("input", { type: "checkbox", checked: !s.exists }) as HTMLInputElement }));
  const replaceAll = h("input", { type: "checkbox" }) as HTMLInputElement;
  const count = h("span", { class: "muted small" });
  const sync = () => { const n = boxes.filter((b) => b.box.checked).length; count.textContent = `${n} of ${boxes.length} selected`; };
  boxes.forEach((b) => b.box.addEventListener("change", sync));
  sync();
  const all = (v: boolean) => { boxes.forEach((b) => (b.box.checked = v)); sync(); };
  const anyExisting = scan.skills.some((s) => s.exists);
  let done = false;
  const m = modal(`Import skills (${scan.skills.length} found)`, h("div", { class: "form" },
    h("div", { class: "row" }, count, h("span", { class: "spacer" }),
      h("button", { class: "btn small", type: "button", onClick: () => all(true) }, "Select all"),
      h("button", { class: "btn small", type: "button", onClick: () => all(false) }, "None")),
    h("div", { class: "skill-pick" }, ...boxes.map(({ s, box }) => h("label", { class: "skill-pick-row" }, box,
      h("div", { class: "skill-main" },
        h("div", { class: "skill-name" }, h("code", {}, `/nebulon:${s.name}`), s.exists ? h("span", { class: "chip conflict" }, "already shared") : null, h("span", { class: "muted small" }, s.rel)),
        h("div", { class: "skill-desc muted" }, s.description || "No description"))))),
    anyExisting ? h("label", { class: "check" }, replaceAll, h("span", {}, "Replace skills that already exist", h("small", {}, "Otherwise those are skipped."))) : null,
    h("small", { class: "muted" }, "⚠ Only import skills from sources you trust: a skill can tell Claude to run the scripts that come with it.")), [
    { label: "Cancel", onClick: (c) => c() },
    { label: "Import", kind: "primary", onClick: async (close) => {
      const picked = boxes.filter((b) => b.box.checked).map((b) => b.s);
      if (!picked.length) { toast("Select at least one skill", "warn"); return; }
      let ok = 0, skipped = 0;
      const failed: string[] = [];
      for (const s of picked) {
        try { await api.importSkill(s.path, s.exists ? replaceAll.checked : false); ok++; }
        catch (e) { const msg = errMsg(e); if (/EXISTS:/.test(msg)) skipped++; else failed.push(`${s.name}: ${msg}`); }
      }
      done = true;
      close();
      cleanup();
      render();
      if (failed.length) toast(`Imported ${ok}. Failed: ${failed.join("; ")}`, "error", 9000);
      else toast(`Imported ${ok} skill${ok === 1 ? "" : "s"}${skipped ? `, skipped ${skipped} that already exist` : ""}`, "ok");
      if (ok) offerReload();
    } },
  ], { wide: true });
  const obs = new MutationObserver(() => { if (!m.el.isConnected) { obs.disconnect(); if (!done) cleanup(); } });
  obs.observe(document.body, { childList: true });
}

function importMenu(e: MouseEvent, render: () => void) {
  menuFrom(e, [
    { label: "Folder…", icon: "folder", hint: "one skill or many", onClick: async () => {
      const dir = await openDialog({ directory: true, title: "Choose a skill folder, or a folder containing skills" });
      if (typeof dir === "string") importSource(dir, render);
    } },
    { label: "File (.zip or .md)…", icon: "files", onClick: async () => {
      const file = await openDialog({ multiple: false, title: "Choose a .zip of skills, or a SKILL.md / .md file", filters: [{ name: "Skills", extensions: ["zip", "md"] }] });
      if (typeof file === "string") importSource(file, render);
    } },
    { label: "GitHub link…", icon: "branch", onClick: async () => {
      const url = await linkDialog();
      if (url) importSource(url, render);
    } },
  ]);
}

/** The Skills tab. `enabled` is the Settings checkbox for sharedSkills. */
export function skillsPanel(enabled: HTMLElement): HTMLElement {
  const list = h("div", { class: "skill-list" });
  const personal = h("div", { class: "skill-list" });
  const personalSec = h("section", { class: "settings-sec" });

  const row = (s: SkillInfo, actions: HTMLElement[]) =>
    h("div", { class: "skill-row" },
      h("div", { class: "skill-main" },
        h("div", { class: "skill-name" }, icon("sparkle", 13), h("code", {}, `/nebulon:${s.name}`), s.extraFiles ? h("span", { class: "muted small" }, ` + ${s.extraFiles} file${s.extraFiles > 1 ? "s" : ""}`) : null),
        h("div", { class: "skill-desc muted" }, s.description || "No description")),
      h("div", { class: "skill-actions" }, ...actions));

  const render = async () => {
    const [skills, mine] = await Promise.all([api.listSkills(), api.listPersonalSkills()]).catch((e) => { toast(errMsg(e), "error"); return [[], []] as SkillInfo[][]; });
    list.replaceChildren(...(skills.length ? skills.map((s) => row(s, [
      h("button", { class: "btn small", type: "button", onClick: async () => { if (await skillEditor(await api.readSkill(s.name))) render(); } }, "Edit"),
      h("button", { class: "icon-btn", type: "button", title: "Delete skill", onClick: async () => {
        if (!(await confirmDialog(`Delete “${s.name}”?`, "The skill is removed from the shared folder. Sessions already running keep it until they restart.", "Delete", "danger"))) return;
        await api.deleteSkill(s.name).catch((e) => toast(errMsg(e), "error"));
        render();
      } }, icon("trash", 14)),
    ])) : [h("div", { class: "empty-note muted" }, "No shared skills yet. Create one, import a skill folder, or copy in one of your personal skills below.")]));
    personalSec.hidden = !mine.length;
    personal.replaceChildren(...mine.map((s) => row(s, [
      s.shared
        ? h("span", { class: "muted small" }, "Shared ✓")
        : h("button", { class: "btn small", type: "button", onClick: () => importFrom(s.path, render).catch((e) => toast(errMsg(e), "error")) }, icon("plus", 12), " Share"),
    ])));
  };
  render();

  personalSec.append(h("h3", {}, "Your personal skills"),
    h("small", { class: "muted" }, "Skills in your own Claude folder (~/.claude/skills) only reach sessions that use that account. Share one to copy it into every session."),
    personal);

  return h("div", { class: "form" },
    h("section", { class: "settings-sec" }, h("h3", {}, "Shared skills"),
      enabled,
      h("small", { class: "muted" }, "Every Claude session Nebulon starts gets these skills, whichever account, Claude folder or project it uses. Type ", h("code", {}, "/nebulon:name"), " in a session, or let Claude pick a skill when its description fits. Changes reach a session when it starts or restarts."),
      h("div", { class: "row" },
        h("button", { class: "btn small primary", type: "button", onClick: async () => { if (await skillEditor()) render(); } }, icon("plus", 13), " New skill"),
        h("button", { class: "btn small", type: "button", onClick: (e: MouseEvent) => importMenu(e, render) }, icon("folder", 13), " Import…", icon("chevron", 12)),
        h("button", { class: "btn small", type: "button", onClick: () => api.openSkillsFolder().catch((e) => toast(errMsg(e), "error")) }, "Open folder")),
      list),
    personalSec);
}
