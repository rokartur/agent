// Drafts set aside with mod+S, after T3 Code's `useComposerStash.ts`, `ComposerStashBadge.tsx` and
// `docs/user/composer.md` at 3f4e5a2. The list is the window's: a draft stashed in one session can be taken out in
// another. What is stored outlives a restart; the files of a stashed draft live only as long as the window does.
import { interpolate, translate, type Translate } from "./internationalization";
import { namesSavedKey } from "./pasted-keys";
import { ATTACHMENT_LIMITS, checkAttachments, largeAttachmentsAllowed, type Sized } from "./media";

export const MAX_STASH_ENTRIES = 100;

export type StashedFile = { name: string; size: number; type: string };

export type StashEntry = {
  id: string;
  text: string;
  /** What was attached. The files themselves are kept by the window, apart from this record. */
  files: StashedFile[];
  /** The session the draft was written in. */
  session: string;
  /** Only attachments and saved keys are bound to their source host. */
  environment?: string;
  at: number;
};

export const stashFull = () =>
  translate("The stash holds {count} prompts. Restore or delete one to make room; the composer was left as-is.", {
    count: MAX_STASH_ENTRIES,
  });

/** The list with `entry` first, or the list as it was with why not: a full stash, or nothing to stash. */
export function stashAdd(list: StashEntry[], entry: StashEntry): { list: StashEntry[]; problem: string | null } {
  if (!entry.text.trim() && !entry.files.length) return { list, problem: null };
  if (list.length >= MAX_STASH_ENTRIES) return { list, problem: stashFull() };
  return { list: [entry, ...list], problem: null };
}

export function stashRemove(list: StashEntry[], id: string) {
  return list.filter((entry) => entry.id !== id);
}

export const stashBadgeLabel = (count: number, t: Translate = interpolate) =>
  t("Stashed prompts: {count}. Open stash.", { count });

const PREVIEW_CHARS = 90;

/**
 * One line for a stashed draft, as T3 Code's `stashEntrySnippet`: its text with the line breaks gone, cut at 90
 * characters and never inside one, or what it carries when it has no text.
 */
export function stashPreview(entry: StashEntry) {
  const line = entry.text.trim().replace(/\s+/gu, " ");
  if (line) {
    if (line.length <= PREVIEW_CHARS) return line;
    const cut =
      new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(line).containing(PREVIEW_CHARS)?.index ??
      PREVIEW_CHARS;
    return `${line.slice(0, cut).trimEnd()}…`;
  }
  const count = entry.files.length;
  if (count === 0) return "(empty)";
  const images = entry.files.filter((file) => file.type.startsWith("image/")).length;
  const noun = images === count ? "image" : images === 0 ? "file" : "attachment";
  return `(${count} ${noun}${count === 1 ? "" : "s"})`;
}

/** How long ago a draft was stashed, short enough for the end of a row. */
export function stashAge(at: number, now: number, t: Translate = interpolate) {
  const minutes = Math.floor(Math.max(0, now - at) / 60_000);
  if (minutes < 1) return t("just now");
  if (minutes < 60) return t("{count}m ago", { count: minutes });
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? t("{count}h ago", { count: hours }) : t("{count}d ago", { count: Math.floor(hours / 24) });
}

/**
 * What mod+S does: a draft is stashed; an empty composer takes back the only stashed draft, or opens the list when
 * there are several to choose from.
 */
export function stashKeyAction(empty: boolean, count: number): "stash" | "restore" | "menu" | "none" {
  if (!empty) return "stash";
  if (count === 0) return "none";
  return count === 1 ? "restore" : "menu";
}

/** The composer's text once `stashed` is taken out: what was being typed stays, the stashed draft follows it. */
export function restoreInto(draft: string, stashed: string) {
  return draft.trim() ? `${draft}\n\n${stashed}` : stashed;
}

/**
 * Why a stashed draft cannot be taken out beside the files the composer already holds, or null: together they are one
 * message, with its limits (`media.ts`). Nothing is taken then, so nothing is lost. A composer without files takes the
 * stashed draft as it was set aside, whatever it holds.
 */
export function restoreProblem(
  draft: readonly Sized[],
  stashed: readonly Sized[],
  t: Translate = interpolate,
): string | null {
  if (draft.length === 0 || stashed.length === 0) return null;
  const kept = t("The stashed prompt was left in the stash; send or remove the composer's attachments first.");
  if (draft.length + stashed.length > ATTACHMENT_LIMITS.files) {
    const count = t("Only {max} files fit in one message: the composer has {draft} and the stashed prompt {stashed}.", {
      max: ATTACHMENT_LIMITS.files,
      draft: draft.length,
      stashed: stashed.length,
    });
    return `${count} ${kept}`;
  }
  const refused = checkAttachments([...draft], [...stashed], largeAttachmentsAllowed(), t).rejected[0];
  return refused ? `${refused.reason} ${kept}` : null;
}

function isEntry(value: unknown): value is StashEntry {
  if (typeof value !== "object" || value === null) return false;
  const entry = value as Record<string, unknown>;
  return (
    typeof entry.id === "string" &&
    typeof entry.text === "string" &&
    typeof entry.session === "string" &&
    (entry.environment === undefined || typeof entry.environment === "string") &&
    typeof entry.at === "number" &&
    Array.isArray(entry.files) &&
    entry.files.every(
      (file: unknown) =>
        typeof file === "object" &&
        file !== null &&
        typeof (file as StashedFile).name === "string" &&
        typeof (file as StashedFile).size === "number" &&
        typeof (file as StashedFile).type === "string",
    )
  );
}

export function serializeStash(list: StashEntry[]) {
  return JSON.stringify(list);
}

/** The stored list, without anything that is not an entry: another version's or a damaged value reads as empty. */
export function parseStash(raw: string | null): StashEntry[] {
  if (!raw) return [];
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  return parsed
    .filter(isEntry)
    .slice(0, MAX_STASH_ENTRIES)
    .map(({ id, text, files, session, environment, at }) => ({
      id,
      text,
      files: files.map(({ name, size, type }) => ({ name, size, type })),
      session,
      ...(environment === undefined ? {} : { environment }),
      at,
    }));
}

/** Its files, or the keys it names, are on the computer it was written for. */
export function boundToHost(entry: { text: string; files: readonly unknown[] }) {
  return entry.files.length > 0 || namesSavedKey(entry.text);
}

export function canRestoreStash(entry: StashEntry, environment: string, session: string) {
  if (!boundToHost(entry)) return true;
  // Old entries predate host labels. Restore those only in the original conversation.
  return entry.environment === undefined ? entry.session === session : entry.environment === environment;
}
