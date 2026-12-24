// Long pastes stay out of the way, as in cli/src/tui/editor.rs: more than 3 lines show in the field as one
// `[Pasted text #1 +12 lines]` tag, and the message carries the text. The tag is ordinary text of the field, so its
// undo, selection and layout stay the browser's; what each tag stands for is kept here, in memory only. Everything
// that leaves the field (a message, the stored draft, the stash) is written out in full first, so nothing depends on
// this window living on.

/** A paste of more lines than this becomes a tag. */
const PASTE_LINES = 3;
/** The lines of a paste the box over the field shows. */
const PREVIEW_LINES = 6;

/** What the tags of one composer stand for. */
export type Pastes = Map<string, string>;
type Range = { start: number; end: number };
export type PasteAt = Range & { tag: string; text: string };

const TAG = /\[Pasted text #(\d+) \+\d+ lines\]/gu;

const composers = new Map<string, Pastes>();
/** The pastes of session `id`'s composer. They outlive its field, which comes and goes with the tab. */
export function pastesOf(id: string): Pastes {
  let pastes = composers.get(id);
  if (!pastes) composers.set(id, (pastes = new Map()));
  return pastes;
}

/** The lines as Rust counts them: the last line break ends a line and starts none. */
const linesOf = (text: string) => text.replace(/\n$/u, "").split("\n");

/** The text with every tag written out. */
export function expandPastes(text: string, pastes: Pastes) {
  return pastes.size ? text.replace(TAG, (tag) => pastes.get(tag) ?? tag) : text;
}

/** The stored text of a draft as the field showed it: a paste it holds in full is its tag again. */
export function foldPastes(text: string, pastes: Pastes) {
  let folded = text;
  for (const [tag, paste] of pastes) folded = folded.replaceAll(paste, () => tag);
  return folded;
}

/** Forgets the pastes of a message that was sent, but the ones a draft still `shown` has. The ones of stashed prompts stay. */
export function dropPastes(sent: string, pastes: Pastes, shown = "") {
  for (const [tag] of sent.matchAll(TAG)) if (!shown.includes(tag)) pastes.delete(tag);
}

/** The text with other characters in the place of each tag: a tag is part of one word, whatever spaces it has. */
export function maskTags(text: string, pastes: Pastes) {
  return pastes.size ? text.replace(TAG, (tag) => (pastes.has(tag) ? "x".repeat(tag.length) : tag)) : text;
}

/** The text with each tag as one character it does not have, the caret in it, and the way back. Null without a tag. */
export function tagsAsOne(text: string, caret: number, pastes: Pastes) {
  const tags = new Map<string, string>();
  let code = 0xe000;
  for (const [tag] of text.matchAll(TAG)) {
    if (!pastes.has(tag) || tags.has(tag)) continue;
    while (text.includes(String.fromCharCode(code))) code++;
    tags.set(tag, String.fromCharCode(code++));
  }
  if (!tags.size) return null;
  const one = (part: string) => part.replace(TAG, (tag) => tags.get(tag) ?? tag);
  return {
    text: one(text),
    caret: one(text.slice(0, wholeTags(text, caret, caret, pastes).start)).length,
    whole: (part: string) => [...tags].reduce((whole, [tag, char]) => whole.replaceAll(char, () => tag), part),
  };
}

/** `start..end` where it cuts no tag: a caret inside one is after it, and a selection has all of each tag it reaches. */
export function wholeTags(text: string, start: number, end: number, pastes: Pastes): Range {
  const range = { start, end };
  if (!pastes.size) return range;
  for (const match of text.matchAll(TAG)) {
    const last = match.index + match[0].length;
    if (!pastes.has(match[0]) || match.index >= end || last <= start) continue;
    if (start === end) return { start: last, end: last };
    range.start = Math.min(range.start, match.index);
    range.end = Math.max(range.end, last);
  }
  return range;
}

/** A tag for `paste` that no text of this composer uses, its undo steps included. */
function newTag(shown: string, paste: string, pastes: Pastes) {
  let number = Math.max(0, ...[...shown.matchAll(TAG)].map((match) => Number(match[1]))) + 1;
  const lines = linesOf(paste).length;
  for (; ; number++) {
    const tag = `[Pasted text #${number} +${lines} lines]`;
    if (!pastes.has(tag)) return tag;
  }
}

/** The tag the caret is in or next to; with a selection, the tag that holds all of it. */
export function pasteAt(text: string, start: number, end: number, pastes: Pastes): PasteAt | null {
  if (!pastes.size) return null;
  for (const match of text.matchAll(TAG)) {
    const paste = pastes.get(match[0]);
    const last = match.index + match[0].length;
    if (paste !== undefined && match.index <= start && end <= last)
      return { tag: match[0], text: paste, start: match.index, end: last };
  }
  return null;
}

/**
 * What a paste writes over `start..end`: a new tag, the text itself where the same paste is pressed again at its tag,
 * or null for a short one, which is the field's own.
 */
export function pasteEdit(field: Range & { text: string }, pasted: string, pastes: Pastes) {
  const text = pasted.replace(/\r\n?/gu, "\n");
  if (linesOf(text).length <= PASTE_LINES) return null;
  const at = field.start === field.end ? pasteAt(field.text, field.start, field.end, pastes) : null;
  if (at?.text === text) return { start: at.start, end: at.end, insert: text };
  const tag = newTag(field.text, text, pastes);
  const over = wholeTags(field.text, field.start, field.end, pastes);
  pastes.set(tag, text);
  return { ...over, insert: tag };
}

/** The box over the field: the first lines of a paste and how many it leaves out. */
export function pastePreview(text: string) {
  const lines = linesOf(text);
  // One hidden line would cost the same row as its "… more" note.
  const shown = lines.length > PREVIEW_LINES + 1 ? PREVIEW_LINES : lines.length;
  return { lines: lines.slice(0, shown), more: lines.length - shown };
}

type Key = Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "metaKey" | "shiftKey">;

/**
 * A tag is one character to the arrows, Backspace and Delete, as in the CLI, and nothing is typed inside one: half a
 * tag would stand for nothing. `keep` leaves the key to the field once the caret is out of the tag, or the selection
 * has all of it. The keys that delete words and lines are in `composer-line-keys.ts`.
 */
export function pasteKey(event: Key, text: string, start: number, end: number, pastes: Pastes) {
  // Option types letters of many languages on macOS, as AltGr does elsewhere.
  const letter = event.key.length === 1 && !event.metaKey && (!event.ctrlKey || event.altKey);
  if (!letter && (event.ctrlKey || event.altKey || event.metaKey)) return null;
  if (start !== end) {
    const whole = wholeTags(text, start, end, pastes);
    const cuts = whole.start !== start || whole.end !== end;
    return cuts && (letter || event.key === "Backspace" || event.key === "Delete")
      ? { text, ...whole, keep: true }
      : null;
  }
  const at = pasteAt(text, start, end, pastes);
  if (!at) return null;
  const go = (to: number, keep = false) => ({ text, start: to, end: to, keep });
  if ((event.key === "Backspace" && start > at.start) || (event.key === "Delete" && start < at.end))
    return { ...go(at.start), text: text.slice(0, at.start) + text.slice(at.end) };
  if (event.key === "ArrowLeft" && !event.shiftKey && start > at.start) return go(at.start);
  if (event.key === "ArrowRight" && !event.shiftKey && start < at.end) return go(at.end);
  return letter && start > at.start && start < at.end ? go(at.end, true) : null;
}
