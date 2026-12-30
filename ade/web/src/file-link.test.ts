import { expect, test } from "vitest";
import { fileLink } from "./file-link";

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
