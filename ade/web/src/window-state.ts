import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { appearanceStore, subscribeAppearance } from "./appearance";
import { windowTheme } from "./ipc";

/** Whether the page draws the window's buttons (`window-caption.tsx`): macOS puts its own over the page. */
export const ownsCaption = () => isTauri() && !navigator.userAgent.includes("Mac");

/** The window's own state on the root, for the css: `data-inactive` without the keyboard, `data-fullscreen`. */
export function watchWindow() {
  if (!isTauri()) return;
  const root = document.documentElement;
  if (ownsCaption()) root.dataset.caption = navigator.userAgent.includes("Windows") ? "windows" : "linux";
  const appWindow = getCurrentWindow();
  // Not the page's own blur: a browser tab is a web view beside it, which takes the keyboard inside the window.
  void appWindow.onFocusChanged(({ payload: focused }) => root.toggleAttribute("data-inactive", !focused));

  let after: ReturnType<typeof setTimeout>;
  const measure = () => void appWindow.isFullscreen().then((full) => root.toggleAttribute("data-fullscreen", full));
  measure();
  window.addEventListener("resize", () => {
    measure();
    // macOS sets the state only once its animation ends, after the last resize.
    clearTimeout(after);
    after = setTimeout(measure, 800);
  });
}

/** Keeps the window's frame, menus and dialogs in the light or dark the interface shows. */
export function followTheme() {
  if (!isTauri()) return;
  let sent: "system" | "light" | "dark" | undefined;
  const send = () => {
    const { scheme } = appearanceStore().getState().shown;
    if (scheme === sent) return;
    sent = scheme;
    void windowTheme(scheme === "system" ? null : scheme);
  };
  send();
  subscribeAppearance(send);
}
