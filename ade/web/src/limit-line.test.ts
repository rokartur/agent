import { expect, test } from "vitest";
import { limitLine } from "./limit-line";

const now = 1_000_000;

test("a planned retry is said before the reset, and one that is due waits", () => {
  expect(limitLine(now + 1, now + 2, now)).toEqual({ text: "Resumes {time}", at: now + 1 });
  expect(limitLine(now - 1, now + 2, now).text).toBe("Waiting to retry");
});

test("a reset lies ahead, is over, or is not known", () => {
  expect(limitLine(0, now + 1, now)).toEqual({ text: "Resets {time}", at: now + 1 });
  expect(limitLine(0, now - 1, now).text).toBe("Reset {time}");
  expect(limitLine(0, 0, now).text).toBe("Reset time unavailable; retry manually");
});
