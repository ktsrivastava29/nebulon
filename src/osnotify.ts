// Window focus as the OS reports it (via Tauri). document.hasFocus() can stay
// true in the webview after another app comes to the front. System
// notifications themselves are sent by the Rust core (osnotify.rs), which keeps
// running while the window is minimised.
import { getCurrentWindow } from "@tauri-apps/api/window";

let focused = document.hasFocus();

/** Whether Nebulon's window is the active one. */
export const appFocused = () => focused;

export function initFocus(onFocus: () => void) {
  getCurrentWindow().onFocusChanged(({ payload }) => {
    focused = payload;
    if (payload) onFocus();
  }).catch(() => {
    window.addEventListener("focus", () => { focused = true; onFocus(); });
    window.addEventListener("blur", () => { focused = false; });
  });
}
