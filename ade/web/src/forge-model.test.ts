import { describe, expect, test } from "vitest";
import { artifactDocument, isWeb, linkRefusal } from "./forge-model";

describe("links", () => {
  test("only web links open", () => {
    expect(isWeb("https://github.com/me/api")).toBe(true);
    expect(isWeb("file:///Applications/Calculator.app")).toBe(false);
    expect(isWeb("javascript:alert(1)")).toBe(false);
  });
});

test("the dialog that links an item takes a number or an address of one", () => {
  expect(linkRefusal("  ")).toMatch(/^Paste/);
  expect(linkRefusal("main")).toMatch(/^Use/);
  for (const fine of ["7", "#7", "https://github.com/me/api/pull/7"]) expect(linkRefusal(fine)).toBe("");
});

describe("a pull request", () => {
  test("an HTML artifact previews in a sandbox that reaches no network, and its source is escaped", () => {
    const html = '<script>fetch("https://evil.example")</script>';
    const preview = artifactDocument(html, true);
    expect(preview).toContain('sandbox="allow-scripts"');
    expect(preview).toContain("default-src 'none'");
    expect(preview).not.toContain("allow-same-origin");
    expect(preview).not.toContain("<script>");
    expect(artifactDocument(html, false)).toContain("&lt;script>");
  });
});
