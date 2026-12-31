import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { expect, test } from "vitest";

test("the lines of a code block do not inherit the height the kit writes on it at every resize", () => {
  const kit = readFileSync(createRequire(import.meta.url).resolve("@rokartur/ui/code-viewer"), "utf8");
  const written = [...kit.matchAll(/style\.setProperty\("(--[\w-]+)"/g)].map(([, name]) => name);
  expect(written).toEqual(["--content-height"]);
  const css = readFileSync(join(import.meta.dirname, "transcript.css"), "utf8");
  expect(css).toMatch(/@property --content-height \{[^}]*inherits: false;/);
});
