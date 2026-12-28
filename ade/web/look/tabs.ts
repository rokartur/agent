// Where Tab goes from what a scene shows, one line a stop: <scene>.web.tabs, <scene>.gpui.tabs.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
// Playwright brings a PNG reader; its types do not name it.
// @ts-expect-error -- no types
import { PNG } from "playwright-core/lib/utilsBundle";

const MOST = 140;
/** The names whose ring has a picture already: ring-<name>.<side>.png, the control with 12 px around it. */
const seen = new Set<string>();

function around(path: string, box: number[]) {
  const whole = PNG.sync.read(readFileSync(path));
  const [left, top] = [box[0]! - 12, box[1]! - 12].map((at) => Math.max(0, Math.min(at * 2, whole.width - 2)));
  const [wide, high] = [
    Math.min((box[2]! + 24) * 2, whole.width - left!, 800),
    Math.min((box[3]! + 24) * 2, whole.height - Math.min(top!, whole.height - 2), 400),
  ];
  const part = new PNG({ width: Math.max(2, wide), height: Math.max(2, high) });
  PNG.bitblt(whole, part, left, Math.min(top!, whole.height - 2), part.width, part.height, 0, 0);
  writeFileSync(path, PNG.sync.write(part));
}

/** Presses Tab until it is back at the first stop. */
export async function walk(press: () => Promise<unknown>, focused: () => Promise<string>, side: string, shoot: (path: string) => Promise<unknown>) {
  const stops = [await focused()];
  for (let nth = 0; nth < MOST; nth++) {
    await press();
    const now = await focused();
    if (now === stops[1] || (now === stops[0] && nth > 0) || now === stops.at(-1)) break;
    stops.push(now);
    const [, sides, name] = now.match(/^((?:-?\d+ ){4})\S+ (.*)$/) ?? [];
    const key = name?.toLowerCase().replace(/[^a-z0-9]+/g, "-").slice(0, 40);
    if (!key || seen.has(key)) continue;
    seen.add(key);
    const path = join(process.env.LOOK_OUT!, `ring-${key}.${side}.png`);
    await shoot(path);
    around(path, sides!.trim().split(" ").map(Number));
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
