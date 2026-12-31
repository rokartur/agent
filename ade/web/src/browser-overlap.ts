// A browser tab's page is a native view, which draws above everything the interface draws. What would lie over it hides
// it, and a notice that comes up in the window's corner stands beside it.

/** The window's popups and dialogs. */
export const OVERLAY = '[role="dialog"]:not([data-panels]), [role="alertdialog"], [role="menu"], [role="listbox"]';
const MODAL = '[aria-modal="true"], [role="alertdialog"], .page-modal';
/** The corner the notices come up in, with some room for more than one. */
const NOTICES = { width: 440, height: 240 };

type Box = { x: number; y: number; width: number; height: number };

export const overlap = (a: Box, b: Box) =>
  a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

/** Whether a popup lies over `page`, or a dialog that dims the whole window is open. */
export function isObscured(page: Box) {
  return Array.from(document.querySelectorAll(OVERLAY)).some((overlay) => {
    const box = overlay.getBoundingClientRect();
    return box.width > 0 && box.height > 0 && (overlay.matches(MODAL) || overlap(box, page));
  });
}

/** How far from the window's right edge the notices stand to be clear of `pages`; 0 where none has room beside it. */
export function noticeShift(pages: Iterable<Box>, view: { width: number; height: number }) {
  const corner = { x: view.width - NOTICES.width, y: view.height - NOTICES.height, ...NOTICES };
  let shift = 0;
  for (const page of pages)
    if (overlap(page, corner) && page.x >= NOTICES.width) shift = Math.max(shift, view.width - page.x);
  return shift;
}

const shown = new Map<string, Box>();

/** Says where the page of a tab is in the window; null while it is out of sight. */
export function tellPage(id: string, box: Box | null) {
  if (box) shown.set(id, box);
  else if (!shown.delete(id)) return;
  const shift = noticeShift(shown.values(), { width: innerWidth, height: innerHeight });
  document.documentElement.style.setProperty("--notice-shift", `${shift}px`);
}
