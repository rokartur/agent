import { expect, test } from "vitest";
import { fileLink } from "./file-link";

test("workspace targets keep only the relative path and one-based source position", () => {
  expect(fileLink("/work/repo", "src/index.ts#L2C7")).toEqual({ path: "src/index.ts", line: 2, column: 7 });
  expect(fileLink("/work/repo", "index.ts:2:7")).toEqual({ path: "index.ts", line: 2, column: 7 });
  expect(fileLink("/work/repo", "file:///work/repo/words%20here.md#L1-L5")).toEqual({ path: "words here.md", line: 1 });
  expect(fileLink("/work/repo", "/work/repo/./src/index.ts:20")).toEqual({ path: "src/index.ts", line: 20 });
  expect(fileLink("/work/repo", "../src/index.ts", "docs/guide.md")).toEqual({ path: "src/index.ts" });
  expect(fileLink("C:\\Work\\repo", "file:///C:/Work/repo/src/a.ts:1:4")).toEqual({
    path: "src/a.ts",
    line: 1,
    column: 4,
  });
  expect(fileLink("C:\\Work\\repo", "c:\\Work\\repo\\src\\a.ts")).toEqual({ path: "src/a.ts" });
});

test("paths outside this folder retain only a name for the user's file picker", () => {
  expect(fileLink("/work/repo", "../outside.txt#L1200")).toEqual({ outside: "outside.txt", line: 1200 });
  expect(fileLink("/work/repo", "/work/repo-copy/src/app.rs:33")).toEqual({ outside: "app.rs", line: 33 });
  expect(fileLink("/work/repo", "/work/repo/%2e%2e/example.rs")).toEqual({ outside: "example.rs" });
  expect(fileLink("/work/repo", "~/file.txt")).toEqual({ outside: "file.txt" });
  expect(fileLink("/work/repo", "D:\\tmp\\a.txt")).toEqual({ outside: "a.txt" });
  expect(fileLink("/work/repo", "file://localhost/other/folder/a.txt")).toEqual({ outside: "a.txt" });
});

test("no scheme, network authority, control character or invalid encoding becomes a filesystem request", () => {
  for (const href of [
    "https://example.test/a",
    "//host/file",
    "file://host/a",
    "file:////host/a",
    "\\\\host\\a",
    "vbscript:1",
    "javascript:1",
    "data:,123",
    "mailto:a@mail.test",
    "#L2",
    "%ZZ",
    "a%00b",
    "a%0Ab",
    "https%3A%2F%2Fexample.test/file",
    "%2f%2fhost/file",
    "/work/repo",
  ]) {
    expect(fileLink("/work/repo", href), href).toBeNull();
  }
});
