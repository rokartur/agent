import { expect, it } from "vitest";
import { fileTree, folderPaths } from "./diff-file-tree-model";

it("joins folders that hold only one folder and keeps the files where they are", () => {
  const tree = fileTree(
    ["README.md", "src/lib/a.ts", "src/lib/deep/er/b.ts", "docs/x/y/c.md"].map((path) => ({ path })),
  );
  expect(tree.files).toEqual([{ path: "README.md" }]);
  expect(tree.folders.map(({ name }) => name)).toEqual(["src/lib", "docs/x/y"]);
  expect(tree.folders[0]!.files).toEqual([{ path: "src/lib/a.ts" }]);
  expect(folderPaths(tree)).toEqual(["src/lib/", "src/lib/deep/er/", "docs/x/y/"]);
});
