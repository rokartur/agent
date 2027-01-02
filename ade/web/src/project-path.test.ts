import { expect, test } from "vitest";
import { sameFolder } from "./project-path";

test("a Windows folder is the same with either slash, any case and a trailing slash", () => {
  expect(sameFolder("C:\\Work\\Agent", "c:/work/agent/")).toBe(true);
  expect(sameFolder("C:\\", "c:/")).toBe(true);
  expect(sameFolder("\\\\server\\share\\agent", "\\\\SERVER\\share\\agent\\")).toBe(true);
  expect(sameFolder("C:\\work\\agent", "D:\\work\\agent")).toBe(false);
});

test("a folder elsewhere keeps its case and its backslashes", () => {
  expect(sameFolder("/work/agent/", "/work/agent")).toBe(true);
  expect(sameFolder("/work/Agent", "/work/agent")).toBe(false);
  expect(sameFolder("/work/a\\b", "/work/a/b")).toBe(false);
  expect(sameFolder("/", "/")).toBe(true);
});
