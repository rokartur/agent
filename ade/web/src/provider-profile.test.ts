import { expect, test } from "vitest";
import { compactTokens } from "./provider-profile";

test("auto-compact takes 100,000 to 1,000,000 tokens, or nothing", () => {
  expect(["", " ", "100000", " 1000000 "].map(compactTokens)).toEqual([null, null, 100_000, 1_000_000]);
  expect(["99999", "1000001", "200000.5", "2e5", "many"].map(compactTokens)).toEqual(Array(5).fill(undefined));
});
