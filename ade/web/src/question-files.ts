import { interpolate, translate, type Translate } from "./internationalization";
import { copiedFile, copiedFiles } from "./ipc";
import { ATTACHMENT_LIMITS as limits, MIB as MiB, mediaKind, mimeFor } from "./media";
const chunkSize = 256 * 1024;
export type AnswerFilePolicy = { private: boolean; maxTotalBytes: number };
export type QuestionAttachment = {
  id: string;
  question: number;
  file: File;
  state: "uploading" | "done" | "error";
  ticket?: string;
  progress?: number;
  error?: string;
};

function field(value: unknown, key: string): unknown {
  return value && typeof value === "object" ? (value as Record<string, unknown>)[key] : undefined;
}

export function answerFilePolicy(schema: unknown): AnswerFilePolicy | null {
  const offer = field(field(field(schema, "_meta"), "agent"), "questionAttachments");
  const hidden = field(offer, "private");
  const size = field(offer, "maxTotalBytes");
  if (typeof hidden !== "boolean" || typeof size !== "number" || !Number.isSafeInteger(size) || size <= 0) return null;
  return { private: hidden, maxTotalBytes: Math.min(size, (hidden ? 64 : 256) * MiB) };
}

export function isAnswerImage(file: File) {
  return file.type.toLowerCase().startsWith("image/") || mediaKind(file.name) === "image";
}

export function fileProblem(
  file: File,
  active: readonly QuestionAttachment[],
  policy: AnswerFilePolicy,
  t: Translate = interpolate,
): string | null {
  const name = file.name.trim();
  if (
    !name ||
    name === "." ||
    name === ".." ||
    /[/:\\\p{Cc}\u202A-\u202E\u2066-\u2069]/u.test(file.name) ||
    new TextEncoder().encode(file.name).length > 255
  ) {
    return t("Choose a file with a valid name.");
  }
  if (active.length >= limits.files)
    return t("You can attach up to {count} files across all questions.", { count: limits.files });
  const image = isAnswerImage(file);
  if (image && file.size > limits.image) return t("Choose an image up to 10 MiB.");
  if (file.size > limits.other) return t("Choose a file up to 50 MiB.");
  if (file.size + active.reduce((sum, item) => sum + item.file.size, 0) > policy.maxTotalBytes) {
    return t("Attachments across all questions must fit within {size} MiB.", { size: policy.maxTotalBytes / MiB });
  }
  if (
    image &&
    file.size + active.reduce((sum, item) => sum + (isAnswerImage(item.file) ? item.file.size : 0), 0) > limits.images
  ) {
    return t("Images can total up to 80 MiB across all questions. Choose smaller images or remove some.");
  }
  if (
    policy.private &&
    !image &&
    file.size + active.reduce((sum, item) => sum + (isAnswerImage(item.file) ? 0 : item.file.size), 0) > MiB
  ) {
    return t("Private answers accept images and up to 1 MiB of UTF-8 text across all questions.");
  }
  return null;
}

/** WebKitGTK names a list of copied files and gives neither the files nor their addresses: only the host reads them. */
export const hidesFiles = (data: DataTransfer) =>
  !data.files.length &&
  data.types.includes("text/uri-list") &&
  !data.getData("text/uri-list") &&
  !data.getData("text/plain");

/** The copied files a message can carry, and the paths of the rest: folders, and files too large to read here. */
export async function copiedForMessage(): Promise<{ files: File[]; paths: string[] }> {
  const files: File[] = [];
  const paths: string[] = [];
  for (const path of await copiedFiles()) {
    const bytes = await copiedFile(path).catch(() => null);
    // `copied_file` stops one byte after the limit.
    if (!bytes || bytes.byteLength > limits.other) paths.push(path);
    else {
      const name = path.slice(path.lastIndexOf("/") + 1);
      files.push(new File([bytes], name, { type: mimeFor(name) }));
    }
  }
  return { files, paths };
}

/** The files a file manager copied, else the clipboard's pictures. Folders and what cannot be read are left out. */
export async function clipboardFiles(): Promise<File[]> {
  // The mobile page has no `copied_files`; its clipboard still has pictures.
  const paths = await copiedFiles().catch(() => []);
  const files: File[] = [];
  for (const path of paths) {
    const bytes = await copiedFile(path).catch(() => null);
    const name = path.slice(path.lastIndexOf("/") + 1);
    if (bytes) files.push(new File([bytes], name, { type: mimeFor(name) }));
  }
  // Finder also puts the icon of a copied file on the clipboard, as a picture.
  if (paths.length) return files;
  for (const item of await navigator.clipboard.read()) {
    const type = item.types.find((type) => type.startsWith("image/"));
    if (type) files.push(new File([await item.getType(type)], "clipboard." + type.slice(6), { type }));
  }
  return files;
}

export type AnswerChunk = {
  name: string;
  mimeType: string;
  kind: "image" | "file";
  size: number;
  offset: number;
  ticket?: string;
  data: string;
};
export type AnswerOffset = { ticket: string; offset: number };

/** Backpressure is the acknowledgement of the previous chunk, including for a zero-byte file. */
export async function uploadAnswerFile(
  file: File,
  send: (chunk: AnswerChunk) => Promise<AnswerOffset>,
  changed: (ticket: string, progress: number) => void,
  active: () => boolean,
): Promise<string> {
  let offset = 0;
  let ticket: string | undefined;
  const kind = isAnswerImage(file) ? "image" : "file";
  do {
    if (!active()) throw new Error("The file was removed.");
    const end = Math.min(file.size, offset + chunkSize);
    const bytes = new Uint8Array(await file.slice(offset, end).arrayBuffer());
    if (!active()) throw new Error("The file was removed.");
    const reply = await send({
      name: file.name,
      size: file.size,
      kind,
      mimeType: mimeFor(file.name, file.type),
      data: bytes.toBase64(),
      offset,
      ticket,
    });
    if (
      !reply ||
      typeof reply.ticket !== "string" ||
      !reply.ticket ||
      (ticket !== undefined && ticket !== reply.ticket) ||
      reply.offset !== end
    ) {
      throw new Error(translate("The agent did not confirm the upload. Try again."));
    }
    offset = end;
    ticket = reply.ticket;
    changed(ticket, offset === file.size ? 100 : Math.floor((100 * offset) / file.size));
  } while (offset < file.size);
  return ticket;
}
