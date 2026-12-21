// Where the composer folds, after T3 Code at 3f4e5a2: `ChatComposer.tsx` (`isComposerCollapsedMobile`) for the
// one-line row a narrow view shows in place of a resting composer, and `CompactComposerControlsMenu.tsx` for the
// pickers that become one menu in a narrow composer. And when the row under it shows, after `BranchToolbar.logic.ts`
// at 6517.

/** A composer narrower than this shows its pickers as one menu. It measures itself: a narrow pane in a wide window folds too. */
export const COMPACT_WIDTH = 620;

/** Tailwind's `max-sm`, the width under which T3 Code collapses a resting composer. */
export const NARROW_VIEW = "(max-width: 639.98px)";

/** Whether the footer folds at this width. A composer not measured yet does not. */
export function compactFooter(width: number | null) {
  return width !== null && width > 0 && width < COMPACT_WIDTH;
}

/**
 * Whether the composer is the one-line row. Only a composer at rest folds: focus opens it, and a draft of several
 * lines, attachments, an agent's question, dictation or a queued message being edited keep it open.
 */
export function collapsesComposer(state: {
  /** The view is narrow. */
  narrow: boolean;
  /** The window asks for the fold in a wide view too. */
  forced: boolean;
  /** The focus is in the composer or in a menu it opened. */
  focused: boolean;
  text: string;
  /** The draft takes more than one row of the field. */
  wrapped: boolean;
  files: number;
  request: boolean;
  dictating: boolean;
  editing: boolean;
}) {
  if (!state.narrow && !state.forced) return false;
  if (state.focused || state.request || state.dictating || state.editing || state.files > 0) return false;
  return !state.wrapped && !state.text.includes("\n");
}

/**
 * Whether the row under the composer is drawn, by T3 Code's `shouldShowComposerContextStrip`: under a new thread
 * always, under a started one only when the window keeps it there, and never as an empty row.
 */
export function showsContextRow(state: {
  /** There is something to put in the row. */
  content: boolean;
  /** The session has no history yet. */
  pristine: boolean;
  /** The window keeps the row once the thread has started (T3 Code's `persistComposerContextStrip`). */
  persist: boolean;
}) {
  return state.content && (state.pristine || state.persist);
}
