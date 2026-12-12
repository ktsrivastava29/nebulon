// Tiny DOM toolkit: element builder, modals, context menus, toasts.
import { icon } from "./icons";

type Attrs = Record<string, unknown> & { class?: string; style?: string };
type Child = Node | string | null | undefined | false;

export function h<K extends keyof HTMLElementTagNameMap>(tag: K, attrs: Attrs = {}, ...children: (Child | Child[])[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k.startsWith("on") && typeof v === "function") el.addEventListener(k.slice(2).toLowerCase(), v as EventListener);
    else if (k === "class") el.className = String(v);
    else if (k === "style") el.setAttribute("style", String(v));
    else if (k in el && typeof v !== "string") (el as any)[k] = v;
    else el.setAttribute(k, v === true ? "" : String(v));
  }
  for (const c of children.flat()) {
    if (c === null || c === undefined || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(c));
  }
  return el;
}

export function toast(msg: string, kind: "info" | "error" | "warn" | "ok" = "info", ms = 4200): HTMLElement {
  let root = document.getElementById("toasts");
  if (!root) document.body.append((root = h("div", { id: "toasts" })));
  const t = h("div", { class: `toast ${kind}` }, msg);
  root.append(t);
  setTimeout(() => t.classList.add("out"), ms);
  setTimeout(() => t.remove(), ms + 400);
  return t;
}

export function errMsg(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

export interface ModalHandle { close: () => void; el: HTMLElement }

export function modal(title: string, body: Node, actions: { label: string; kind?: string; onClick: (close: () => void) => unknown }[], opts: { wide?: boolean } = {}): ModalHandle {
  const backdrop = h("div", { class: "backdrop" });
  const close = () => {
    backdrop.remove();
    document.removeEventListener("keydown", onKey, true);
  };
  const onKey = (e: KeyboardEvent) => {
    // Only the topmost dialog reacts (a confirm can open on top of Settings).
    const all = document.querySelectorAll(".backdrop");
    if (all[all.length - 1] !== backdrop) return;
    if (e.key === "Escape") { e.stopPropagation(); close(); }
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); (backdrop.querySelector(".btn.primary") as HTMLButtonElement | null)?.click(); }
  };
  document.addEventListener("keydown", onKey, true);
  const dlg = h("div", { class: `modal${opts.wide ? " wide" : ""}`, role: "dialog" },
    h("div", { class: "modal-head" }, h("h2", {}, title), h("button", { class: "icon-btn", title: "Close (Esc)", onClick: close }, icon("x", 16))),
    h("div", { class: "modal-body" }, body),
    h("div", { class: "modal-foot" }, ...actions.map((a) =>
      h("button", { class: `btn ${a.kind ?? ""}`, onClick: async (ev: Event) => {
        const b = ev.currentTarget as HTMLButtonElement;
        b.disabled = true;
        try { await a.onClick(close); } catch (e) { toast(errMsg(e), "error", 7000); } finally { b.disabled = false; }
      } }, a.label))),
  );
  backdrop.append(dlg);
  backdrop.addEventListener("mousedown", (e) => { if (e.target === backdrop) close(); });
  document.body.append(backdrop);
  setTimeout(() => (dlg.querySelector("input:not([type=checkbox]):not([type=radio]),textarea,select") as HTMLElement | null)?.focus(), 30);
  return { close, el: dlg };
}

export function confirmDialog(title: string, message: string | Node, okLabel = "OK", kind = "primary"): Promise<boolean> {
  return new Promise((res) => {
    let done = false;
    const m = modal(title, typeof message === "string" ? h("p", {}, message) : message, [
      { label: "Cancel", onClick: (c) => { done = true; res(false); c(); } },
      { label: okLabel, kind, onClick: (c) => { done = true; res(true); c(); } },
    ]);
    const obs = new MutationObserver(() => { if (!m.el.isConnected) { obs.disconnect(); if (!done) res(false); } });
    obs.observe(document.body, { childList: true });
  });
}

export function promptDialog(title: string, label: string, value = ""): Promise<string | null> {
  return new Promise((res) => {
    let done = false;
    const input = h("input", { type: "text", value });
    const m = modal(title, h("label", { class: "field" }, h("span", {}, label), input), [
      { label: "Cancel", onClick: (c) => { done = true; res(null); c(); } },
      { label: "Save", kind: "primary", onClick: (c) => { done = true; res(input.value); c(); } },
    ]);
    input.addEventListener("keydown", (e) => { if (e.key === "Enter") { done = true; res(input.value); m.close(); } });
    setTimeout(() => input.select(), 40);
    const obs = new MutationObserver(() => { if (!m.el.isConnected) { obs.disconnect(); if (!done) res(null); } });
    obs.observe(document.body, { childList: true });
  });
}

export interface MenuItem {
  label?: string;
  icon?: string;
  hint?: string;
  danger?: boolean;
  disabled?: boolean;
  sep?: boolean;
  submenu?: MenuItem[];
  onClick?: () => unknown;
}

let openMenu: HTMLElement | null = null;
let openAnchor: HTMLElement | null = null;
export function closeMenu() {
  openMenu?.remove();
  openMenu = null;
  openAnchor?.classList.remove("open");
  openAnchor?.removeAttribute("aria-expanded");
  openAnchor = null;
}
document.addEventListener("mousedown", (e) => {
  if (!openMenu || openMenu.contains(e.target as Node)) return;
  // A click on the button that opened the menu closes it (toggle) without reopening.
  if (e.button === 0 && openAnchor?.contains(e.target as Node) && !openAnchor.matches(".srow, .crow, .grow, .pane-head")) {
    e.stopPropagation(); e.preventDefault(); closeMenu(); suppressClick = true; setTimeout(() => (suppressClick = false), 500); return;
  }
  closeMenu();
}, true);
let suppressClick = false;
document.addEventListener("click", (e) => { if (suppressClick) { suppressClick = false; e.stopPropagation(); e.preventDefault(); } }, true);
window.addEventListener("blur", () => closeMenu());
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && openMenu) closeMenu(); });
window.addEventListener("resize", () => closeMenu());

/** Keep an element fully inside the window. */
function clamp(el: HTMLElement, x: number, y: number) {
  const r = el.getBoundingClientRect();
  el.style.left = `${Math.max(6, Math.min(x, innerWidth - r.width - 6))}px`;
  el.style.top = `${Math.max(6, Math.min(y, innerHeight - r.height - 6))}px`;
}

/** Position a submenu beside its row: right if it fits, otherwise left; shifted up if needed. */
function placeSub(row: HTMLElement, sub: HTMLElement) {
  sub.classList.add("measuring");
  const rr = row.getBoundingClientRect();
  const sr = sub.getBoundingClientRect();
  sub.classList.remove("measuring");
  const fitsRight = rr.right + sr.width - 2 <= innerWidth - 6;
  const left = fitsRight ? rr.right - 2 : Math.max(6, rr.left - sr.width + 2);
  const top = Math.max(6, Math.min(rr.top - 5, innerHeight - sr.height - 6));
  sub.style.left = `${left}px`;
  sub.style.top = `${top}px`;
}

/**
 * Open a context menu at (x, y). Pass `anchor` (the button that opened it) to
 * highlight that button while the menu is open and let a second click close it.
 */
export function contextMenu(x: number, y: number, items: MenuItem[], anchor?: HTMLElement | null) {
  closeMenu();
  const build = (list: MenuItem[]): HTMLElement =>
    h("div", { class: "menu", role: "menu" }, ...list.map((it) => {
      if (it.sep) return h("div", { class: "menu-sep" });
      const row = h("div", { class: `menu-item${it.danger ? " danger" : ""}${it.disabled ? " disabled" : ""}${it.submenu ? " has-sub" : ""}${it.hint === "✓" ? " checked" : ""}`, role: "menuitem", tabindex: -1 },
        h("span", { class: "menu-ico" }, it.icon ? icon(it.icon, 14) : null), h("span", { class: "menu-label" }, it.label ?? ""), h("span", { class: "menu-hint" }, it.submenu ? "›" : it.hint ?? ""));
      if (it.submenu) {
        const sub = build(it.submenu);
        row.append(sub);
        row.addEventListener("mouseenter", () => placeSub(row, sub));
        row.addEventListener("click", (e) => { if (e.target === row || !sub.contains(e.target as Node)) { placeSub(row, sub); row.classList.toggle("sub-open"); } });
      } else if (!it.disabled) row.addEventListener("click", (e) => { e.stopPropagation(); closeMenu(); it.onClick?.(); });
      return row;
    }));
  const m = build(items);
  m.classList.add("root");
  document.body.append(m);
  clamp(m, x, y);
  openMenu = m;
  if (anchor) { openAnchor = anchor; anchor.classList.add("open"); anchor.setAttribute("aria-expanded", "true"); }
  // Keyboard: arrows move, Enter/Space picks, Right/Left enter/leave submenus.
  const rows = (menu: Element) => [...menu.querySelectorAll(":scope > .menu-item:not(.disabled)")] as HTMLElement[];
  m.tabIndex = -1;
  m.focus();
  m.addEventListener("keydown", (e) => {
    const cur = document.activeElement as HTMLElement | null;
    const menu = cur?.closest(".menu") ?? m;
    const list = rows(menu);
    const i = cur ? list.indexOf(cur) : -1;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      list[(i + (e.key === "ArrowDown" ? 1 : -1) + list.length) % list.length]?.focus();
    } else if ((e.key === "Enter" || e.key === " ") && cur?.classList.contains("menu-item")) {
      e.preventDefault();
      if (cur.classList.contains("has-sub")) { const sub = cur.querySelector(":scope > .menu") as HTMLElement; placeSub(cur, sub); cur.classList.add("sub-open"); rows(sub)[0]?.focus(); }
      else cur.click();
    } else if (e.key === "ArrowRight" && cur?.classList.contains("has-sub")) {
      e.preventDefault();
      const sub = cur.querySelector(":scope > .menu") as HTMLElement; placeSub(cur, sub); cur.classList.add("sub-open"); rows(sub)[0]?.focus();
    } else if (e.key === "ArrowLeft" && menu !== m) {
      e.preventDefault();
      const parent = menu.parentElement as HTMLElement; parent.classList.remove("sub-open"); parent.focus();
    } else if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); closeMenu(); }
  });
}

/** Open a menu under the element that was clicked, highlighting it while open. */
export function menuFrom(e: MouseEvent, items: MenuItem[], align: "left" | "right" = "left", above = false) {
  e.stopPropagation();
  const el = e.currentTarget as HTMLElement;
  const b = el.getBoundingClientRect();
  contextMenu(b.left, b.bottom + 4, items, el);
  const m = openMenu;
  if (!m) return;
  if (align === "right") clamp(m, b.right - m.offsetWidth, b.bottom + 4);
  if (above) m.style.top = `${Math.max(6, b.top - m.offsetHeight - 6)}px`;
}

export function field(label: string, input: HTMLElement, hint?: string) {
  return h("label", { class: "field" }, h("span", {}, label), input, hint ? h("small", {}, hint) : null);
}

export function select(options: [string, string][], value: string): HTMLSelectElement {
  return h("select", {}, ...options.map(([v, l]) => h("option", { value: v, selected: v === value }, l)));
}

export function shortPath(p: string, max = 42) {
  const s = p.replace(/\\/g, "/");
  if (s.length <= max) return s;
  const parts = s.split("/");
  return "…/" + parts.slice(-2).join("/");
}
