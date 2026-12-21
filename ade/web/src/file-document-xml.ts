import { SaxesParser } from "saxes";

export type Parts = ReadonlyMap<string, Uint8Array>;
export type XmlElement = { name: string; attrs: Record<string, string>; children: (XmlElement | string)[] };
export type Sheet = { name: string; rows: string[][] };
export type Inline = { text: string; bold?: boolean; italic?: boolean; underline?: boolean };
export type Block =
  | { kind: "text"; runs: Inline[]; heading?: number; anchor?: string }
  | { kind: "table"; rows: string[][] }
  | { kind: "image" | "audio" | "video"; src: string; alt: string };
export type Cue = { src: string; start: number; end?: number; anchor?: string };
export type Page = { title: string; blocks: Block[]; cues?: Cue[] };
export type DocumentView =
  | { type: "pages"; format: "book" | "slides" | "document"; title: string; pages: Page[] }
  | { type: "sheets"; sheets: Sheet[] };

export class FormatError extends Error {}
export const limit = () => {
  throw new FormatError("This document is too complex to preview safely. Open it in another app.");
};
export const invalid = (): never => {
  throw new FormatError("Could not read the document. Check the file or open it in another app.");
};

export function resolvePart(base: string, href: string): string | null {
  let decoded: string;
  try {
    decoded = decodeURIComponent(href.trim().split(/[?#]/, 1)[0]!);
  } catch {
    return null;
  }
  if (!decoded || decoded.startsWith("//") || /[:\\\0]/.test(decoded)) return null;
  const path = decoded.startsWith("/") ? [] : base.split("/").slice(0, -1);
  for (const part of decoded.split("/")) {
    if (part === "." || !part) continue;
    if (part === "..") {
      if (!path.length) return null;
      path.pop();
    } else path.push(part);
  }
  return path.length ? path.join("/") : null;
}

export const elements = (node: XmlElement) =>
  node.children.filter((child): child is XmlElement => typeof child !== "string");
export const named = (node: XmlElement, tag: string) => elements(node).filter((c) => c.name === tag);
export const child = (node: XmlElement, tag: string) => elements(node).find((c) => c.name === tag);

export function* descendants(node: XmlElement, name: string): Generator<XmlElement> {
  for (const part of node.children) {
    if (typeof part === "string") continue;
    if (part.name === name) yield part;
    else yield* descendants(part, name);
  }
}

export const first = (node: XmlElement, tag: string) => descendants(node, tag).next().value as XmlElement | undefined;
export function text(node: XmlElement | undefined): string {
  return node?.children.map((value) => (typeof value === "string" ? value : text(value))).join("") ?? "";
}

export function attr(node: XmlElement | undefined, name: string) {
  if (!node) return "";
  return node.attrs[name] ?? Object.entries(node.attrs).find(([key]) => key.endsWith(":" + name))?.[1] ?? "";
}

export function positive(raw: string, fallback: number, maximum: number) {
  const value = raw ? Number(raw) : fallback;
  if (!Number.isSafeInteger(value) || value < 1 || value > maximum) limit();
  return value;
}

/** One budget covers every part, including repeated links and shared strings. */
export class Reader {
  private nodes = 0;
  private characters = 0;
  private cells = 0;
  constructor(readonly parts: Parts) {}

  count(cells: number, textSize: number) {
    this.cells += cells;
    this.characters += textSize;
    if (this.cells > 1000000 || this.characters > 24 << 20) limit();
  }

  require(path: string, tag?: string, consume?: (found: XmlElement) => void) {
    const bytes = this.parts.get(path);
    if (!bytes) return invalid();
    const encoding =
      bytes[0] === 0xff && bytes[1] === 0xfe
        ? "utf-16le"
        : bytes[0] === 0xfe && bytes[1] === 0xff
          ? "utf-16be"
          : "utf-8";
    const source = new TextDecoder(encoding, { fatal: true }).decode(bytes);
    this.count(0, source.length);
    const root: XmlElement = { name: "", attrs: {}, children: [] };
    const stack = [root];
    const parser = new SaxesParser({ xmlns: false });
    parser.on("doctype", (value) => {
      if (value.trim().toLowerCase() !== "html") invalid();
    });
    parser.on("opentag", (node) => {
      if (stack.length > 100 || ++this.nodes > 850000 || Object.keys(node.attributes).length > 128) limit();
      stack.push({ name: node.name.split(":").at(-1)!, attrs: node.attributes, children: [] });
    });
    const add = (value: string) => {
      if (++this.nodes > 850000) limit();
      stack.at(-1)!.children.push(value);
    };
    parser.on("text", add);
    parser.on("cdata", add);
    parser.on("closetag", () => {
      const value = stack.pop()!;
      // Sheet rows can be emitted and dropped as the parser advances.
      if (tag === value.name && consume) consume(value);
      else if (!["script", "style", "iframe", "embed", "object", "head", "noscript"].includes(value.name.toLowerCase()))
        stack.at(-1)!.children.push(value);
    });
    parser.write(source).close();
    return elements(root)[0] ?? invalid();
  }

  links(part: string) {
    const names = part.split("/");
    const file = names.pop()!;
    const path = [...names, "_rels", file + ".rels"].join("/");
    const targets = new Map<string, string>();
    if (!this.parts.has(path)) return targets;
    for (const entry of descendants(this.require(path), "Relationship")) {
      if (attr(entry, "TargetMode").toLowerCase() === "external") continue;
      const target = resolvePart(part, attr(entry, "Target"));
      if (target) targets.set(attr(entry, "Id"), target);
    }
    return targets;
  }
}
