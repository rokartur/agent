import type { DiffHunk, DiffView, ReviewFile } from "@rokartur/ui/diff-review";
import type { DiffSearchMatch } from "./review-model";

// Cap the work done by each mounted DiffReviewFile, including syntax highlighting
// and per-line comment targets. One visual line can have two cells in split mode.
const LINES_PER_BLOCK = 80;

export type DiffBlock = {
  key: string;
  file: ReviewFile;
  hunkIndex: number;
  first: boolean;
  continuation: boolean;
  expanded: boolean;
  showHunkActions: boolean;
};

type Rows = DiffHunk["rows"];

/** Keep consecutive removals aligned with their additions, even when both sides
 * of a single replacement span many screens. Original row objects retain their
 * old/new numbers for selection, comments, and search. */
function* splitRows(rows: Rows, view: DiffView): Generator<Rows> {
  if (view === "unified" || rows.length <= LINES_PER_BLOCK) {
    for (let at = 0; at < rows.length; at += LINES_PER_BLOCK) yield rows.slice(at, at + LINES_PER_BLOCK);
    return;
  }
  let part: Rows = [];
  let size = 0;
  let at = 0;
  while (at < rows.length) {
    if (rows[at]!.kind === "context") {
      part.push(rows[at++]!);
      size++;
    } else {
      const start = at;
      while (rows[at]?.kind === "remove") at++;
      const middle = at;
      while (rows[at]?.kind === "add") at++;
      const length = Math.max(middle - start, at - middle);
      let offset = 0;
      while (offset < length) {
        const take = Math.min(LINES_PER_BLOCK - size, length - offset);
        part.push(...rows.slice(start + offset, Math.min(middle, start + offset + take)));
        part.push(...rows.slice(middle + offset, Math.min(at, middle + offset + take)));
        offset += take;
        size += take;
        if (size === LINES_PER_BLOCK) {
          yield part;
          part = [];
          size = 0;
        }
      }
    }
    if (size === LINES_PER_BLOCK) {
      yield part;
      part = [];
      size = 0;
    }
  }
  if (part.length) yield part;
}

/** One source hunk still owns exactly one set of Git operations. Rendering a
 * portion must never turn that portion into a patch that Git can apply. */
export function diffBlocks(
  files: readonly ReviewFile[],
  view: DiffView,
  open: ReadonlyMap<string, boolean>,
  collapsed = false,
): DiffBlock[] {
  const blocks: DiffBlock[] = [];
  for (const file of files) {
    const expanded = open.get(file.id) ?? (!collapsed && file.status !== "deleted");
    if (!expanded || !file.hunks.length) {
      blocks.push({
        key: JSON.stringify([file.id, expanded]),
        file,
        hunkIndex: 0,
        first: true,
        continuation: false,
        expanded,
        showHunkActions: false,
      });
      continue;
    }
    for (const [hunkIndex, hunk] of file.hunks.entries()) {
      let part = 0;
      for (const rows of hunk.rows.length ? splitRows(hunk.rows, view) : [[]]) {
        // The review store navigates by hunk.id. The UI scopes open comment
        // editors by file.id and hunk.index, which must be unique per block.
        const fragment = { ...hunk, index: hunkIndex + part * file.hunks.length, rows };
        blocks.push({
          key: JSON.stringify([hunk.id, part, view]),
          file: { ...file, hunks: [fragment], rows: rows.length },
          hunkIndex,
          first: hunkIndex === 0 && part === 0,
          continuation: part > 0,
          expanded,
          showHunkActions: part === 0,
        });
        part++;
      }
    }
  }
  return blocks;
}

export function blockForMatch(blocks: readonly DiffBlock[], match: DiffSearchMatch): number {
  return blocks.findIndex(
    (block) =>
      block.expanded &&
      block.file.path === match.filePath &&
      block.hunkIndex === match.hunkIndex &&
      block.file.hunks[0]?.rows.some((row) => row[match.side] === match.lineNumber),
  );
}

/** The unchanged lines between the hunk at `index` and the one before it. */
export function linesBefore(hunks: DiffHunk[], index: number): number {
  const before = hunks[index - 1];
  const start = hunks[index]!.newStart;
  return Math.max(0, before ? start - before.newStart - before.newLines : start - 1);
}
