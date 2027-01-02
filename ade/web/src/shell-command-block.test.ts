import { expect, test } from "vitest";
import { outputEnd } from "./shell-command-block";

test("output keeps its last 500 lines, whole ones", () => {
  expect(outputEnd("a\nb\n")).toEqual({ shown: "a\nb", cut: false });
  const lines = Array.from({ length: 501 }, (_, ix) => `line ${ix}`);
  expect(outputEnd(lines.join("\n"))).toEqual({ shown: lines.slice(1).join("\n"), cut: true });
  const long = `${"x".repeat(100_000)}\nend`;
  expect(outputEnd(long)).toEqual({ shown: "end", cut: true });
});
