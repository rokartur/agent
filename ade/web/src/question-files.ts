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
): string | null {
  const name = file.name.trim();
  if (
    !name ||
    name === "." ||
    name === ".." ||
    /[/:\\\p{Cc}\u202A-\u202E\u2066-\u2069]/u.test(file.name) ||
    new TextEncoder().encode(file.name).length > 255
  ) {
    return "Choose a file with a valid name.";
  }
  if (active.length >= limits.files) return `You can attach up to ${limits.files} files across all questions.`;
  const image = isAnswerImage(file);
  if (image && file.size > limits.image) return "Choose an image up to 10 MiB.";
  if (file.size > limits.other) return "Choose a file up to 50 MiB.";
  if (file.size + active.reduce((sum, item) => sum + item.file.size, 0) > policy.maxTotalBytes) {
    return `Attachments across all questions must fit within ${policy.maxTotalBytes / MiB} MiB.`;
  }
  if (
    image &&
    file.size + active.reduce((sum, item) => sum + (isAnswerImage(item.file) ? item.file.size : 0), 0) > limits.images
  ) {
    return "Images can total up to 80 MiB across all questions. Choose smaller images or remove some.";
  }
  if (
    policy.private &&
    !image &&
    file.size + active.reduce((sum, item) => sum + (isAnswerImage(item.file) ? 0 : item.file.size), 0) > MiB
  ) {
    return "Private answers accept images and up to 1 MiB of UTF-8 text across all questions.";
  }
  return null;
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
      throw new Error("The agent did not confirm the upload. Try again.");
    }
    offset = end;
    ticket = reply.ticket;
    changed(ticket, offset === file.size ? 100 : Math.floor((100 * offset) / file.size));
  } while (offset < file.size);
  return ticket;
}
