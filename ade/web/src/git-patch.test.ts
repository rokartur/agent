import { expect, test } from "vitest";
import { parseGitPatch } from "./git-patch";

test("a renamed file keeps its metadata and all hunk content up to the next Git header", () => {
  const hunks = [
    "@@ -1 +1 @@",
    "--- old",
    "+++ new",
    "@@ -9 +9 @@",
    "-diff --git a/example b/example",
    "+text\rdiff --git a/example b/example",
  ].join("\n");
  const patch = [
    "diff --git a/before b/after",
    "similarity index 80%",
    "rename from before",
    "rename to after",
    "--- a/before",
    "+++ b/after",
    hunks,
    "diff --git a/image.png b/image.png",
    "Binary files a/image.png and b/image.png differ",
  ].join("\n");
  expect(parseGitPatch(patch)).toEqual([
    { path: "after", oldPath: "before", status: "renamed", patch: hunks + "\n" },
    { path: "image.png", oldPath: undefined, binary: true },
  ]);
});
