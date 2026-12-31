import { expect, test } from "vitest";
import { fileForPanel } from "./file-link-dialog";

test("a file taken to the panel keeps its rendered view, and a line shows the source", () => {
  const rendered = (path: string) => path.endsWith(".md");
  expect(fileForPanel({ path: "README.md" }, rendered)).toEqual({ path: "README.md", preview: true });
  expect(fileForPanel({ path: "README.md", line: 4 }, rendered)).toEqual({ path: "README.md", line: 4 });
  expect(fileForPanel({ path: "main.rs" }, rendered)).toEqual({ path: "main.rs" });
});
