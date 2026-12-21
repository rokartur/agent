// "Paste as Text" (Edit menu, mod+shift+V) and the middle-click paste switch, after T3 Code's
// `apps/web/src/lib/desktopPasteAsText.ts`, `packages/client-runtime/src/textPaste.ts` and `apps/desktop/src/preload.ts`
// at 3f4e5a2.
//
// The menu item and the key both end in one native paste-and-match-style, asked of the app (`desktop_paste_text`). The
// page is armed first, for one second: the paste that arrives inside that second goes into a text field as the
// clipboard's plain text, before any other paste handler sees it. So a large block stays text instead of becoming an
// attachment, and nothing inspects or rewrites what was pasted.

export const PASTE_AS_TEXT_EVENT = "agent:paste-as-text";
/** How long after the request a paste still counts as the asked-for one. */
export const ARMED_MS = 1_000;

/** Non-Latin layouts (Cyrillic, Greek) report the typed letter; fall back to the physical key. */
function isVKey(event: { key: string; code?: string }): boolean {
  const key = event.key.toLowerCase();
  return /^[a-z]$/.test(key) ? key === "v" : event.code === "KeyV";
}

export function isPasteAsTextShortcut(
  event: Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey"> & { code?: string },
  macPlatform: boolean,
): boolean {
  return (
    isVKey(event) &&
    event.shiftKey &&
    !event.altKey &&
    (macPlatform ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey)
  );
}

/** The one-second window after a request, on a clock the tests can move. */
export function makePasteArm(now: () => number = () => performance.now()) {
  let until = -Infinity;
  return {
    arm() {
      until = now() + ARMED_MS;
    },
    /** True once per request: the paste that used the window closes it. */
    take() {
      const armed = now() <= until;
      until = -Infinity;
      return armed;
    },
    armed: () => now() <= until,
  };
}

export type PasteArm = ReturnType<typeof makePasteArm>;

/** A field whose paste the page writes itself: a text box outside a terminal, which reads its own clipboard text. */
export function takesPlainPaste(target: EventTarget | null): target is HTMLTextAreaElement | HTMLInputElement {
  const element = target as Partial<HTMLTextAreaElement> | null;
  if (!element || typeof element.setRangeText !== "function" || typeof element.closest !== "function") return false;
  if (element.readOnly || element.disabled) return false;
  return !element.closest(".xterm");
}

/** Writes `text` over the field's selection as typing would, so the framework sees the change and undo keeps it. */
export function insertPlainText(field: HTMLTextAreaElement | HTMLInputElement, text: string): void {
  const typed = field.ownerDocument?.execCommand?.("insertText", false, text);
  if (typed) return;
  const start = field.selectionStart ?? field.value.length;
  const end = field.selectionEnd ?? start;
  field.setRangeText(text, start, end, "end");
  field.dispatchEvent(new Event("input", { bubbles: true }));
}

/**
 * Handles one `paste` event while armed. Returns whether it wrote the text itself; a paste into anything but a text
 * field (a terminal, an editor) is left to that surface, which already pastes plain text after a match-style paste.
 */
export function pastePlain(
  event: Pick<ClipboardEvent, "target" | "clipboardData" | "preventDefault" | "stopImmediatePropagation">,
  arm: PasteArm,
): boolean {
  if (!arm.take()) return false;
  if (!takesPlainPaste(event.target)) return false;
  const text = event.clipboardData?.getData("text/plain") ?? "";
  // Nothing else may see this paste: not the composer's block-to-attachment rule, not a later inspector.
  event.preventDefault();
  event.stopImmediatePropagation();
  if (text) insertPlainText(event.target, text);
  return true;
}

/** Listens on `page` in capture, ahead of every component's own paste handler. Returns the function that stops. */
export function installPasteAsText(page: EventTarget, arm: PasteArm): () => void {
  const onPaste = (event: Event) => void pastePlain(event as ClipboardEvent, arm);
  page.addEventListener("paste", onPaste, true);
  return () => page.removeEventListener("paste", onPaste, true);
}

/**
 * Asks for the paste: tells the focused element (a composer may listen for `PASTE_AS_TEXT_EVENT`), arms the page,
 * then has the app paste natively into whatever has the keyboard.
 */
export async function requestPasteAsText(
  focused: EventTarget | null,
  arm: PasteArm,
  paste: () => Promise<unknown>,
): Promise<void> {
  focused?.dispatchEvent(new Event(PASTE_AS_TEXT_EVENT, { bubbles: true }));
  arm.arm();
  await paste();
}

/**
 * Blink pastes the PRIMARY selection on a middle-click mouseup unless it is default-prevented. Installed only when
 * the desktop's own setting turns that paste off (GNOME's `gtk-enable-primary-paste`); never on macOS or Windows,
 * where a middle click pastes nothing to begin with.
 */
export function installPrimaryPasteGuard(page: EventTarget): () => void {
  const onMouseUp = (event: Event) => {
    if ((event as MouseEvent).button === 1) event.preventDefault();
  };
  page.addEventListener("mouseup", onMouseUp, true);
  return () => page.removeEventListener("mouseup", onMouseUp, true);
}
