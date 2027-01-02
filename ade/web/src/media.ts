// What an attachment is and what one message may carry: the rules shared by the composer, the thread and the capture
// dialogs. No DOM and no IPC here, so the rules are tested as plain functions.
import { interpolate, msg, type Translate } from "./internationalization";
import type { MediaFile } from "./media-ipc";

export const MIB = 1024 * 1024;

/** T3 Code's limits for one message. */
export const ATTACHMENT_LIMITS = {
  files: 100,
  image: 10 * MIB,
  images: 80 * MIB,
  other: 50 * MIB,
  otherLocal: 2048 * MIB,
} as const;

export type MediaKind = "image" | "audio" | "video" | "text" | "file";

/** The part of a file the limits need. */
export type Sized = { name: string; size: number; type?: string };

const TYPES: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  webp: "image/webp",
  gif: "image/gif",
  avif: "image/avif",
  bmp: "image/bmp",
  heic: "image/heic",
  heif: "image/heif",
  tif: "image/tiff",
  tiff: "image/tiff",
  wav: "audio/wav",
  mp3: "audio/mpeg",
  m4a: "audio/mp4",
  aac: "audio/aac",
  ogg: "audio/ogg",
  oga: "audio/ogg",
  opus: "audio/ogg",
  flac: "audio/flac",
  mp4: "video/mp4",
  m4v: "video/mp4",
  mov: "video/quicktime",
  webm: "video/webm",
  mkv: "video/x-matroska",
  md: "text/markdown",
  txt: "text/plain",
  log: "text/plain",
  json: "application/json",
  csv: "text/csv",
};

/** The image types a webview draws; a HEIC photo is an image without a preview. */
const DRAWN = new Set(["image/png", "image/jpeg", "image/webp", "image/gif", "image/avif", "image/bmp"]);

export function baseName(path: string) {
  return path.split(/[\\/]/).pop() ?? "";
}

/** The extension in lower case, without the dot; empty for none and for a dot file. */
export function extension(name: string) {
  const base = baseName(name);
  const dot = base.lastIndexOf(".");
  return dot > 0 ? base.slice(dot + 1).toLowerCase() : "";
}

export function stem(name: string) {
  const base = baseName(name);
  const dot = base.lastIndexOf(".");
  return dot > 0 ? base.slice(0, dot) : base;
}

const generic = (type: string | undefined) => !type || type === "application/octet-stream";

/** The given type unless it says nothing, then the one the extension names. */
export function mimeFor(name: string, type?: string) {
  if (!generic(type)) return type!;
  return TYPES[extension(name)] ?? "application/octet-stream";
}

export function mediaKind(name: string, type?: string): MediaKind {
  const mime = mimeFor(name, type);
  if (mime.startsWith("image/")) return "image";
  if (mime.startsWith("audio/")) return "audio";
  if (mime.startsWith("video/")) return "video";
  if (mime.startsWith("text/") || mime === "application/json") return "text";
  return "file";
}

/** Whether the webview can draw this image, for a thumbnail, the lightbox and the annotation canvas. */
export function decodable(name: string, type?: string) {
  return DRAWN.has(mimeFor(name, type));
}

export function formatSize(bytes: number) {
  if (bytes < 1024) return `${Math.max(0, Math.round(bytes))} B`;
  if (bytes < MIB) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / MIB).toFixed(1)} MB`;
}

/** `m:ss`, or `h:mm:ss` from an hour on. */
export function formatDuration(seconds: number) {
  const whole = Number.isFinite(seconds) && seconds > 0 ? Math.floor(seconds) : 0;
  const pad = (value: number) => String(value).padStart(2, "0");
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor((whole % 3600) / 60);
  return hours ? `${hours}:${pad(minutes)}:${pad(whole % 60)}` : `${minutes}:${pad(whole % 60)}`;
}

/** The host still checks the pairing and request origin before accepting a large upload. */
export function largeAttachmentsAllowed(location: Pick<Location, "hostname" | "protocol"> = globalThis.location) {
  if (!location) return false;
  const host = location.hostname.toLowerCase();
  return (
    location.protocol === "tauri:" ||
    host === "tauri.localhost" ||
    host === "localhost" ||
    host === "[::1]" ||
    host.endsWith(".ts.net") ||
    /^127(?:\.\d{1,3}){3}$/.test(host) ||
    /^100\.(?:6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.\d{1,3}\.\d{1,3}$/.test(host) ||
    host.startsWith("[fd7a:115c:a1e0:")
  );
}

/** Why `file` cannot join `others` in one message, or null when it can. */
export function attachmentProblem(
  file: Sized,
  others: Sized[],
  large = false,
  t: Translate = interpolate,
): string | null {
  const { name } = file;
  if (others.length >= ATTACHMENT_LIMITS.files) {
    return t("Only {max} files fit in one message. {name} was left out.", { max: ATTACHMENT_LIMITS.files, name });
  }
  const size = formatSize(file.size);
  const image = mediaKind(file.name, file.type) === "image";
  if (!image) {
    return file.size > (large ? ATTACHMENT_LIMITS.otherLocal : ATTACHMENT_LIMITS.other)
      ? t("{name} is {size}. Files can be up to {max}.", { name, size, max: large ? "2 GB" : "50 MB" })
      : null;
  }
  if (file.size > ATTACHMENT_LIMITS.image)
    return t("{name} is {size}. Images can be up to {max}.", { name, size, max: "10 MB" });
  const images = others.reduce(
    (sum, other) => (mediaKind(other.name, other.type) === "image" ? sum + other.size : sum),
    0,
  );
  if (images + file.size > ATTACHMENT_LIMITS.images) {
    return t("{name} would take the images in this message over {max}.", { name, max: "80 MB" });
  }
  return null;
}

/** Splits `incoming` into the files that fit beside `existing` and the ones left out, each with its reason. */
export function checkAttachments<T extends Sized>(
  existing: Sized[],
  incoming: T[],
  large = false,
  t: Translate = interpolate,
) {
  const accepted: T[] = [];
  const rejected: { file: T; reason: string }[] = [];
  for (const file of incoming) {
    const reason = attachmentProblem(file, [...existing, ...accepted], large, t);
    if (reason) rejected.push({ file, reason });
    else accepted.push(file);
  }
  return { accepted, rejected };
}

/** `name`, or `name-2`, `name-3`… before the extension when it is taken. */
export function uniqueName(name: string, taken: Iterable<string>) {
  const used = new Set(taken);
  if (!used.has(name)) return name;
  const ext = extension(name);
  const base = ext ? name.slice(0, -ext.length - 1) : name;
  const tail = ext ? name.slice(-ext.length - 1) : "";
  for (let nth = 2; ; nth++) {
    const candidate = `${base}-${nth}${tail}`;
    if (!used.has(candidate)) return candidate;
  }
}

/** The files a capture command returned, as the composer takes them. */
export function filesFromBase64(files: MediaFile[]) {
  return files.map((file) => new File([bytesFromBase64(file.data)], file.name, { type: file.mime }));
}

/** The type and bytes of a base64 `data:` URL; null for any other URL. */
export function dataUrlParts(url: string) {
  const match = /^data:([^;,]+);base64,(.*)$/s.exec(url);
  if (!match) return null;
  try {
    return { mime: match[1], bytes: bytesFromBase64(match[2]) };
  } catch {
    return null;
  }
}

/** The zoom levels of the image viewer: 1 fits the picture into the window. */
export const ZOOM_LEVELS = [1, 1.5, 2, 3, 4, 6, 8];

/** The level after `zoom` going in (1) or out (-1); the ends stay where they are. */
export function nextZoom(zoom: number, direction: 1 | -1) {
  if (direction > 0) return ZOOM_LEVELS.find((level) => level > zoom) ?? ZOOM_LEVELS[ZOOM_LEVELS.length - 1];
  return ZOOM_LEVELS.findLast((level) => level < zoom) ?? ZOOM_LEVELS[0];
}

/** Never present a path outside the conversation folder as a project-relative reference. */
export function relativeMediaPath(path: string, cwd?: string) {
  if (!cwd) return;
  const root = cwd.replaceAll("\\", "/").replace(/\/+$/, "") + "/";
  const file = path.replaceAll("\\", "/");
  if (!(file.startsWith(root) || (/^[a-z]:\//i.test(root) && file.toLowerCase().startsWith(root.toLowerCase()))))
    return;
  const relative = file.slice(root.length);
  if (!relative.split("/").some((part) => !part || part === "." || part === "..")) return relative;
}

export type AttachmentAction =
  | "copy-image"
  | "copy-file"
  | "copy-full-path"
  | "copy-relative-path"
  | "open-file"
  | "save";

/** What the context menu of an attachment offers: copying the picture needs a picture the webview can draw. */
export function attachmentActions(
  name: string,
  type?: string,
  relative?: string,
): { id: AttachmentAction; label: string }[] {
  const all: { id: AttachmentAction; label: string }[] = [
    { id: "copy-image", label: msg("Copy image") },
    { id: "copy-file", label: msg("Copy file") },
    { id: "copy-full-path", label: msg("Copy full path") },
    ...(relative ? [{ id: "copy-relative-path" as const, label: msg("Copy relative path") }] : []),
    { id: "open-file", label: "Open" },
    { id: "save", label: msg("Save to Downloads") },
  ];
  return decodable(name, type) ? all : all.slice(1);
}

function bytesFromBase64(data: string) {
  const binary = atob(data);
  const bytes = new Uint8Array(binary.length);
  for (let ix = 0; ix < binary.length; ix++) bytes[ix] = binary.charCodeAt(ix);
  return bytes;
}
