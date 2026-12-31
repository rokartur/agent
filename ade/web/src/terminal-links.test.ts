import { expect, test } from "vitest";
import { hyperlinkTarget, opensHyperlink } from "./terminal-links";

test("a program's own link opens a page or a file, and no other scheme", () => {
  for (const url of ["https://a.dev/x", "http://a.dev", "file:///tmp/a.txt"]) expect(opensHyperlink(url)).toBe(true);
  for (const url of ["javascript:alert(1)", "data:text/html,x", "ade://session/1", "/bin/sh", "nothttps://a"])
    expect(opensHyperlink(url)).toBe(false);
});

test("a file link of a program names the path the host reads", () => {
  expect(hyperlinkTarget("file:///tmp/a%20b.txt")).toBe("file:///tmp/a b.txt");
  expect(hyperlinkTarget("file://localhost/tmp/a.txt")).toBe("file:///tmp/a.txt");
  expect(hyperlinkTarget("file://other-machine/tmp/a.txt")).toBe("file://other-machine/tmp/a.txt");
  expect(hyperlinkTarget("https://a.dev/a%20b")).toBe("https://a.dev/a%20b");
});
