import { normalizeFile } from "@rokartur/ui/diff-review";
import { describe, expect, test } from "vitest";
import { diffBlocks, blockForMatch, needsVirtualDiff } from "./diff-large-model";
import { findDiffMatches } from "./review-model";

const original = Array.from({ length: 1_003 }, (_, n) => "-old " + (n + 1));
const replacement = Array.from({ length: 1_231 }, (_, n) => "+new " + (n + 1));
const input = {
  path: "large.md",
  patch: ["@@ -1,1003 +1,1231 @@", ...original, ...replacement, "@@ -1301 +1529 @@", "-old tail", "+new tail"].join(
    "\n",
  ),
};
const large = normalizeFile(input);

describe("a virtual diff has the same line anchors as the full review", () => {
  test("small reviews keep the standard UI and many small files switch to virtualization", () => {
    const file = normalizeFile({ path: "tiny", patch: "@@ -1 +1 @@\n-a\n+b" });
    expect(needsVirtualDiff([file])).toBe(false);
    expect(needsVirtualDiff([large])).toBe(true);
    expect(needsVirtualDiff(Array.from({ length: 500 }, () => file))).toBe(true);
  });

  test.each(["unified", "split"] as const)("%s never drops, merges or duplicates source lines", (layout) => {
    const blocks = diffBlocks([large], layout, new Map());
    expect(blocks.length).toBeGreaterThan(10);
    expect(Math.max(...blocks.map((block) => block.file.rows))).toBeLessThanOrEqual(160);
    expect(new Set(blocks.map((block) => block.key)).size).toBe(blocks.length);
    const hunks = blocks.flatMap(({ file }) => file.hunks);
    expect(new Set(hunks.map((hunk) => hunk.index)).size).toBe(hunks.length);
    for (const side of ["old", "new"] as const) {
      expect(hunks.flatMap(({ rows }) => rows.filter((row) => row[side] !== undefined))).toEqual(
        large.hunks.flatMap(({ rows }) => rows.filter((row) => row[side] !== undefined)),
      );
    }
    for (const query of ["old 900", "new 1200", "new tail"]) {
      const match = findDiffMatches([input], query)[0]!;
      const index = blockForMatch(blocks, match);
      const block = blocks[index]!;
      expect(block.file.hunks[0]!.rows.some((row) => row[match.side] === match.lineNumber && row.text === query)).toBe(
        true,
      );
      expect(block.file.hunks[0]!.id).toBe(large.hunks[match.hunkIndex]!.id);
    }
    expect(blocks.filter((block) => block.showHunkActions).map((block) => block.hunkIndex)).toEqual([0, 1]);
  });

  test("split view still pairs corresponding lines across a very large replacement", () => {
    const blocks = diffBlocks([large], "split", new Map());
    for (const part of blocks.filter((part) => part.hunkIndex === 0)) {
      const rows = part.file.hunks[0]!.rows;
      const firstOld = rows.find((row) => row.old !== undefined);
      if (firstOld) expect(firstOld.old).toBe(rows.find((row) => row.new !== undefined)?.new);
    }
  });

  test("folding one file never hides another file or its actions, including metadata-only files", () => {
    const other = normalizeFile({ path: "image.bin", binary: true });
    const blocks = diffBlocks([large, other], "unified", new Map([[large.id, false]]));
    expect(blocks.map(({ file }) => file.path)).toEqual([large.path, other.path]);
    expect(blocks[0]!.expanded).toBe(false);
    expect(blocks[1]!.expanded).toBe(true);
    expect(blocks[1]!.file.binary).toBe(true);
  });
});
