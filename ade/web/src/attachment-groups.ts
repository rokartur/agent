import { decodable, mediaKind } from "./media";

export type SentMedia = { path: string; number?: number };
/** `path` is missing for an image pasted in a terminal, which the prompt names by its number alone. */
export type SentFile = { path?: string; name: string };

/** A prompt's attachments as its bubble shows them: pictures and videos in one block, everything else as cards. The
 * n-th picture is the prompt's "[Image #n]"; a terminal's own number moves the count on. */
export function groupAttachments(paths: readonly string[]) {
  const media: SentMedia[] = [];
  const files: SentFile[] = [];
  let images = 0;
  for (const path of paths) {
    const slot = /^Image ([1-9]\d*)$/.exec(path)?.[1];
    if (slot) {
      images = Number(slot);
      files.push({ name: path });
      continue;
    }
    const kind = mediaKind(path);
    if (kind === "image") images++;
    if (kind === "video") media.push({ path });
    else if (decodable(path)) media.push({ path, number: images });
    else files.push({ path, name: path.split(/[\\/]/).at(-1)! });
  }
  return { media, files };
}
