// Where Tab goes from what a scene shows, one line a stop: <scene>.web.tabs, <scene>.gpui.tabs.
const MOST = 140;

/** Presses Tab until it is back at the first stop. */
export async function walk(press: () => Promise<unknown>, focused: () => Promise<string>) {
  const stops = [await focused()];
  for (let nth = 0; nth < MOST; nth++) {
    await press();
    const now = await focused();
    if (now === stops[1] || (now === stops[0] && nth > 0) || now === stops.at(-1)) break;
    stops.push(now);
  }
  return stops.join("\n");
}

/** Runs in the page: the box, role and name of what has the focus. */
export function focusedInPage() {
  let at = document.activeElement as HTMLElement | null;
  while (at?.shadowRoot?.activeElement) at = at.shadowRoot.activeElement as HTMLElement;
  if (!at || at === document.body) return "0 0 0 0 body";
  const box = at.getBoundingClientRect();
  const by = at.getAttribute("aria-labelledby");
  const named = by && by.split(" ").map((id) => document.getElementById(id)?.textContent ?? "").join(" ");
  const field = "placeholder" in at ? String((at as HTMLInputElement).labels?.[0]?.textContent ?? "") : "";
  const says = at.getAttribute("aria-label") ?? (named || field || at.textContent || at.getAttribute("title") || "");
  const role = at.getAttribute("role") ?? at.tagName.toLowerCase();
  return `${[box.x, box.y, box.width, box.height].map((side) => Math.round(side)).join(" ")} ${role} ${says.replace(/\s+/g, " ").trim().slice(0, 60)}`;
}
