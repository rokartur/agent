import { scoreFolderName } from "./project-sources-model";

const normalized = (value: string) => value.normalize("NFC").toLowerCase().replaceAll("\\", "/");

export function quickOpenFiles(files: readonly string[], query: string) {
  const needle = normalized(query.trim());
  const scored = files.flatMap((path) => {
    const cut = path.lastIndexOf("/");
    const label = path.slice(cut + 1);
    const file = needle ? scoreFolderName(normalized(label), needle) : 0;
    const full = needle ? scoreFolderName(normalized(path), needle) : 0;
    if (file === null && full === null) return [];
    return [{ score: Math.min(file ?? Infinity, full === null ? Infinity : full + 1), path, label, cut }];
  });
  if (needle) scored.sort((a, b) => a.score - b.score);
  // Pinned bypasses the component's substring filter after fuzzy ranking.
  return scored.slice(0, 200).map(({ path, label, cut }) => ({
    id: path,
    label,
    description: cut < 0 ? undefined : path.slice(0, cut),
    pinned: true,
  }));
}
