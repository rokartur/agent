// Links in a reply: what a click opens and what the link menu offers (CHAT-49, CHAT-50).
import { expect, test } from "vitest";
import { fileChip, linkKind } from "./transcript-links";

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

test("a link whose words only name its file is a chip with the name and the lines", () => {
  expect(fileChip("src/main.rs", "src/main.rs#L12")).toEqual({ name: "main.rs", lines: " · L12" });
  expect(fileChip("main.rs:12", "/work/src/main.rs:12:3")).toEqual({ name: "main.rs", lines: " · L12:C3" });
  expect(fileChip("main.rs", "file:///work/src/main.rs#L3-L9")).toEqual({ name: "main.rs", lines: " · L3–9" });
  expect(fileChip("", "docs/a%20b.md")).toEqual({ name: "a b.md", lines: "" });
  expect(fileChip("a.txt", "C:\\work\\a.txt")).toEqual({ name: "a.txt", lines: "" });
});

test("a link with words of its own, another line or another target is no chip", () => {
  expect(fileChip("the entry point", "src/main.rs")).toBeNull();
  expect(fileChip("main.rs:9", "src/main.rs:12")).toBeNull();
  expect(fileChip("ain.rs", "src/main.rs")).toBeNull();
  expect(fileChip("example.com", "https://example.com")).toBeNull();
  expect(fileChip("x", "javascript:alert(1)")).toBeNull();
});
