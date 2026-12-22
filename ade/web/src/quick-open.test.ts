import { test, expect } from "vitest";
import { quickOpenFiles } from "./quick-open";

test("quick open ranks filenames, accepts path fragments and preserves the original filesystem spelling", () => {
  const files = ["src/FooBar.ts", "app/fb.ts", "src/cafe\u0301.ts", "other/README.md"];
  const ids = (query: string) => quickOpenFiles(files, query).map((item) => item.id);
  expect(ids("fb")).toEqual(["app/fb.ts", "src/FooBar.ts"]);
  expect(ids("SRC\\fbr")).toEqual(["src/FooBar.ts"]);
  expect(ids("café")).toEqual([files[2]]);
  expect(ids("")).toEqual(files);
  expect(ids("not-here")).toEqual([]);
});
