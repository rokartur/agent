// Appearance, colors and typography (T3-143, T3-144, T3-145): the contract with the rest of the app.
//
//   main.tsx          `installAppearance()` instead of `showTheme()`, before `createRoot`: it paints the saved theme,
//                     fonts and sizes synchronously, so the first frame is already the user's, and it keeps the page in
//                     step with the system (scheme, reduced motion, contrast, forced colors), with other windows
//                     (the `storage` event), with the themes published for this computer and with two keys (below). It returns what undoes it.
//   settings page     `<AppearancePage close={...} />` from ./appearance-page, a page like SettingsPage.
//   consumers         `useAppearance()` in React, `appearanceSnapshot()` / `subscribeAppearance()` outside it (xterm,
//                     CodeMirror): the family and size the terminal and code draw with, the chat width, the shared
//                     panel width, whether the composer keeps its branch and worktree controls in a started thread
//                     (`persistComposerContextStrip`), the panel animation time and the environment mark.
//   keys              `mod+alt+shift+a` cycles system, light, dark. `mod+alt+a` takes custom CSS off when it is in use
//                     (the way back from CSS that hides the interface), otherwise it calls `openPage` and sends the
//                     `appearance:select-theme` event, for whatever picks a theme. Both work from any field.
//   CSS variables     on the root: --appearance-font-{sans,code,composer,terminal}, --appearance-font-size-{ui,prompt,
//                     code,terminal}, --appearance-panel-duration, --appearance-glass, --appearance-syntax-*;
//                     attributes data-chat-width, data-env-identification, data-shared-panel-width,
//                     data-reduced-motion, data-high-contrast, data-forced-colors, data-glass, data-code-font.
import "./appearance.css";
import { createDocumentApplier, mediaQueries, readEnv } from "./appearance-apply";
import { STORAGE_KEY, resolveEffective, terminalChoices, terminalFontOf, type Env } from "./appearance-model";
import { createAppearanceStore, knownThemes, type AppearanceStore, type State } from "./appearance-store";
import { startPublishedThemes } from "./appearance-published";
import { startAppIcon } from "./app-icon";
import { useSyncExternalStore } from "react";

let singleton: AppearanceStore | null = null;

function deviceStorage(): Pick<Storage, "getItem" | "setItem"> | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** The one store of this window. Made on first use, which also paints it. */
export function appearanceStore(): AppearanceStore {
  singleton ??= createAppearanceStore({ storage: deviceStorage(), env: readEnv, apply: createDocumentApplier().apply });
  return singleton;
}

export type InstallOptions = {
  /** What `mod+alt+a` does when no custom CSS is in use: open the appearance page, say. */
  openPage?: () => void;
};

const NEXT_SCHEME = { system: "light", light: "dark", dark: "system" } as const;

let installed: (() => void) | null = null;

/** The bootstrap: apply the saved appearance before the first paint and keep it current. Safe to call twice. */
export function installAppearance(options: InstallOptions = {}): () => void {
  if (installed) return installed;
  const store = appearanceStore();
  const abort = new AbortController();
  const { signal } = abort;
  for (const query of mediaQueries()) query.addEventListener("change", () => store.refresh(), { signal });
  window.addEventListener(
    "storage",
    (event) => (event.key === STORAGE_KEY || event.key === null ? store.reload() : undefined),
    { signal },
  );
  window.addEventListener(
    "keydown",
    (event) => {
      // AltGr is Ctrl+Alt on Windows and Linux layouts such as the Polish one: it types, it is not a shortcut.
      if (
        event.isComposing ||
        event.repeat ||
        event.getModifierState("AltGraph") ||
        event.code !== "KeyA" ||
        !event.altKey
      )
        return;
      const mac = readEnv().mac;
      if (mac ? !event.metaKey || event.ctrlKey : !event.ctrlKey || event.metaKey) return;
      event.preventDefault();
      if (event.shiftKey) {
        store.update({ scheme: NEXT_SCHEME[store.getState().settings.scheme] });
        return;
      }
      if (store.getState().activeCss) store.rescue();
      else {
        window.dispatchEvent(new CustomEvent("appearance:select-theme"));
        options.openPage?.();
      }
    },
    { capture: true, signal },
  );
  const stopPublished = startPublishedThemes(store);
  const stopAppIcon = startAppIcon(store);
  installed = () => {
    abort.abort();
    stopPublished();
    stopAppIcon();
    installed = null;
  };
  return installed;
}

/** The appearance state as React reads it. */
export function useAppearance(): State {
  const store = appearanceStore();
  return useSyncExternalStore(store.subscribe, store.getState, store.getState);
}

export type AppearanceSnapshot = {
  mode: "light" | "dark";
  chatWidth: "comfortable" | "wide" | "full";
  sharedPanelWidth: boolean;
  /** Whether the branch and worktree controls stay under the composer once a thread has started. */
  persistComposerContextStrip: boolean;
  environmentIdentification: "artwork" | "pill" | "none";
  /** The animation time of panels in ms; 0 when motion is reduced. */
  panelAnimationMs: number;
  reducedMotion: boolean;
  /** What xterm draws with: a concrete font-family list and a size in px. */
  terminal: { family: string; size: number };
  /** Which of the terminal's font, size and colors the user chose here, over those of their Ghostty config. */
  terminalChoices: ReturnType<typeof terminalChoices>;
  /** The size of code and diffs in px. */
  codeSize: number;
  /** Syntax colors of the theme in use by class (keyword, string, ...), where it brings them. */
  syntax: Record<string, string>;
};

const snapshots = new WeakMap<State, AppearanceSnapshot>();

/** The values outside React reads; the same object until something changes. */
export function appearanceSnapshot(): AppearanceSnapshot {
  const state = appearanceStore().getState();
  let snapshot = snapshots.get(state);
  if (!snapshot) {
    const env: Env = readEnv();
    const settings = state.shown;
    const effective = resolveEffective(settings, env);
    const theme = knownThemes(state).findLast((candidate) => candidate.id === effective.themeId);
    snapshot = {
      mode: effective.mode,
      chatWidth: settings.chatWidth,
      sharedPanelWidth: settings.sharedPanelWidth,
      persistComposerContextStrip: settings.persistComposerContextStrip,
      environmentIdentification: settings.environmentIdentification,
      panelAnimationMs: effective.panelAnimationMs,
      reducedMotion: effective.reducedMotion,
      terminal: terminalFontOf(settings),
      terminalChoices: terminalChoices(settings, effective),
      codeSize: settings.fontSizeCode,
      syntax: theme ? { ...theme.syntax?.[effective.mode] } : {},
    };
    snapshots.set(state, snapshot);
  }
  return snapshot;
}

export function subscribeAppearance(listener: () => void): () => void {
  return appearanceStore().subscribe(listener);
}
