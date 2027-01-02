import { scoreFolderName } from "./project-sources-model";

const normalized = (value: string) => value.normalize("NFC").toLowerCase().replaceAll("\\", "/");

const LIMIT = 200;
const MISSED = 1000;

/**
 * What it costs to find `word` in `path` with letters left out, as T3 Code's file search forgives a typo: 1000 for
 * each letter left out and 1 for each one stepped over. Infinity past two letters, or a quarter of a long word.
 */
function looseCost(path: string, word: string) {
  let none = 0;
  // The least cost of the letters so far with the last one found at that place in the path.
  let ends = Array.from({ length: path.length }, () => Infinity);
  for (const letter of word) {
    const next = ends.map((cost) => cost + MISSED);
    let before = Infinity;
    for (let at = 0; at < path.length; at++) {
      if (path[at] === letter) next[at] = Math.min(next[at]!, none, before);
      before = Math.min(before + 1, ends[at]!);
    }
    none += MISSED;
    ends = next;
  }
  const allowed = Math.min(Math.max(2, Math.floor(word.length / 4)), 6, word.length - 1);
  const cost = Math.min(...ends);
  return cost < (allowed + 1) * MISSED ? cost : Infinity;
}

function looseMatches(files: readonly string[], needle: string) {
  const words = needle.split(/\s+/);
  return files
    .map((path) => ({ path, cost: words.reduce((sum, word) => sum + looseCost(normalized(path), word), 0) }))
    .filter(({ cost }) => cost < Infinity)
    .sort((a, b) => a.cost - b.cost)
    .map(({ path }) => path);
}

export function quickOpenFiles(files: readonly string[], query: string) {
  const needle = normalized(query.trim());
  const scored = files.flatMap((path) => {
    const file = needle ? scoreFolderName(normalized(path.slice(path.lastIndexOf("/") + 1)), needle) : 0;
    const full = needle ? scoreFolderName(normalized(path), needle) : 0;
    if (file === null && full === null) return [];
    return [{ score: Math.min(file ?? Infinity, full === null ? Infinity : full + 1), path }];
  });
  if (needle) scored.sort((a, b) => a.score - b.score);
  let paths = scored.slice(0, LIMIT).map(({ path }) => path);
  if (needle && paths.length < LIMIT) {
    const kept = new Set(paths);
    const rest = files.filter((path) => !kept.has(path));
    paths = [...paths, ...looseMatches(rest, needle)].slice(0, LIMIT);
  }
  return paths.map((path) => {
    const cut = path.lastIndexOf("/");
    return {
      id: path,
      label: path.slice(cut + 1),
      description: cut < 0 ? undefined : path.slice(0, cut),
      // Pinned bypasses the component's substring filter after fuzzy ranking.
      pinned: true,
    };
  });
}
