// Speech to text, on this computer (whisper.cpp in the Rust core). Click the
// mic (or press the shortcut) to listen, again to stop; the words are typed
// into the session's prompt for you to check, never sent automatically.
// Esc while listening cancels.
import { listen } from "@tauri-apps/api/event";
import { api, DictationModel } from "./api";
import { store } from "./state";
import { h, modal, toast, errMsg } from "./ui";
import { icon } from "./icons";
import { pasteText, focusTerm } from "./terminals";

type Phase = "idle" | "starting" | "listening" | "transcribing";
let phase: Phase = "idle";
let target: string | null = null;
let startedAt = 0;
let pill: HTMLElement | null = null;
let timer = 0;
let onChange: () => void = () => {};

export const dictationPhase = (id: string): Phase => (target === id ? phase : "idle");
export function initDictation(changed: () => void) {
  onChange = changed;
  listen<number>("dictation-level", (e) => {
    const bar = pill?.querySelector<HTMLElement>(".dict-level i");
    if (bar) bar.style.width = `${Math.round(Math.min(1, e.payload) * 100)}%`;
  }).catch(() => {});
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && (phase === "listening" || phase === "starting")) { e.preventDefault(); e.stopPropagation(); void cancel(); }
  }, true);
}

const modelId = () => store.ws.settings.dictationModel ?? "tiny";

function setPhase(p: Phase, id: string | null) {
  phase = p;
  target = p === "idle" ? null : id;
  renderPill();
  onChange();
}

function renderPill() {
  clearInterval(timer);
  pill?.remove();
  pill = null;
  if (phase === "idle" || !target) return;
  const body = document.querySelector<HTMLElement>(`[data-pane="${target}"] .pane-body`);
  if (!body) return;
  const time = h("span", { class: "dict-time" }, "0:00");
  pill = h("div", { class: `dict-pill ${phase}` },
    phase === "transcribing" ? h("span", { class: "spin" }) : h("span", { class: "dict-dot" }),
    h("span", { class: "dict-label" }, phase === "transcribing" ? "Writing down what you said…" : phase === "starting" ? "Starting the microphone…" : "Listening"),
    phase === "listening" ? h("span", { class: "dict-level" }, h("i", {})) : null,
    phase === "listening" ? time : null,
    phase === "listening" ? h("button", { class: "btn small primary", type: "button", onClick: () => void toggleDictation(target) }, "Done") : null,
    phase !== "transcribing" ? h("button", { class: "btn small", type: "button", title: "Cancel (Esc)", onClick: () => void cancel() }, "Cancel") : null);
  body.append(pill);
  if (phase === "listening") {
    timer = window.setInterval(() => {
      const s = Math.floor((Date.now() - startedAt) / 1000);
      time.textContent = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
      if (s >= 120) void toggleDictation(target); // the core stops at 2 minutes too
    }, 250);
  }
}

async function cancel() {
  const id = target;
  await api.dictationCancel().catch(() => {});
  setPhase("idle", null);
  if (id) focusTerm(id);
}

/** Mic button / shortcut: start listening in a session, or stop and type the words. */
export async function toggleDictation(id: string | null) {
  if (!id) return;
  if (phase === "transcribing" || phase === "starting") return;
  if (phase === "listening") {
    const into = target ?? id;
    setPhase("transcribing", into);
    try {
      const text = await api.dictationStop();
      setPhase("idle", null);
      if (text) pasteText(into, text);
      else toast("Didn't catch anything. Try again, a little closer to the microphone.", "info", 4000);
    } catch (e) { setPhase("idle", null); toast(errMsg(e), "error", 8000); }
    focusTerm(into);
    return;
  }
  const models = await api.dictationModels().catch(() => [] as DictationModel[]);
  if (!models.find((m) => m.id === modelId())?.downloaded) {
    const ok = await setupDialog(models);
    if (!ok) return;
  }
  setPhase("starting", id);
  try {
    await api.dictationStart();
    startedAt = Date.now();
    setPhase("listening", id);
  } catch (e) {
    setPhase("idle", null);
    toast(errMsg(e), "error", 10000);
  }
}

/** Model picker with download, shared by the first-use dialog and Settings → Voice. */
export function modelChooser(initial: string, onPick: (id: string) => void): { el: HTMLElement; refresh: () => Promise<void>; selected: () => string; ensure: () => Promise<boolean> } {
  let selected = initial;
  let models: DictationModel[] = [];
  const list = h("div", { class: "dict-models" });
  const status = h("div", { class: "dict-status muted small" });
  const draw = () => {
    list.replaceChildren(...models.map((m) => {
      const radio = h("input", { type: "radio", name: "dict-model", checked: m.id === selected }) as HTMLInputElement;
      radio.addEventListener("change", () => { selected = m.id; onPick(m.id); draw(); });
      const del = m.downloaded ? h("button", { class: "btn small ghost", type: "button", title: `Delete the ${m.name} model (${m.mb} MB)`, onClick: async (e: Event) => {
        e.preventDefault();
        await api.dictationDelete(m.id).catch((err) => toast(errMsg(err), "error"));
        await refresh();
      } }, icon("trash", 12)) : null;
      return h("label", { class: `dict-model${m.id === selected ? " sel" : ""}` }, radio,
        h("span", { class: "dict-model-text" }, h("b", {}, `${m.name} `), h("span", { class: "muted small" }, `${m.mb} MB${m.downloaded ? " · downloaded" : ""}`), h("small", {}, m.note)),
        del);
    }));
  };
  const refresh = async () => { models = await api.dictationModels().catch(() => []); draw(); };
  const ensure = async () => {
    const m = models.find((x) => x.id === selected);
    if (!m || m.downloaded) return !!m;
    status.textContent = `Downloading the ${m.name} model (${m.mb} MB)… 0%`;
    const un = await listen<{ id: string; progress: number }>("dictation-download", (e) => {
      if (e.payload.id === m.id) status.textContent = `Downloading the ${m.name} model (${m.mb} MB)… ${Math.round(e.payload.progress * 100)}%`;
    });
    try {
      await api.dictationDownload(m.id);
      status.textContent = `${m.name} model ready.`;
      await refresh();
      return true;
    } catch (e) { status.textContent = errMsg(e); return false; }
    finally { un(); }
  };
  void refresh();
  return { el: h("div", { class: "form" }, list, status), refresh, selected: () => selected, ensure };
}

async function saveModel(id: string) {
  const s = structuredClone(store.ws.settings);
  s.dictationModel = id;
  await api.updateSettings(s);
  await store.refresh();
}

/** First use: explain, pick a model, download it. Resolves true when ready. */
function setupDialog(_models: DictationModel[]): Promise<boolean> {
  return new Promise((resolve) => {
    let done = false;
    const finish = (v: boolean) => { if (!done) { done = true; resolve(v); } };
    const chooser = modelChooser(modelId(), () => {});
    const m = modal("Turn on speech to text", h("div", { class: "form" },
      h("p", {}, "Talk instead of typing. Your voice is turned into text ", h("b", {}, "on this computer"), ", with the open-source Whisper model. No audio or text is sent anywhere."),
      h("p", { class: "muted small" }, "Pick a model to download once. You can change it later in Settings → Voice."),
      chooser.el), [
      { label: "Cancel", onClick: (c) => { c(); finish(false); } },
      { label: "Download and start", kind: "primary", onClick: async (c) => {
        const ok = await chooser.ensure();
        if (!ok) return;
        await saveModel(chooser.selected()).catch(() => {});
        c();
        finish(true);
      } },
    ]);
    new MutationObserver((_, obs) => { if (!m.el.isConnected) { obs.disconnect(); finish(false); } }).observe(document.body, { childList: true, subtree: true });
  });
}
