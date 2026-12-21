import type { Row } from "./thread";
import type { PreviousHistory_Serialize as PreviousHistory } from "./bindings";
import type { Draft } from "./drafts";
import type { SessionRecord } from "./ipc";

/** Another attached terminal can start a turn while the new conversation is opening.
 * The display name calculation follows PromptDisplay::filename on the CLI. */
export function matchesFreshPrompt(draft: Draft, event: SessionRecord["event"]) {
  if (event.type !== "user" || event.text !== draft.text || event.attachments.length !== draft.paths.length)
    return false;
  return draft.paths.every((path, i) => {
    const leaf = path.split(/[?#]/u, 1)[0].split(/[\\/]/u).at(-1) ?? "";
    const display = Array.from(leaf).slice(0, 255).join("");
    if (!display || display === "." || display === ".." || /\p{Cc}/u.test(display)) {
      return event.attachments[i] === `Attachment ${i + 1}` || event.attachments[i] === `Image ${i + 1}`;
    }
    return event.attachments[i] === display;
  });
}

// Legacy servers cannot supply the preceding journal. Keep a short-lived text
// preview for them, never tool actions, attachments or interactive frames.
const previews = new Map<string, Row[]>();
const maxThreads = 8;
const maxRows = 250;
const maxCharacters = 128 * 1024;
const boundary = "New session";

/** Reading an old conversation cannot add events, change the live turn offset or
 * make old prompts writable. Negative ids reserve the read-only portion of the list. */
export function previousRows(history?: PreviousHistory): Row[] {
  const rows: Row[] = [{ kind: "divider", text: boundary, id: -1 }];
  if (!history) return rows;
  for (let i = history.rows.length - 1; i >= 0; i--) {
    const item = history.rows[i];
    const id = -1 - rows.length;
    if (item.role === "user") rows.push({ kind: "user", text: item.text, id, attachments: [] });
    else if (item.role === "assistant") rows.push({ kind: "text", text: item.text, id });
  }
  if (history.truncated)
    rows.push({
      kind: "divider",
      text: "Earlier messages are available in the previous session.",
      id: -1 - rows.length,
    });
  return rows.reverse();
}

export function rememberFreshSession(source: string, next: string, rows: readonly Row[]) {
  if (!source || !next || source === next) return;
  const preview: Row[] = [{ kind: "divider", text: boundary, id: -1 }];
  let room = maxCharacters;
  // Walk backwards so a truncated preview is still the contiguous end of the conversation.
  scan: for (const section of [rows, previews.get(source) ?? []]) {
    for (let at = section.length - 1; at >= 0; at--) {
      const row = section[at];
      if (row.kind !== "user" && row.kind !== "text" && !(row.kind === "divider" && row.text === boundary)) continue;
      const id = -1 - preview.length;
      if (preview.length >= maxRows - 1 || row.text.length > room) {
        preview.push({ kind: "divider", text: "Earlier messages are available in the previous session.", id });
        break scan;
      }
      room -= row.text.length;
      preview.push(
        row.kind === "user"
          ? { kind: "user", text: row.text, attachments: [], id }
          : { kind: row.kind, text: row.text, id },
      );
    }
  }
  previews.delete(next);
  if (previews.size >= maxThreads) previews.delete(previews.keys().next().value!);
  previews.set(next, preview.reverse());
}

export const hasPreviousSession = (id: string) => previews.has(id);
export function withPreviousSession(id: string, current: Row[]) {
  const earlier = previews.get(id);
  return earlier ? earlier.concat(current) : current;
}

export function forgetFreshSession(id: string) {
  previews.delete(id);
}
