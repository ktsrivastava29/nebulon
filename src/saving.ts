// Save a terminal's output, or a Claude conversation, to a file you choose.
import { save } from "@tauri-apps/plugin-dialog";
import { api } from "./api";
import { store } from "./state";
import { toast, errMsg } from "./ui";
import { terminalText } from "./terminals";

const stamp = () => new Date().toISOString().slice(0, 16).replace(/[:T]/g, "-");
const safe = (s: string) => s.replace(/[^\w.-]+/g, "_").slice(0, 60) || "session";

async function pick(defaultName: string, ext: string, label: string): Promise<string | null> {
  const path = await save({ title: label, defaultPath: defaultName, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] }).catch(() => null);
  return typeof path === "string" && path ? path : null;
}

/** Everything the terminal holds (scrollback and screen) as plain text. */
export async function saveOutput(id: string) {
  const s = store.session(id);
  const text = terminalText(id);
  if (!text.trim()) { toast("Nothing to save yet: open the session first.", "info"); return; }
  const path = await pick(`${safe(s?.name ?? "session")}-${stamp()}.txt`, "txt", "Save output");
  if (!path) return;
  try { await api.saveText(path, text); toast(`Saved ${text.split("\n").length - 1} lines`, "ok"); }
  catch (e) { toast(errMsg(e), "error"); }
}

/** The whole Claude conversation (your prompts and Claude's answers) as Markdown. */
export async function exportConversation(id: string) {
  const s = store.session(id);
  let turns;
  try { turns = (await api.sessionResponses(id, 500)).reverse(); } catch (e) { toast(errMsg(e), "warn"); return; }
  if (!turns.length) { toast("Claude hasn't answered in this session yet.", "info"); return; }
  const parts = [`# ${s?.name ?? "Conversation"}`, "", `Exported from Nebulon on ${new Date().toLocaleString()}${s ? ` · ${s.cwd}` : ""}`, ""];
  for (const t of turns) {
    const prompt = t.promptFull ?? t.prompt;
    if (prompt) parts.push("## You", "", prompt, "");
    parts.push("## Claude", "", t.text, "");
  }
  const path = await pick(`${safe(s?.name ?? "conversation")}-${stamp()}.md`, "md", "Export conversation");
  if (!path) return;
  try { await api.saveText(path, parts.join("\n")); toast(`Exported ${turns.length} turn${turns.length === 1 ? "" : "s"}`, "ok"); }
  catch (e) { toast(errMsg(e), "error"); }
}
