import { expect, test } from "vitest";
import { validLink } from "./pdf-model";

test("a PDF link needs a literal external web destination, no user information or local paths", () => {
  expect(validLink("https://example.invalid/path#title")).toBe("https://example.invalid/path#title");
  for (const target of [
    undefined,
    "/path",
    "#fragment",
    "mailto:test@example.invalid",
    "file:///sample",
    "https://name@example.invalid/",
  ])
    expect(validLink(target)).toBeNull();
});
