import type { Row } from "./thread";
import { sourceOf, type Shown } from "./transcript-model";

/** What can follow a turn's last reply and still belong to that turn. */
const TRAILING = new Set<Row["kind"]>([
  "tools",
  "thought",
  "subagent",
  "plan",
  "banner",
  "note",
  "report",
  "image",
  "html",
  "file",
]);

/** Where the meta row of each turn's last reply stands, as T3 Code places it: under the last row of the turn. Maps the
 * shown index of that row to the reply's index in the thread. */
export function metaPlaces(shown: Shown, final: ReadonlySet<number>) {
  const places = new Map<number, number>();
  for (let ix = 0; ix < shown.rows.length; ix++) {
    const reply = sourceOf(shown, ix);
    if (shown.rows[ix].kind !== "text" || !final.has(reply)) continue;
    let end = ix;
    while (end + 1 < shown.rows.length && TRAILING.has(shown.rows[end + 1].kind)) end++;
    places.set(end, reply);
  }
  return places;
}

/** Whether the turn of the reply at `ix` was stopped before its end. A finished turn's footer stands at its start. */
export function wasInterrupted(rows: readonly Row[], ix: number) {
  for (let at = ix - 1; at >= 0; at--) {
    const row = rows[at];
    if (row.kind === "footer") return row.ended?.reason === "cancelled";
    if (row.kind === "user") return false;
  }
  return false;
}
