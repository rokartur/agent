import type { Row } from "./thread";

/** Strips closer than this merge into one bar once layout rounds their places. */
const MIN_SPACING = 5;

/** How many strips a rail of `height` holds for `items` turns: past that, neighbours share one. */
export function markCount(items: number, height: number) {
  if (height <= 0) return items;
  return Math.min(items, Math.max(2, Math.floor(height / MIN_SPACING) + 1));
}

/** The strip nearest to turn `ix`. */
export function markOf(ix: number, items: number, marks: number) {
  if (marks >= items) return ix;
  return Math.round((ix / (items - 1)) * (marks - 1));
}

/** The turn under a pointer `y` pixels down a rail of `height`. */
export function turnUnder(y: number, height: number, items: number) {
  const progress = Math.max(0, Math.min(1, y / height));
  return Math.round(progress * (items - 1));
}

/** The last thing the agent said in the turn that starts at `start`, or "". */
export function lastReply(rows: readonly Row[], start: number, end: number) {
  for (let ix = end - 1; ix > start; ix--) {
    const row = rows[ix];
    if (row.kind === "text" && row.text.trim()) return row.text;
  }
  return "";
}
