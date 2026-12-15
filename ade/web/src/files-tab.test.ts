import { expect, test } from "vitest";
import { fileTree } from "./files-tab";

test("paths nest under their folders, folders first, each level by name", () => {
  const tree = fileTree(["b.txt", "src/z.rs", "a.txt", "src/lib/a.rs"]);
  expect(tree.map((node) => node.id)).toEqual(["src/", "a.txt", "b.txt"]);
  expect(tree[0]!.children!.map((node) => node.id)).toEqual(["src/lib/", "src/z.rs"]);
  expect(tree[0]!.children![0]!.children!.map((node) => node.label)).toEqual(["a.rs"]);
});
