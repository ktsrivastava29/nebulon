// Updates: check GitHub for a newer release, ask, then let Nebulon replace
// itself (the Rust side runs the verified installer and starts it again).
import { api, UpdateInfo } from "./api";
import { h, modal, toast, errMsg } from "./ui";
import { openAppLink } from "./links";

let found: UpdateInfo | null = null;
let notify: () => void = () => {};
const SKIP = "nebulon.skipUpdate";

/** A newer version found by the background check, unless the user skipped it. */
export const pendingUpdate = () => found;

/** Changelog Markdown → simple readable blocks (headings and bullets only). */
function notesView(md: string): HTMLElement {
  const box = h("div", { class: "update-notes" });
  for (const raw of md.split("\n")) {
    const line = raw.trim();
    if (!line) continue;
    const text = line.replace(/^#+\s*|^-\s*/, "").replace(/\*\*|`/g, "");
    if (line.startsWith("## ")) box.append(h("h3", {}, text.replace(/^\[([^\]]+)\].*$/, "Version $1")));
    else if (line.startsWith("### ")) box.append(h("h4", {}, text));
    else if (line.startsWith("- ")) box.append(h("p", { class: "bullet" }, text));
    else box.append(h("p", {}, text));
  }
  return box;
}

function offer(u: UpdateInfo) {
  modal(`Update to Nebulon ${u.latest}?`, h("div", { class: "form" },
    h("p", {}, `You have ${u.current}. `, u.canInstall
      ? "Nebulon will close for a few seconds, install the new version and open again. Your sessions resume where they were."
      : "This copy wasn't installed with the Nebulon installer, so it can't update itself. Download the new version from GitHub instead."),
    u.notes ? notesView(u.notes) : h("p", { class: "muted small" }, "See what's new on GitHub."),
    u.canInstall ? h("p", { class: "muted small" }, "Sessions in skip-permissions mode stay paused after the restart until you start them, as after any restart.") : null), [
    { label: "Skip this version", onClick: (close) => { try { localStorage.setItem(SKIP, u.latest); } catch { /* storage off */ } found = null; notify(); close(); } },
    { label: "Later", onClick: (close) => close() },
    u.canInstall
      ? { label: "Update now", kind: "primary", onClick: async (close) => {
          await api.installUpdate(u.latest);
          close();
          toast("Updating… Nebulon will open again in a few seconds.", "info", 30000);
        } }
      : { label: "Open download page", kind: "primary", onClick: (close) => { openAppLink(u.url); close(); } },
  ]);
}

/** The update button: check now and say what was found. */
export async function checkForUpdates() {
  const busy = toast("Checking for updates…", "info", 20000);
  try {
    const u = await api.checkUpdate();
    busy.remove();
    if (!u.available) { toast(`You have the latest version (${u.current}).`, "ok", 5000); return; }
    found = u;
    notify();
    offer(u);
  } catch (e) { busy.remove(); toast(errMsg(e), "error", 8000); }
}

/** Open the offer for an update the background check found. */
export function showPendingUpdate() { if (found) offer(found); }

/** Check quietly at start and twice a day; show the result in the status bar. */
export function watchUpdates(onChange: () => void) {
  notify = onChange;
  const quiet = async () => {
    try {
      const u = await api.checkUpdate();
      let skipped = "";
      try { skipped = localStorage.getItem(SKIP) ?? ""; } catch { /* storage off */ }
      const next = u.available && u.latest !== skipped ? u : null;
      if (next?.latest !== found?.latest) { found = next; notify(); }
    } catch { /* offline: try again later */ }
  };
  setTimeout(quiet, 8000);
  setInterval(quiet, 12 * 3600 * 1000);
  // Just restarted after an update?
  api.updateResult().then((r) => {
    if (!r) return;
    const [wanted, ok, log] = r;
    if (ok) toast(`Updated to Nebulon ${wanted}`, "ok", 7000);
    else toast(`The update to ${wanted} didn't finish, so you still have this version. Details: ${log}`, "error", 15000);
  }).catch(() => {});
}
