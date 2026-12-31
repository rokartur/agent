// As in T3 Code's apps/web/src/shortcuts/dispatcher.ts, read the focus on each key press.
// Workspace scopes provide panel, route and turn state. Other conditions fall back to the page.
import { useEffect, useRef } from "react";
import { CONTEXT_ALIASES } from "./keys-rules";

/** T3 Code's context keys (`docs/user/keybindings.md`), in its order. */
export const T3_CONTEXT_KEYS = [
  "terminalFocus",
  "terminalOpen",
  "previewFocus",
  "previewOpen",
  "rightPanelOpen",
  "modelPickerOpen",
  "usagePageOpen",
  "composerFocus",
  "draftThreadRoute",
  "turnRunning",
  "composerEmpty",
  "editableFocus",
  "isMac",
  "isWeb",
  "isDesktop",
] as const;

/** Focus and workspace conditions specific to ADE. */
export const ADE_CONTEXT_KEYS = [
  "threadFocus",
  "editorFocus",
  "browserFocus",
  "diffFocus",
  "menuOpen",
  "multipleThreads",
] as const;

export type ContextKey = (typeof T3_CONTEXT_KEYS)[number] | (typeof ADE_CONTEXT_KEYS)[number];
export type ContextValues = Partial<Record<ContextKey, boolean>>;

type Node = Pick<Element, "closest"> & Partial<Pick<Element, "getAttribute" | "id">>;
type Page = Pick<Document, "querySelector">;

const SELECTORS = {
  terminal: ".xterm, [data-terminal], [data-terminal-owner]",
  editor: ".cm-editor",
  browser: "[data-browser-tab]",
  diff: "[data-diff-review]",
  preview: "[data-browser-tab], [data-preview-panel-mode], [data-file-preview]",
  composer: '[data-slot="prompt-input-textarea"]',
  composerForm: '[data-slot="prompt-input"]',
  // T3 Code's lib/editableFocus.ts.
  editable:
    'input, textarea, select, [contenteditable=""], [contenteditable="true"], [contenteditable="plaintext-only"], [role="textbox"], [role="spinbutton"]',
  menu: '[role="menu"], [role="menubar"], [role="listbox"]',
} as const;

const providers = new Set<() => ContextValues>();

/**
 * Says what only the workspace knows (the open panels, the page, the turn) for every key press until the returned
 * function runs. Later providers win over earlier ones.
 */
export function provideKeyContext(read: () => ContextValues) {
  providers.add(read);
  return () => void providers.delete(read);
}

/** Provides `values` while the component is mounted, as they are at its latest render. */
export function useKeyContextValues(values: ContextValues) {
  const latest = useRef(values);
  latest.current = values;
  useEffect(() => provideKeyContext(() => latest.current), []);
}

function provided(): ContextValues {
  const values: ContextValues = {};
  for (const read of providers) {
    try {
      Object.assign(values, read());
    } catch (error) {
      console.error("ade: a key context provider failed", error);
    }
  }
  return values;
}

/** The platform keys, which hold whatever has the focus. */
export function platformContext(): Record<"isMac" | "isDesktop" | "isWeb", boolean> {
  const isMac = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");
  const internals =
    typeof window === "undefined"
      ? undefined
      : (window as { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } }).__TAURI_INTERNALS__;
  // The paired phone's page answers Tauri's calls itself, as the window "mobile".
  const isDesktop = !!internals && internals.metadata?.currentWindow?.label !== "mobile";
  return { isMac, isDesktop, isWeb: !isDesktop };
}

/**
 * Where the focus counts from: a menu or list that a portal draws outside its pane counts as the control that opened
 * it, so a terminal's menu still reads as the terminal.
 */
function origin(focused: Node | null, page: Page | null): Node | null {
  const popup = focused?.closest(SELECTORS.menu) as Node | null | undefined;
  if (!popup || !page) return focused;
  const id = popup.id;
  const owner =
    (id && (page.querySelector(`[aria-controls="${cssEscape(id)}"], [aria-owns="${cssEscape(id)}"]`) as Node | null)) ||
    (page.querySelector('[aria-expanded="true"][aria-haspopup]') as Node | null);
  return owner ?? focused;
}

function cssEscape(text: string) {
  return typeof CSS !== "undefined" && CSS.escape ? CSS.escape(text) : text.replace(/["\\]/g, "\\$&");
}

function activeElement(): Node | null {
  return typeof document === "undefined" ? null : (document.activeElement as Node | null);
}

function currentPage(): Page | null {
  return typeof document === "undefined" ? null : document;
}

const inside = (node: Node | null, selector: string) => !!node?.closest(selector);

/**
 * Reads the context keys for a press with the focus on `focused`: what a provider says first, then the page. Each key
 * is read once, when a rule's condition first names it. An unknown key is false, as in T3 Code.
 */
export function contextReader(focused: Node | null = activeElement(), page: Page | null = currentPage()) {
  const values = provided();
  const platform = platformContext();
  const from = origin(focused, page);
  const composer = () =>
    from?.closest(SELECTORS.composerForm) as (Node & { querySelector?: Page["querySelector"] }) | null;
  const read: Record<ContextKey, () => boolean> = {
    terminalFocus: () => inside(from, SELECTORS.terminal),
    threadFocus: () => focused?.getAttribute?.("data-thread-scroll") === "",
    editorFocus: () => inside(from, SELECTORS.editor),
    browserFocus: () => inside(from, SELECTORS.browser),
    diffFocus: () => inside(from, SELECTORS.diff),
    previewFocus: () => inside(from, SELECTORS.preview),
    composerFocus: () => inside(from, SELECTORS.composer),
    editableFocus: () => inside(focused, SELECTORS.editable),
    menuOpen: () =>
      inside(focused, SELECTORS.menu) ||
      (focused?.getAttribute?.("aria-expanded") === "true" &&
        (focused.getAttribute("aria-haspopup") ?? "false") !== "false"),
    terminalOpen: () => !!page?.querySelector(".xterm"),
    previewOpen: () => !!page?.querySelector(SELECTORS.browser),
    rightPanelOpen: () => false,
    multipleThreads: () => false,
    modelPickerOpen: () => false,
    usagePageOpen: () => false,
    draftThreadRoute: () => false,
    turnRunning: () => composer()?.getAttribute?.("data-status") === "streaming",
    composerEmpty: () => {
      const field = composer()?.querySelector?.(SELECTORS.composer) as { value?: string } | null | undefined;
      return field?.value === "";
    },
    isMac: () => platform.isMac,
    isDesktop: () => platform.isDesktop,
    isWeb: () => platform.isWeb,
  };
  const known = new Map<string, boolean>();
  return (name: string) => {
    const key = (CONTEXT_ALIASES[name] ?? name) as ContextKey;
    if (known.has(key)) return known.get(key)!;
    const value = values[key] ?? (Object.hasOwn(read, key) ? read[key]() : false);
    known.set(key, value);
    return value;
  };
}
