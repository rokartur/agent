/** A link a terminal line shows: columns `start` to `end` (end exclusive) hold `text`. */
export type Link = { start: number; end: number; url: string };

const BOUNDS = "\"'`<>()[]{}|";

/** The URLs and paths in `line`: a word with `/` or `.`, a trailing `:line:col` and punctuation dropped from what
 * opens. A column is a UTF-16 unit, so a line with wide or astral characters shifts the ones after them. */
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
