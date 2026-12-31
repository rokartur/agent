import { expect, test } from "vitest";
import { createPressGuard } from "./composer-mouse";

test("the second press of a double click does not answer the request that came in between", () => {
  const presses = createPressGuard();
  presses.press(1, "one");
  expect(presses.isStale(1, "one")).toBe(false);
  presses.press(2, "two");
  expect(presses.isStale(2, "two")).toBe(true);
  presses.press(1, "two");
  expect(presses.isStale(1, "two")).toBe(false);
  expect(presses.isStale(2, "two")).toBe(false);
});

test("a button pressed with the keyboard answers", () => {
  const presses = createPressGuard();
  presses.press(1, "one");
  expect(presses.isStale(0, "two")).toBe(false);
});
