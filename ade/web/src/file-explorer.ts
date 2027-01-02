// The file explorer's model: tree paths to composer mentions (T3's fileTreeDragMention.ts and composerMentionDrag.ts),
// breadcrumbs (FileBreadcrumbs.tsx) and the git status a folder rolls up from its files.

/** The drag type the composer accepts from the tree; never `text/plain`, so selected panel text is not a mention. */
export const FILE_MENTION_DRAG_TYPE = "application/x-ade-composer-mention";

export function dataTransferHasFileMention(types: readonly string[]) {
  return types.includes(FILE_MENTION_DRAG_TYPE);
}

/** Match T3's insertion at the end of the draft, preserving selected text.
 * The CLI consumes @paths. A drop must not introduce another line or an absolute path. */
export function mentionSuffix(draft: string, value: string) {
  if (!value.startsWith("@") || /[\r\n\0]/.test(value)) return null;
  for (const path of value.slice(1).split(" @")) {
    if (!path || /^[A-Za-z]:/.test(path) || path.split(/[\\/]/).some((part) => !part || part === "." || part === ".."))
      return null;
  }
  return (draft && !/\s$/u.test(draft) ? " " : "") + value + " ";
}

/** `@path` for a tree row (a folder's trailing `/` dropped), or null for the root. */
export function mentionFromTreePath(treePath: string): string | null {
  const relative = treePath.replace(/\/+$/, "").replace(/^\/+/, "");
  return relative ? `@${relative}` : null;
}

/** The mentions a drag from `itemPath` carries: the selection when the row is in it, else the row alone. */
export function mentionsForDrag(itemPath: string, selection: readonly string[]) {
  const dragged = selection.includes(itemPath) ? selection : [itemPath];
  return dragged
    .map(mentionFromTreePath)
    .filter((mention): mention is string => mention !== null)
    .join(" ");
}

export type Crumb = { label: string; path: string };

/** From the session's folder to `path`; folder crumbs end in `/`, like the tree's folder ids. */
export function breadcrumbs(rootLabel: string, path: string): Crumb[] {
  const crumbs: Crumb[] = [{ label: rootLabel, path: "" }];
  const parts = path.split("/").filter(Boolean);
  parts.forEach((part, index) => {
    const prefix = parts.slice(0, index + 1).join("/");
    crumbs.push({ label: part, path: index === parts.length - 1 && !path.endsWith("/") ? prefix : `${prefix}/` });
  });
  return crumbs;
}

/** Strongest first: a conflict outweighs an edit, an edit a deletion, and so on. */
const SEVERITY = ["!", "M", "D", "A", "U"];

/** The strongest status of anything under `folder` (an id ending in `/`). */
export function folderStatus(folder: string, changes: Record<string, string>): string | undefined {
  let best: string | undefined;
  for (const [path, status] of Object.entries(changes)) {
    if (!path.startsWith(folder)) continue;
    if (best === undefined || SEVERITY.indexOf(status) < SEVERITY.indexOf(best)) best = status;
    if (best === "!") break;
  }
  return best;
}

/** The words a status letter stands for, for screen readers and the tooltip. */
export function statusLabel(status: string) {
  return (
    ({ A: "Added", M: "Modified", D: "Deleted", U: "Untracked", "!": "Conflicted" } as Record<string, string>)[
      status
    ] ?? status
  );
}

/** Paths that match `query` (case aside, every word somewhere in the path), for the explorer's filter. */
export function filterPaths(paths: readonly string[], query: string) {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [...paths];
  return paths.filter((path) => {
    const lower = path.toLowerCase();
    return words.every((word) => lower.includes(word));
  });
}

export type TreeNode = { id: string; label: string; children?: TreeNode[] };
/** A row in sight or not; `parent` is the index of its folder's row. */
export type TreeRow = {
  node: TreeNode;
  depth: number;
  parent?: number;
  position: number;
  setSize: number;
  expanded: boolean;
};
type Folder = { folders: Map<string, Folder>; files: string[] };

/** `paths` as nested nodes, folders first, each level by name; a folder's id ends in `/`. */
export function fileTree(paths: readonly string[]): TreeNode[] {
  const root: Folder = { folders: new Map(), files: [] };
  for (const path of paths) {
    const parts = path.split("/");
    const file = parts.pop()!;
    let folder = root;
    for (const part of parts) {
      let inner = folder.folders.get(part);
      if (!inner) folder.folders.set(part, (inner = { folders: new Map(), files: [] }));
      folder = inner;
    }
    if (file) folder.files.push(file);
  }
  return nodesOf(root, "");
}

const order = new Intl.Collator("en-US", { numeric: true, sensitivity: "base" });

function nodesOf(folder: Folder, prefix: string): TreeNode[] {
  const nodes: TreeNode[] = [];
  for (const name of [...folder.folders.keys()].sort(order.compare)) {
    const id = `${prefix}${name}/`;
    nodes.push({ id, label: name, children: nodesOf(folder.folders.get(name)!, id) });
  }
  for (const name of folder.files.sort(order.compare)) nodes.push({ id: `${prefix}${name}`, label: name });
  return nodes;
}

/** What `folder` of `paths` holds, "" for the top. */
export function folderContents(paths: readonly string[], folder: string): TreeNode[] {
  return fileTree(paths.filter((path) => path.startsWith(folder)).map((path) => path.slice(folder.length))).map(
    (node) => ({ ...node, id: folder + node.id }),
  );
}

/** The folder `folder` is in, "" for the top. */
export const parentFolder = (folder: string) => folder.slice(0, folder.lastIndexOf("/", folder.length - 2) + 1);

/** `folder` and the folders below it that are alone in theirs, which open with it. */
export function aloneInside(paths: readonly string[], folder: string): string[] {
  const inner = folderContents(paths, folder);
  const only = inner[0];
  return inner.length === 1 && only?.children ? [folder, ...aloneInside(paths, only.id)] : [folder];
}

/** Shift and drag operate in visible tree order, including folders, never hidden or filtered rows. */
export function treeRows(nodes: readonly TreeNode[], expandedIds: readonly string[]) {
  const open = new Set(expandedIds);
  const rows: TreeRow[] = [];
  const visit = (items: readonly TreeNode[], depth: number, parent?: number) => {
    for (const [i, node] of items.entries()) {
      const expanded = !!node.children?.length && open.has(node.id);
      const row = rows.push({ node, depth, parent, position: i + 1, setSize: items.length, expanded }) - 1;
      if (expanded) visit(node.children!, depth + 1, row);
    }
  };
  visit(nodes, 1);
  return rows;
}

export function selectedRange(order: readonly string[], anchor: string | null, id: string) {
  const to = order.indexOf(id);
  if (to < 0) return [];
  const from = anchor ? order.indexOf(anchor) : -1;
  return from < 0 ? [id] : order.slice(Math.min(from, to), Math.max(from, to) + 1);
}
