export const lines = ["top", "middle", "bottom", "hidden"] as const;
export type Line = (typeof lines)[number];
export type StoredLayout = Record<string, string[] | string>;
export type Layout = Record<Line, string[]> & StoredLayout;
export const defaults: Layout = {
  top: ["projectIcon", "projectName", "spacer", "time"],
  middle: ["title"],
  bottom: ["environment:wide", "spacer", "terminals", "subagents", "pullRequest", "issues", "agents"],
  hidden: ["branch:wide"],
};
export function itemId(token: string) {
  return token.split(":")[0]!;
}
const known = new Set(lines.flatMap((line) => defaults[line].map(itemId)));
export function isKnown(token: string) {
  return known.has(itemId(token));
}

/** Preserve later clients' lines, items and forms when moving a known token.
 * The first desktop builds stored an item-to-line map instead of line arrays. */
export function resolveLayout(raw: StoredLayout): Layout {
  const result: Layout = { ...raw, top: [], middle: [], bottom: [], hidden: [] };
  const seen = new Set<string>();
  let spacers = 0;
  function add(line: Line, token: string) {
    const id = itemId(token);
    if (id === "spacer") {
      if (line !== "hidden" && spacers++ < 6) result[line].push(token);
      return;
    }
    if (isKnown(token)) {
      if (seen.has(id) || (id === "title" && line === "hidden")) return;
      seen.add(id);
    }
    result[line].push(token);
  }
  for (const line of lines) {
    const list = raw[line] ?? (line === "middle" ? raw.title : undefined);
    if (Array.isArray(list)) for (const token of list) add(line, token);
  }
  for (const [id, value] of Object.entries(raw)) {
    if (typeof value !== "string") continue;
    const line = value === "title" ? "middle" : value;
    if (lines.includes(line as Line) && isKnown(id)) {
      add(line as Line, id);
      if (!lines.includes(id as Line)) delete result[id];
    }
  }
  const legacy = !lines.some((line) => Array.isArray(raw[line]));
  for (const line of lines)
    for (const token of defaults[line]) {
      if (token !== "spacer" || legacy) add(line, token);
    }
  return result;
}
export function moveLayoutItem(layout: Layout, line: Line, index: number, to: Line, at?: number): Layout {
  const result = structuredClone(layout);
  const [item] = result[line].splice(index, 1);
  if (!item || !isKnown(item) || (to === "hidden" && ["title", "spacer"].includes(itemId(item)))) return layout;
  result[to].splice(at ?? result[to].length, 0, item);
  return result;
}
