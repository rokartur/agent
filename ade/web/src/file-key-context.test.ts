import { expect, test } from "vitest";
import { contextReader } from "./keys-context";

function focusedInside(parent: string) {
  const node = {
    closest: (query: string) => (query.split(",").some((selector) => selector.trim() === parent) ? node : null),
  } as unknown as Element;
  return contextReader(node, null);
}

test("the focused document owns Find, while the thread and the adjacent file tree do not claim a preview", () => {
  const preview = focusedInside("[data-file-preview]");
  expect(preview("previewFocus")).toBe(true);
  expect(preview("browserFocus")).toBe(false);
  expect(preview("editorFocus")).toBe(false);
  expect(focusedInside("[data-file-explorer]")("previewFocus")).toBe(false);
  expect(focusedInside(".cm-editor")("editorFocus")).toBe(true);
  expect(focusedInside("[data-browser-tab]")("previewFocus")).toBe(true);
  expect(focusedInside("[data-preview-panel-mode]")("previewFocus")).toBe(true);
  expect(contextReader(null, null)("previewFocus")).toBe(false);
});
