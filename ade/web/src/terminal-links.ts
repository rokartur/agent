/** A link in a string: UTF-16 offsets `start` to `end` (end exclusive) hold `text`. */
export type Link = { start: number; end: number; url: string };

const BOUNDS = "\"'`<>()[]{}|";

/** The URLs and paths in `line`: a word with `/` or `.`, a trailing `:line:col` and punctuation dropped from what
 * opens. */
export function linksIn(line: string) {
  const links: Link[] = [];
  let start = 0;
  for (let at = 0; at <= line.length; at++) {
    if (at < line.length && !/\s/.test(line[at]!) && !BOUNDS.includes(line[at]!)) continue;
    const link = linkOf(line.slice(start, at), start);
    if (link) links.push(link);
    start = at + 1;
  }
  return links;
}

function linkOf(word: string, start: number): Link | null {
  const token = word.replace(/[.,;:!?]+$/, "");
  if (token.startsWith("http://") || token.startsWith("https://"))
    return { start, end: start + token.length, url: token };
  const path = token.split(":")[0]!;
  if (!path.includes("/") && !path.includes(".")) return null;
  return { start, end: start + token.length, url: path };
}

/** Whether a link a program wrote itself (OSC 8) may open: a page, or a file, which the host checks. */
export const opensHyperlink = (url: string) => /^(https?|file):\/\//.test(url);

/** The host reads a path as it stands, while `file:` URLs escape theirs and may name this machine. */
export function hyperlinkTarget(url: string) {
  if (!url.startsWith("file://")) return url;
  try {
    const { host, pathname } = new URL(url);
    return host ? url : "file://" + decodeURIComponent(pathname);
  } catch {
    return url;
  }
}

/** Convert text offsets to xterm columns, including double-width glyphs and combining marks. */
export function linksInBuffer(line: {
  length: number;
  getCell(x: number): { getChars(): string; getWidth(): number } | undefined;
}) {
  let text = "";
  const columns: number[] = [];
  for (let x = 0; x < line.length; x++) {
    const cell = line.getCell(x);
    if (!cell || !cell.getWidth()) continue;
    columns[text.length] = x;
    text += cell.getChars() || " ";
    columns[text.length] = x + cell.getWidth();
  }
  return linksIn(text).map(({ start, end, url }) => ({ start: columns[start]!, end: columns[end]!, url }));
}
