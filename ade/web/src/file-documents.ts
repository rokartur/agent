import {
  attr,
  child,
  descendants,
  elements,
  first,
  FormatError,
  invalid,
  limit,
  named,
  positive,
  Reader,
  resolvePart,
  text,
  type Block,
  type Cue,
  type DocumentView,
  type Inline,
  type Page,
  type Parts,
  type XmlElement,
} from "./file-document-xml";
import { odfSheets, odfTable, officeSheets } from "./file-document-sheets";

export { resolvePart } from "./file-document-xml";

const MAX_PAGES = 2000;

function inline(root: XmlElement, reader: Reader) {
  const runs: Inline[] = [];
  function append(text: string, style: Omit<Inline, "text">) {
    if (!text) return;
    reader.count(1, text.length);
    runs.push({ text, ...style });
  }
  function visit(node: XmlElement, style: Omit<Inline, "text"> = {}) {
    const tag = node.name;
    if (["pPr", "rPr", "instrText", "del", "delText", "style", "script", "docPr"].includes(tag)) return;
    if (tag === "tab") return append("\t", style);
    if (["br", "line-break", "cr"].includes(tag)) return append("\n", style);
    if (tag === "s" && attr(node, "c")) return append(" ".repeat(positive(attr(node, "c"), 1, 4096)), style);
    const props = child(node, "rPr");
    const enabled = (name: string) => {
      const value = props && child(props, name);
      return value && !["0", "false", "off", "none"].includes(attr(value, "val"));
    };
    const next = { ...style };
    if (tag === "strong" || tag === "b" || enabled("b") || attr(props, "b") === "1") next.bold = true;
    if (tag === "em" || tag === "i" || enabled("i") || attr(props, "i") === "1") next.italic = true;
    if (tag === "u" || enabled("u")) next.underline = true;
    for (const entry of node.children) {
      if (typeof entry === "string") append(entry, next);
      else visit(entry, next);
    }
  }
  visit(root);
  return runs;
}

function table(reader: Reader, node: XmlElement) {
  if (first(node, "table-row")) return odfTable(reader, node);
  const rows: string[][] = [];
  for (const row of descendants(node, "tr")) {
    const cells = elements(row)
      .filter((cell) => ["tc", "td", "th"].includes(cell.name))
      .map((cell) => text(cell));
    reader.count(
      cells.length + 1,
      cells.reduce((sum, value) => sum + value.length, 0),
    );
    rows.push(cells);
  }
  return rows;
}

function heading(node: XmlElement) {
  const name = attr(first(node, "pStyle"), "val");
  const level = /^h([1-6])$/i.exec(node.name)?.[1] ?? /^heading\s*([1-6])$/i.exec(name)?.[1];
  if (level) return Number(level);
  if (node.name === "h") return Math.min(Number(attr(node, "outline-level")) || 1, 6);
  return undefined;
}

function blocks(reader: Reader, part: string, body: XmlElement): Block[] {
  const output: Block[] = [];
  const links = reader.links(part);
  function media(node: XmlElement) {
    const target = attr(node, "src") || attr(node, "href") || attr(child(node, "source"), "src");
    const src = node.name === "blip" ? links.get(attr(node, "embed")) : resolvePart(part, target);
    if (!src || !reader.parts.has(src)) return;
    const kind = node.name === "video" || node.name === "audio" ? node.name : "image";
    if (kind === "image" && !/\.(png|jpe?g|gif|webp|avif|bmp)$/i.test(src)) return;
    if (kind === "audio" && !/\.(mp3|wav|m4a|ogg|opus|aac|flac)$/i.test(src)) return;
    if (kind === "video" && !/\.(mp4|webm|mov|ogv)$/i.test(src)) return;
    output.push({ kind, src, alt: attr(node, "alt") || attr(node, "title") });
  }
  const embedded = ["img", "image", "audio", "video", "blip"];
  function visit(node: XmlElement, anchor?: string) {
    const name = node.name;
    const id = attr(node, "id") || anchor;
    if (embedded.includes(name)) return media(node);
    if (name === "table" || name === "tbl") {
      output.push({ kind: "table", rows: table(reader, node) });
      return;
    }
    if (["p", "h", "pre", "li", "figcaption", "blockquote"].includes(name) || /^h[1-6]$/.test(name)) {
      const runs = inline(node, reader);
      if (runs.length) output.push({ kind: "text", runs, heading: heading(node), anchor: id });
      for (const tag of embedded) for (const item of descendants(node, tag)) media(item);
      return;
    }
    for (const item of node.children) {
      if (typeof item !== "string") visit(item, id);
      else if (item.trim()) output.push({ kind: "text", runs: [{ text: item }], anchor: id });
    }
  }
  visit(body);
  return output;
}

function word(reader: Reader): DocumentView {
  const path = "word/document.xml";
  const body = first(reader.require(path), "body") ?? invalid();
  const pages: Page[] = [];
  let children: XmlElement[] = [];
  function finish() {
    if (pages.length >= MAX_PAGES) limit();
    pages.push({ title: "Page " + (pages.length + 1), blocks: blocks(reader, path, { ...body, children }) });
    children = [];
  }
  for (const item of elements(body)) {
    if (children.length && first(item, "pageBreakBefore")) finish();
    children.push(item);
    if (
      first(item, "lastRenderedPageBreak") ||
      Array.from(descendants(item, "br")).some((br) => attr(br, "type") === "page")
    )
      finish();
  }
  if (children.length || !pages.length) finish();
  return { type: "pages", format: "document", title: "", pages };
}

function powerpoint(reader: Reader): DocumentView {
  const part = "ppt/presentation.xml";
  const deck = reader.require(part);
  const links = reader.links(part);
  const pages: Page[] = [];
  for (const slide of descendants(deck, "sldId")) {
    if (pages.length >= MAX_PAGES) limit();
    const path = links.get(attr(slide, "r:id")) ?? invalid();
    const content = first(reader.require(path), "cSld") ?? invalid();
    pages.push({
      title: attr(content, "name") || "Slide " + (pages.length + 1),
      blocks: blocks(reader, path, content),
    });
  }
  return { type: "pages", format: "slides", title: "", pages: pages.length ? pages : invalid() };
}

function openDocument(reader: Reader, kind: string): DocumentView {
  const manifest = "META-INF/manifest.xml";
  if (reader.parts.has(manifest) && first(reader.require(manifest), "encryption-data"))
    throw new FormatError("Open this protected OpenDocument file with its original app.");
  const part = "content.xml";
  const root = reader.require(part);
  if (kind === "ods") return { type: "sheets", sheets: odfSheets(reader, root) };
  if (kind === "odt") {
    const body = first(root, "text") ?? invalid();
    return {
      type: "pages",
      format: "document",
      title: "",
      pages: [{ title: "Page 1", blocks: blocks(reader, part, body) }],
    };
  }
  const pages: Page[] = [];
  for (const slide of descendants(first(root, "presentation") ?? invalid(), "page")) {
    if (pages.length >= MAX_PAGES) limit();
    pages.push({ title: attr(slide, "name") || "Slide " + (pages.length + 1), blocks: blocks(reader, part, slide) });
  }
  return { type: "pages", format: "slides", title: "", pages: pages.length ? pages : invalid() };
}

function seconds(value: string) {
  const clock = /^(?:(?:(\d+):)?(\d{1,2}):)?(\d+(?:\.\d+)?)(h|min|s|ms)?$/.exec(value);
  if (!clock) return undefined;
  const scale = clock[4] === "h" ? 3600 : clock[4] === "min" ? 60 : clock[4] === "ms" ? 0.001 : 1;
  const time = Number(clock[1] ?? 0) * 3600 + Number(clock[2] ?? 0) * 60 + Number(clock[3]) * scale;
  return Number.isFinite(time) ? time : undefined;
}

function narration(reader: Reader, part: string, chapter: string) {
  const cues: Cue[] = [];
  for (const par of descendants(reader.require(part), "par")) {
    const audio = child(par, "audio");
    const target = attr(child(par, "text"), "src");
    if (!audio || resolvePart(part, target) !== chapter) continue;
    const src = resolvePart(part, attr(audio, "src"));
    if (!src || !reader.parts.has(src) || !/\.(mp3|wav|m4a|ogg|opus|aac|flac)$/i.test(src)) continue;
    const start = seconds(attr(audio, "clipBegin") || "0");
    const end = seconds(attr(audio, "clipEnd"));
    if (start === undefined || (end !== undefined && end <= start)) continue;
    cues.push({ src, start, end, anchor: target.split("#")[1] });
  }
  return cues;
}

function epub(reader: Reader): DocumentView {
  if (
    ["META-INF/license.lcpl", "META-INF/rights.xml", "META-INF/encryption.xml"].some((part) => reader.parts.has(part))
  )
    throw new FormatError("This ebook requires a reader that supports its DRM.");
  const container = reader.require("META-INF/container.xml");
  const path = resolvePart("", attr(first(container, "rootfile"), "full-path")) ?? invalid();
  const book = reader.require(path);
  const manifest = new Map<string, XmlElement>();
  for (const item of descendants(first(book, "manifest") ?? invalid(), "item")) manifest.set(attr(item, "id"), item);
  const pages: Page[] = [];
  for (const ref of named(first(book, "spine") ?? invalid(), "itemref")) {
    if (pages.length >= MAX_PAGES) limit();
    const item = manifest.get(attr(ref, "idref")) ?? invalid();
    const chapter = resolvePart(path, attr(item, "href")) ?? invalid();
    const body = first(reader.require(chapter), "body") ?? invalid();
    const overlay = manifest.get(attr(item, "media-overlay"));
    const smil = overlay && resolvePart(path, attr(overlay, "href"));
    const cues = smil ? narration(reader, smil, chapter) : undefined;
    const title = text(first(body, "h1") ?? first(body, "h2")) || "Chapter " + (pages.length + 1);
    pages.push({ title, blocks: blocks(reader, chapter, body), cues });
  }
  return { type: "pages", format: "book", title: text(first(book, "title")), pages: pages.length ? pages : invalid() };
}

export function readDocument(kind: string, parts: Parts): DocumentView {
  const reader = new Reader(parts);
  switch (kind) {
    case "docx":
      return word(reader);
    case "pptx":
      return powerpoint(reader);
    case "xlsx":
      return { type: "sheets", sheets: officeSheets(reader) };
    case "odt":
    case "ods":
    case "odp":
      return openDocument(reader, kind);
    case "epub":
      return epub(reader);
    default:
      return invalid();
  }
}
