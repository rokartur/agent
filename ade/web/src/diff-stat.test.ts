import { expect, it } from "vitest";
import { shortCount } from "./diff-stat";

it("shortens counts from a thousand up", () => {
  expect([0, 999, 1000, 1234, 9960, 12_345, 5_400_000, 2_000_000_000].map(shortCount)).toEqual([
    "0",
    "999",
    "1k",
    "1.2k",
    "10k",
    "12k",
    "5.4m",
    "2b",
  ]);
});
