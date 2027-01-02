import { msg } from "./internationalization";

/** What the usage limit banner says of time: when the thread goes on by itself, else when the limit resets. `due` is
 * the planned retry, `resetsAt` the reset, both in milliseconds and 0 when there is none; `at` goes in the text. */
export function limitLine(due: number, resetsAt: number, now: number) {
  if (due) return due > now ? { text: msg("Resumes {time}"), at: due } : { text: msg("Waiting to retry"), at: due };
  if (!resetsAt) return { text: msg("Reset time unavailable; retry manually"), at: 0 };
  return { text: resetsAt > now ? msg("Resets {time}") : msg("Reset {time}"), at: resetsAt };
}
