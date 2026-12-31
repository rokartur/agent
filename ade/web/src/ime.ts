/**
 * WebKit sends the Enter that takes an input method's word after `compositionend`: keyCode 229, isComposing false.
 * Marked here before any other listener, no `isComposing` check of the window takes it for an Enter of its own.
 */
export function markComposing(event: KeyboardEvent) {
  if (event.keyCode === 229 && !event.isComposing) Object.defineProperty(event, "isComposing", { value: true });
}

if (typeof window !== "undefined") window.addEventListener("keydown", markComposing, true);
