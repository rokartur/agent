/** A Ctrl+C that isn't copying text backs out by one level, like the CLI's panel_key. */
export function panelCancel(event: KeyboardEvent) {
  if (
    !event.ctrlKey ||
    event.altKey ||
    event.metaKey ||
    event.shiftKey ||
    event.key.toLowerCase() !== "c" ||
    event.isComposing ||
    event.defaultPrevented
  )
    return false;
  const target = event.target;
  if (
    (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) &&
    target.selectionStart !== target.selectionEnd
  )
    return false;
  return !window.getSelection()?.toString();
}

export function backOutOfPanel(event: KeyboardEvent) {
  const target = event.target;
  if (
    !panelCancel(event) ||
    !(target instanceof HTMLElement) ||
    !target.closest('[role="dialog"]:not([data-panels]),[role="alertdialog"],[role="menu"]') ||
    target.closest("[data-side-question],.xterm,[data-recording]")
  )
    return;
  event.preventDefault();
  event.stopPropagation();
  if (!event.repeat)
    target.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", code: "Escape", bubbles: true, cancelable: true, composed: true }),
    );
}
