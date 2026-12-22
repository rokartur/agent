import { mentionRanges } from "./composer-tokens";
import { mediaKind } from "./media";

type FileEntry = { name: string; type: string; id: string };

/** Separate uploaded files from project mentions, even if they have the same basename. */
export function attachmentMention(name: string) {
  return "attachment:" + encodeURIComponent(name).replace(/[!'().*]/g, (c) => "%" + c.charCodeAt(0).toString(16));
}

/** A repeated filename is ambiguous. Never remove an upload on a guess. */
export function mentionableAttachments<T extends FileEntry>(files: readonly T[]) {
  const count = new Map<string, number>();
  for (const file of files) count.set(file.name, (count.get(file.name) ?? 0) + 1);
  return files.filter((file) => count.get(file.name) === 1 && mediaKind(file.name, file.type) !== "image");
}

export function linkedAttachments(text: string, files: readonly FileEntry[]) {
  if (!files.length || !text.includes("@attachment:")) return new Set<string>();
  const references = new Set(
    mentionRanges(text)
      .filter((range) => range.kind === "file")
      .map((range) => range.value),
  );
  return new Set(
    mentionableAttachments(files)
      .filter((file) => references.has(attachmentMention(file.name)))
      .map((file) => file.id),
  );
}
