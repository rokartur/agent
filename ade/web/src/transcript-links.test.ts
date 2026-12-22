// Links in a reply: what a click opens and what the link menu offers (CHAT-49, CHAT-50).
import { expect, test } from "vitest";
import { clickTarget, linkKind, linkMenu, panelLinks } from "./transcript-links";

test("a link is a web, mail, session, file, app or anchor link; a script or data link is blocked", () => {
  expect(linkKind("https://example.com/a")).toBe("web");
  expect(linkKind("//example.com")).toBe("web");
  expect(linkKind("mailto:me@example.com")).toBe("mail");
  expect(linkKind("ade://session/s1")).toBe("session");
  expect(linkKind("src/main.rs:42")).toBe("file");
  expect(linkKind("../notes.md")).toBe("file");
  expect(linkKind("/Users/me/a.pdf")).toBe("file");
  expect(linkKind("C:\\work\\a.txt")).toBe("file");
  expect(linkKind("file:///tmp/a.txt")).toBe("file");
  expect(linkKind("vscode://file/a")).toBe("app");
  expect(linkKind("#usage")).toBe("anchor");
  expect(linkKind("javascript:alert(1)")).toBe("blocked");
  expect(linkKind(" JaVa\nScRiPt:alert(1)")).toBe("blocked");
  expect(linkKind("data:text/html,<b>x</b>")).toBe("blocked");
  expect(linkKind("")).toBe("blocked");
});

test("a click opens a relative path as written, for Rust to resolve in the session's folder", () => {
  expect(clickTarget("src/main.rs:42")).toBe("src/main.rs:42");
  expect(clickTarget("//example.com/x")).toBe("https://example.com/x");
  expect(clickTarget("ade://session/s1")).toBe("ade://session/s1");
  expect(clickTarget("javascript:alert(1)")).toBeNull();
  expect(clickTarget("#usage")).toBeNull();
});

test("only a web link has the menu, and the integrated browser only when the window has one", () => {
  expect(linkMenu("https://example.com", true).map((item) => item.label)).toEqual([
    "Open in integrated browser",
    "Open in system browser",
    "Copy Link",
  ]);
  expect(linkMenu("https://example.com", false).map((item) => item.label)).toEqual([
    "Open in system browser",
    "Copy Link",
  ]);
  expect(linkMenu("javascript:alert(1)", true)).toEqual([]);
  expect(linkMenu("mailto:me@example.com", true)).toEqual([]);
  expect(linkMenu("src/a.ts", true)).toEqual([]);
});

test("links in plain command replies keep paired parentheses and leave trailing punctuation outside", () => {
  const text = "read (https://a.test/p_(q)).\n<http://b.test/path?x=3>, javascript:foo file:///tmp/a https://.";
  expect(panelLinks(text)).toEqual([
    { start: 6, url: "https://a.test/p_(q)" },
    { start: text.indexOf("http:"), url: "http://b.test/path?x=3" },
  ]);
});
