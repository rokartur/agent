import { expect, test } from "vitest";
import { fileTree } from "./files-tab";

test("paths nest under their folders, folders first, each level by name", () => {
  const tree = fileTree(["b.txt", "src/z.rs", "a.txt", "src/lib/a.rs"]);
  expect(tree.map((node) => node.id)).toEqual(["src/", "a.txt", "b.txt"]);
  expect(tree[0]!.children!.map((node) => node.id)).toEqual(["src/lib/", "src/z.rs"]);
  expect(tree[0]!.children![0]!.children!.map((node) => node.label)).toEqual(["a.rs"]);
});

test("the tree keeps empty folders and orders files naturally without creating unnamed children", () => {
  const tree = fileTree(["src/Empty/", "src/src.ts", "docs/", "Zed.txt", "abc10.txt", "abc2.txt"]);
  expect(tree.map((node) => node.id)).toEqual(["docs/", "src/", "abc2.txt", "abc10.txt", "Zed.txt"]);
  expect(tree[0]?.children).toEqual([]);
  expect(tree[1]?.children).toEqual([
    { label: "Empty", id: "src/Empty/", children: [] },
    { label: "src.ts", id: "src/src.ts" },
  ]);
});
