import { expect, test } from "vitest";
import { aloneInside, folderContents, parentFolder } from "./file-explorer";

const paths = ["readme.md", "src/app/main.ts", "src/app/lib/a.ts", "docs/", "src/empty/"];

test("a folder lists what is right in it, folders first", () => {
  expect(folderContents(paths, "").map((node) => node.id)).toEqual(["docs/", "src/", "readme.md"]);
  expect(folderContents(paths, "src/app/").map((node) => node.id)).toEqual(["src/app/lib/", "src/app/main.ts"]);
  expect(folderContents(paths, "src/empty/")).toEqual([]);
});

test("the folder above", () => {
  expect(parentFolder("src/app/")).toBe("src/");
  expect(parentFolder("src/")).toBe("");
});

test("folders alone in theirs open together", () => {
  expect(aloneInside(["a/b/c/one.ts", "a/b/c/two.ts"], "a/")).toEqual(["a/", "a/b/", "a/b/c/"]);
  expect(aloneInside(["a/only.ts"], "a/")).toEqual(["a/"]);
  expect(aloneInside(paths, "src/")).toEqual(["src/"]);
});
