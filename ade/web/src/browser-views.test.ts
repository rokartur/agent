import { expect, test } from "vitest";
import { shortAddress } from "./browser-views";

test("an address stands without its scheme", () => {
  expect(shortAddress("https://example.com/")).toBe("example.com");
  expect(shortAddress("http://localhost:3000/one?x=1#y")).toBe("localhost:3000/one?x=1#y");
  expect(shortAddress("nowhere")).toBe("nowhere");
});
