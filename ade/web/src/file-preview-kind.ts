// Which viewer a file gets, by its name, as T3 Code's FilePreviewPanel and filePreviewMode.ts choose.

export type PreviewKind =
  | "markdown"
  | "html"
  | "pdf"
  | "image"
  | "video"
  | "audio"
  | "font"
  | "table"
  | "notebook"
  | "mermaid"
  | "archive"
  | "sqlite"
  | "text";

export type RenderedMode = "markdown" | "html" | "table" | "mermaid";

/** Rendered Markdown and highlighted text hold the whole file on the main thread (T3's `FULL_TEXT_MAX_BYTES`). */
export const FULL_TEXT_MAX_BYTES = 64 * 1024 * 1024;
/** The plain viewer's ceiling (T3's `LARGE_TEXT_MAX_BYTES`). */
export const LARGE_TEXT_MAX_BYTES = 256 * 1024 * 1024;
/** Media and PDFs load whole, like the thread's attachment player. */
export const MEDIA_MAX_BYTES = 64 * 1024 * 1024;

const extension = (path: string) => /\.([^./\\]+)$/.exec(path)?.[1]?.toLowerCase() ?? "";

const KINDS: [PreviewKind, string[]][] = [
  ["markdown", ["md", "mdx", "markdown", "mdown", "mkd"]],
  ["html", ["html", "htm", "xhtml"]],
  ["pdf", ["pdf"]],
  ["image", ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg", "avif", "apng"]],
  ["video", ["mp4", "m4v", "webm", "mov", "ogv"]],
  ["audio", ["mp3", "wav", "ogg", "oga", "m4a", "aac", "flac", "opus", "weba"]],
  ["font", ["ttf", "otf", "woff", "woff2"]],
  ["table", ["csv", "tsv"]],
  ["sqlite", ["sqlite", "sqlite3", "db"]],
  ["notebook", ["ipynb"]],
  ["mermaid", ["mmd", "mermaid"]],
  // Office, OpenDocument and EPUB use dedicated readers for the container's parts.
  ["archive", ["zip", "jar", "dmg", "docx", "xlsx", "pptx", "odt", "ods", "odp", "epub", "apk", "ipa", "vsix", "whl"]],
];

export function previewKind(path: string): PreviewKind {
  const ext = extension(path);
  return KINDS.find(([, exts]) => exts.includes(ext))?.[0] ?? "text";
}

export function delimiterOf(path: string): "," | "\t" | null {
  const ext = extension(path);
  return ext === "csv" ? "," : ext === "tsv" ? "\t" : null;
}

/** The kinds with a rendered and a source view, toggled from the toolbar. */
export function renderedModeOf(path: string): RenderedMode | null {
  const kind = previewKind(path);
  return kind === "markdown" || kind === "html" || kind === "table" || kind === "mermaid" ? kind : null;
}

/** Whether `path` of `size` bytes may show rendered; Markdown past 64 MiB stays plain. */
export function isRenderable(path: string, size: number) {
  return renderedModeOf(path) !== null && size <= FULL_TEXT_MAX_BYTES;
}

export function mimeOf(path: string): string {
  const ext = extension(path);
  const known: Record<string, string> = {
    png: "image/png",
    jpg: "image/jpeg",
    jpeg: "image/jpeg",
    gif: "image/gif",
    webp: "image/webp",
    bmp: "image/bmp",
    ico: "image/x-icon",
    svg: "image/svg+xml",
    avif: "image/avif",
    apng: "image/apng",
    mp4: "video/mp4",
    m4v: "video/mp4",
    webm: "video/webm",
    mov: "video/quicktime",
    ogv: "video/ogg",
    mp3: "audio/mpeg",
    wav: "audio/wav",
    ogg: "audio/ogg",
    oga: "audio/ogg",
    m4a: "audio/mp4",
    aac: "audio/aac",
    flac: "audio/flac",
    opus: "audio/ogg",
    weba: "audio/webm",
    pdf: "application/pdf",
    ttf: "font/ttf",
    otf: "font/otf",
    woff: "font/woff",
    woff2: "font/woff2",
  };
  return known[ext] ?? "application/octet-stream";
}

/** A project link can name a location (`#L12C5` or `:12:5`). A range goes to its beginning.
 * A fragment takes priority, so a literal numeric suffix in the filename survives. */
export function resolveLink(from: string, href: string): { path: string; line?: number; column?: number } | null {
  if (!href || href.startsWith("#") || /^[a-z][a-z0-9+.-]*:/i.test(href) || href.startsWith("//")) return null;
  let target = href.replace(/[#?].*$/, "");
  const hash = /#L(\d+)(?:C(\d+))?(?:-L?\d+(?:C\d+)?)?$/i.exec(href);
  const suffix = hash ? null : /:(\d+)(?::(\d+))?$/.exec(target);
  if (suffix) target = target.slice(0, suffix.index);
  const position = hash ?? suffix;
  const line = position ? Number(position[1]) : undefined;
  const column = position?.[2] ? Number(position[2]) : undefined;
  try {
    target = decodeURIComponent(target);
  } catch {
    return null;
  }
  const parts = target.startsWith("/") ? [] : from.split("/").slice(0, -1);
  for (const part of target.split("/")) {
    if (part === "" || part === ".") continue;
    if (part === "..") {
      if (parts.length === 0) return null;
      parts.pop();
    } else parts.push(part);
  }
  return parts.length ? { path: parts.join("/"), line, column } : null;
}

/** YAML front matter as a fenced block, so it does not render as a rule and a heading (T3's maskMarkdownFrontmatter). */
export function maskFrontmatter(text: string) {
  const match = /^---\r?\n([\s\S]*?)\r?\n---\r?\n?/.exec(text);
  return match ? `\`\`\`yaml\n${match[1]}\n\`\`\`\n${text.slice(match[0].length)}` : text;
}
