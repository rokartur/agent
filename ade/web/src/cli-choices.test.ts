import { expect, test } from "vitest";
import { choiceName } from "./cli-choices";

test("a choice of the CLI reads as a name", () => {
  const names = ["auto", "run", "xhigh", "base16-ocean.light", "zenburn", "OneHalfDark", "1337", ".claude"];
  expect(names.map((value) => choiceName(value, (text) => text))).toEqual([
    "Auto",
    "Consecutive calls",
    "Extra High",
    "Base16 Ocean Light",
    "Zenburn",
    "OneHalfDark",
    "1337",
    ".claude",
  ]);
});
