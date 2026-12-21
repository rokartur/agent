import { expect, test } from "vitest";
import {
  breadcrumbs,
  dataTransferHasFileMention,
  FILE_MENTION_DRAG_TYPE,
  folderStatus,
  mentionFromTreePath,
  mentionsForDrag,
  mentionSuffix,
  treeOrder,
  selectedRange,
  fileTree,
} from "./file-explorer";

test("a dragged row mentions its path without a trailing slash", () => {
  expect(mentionFromTreePath("src/a.rs")).toBe("@src/a.rs");
  expect(mentionFromTreePath("src/lib/")).toBe("@src/lib");
  expect(mentionFromTreePath("/")).toBeNull();
  expect(mentionFromTreePath("")).toBeNull();
});

test("dragging a selected row takes the whole selection, another row only itself", () => {
  expect(mentionsForDrag("b.rs", ["a.rs", "b.rs"])).toBe("@a.rs @b.rs");
  expect(mentionsForDrag("c.rs", ["a.rs", "b.rs"])).toBe("@c.rs");
  expect(dataTransferHasFileMention([FILE_MENTION_DRAG_TYPE])).toBe(true);
  expect(dataTransferHasFileMention(["text/plain"])).toBe(false);
});

test("ranges include only visible tree rows in their displayed order, including backwards selection", () => {
  const nodes = fileTree(["docs/a.md", "src/a.rs", "z", "a"]);
  const rows = treeOrder(nodes, ["docs/"]);
  expect(rows).toEqual(["docs/", "docs/a.md", "src/", "a", "z"]);
  expect(selectedRange(rows, "a", "docs/a.md")).toEqual(["docs/a.md", "src/", "a"]);
  expect(selectedRange(rows, "src/a.rs", "a")).toEqual(["a"]);
  expect(selectedRange(rows, "a", "src/a.rs")).toEqual([]);
});

test("a tree drop preserves the message and adds one separated mention for every selected path", () => {
  expect(mentionSuffix("", "@docs/a file.md")).toBe("@docs/a file.md ");
  expect(mentionSuffix("Read", "@docs/a.md @docs/b.md")).toBe(" @docs/a.md @docs/b.md ");
  expect(mentionSuffix("Read\n", "@src")).toBe("@src ");
  for (const unsafe of ["", "plain text", "@", "@../notes", "@a @/tmp/outside", "@a\n/check", "@a\0b"]) {
    expect(mentionSuffix("Read", unsafe)).toBeNull();
  }
});

test("breadcrumbs lead from the folder to the file", () => {
  expect(breadcrumbs("repo", "src/lib/a.rs")).toEqual([
    { label: "repo", path: "" },
    { label: "src", path: "src/" },
    { label: "lib", path: "src/lib/" },
    { label: "a.rs", path: "src/lib/a.rs" },
  ]);
  expect(breadcrumbs("repo", "")).toEqual([{ label: "repo", path: "" }]);
});

test("a folder shows the strongest change of anything under it", () => {
  const changes = { "src/a.rs": "M", "src/new.rs": "U", "docs/x.md": "!", "b.txt": "D" };
  expect(folderStatus("src/", changes)).toBe("M");
  expect(folderStatus("docs/", changes)).toBe("!");
  expect(folderStatus("empty/", changes)).toBeUndefined();
});
