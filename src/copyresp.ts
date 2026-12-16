// Copy Claude's responses with their formatting. The text comes from the
// session's Claude Code transcript (Markdown, exactly as Claude wrote it), not
// from the terminal. The clipboard gets Markdown as plain text (editors, Slack,
// GitHub) and rendered HTML (Docs, Notion, email keep headings, lists, code).
import { marked } from "marked";
import { api, ClaudeResponse } from "./api";
import { store } from "./state";
import { h, modal, toast, errMsg } from "./ui";
import { icon } from "./icons";

const html = (md: string) => marked.parse(md, { async: false, gfm: true, breaks: false }) as string;

/** Text without Markdown symbols, for "plain text": paragraphs separated by
 *  a blank line, list items on their own lines with bullets or numbers. */
export function plainText(md: string): string {
  const div = document.createElement("div");
  div.innerHTML = html(md); // detached element: never shown, scripts don't run
  const clean = (t: string) => t.replace(/\s+\n/g, "\n").trim();
  const block = (el: Element, depth = 0): string => {
    const tag = el.tagName.toLowerCase();
    if (tag === "ul" || tag === "ol") {
      return [...el.children].filter((c) => c.tagName === "LI").map((li, i) => {
        const nested = [...li.children].filter((c) => c.tagName === "UL" || c.tagName === "OL");
        nested.forEach((n) => n.remove());
        const mark = tag === "ol" ? `${i + 1}.` : "•";
        const own = `${"  ".repeat(depth)}${mark} ${clean(li.textContent ?? "")}`;
        return [own, ...nested.map((n) => block(n, depth + 1))].join("\n");
      }).join("\n");
    }
    if (tag === "pre") return (el.textContent ?? "").replace(/\n$/, "");
    if (tag === "table") return [...el.querySelectorAll("tr")].map((tr) => [...tr.children].map((c) => clean(c.textContent ?? "")).join("\t")).join("\n");
    if (tag === "hr") return "";
    return clean(el.textContent ?? "");
  };
  return [...div.children].map((el) => block(el)).filter((t) => t !== "").join("\n\n");
}

export async function copyFormatted(md: string, mode: "rich" | "plain" = "rich") {
  if (mode === "plain") { await navigator.clipboard.writeText(plainText(md)); return; }
  const doc = `<meta charset="utf-8">${html(md)}`;
  try {
    await navigator.clipboard.write([new ClipboardItem({
      "text/plain": new Blob([md], { type: "text/plain" }),
      "text/html": new Blob([doc], { type: "text/html" }),
    })]);
  } catch {
    await navigator.clipboard.writeText(md); // no rich clipboard: Markdown still keeps the structure
  }
}

/** Copy the latest response of a Claude session. */
export async function copyLastResponse(id: string) {
  try {
    const [r] = await api.sessionResponses(id, 1);
    if (!r) { toast("Claude hasn't answered in this session yet.", "info"); return; }
    await copyFormatted(r.text);
    toast(`Copied Claude's last response (${r.text.split("\n").length} lines)`, "ok");
  } catch (e) { toast(errMsg(e), "warn"); }
}

const when = (iso?: string | null) => {
  if (!iso) return "";
  const d = new Date(iso);
  return isNaN(+d) ? "" : d.toLocaleString(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
};

/** Pick any recent response to copy. */
export async function copyResponseDialog(id: string) {
  let list: ClaudeResponse[] = [];
  try { list = await api.sessionResponses(id, 30); } catch (e) { toast(errMsg(e), "warn"); return; }
  if (!list.length) { toast("Claude hasn't answered in this session yet.", "info"); return; }
  const s = store.session(id);
  const done = (btn: HTMLElement, label: string) => { const old = btn.innerHTML; btn.textContent = label; setTimeout(() => { btn.innerHTML = old; }, 1400); };
  const items = list.map((r, i) => {
    const lines = r.text.split("\n");
    const copyBtn = h("button", { class: "btn small primary", type: "button", title: "Formatted (keeps headings, lists, code) and Markdown" }, icon("copy", 12), "Copy") as HTMLButtonElement;
    const plainBtn = h("button", { class: "btn small", type: "button", title: "Text only, no Markdown symbols" }, "Plain text") as HTMLButtonElement;
    copyBtn.onclick = () => copyFormatted(r.text).then(() => done(copyBtn, "Copied")).catch((e) => toast(errMsg(e), "error"));
    plainBtn.onclick = () => copyFormatted(r.text, "plain").then(() => done(plainBtn, "Copied")).catch((e) => toast(errMsg(e), "error"));
    return h("div", { class: "resp-item" },
      h("div", { class: "resp-head" },
        h("span", { class: "resp-prompt", title: r.prompt ?? "" }, i === 0 ? h("b", {}, "Latest · ") : null, r.prompt ? `“${r.prompt}”` : "Response"),
        h("span", { class: "muted small" }, when(r.at))),
      h("pre", { class: "resp-preview" }, lines.slice(0, 8).join("\n") + (lines.length > 8 ? `\n… ${lines.length - 8} more lines` : "")),
      h("div", { class: "resp-actions" }, copyBtn, plainBtn));
  });
  modal(`Copy a response${s ? ` · ${s.name}` : ""}`, h("div", { class: "form" },
    h("p", { class: "muted small" }, "Exactly what Claude wrote. “Copy” keeps the formatting when you paste into Docs, Notion or email, and gives Markdown to editors, Slack and GitHub."),
    h("div", { class: "resp-list" }, ...items)), [{ label: "Close", onClick: (c) => c() }], { wide: true });
}
