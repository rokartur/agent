import { useEffect, type RefObject } from "react";
import type { Thread } from "./thread";

/** Leave caret placement, drag selection, clipping and trackpad scrolling to the
 * textarea. The CLI preferences only affect mouse release and line-mode wheels. */
export function useComposerMouse(root: RefObject<HTMLElement | null>, preferences: Thread["transcript"]) {
  const copy = preferences?.copy_on_select;
  const lines = preferences?.scroll_lines;
  useEffect(() => {
    const element = root.current;
    if (!element || (!copy && !lines)) return;
    const page = element.ownerDocument;
    const message = (target: EventTarget | null) =>
      target instanceof HTMLTextAreaElement && target.name === "message" && element.contains(target) ? target : null;
    let pressed: { id: number; field: HTMLTextAreaElement } | undefined;
    const press = (event: PointerEvent) => {
      const field = message(event.target);
      pressed =
        field && event.isTrusted && event.pointerType === "mouse" && event.button === 0
          ? { id: event.pointerId, field }
          : undefined;
    };
    const release = (event: PointerEvent) => {
      if (!pressed || pressed.id !== event.pointerId) return;
      const { field } = pressed;
      pressed = undefined;
      if (
        event.type !== "pointerup" ||
        !event.isTrusted ||
        event.button !== 0 ||
        !message(field) ||
        page.activeElement !== field
      )
        return;
      const text = field.value.slice(field.selectionStart, field.selectionEnd);
      if (text.trim()) void navigator.clipboard?.writeText(text).catch(() => {});
    };
    const wheel = (event: WheelEvent) => {
      if (
        !lines ||
        event.deltaMode !== WheelEvent.DOM_DELTA_LINE ||
        !event.deltaY ||
        event.ctrlKey ||
        event.shiftKey ||
        !event.cancelable ||
        event.defaultPrevented
      )
        return;
      const field = message(event.target);
      if (!field || field.scrollHeight <= field.clientHeight) return;
      event.preventDefault();
      const style = getComputedStyle(field);
      const line = parseFloat(style.lineHeight) || parseFloat(style.fontSize) * 1.2;
      field.scrollTop += event.deltaY * lines * line;
    };
    if (copy) {
      element.addEventListener("pointerdown", press, true);
      page.addEventListener("pointerup", release, true);
      page.addEventListener("pointercancel", release, true);
    }
    if (lines) element.addEventListener("wheel", wheel, { passive: false });
    return () => {
      element.removeEventListener("pointerdown", press, true);
      page.removeEventListener("pointerup", release, true);
      page.removeEventListener("pointercancel", release, true);
      element.removeEventListener("wheel", wheel);
    };
  }, [root, copy, lines]);
}

/** The first press of a double click may answer the request: the second is not for what took its place. */
export function createPressGuard() {
  let pressedOn: string | null = null;
  return {
    press(count: number, request: string | null) {
      if (count === 1) pressedOn = request;
    },
    isStale: (count: number, request: string | null) => count > 1 && request !== pressedOn,
  };
}
