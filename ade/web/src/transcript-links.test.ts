// Links in a reply: what a click opens and what the link menu offers (CHAT-49, CHAT-50).
import { expect, test } from "vitest";
import { linkKind } from "./transcript-links";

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
