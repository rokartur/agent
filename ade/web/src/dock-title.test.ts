import { expect, test } from "vitest";
import { title } from "./dock";

test("the names of tabs are translated, a device's own name is not", () => {
  const t = (source: string) => `<${source}>`;
  expect(title({ kind: "files" }, t)).toBe("<Files>");
  expect(title({ kind: "linked_items", session: "a" }, t)).toBe("<Linked items>");
  expect(title({ kind: "device", name: "Files" }, t)).toBe("Files");
});
