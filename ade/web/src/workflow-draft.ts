// What the workflow editor knows of a file: the text it began from, and what to do when the file changes on disk.

/** A script as it is on disk. `hash` names it when it is saved over. */
export type Disk = { text: string; hash: string };

/** Unsaved text by file. It outlives the page, so a thread opened from the sidebar does not lose it. */
export const drafts = new Map<string, { base: Disk | null; text: string }>();

const lines = (text: string) => text.replaceAll("\r\n", "\n");
/** CodeMirror ends every line with \n, also in a file with \r\n. */
export const sameText = (a: string, b: string) => lines(a) === lines(b);

/**
 * What a save leaves of the runs the file starts by itself: a plain one drops the triggers it had, because consent is
 * to one exact text.
 */
export type Saved = "running" | "triggers-off";
export const afterSave = (at: { enabled: boolean; hadTriggers: boolean; before: Saved | null }): Saved =>
  !at.enabled && (at.hadTriggers || at.before === "triggers-off") ? "triggers-off" : "running";

/** What a changed file does to the editor: nothing, its text comes in, or the user has to choose. */
export function onDiskChange(at: {
  disk: Disk;
  base: Disk | null;
  text: string;
  /** The text a save in flight writes. */
  saving: string | null;
}): "none" | "follow" | "stale" {
  const { disk, base, text, saving } = at;
  if (disk.hash === base?.hash) return "none";
  if (saving !== null && sameText(saving, disk.text)) return "none";
  const dirty = !base || !sameText(text, base.text);
  return !dirty || sameText(text, disk.text) ? "follow" : "stale";
}
