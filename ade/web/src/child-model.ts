// The sessions a thread started, as `child_sessions` lists them, for the subagents panel and the thread's details.
import type { ActivityNeed } from "./bindings";
import { msg } from "./internationalization";
import type { SessionRecord } from "./ipc";

export type Child = [id: string, title: string, working: boolean, needs: ActivityNeed | null];

/** What a child waits on the user for, in T3 Code's words (`ThreadSubagentsPanel.tsx`); undefined when nothing. */
export function attentionOf([, , , needs]: Child) {
  if (needs === "approval") return msg("Needs approval");
  if (needs === "question") return msg("Needs input");
  return undefined;
}

const MOVES: readonly SessionRecord["event"]["type"][] = [
  "turn_start",
  "turn_end",
  "permission",
  "question",
  "answered",
];

/** Whether these records may change a row of the list. */
export const movesChildren = (records: readonly SessionRecord[]) =>
  records.some(({ event }) => MOVES.includes(event.type));
