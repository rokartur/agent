import { expect, test } from "vitest";
import { inContext, resolve } from "./keys";

const at = (target: "log" | "button" | "composer") =>
  ({
    closest: (selector: string) => {
      if (selector === "[data-thread-scroll]" && target !== "composer") return {};
      return null;
    },
    getAttribute: (name: string) => (name === "data-thread-scroll" && target === "log" ? "" : null),
  }) as unknown as Element;

test("thread scrolling is scoped to the log, never a button inside a row or the composer", () => {
  expect(inContext("Thread", at("log"))).toBe(true);
  expect(inContext("threadFocus", at("log"))).toBe(true);
  expect(inContext("Thread", at("button"))).toBe(false);
  expect(inContext("Thread", at("composer"))).toBe(false);
  expect(inContext("Thread", null)).toBe(false);
  const keys = resolve({});
  expect(keys.get("thread::ScrollUp")?.key).toBe("up");
  expect(keys.get("thread::ScrollDown")?.key).toBe("down");
  expect(keys.get("thread::ScrollToTop")?.key).toBe("home");
  expect(keys.get("thread::ScrollToBottom")?.key).toBe("end");
});
