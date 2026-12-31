// What the keyboard does in the settings navigation, as decisions the components apply: the arrows over the sections,
// the two search shortcuts, the keys of the search field, and Escape one step at a time.
// Adapted from T3 Code, apps/web/src/components/settings/SettingsSidebarNav.tsx and settingsSectionNavigation.ts at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.

/** The section the focus moves to from `index` of `count`, or undefined when the key is not a navigation key. */
export function sectionFocusTarget(key: string, index: number, count: number): number | undefined {
  if (count <= 0) return undefined;
  switch (key) {
    case "ArrowDown":
      return Math.min(index + 1, count - 1);
    case "ArrowUp":
      return Math.max(index - 1, 0);
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return undefined;
  }
}

export interface ShortcutKey {
  readonly key: string;
  /** The physical key, so a layout that types another letter on it still finds. */
  readonly code?: string;
  readonly metaKey: boolean;
  readonly ctrlKey: boolean;
  readonly altKey: boolean;
  readonly shiftKey: boolean;
  readonly defaultPrevented: boolean;
  readonly isComposing: boolean;
}

export interface ShortcutTarget {
  /** The key was typed into a text field. */
  readonly editable: boolean;
  /** The key was pressed inside a dialog, a menu or another popup, which keeps its own keys. */
  readonly insidePopup: boolean;
}

/** Which search shortcut the key press is: `/`, mod+f, or neither. */
export function searchShortcut(event: ShortcutKey, target: ShortcutTarget): "slash" | "find" | null {
  if (event.defaultPrevented || event.isComposing) return null;
  const find =
    (event.key.toLowerCase() === "f" || event.code === "KeyF") &&
    (event.metaKey || event.ctrlKey) &&
    !event.altKey &&
    !event.shiftKey;
  // Shift is allowed only when the layout types "/" with it (German Shift+7); Shift on the physical Slash key types
  // "?" or "," instead.
  const slash =
    (event.key === "/" || (event.code === "Slash" && !event.shiftKey)) &&
    !event.metaKey &&
    !event.ctrlKey &&
    !event.altKey;
  if (!find && !slash) return null;
  if (target.insidePopup) return null;
  if (find) return "find";
  return target.editable ? null : "slash";
}

export type SearchKeyAction =
  | { readonly type: "clear" }
  | { readonly type: "move"; readonly index: number }
  | { readonly type: "open"; readonly index: number };

/** What a key does in the search field with `count` results and the one at `active` highlighted. */
export function searchKeyAction(input: {
  key: string;
  query: string;
  repeat: boolean;
  composing: boolean;
  count: number;
  active: number;
}): SearchKeyAction | null {
  if (input.composing) return null;
  // A held Escape that already cleared the query must not go on to close the page.
  if (input.key === "Escape") return input.query || input.repeat ? { type: "clear" } : null;
  if (input.count <= 0) return null;
  if (input.key === "ArrowDown") return { type: "move", index: (input.active + 1) % input.count };
  if (input.key === "ArrowUp") return { type: "move", index: (input.active - 1 + input.count) % input.count };
  if (input.key === "Enter") return { type: "open", index: input.active };
  return null;
}

/** What of an element says whether it is on screen. */
export interface Drawable {
  checkVisibility?(options?: { checkVisibilityCSS?: boolean; visibilityProperty?: boolean }): boolean;
  getClientRects(): { readonly length: number };
}

/**
 * Whether a popup is on screen. A control may keep the list it opened once in the document afterwards, hidden, and
 * what is not drawn holds no key. Opacity is not asked about: a popup that is still fading in is open already.
 */
export function isDrawn(element: Drawable): boolean {
  // The option has had two names; a browser ignores the one it does not know.
  if (typeof element.checkVisibility === "function")
    return element.checkVisibility({ checkVisibilityCSS: true, visibilityProperty: true });
  return element.getClientRects().length > 0;
}

export type EscapeStep = "clear-search" | "collapse-search" | "close";

/**
 * What Escape does next: it clears a query typed in the navigation, then folds the search a narrow window expanded,
 * then closes Settings. A popup, a composing input method or a section that handles Escape itself keeps the key.
 */
export function escapeStep(input: {
  searching: boolean;
  compactOpen: boolean;
  narrow: boolean;
  /** Escape was pressed with the focus in the navigation. */
  fromNavigation: boolean;
  composing: boolean;
  popupOpen: boolean;
  ownedBySection: boolean;
}): EscapeStep | null {
  if (input.composing || input.popupOpen || input.ownedBySection) return null;
  if (input.fromNavigation && input.searching) return "clear-search";
  if (input.fromNavigation && input.compactOpen && input.narrow) return "collapse-search";
  return "close";
}
