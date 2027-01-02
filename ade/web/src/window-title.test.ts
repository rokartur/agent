import { expect, test } from "vitest";
import { windowTitle } from "./window-title";

test("names the project before the thread", () => {
  expect(windowTitle("Add rate limiting", "orbit-api")).toBe("orbit-api / Add rate limiting");
  expect(windowTitle("Add rate limiting", "")).toBe("Add rate limiting");
});

test("begins with the status for screen readers", () => {
  expect(windowTitle("Add rate limiting", "orbit-api", { status: "Working" })).toBe(
    "Working: Add rate limiting - orbit-api",
  );
  expect(windowTitle("Add rate limiting", "orbit-api", { status: "" })).toBe("Add rate limiting - orbit-api");
});

test("names the app while the thread has no name", () => {
  expect(windowTitle("", "orbit-api")).toBe("Agent");
});
