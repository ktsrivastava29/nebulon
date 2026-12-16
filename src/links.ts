// Opening links from terminals: the first click asks which browser (and which
// Chrome/Edge/Brave profile), then every link opens there. Changeable in
// Settings → General → Open links with.
import { api, BrowserInfo, LinkBrowser } from "./api";
import { store } from "./state";
import { h, modal, toast, errMsg } from "./ui";
import { icon } from "./icons";

export type LinkOption = { key: string; label: string; choice: LinkBrowser };

const keyOf = (c: LinkBrowser) => `${c.browser}|${c.profile ?? ""}`;
export const currentKey = () => (store.ws.settings.linkBrowser ? keyOf(store.ws.settings.linkBrowser) : "");

/** Every choice: system default, each browser, and each profile of browsers that have several. */
export function linkOptions(browsers: BrowserInfo[]): LinkOption[] {
  const out: LinkOption[] = [{ key: "system|", label: "System default browser", choice: { browser: "system", profile: null } }];
  for (const b of browsers) {
    if (b.profiles.length > 1) {
      for (const p of b.profiles) out.push({ key: keyOf({ browser: b.id, profile: p.dir }), label: `${b.name} — ${p.name}`, choice: { browser: b.id, profile: p.dir } });
    } else {
      const only = b.profiles[0]?.dir ?? null;
      out.push({ key: keyOf({ browser: b.id, profile: only }), label: b.name, choice: { browser: b.id, profile: only } });
    }
  }
  return out;
}

export async function saveLinkChoice(choice: LinkBrowser | null) {
  const s = structuredClone(store.ws.settings);
  s.linkBrowser = choice;
  await api.updateSettings(s);
  await store.refresh();
}

/** Ask which browser to use. Resolves with the choice (already saved), or null if cancelled. */
export async function chooseBrowser(url?: string): Promise<LinkBrowser | null> {
  let browsers: BrowserInfo[] = [];
  try { browsers = await api.listBrowsers(); } catch (e) { toast(errMsg(e), "warn"); }
  const opts = linkOptions(browsers);
  const cur = currentKey();
  let picked = opts.find((o) => o.key === cur) ?? opts.find((o) => o.choice.browser !== "system") ?? opts[0];
  return new Promise((resolve) => {
    const list = h("div", { class: "browser-list" }, ...opts.map((o) => {
      const radio = h("input", { type: "radio", name: "link-browser", value: o.key, checked: o === picked }) as HTMLInputElement;
      radio.addEventListener("change", () => { picked = o; });
      return h("label", { class: "browser-opt" }, radio, h("span", {}, o.label));
    }));
    let done = false;
    const finish = (v: LinkBrowser | null) => { if (!done) { done = true; resolve(v); } };
    const m = modal(url ? "Open links with…" : "Open links with", h("div", { class: "form" },
      url ? h("p", { class: "muted small link-url" }, icon("link", 12), " ", url.length > 90 ? url.slice(0, 90) + "…" : url) : null,
      list,
      h("p", { class: "muted small" }, "Nebulon remembers this and opens every link from your sessions there. Change it any time in Settings → Links.")), [
      { label: "Cancel", onClick: (close) => { close(); finish(null); } },
      { label: url ? "Open" : "Save", kind: "primary", onClick: async (close) => {
        try { await saveLinkChoice(picked.choice); } catch (e) { toast(errMsg(e), "error"); return; }
        close();
        finish(picked.choice);
      } },
    ]);
    new MutationObserver((_, obs) => { if (!m.el.isConnected) { obs.disconnect(); finish(null); } }).observe(document.body, { childList: true, subtree: true });
  });
}

/** Open one of Nebulon's own links (release notes, GitHub). Never asks:
 *  system default browser, or the links browser if the user chose that. */
export function openAppLink(url: string) {
  api.openUrl(url, true).catch((e) => toast(errMsg(e), "warn", 8000));
}

/** Open a link the user clicked: ask the first time, then always use the saved browser. */
export async function openLink(url: string) {
  if (!store.ws.settings.linkBrowser && !(await chooseBrowser(url))) return;
  try { await api.openUrl(url); }
  catch (e) {
    toast(errMsg(e), "warn", 8000);
    // The saved browser is gone: ask again.
    if (/wasn't found/.test(errMsg(e)) && (await chooseBrowser(url))) api.openUrl(url).catch((err) => toast(errMsg(err), "error"));
  }
}
