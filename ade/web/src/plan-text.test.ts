import { expect, test } from "vitest";
import { planFile, planOf, readPlan } from "./plan-text";
import type { Call } from "./thread";

const call = (title: string, input: unknown, kind = "other") => ({ title, input, kind }) as Call;

test("only the call that proposes a plan has one", () => {
  expect(planOf(call("ExitPlanMode {}", { plan: "# Move it" }))).toBe("# Move it");
  expect(planOf(call("Ready to code?", { plan: "# Move it" }, "switch_mode"))).toBe("# Move it");
  expect(planOf(call("ExitPlanMode {}", { plan: " " }))).toBeNull();
  expect(planOf(call("Write {}", { plan: "# Move it" }))).toBeNull();
});

test("a plan's heading is its title and not in its body", () => {
  expect(readPlan("# Move the **store**\n\n## Summary\n\nTo SQLite.\n")).toEqual({
    title: "Move the store",
    body: "To SQLite.",
    preview: null,
  });
  expect(readPlan("Just do it.").title).toBeUndefined();
});

test("a long plan shows its first ten lines, with an open code block closed", () => {
  const lines = Array.from({ length: 30 }, (_, ix) => `line ${ix}`);
  const { preview } = readPlan(["# Plan", "```sh", ...lines, "```"].join("\n"));
  expect(preview).toBe(["```sh", ...lines.slice(0, 9), "```", "", "..."].join("\n"));
});

test("the file of a plan is named after it", () => {
  expect(planFile("Move the store: to 'SQLite'!")).toBe("move-the-store-to-sqlite.md");
  expect(planFile("???")).toBe("plan.md");
  expect(planFile()).toBe("plan.md");
});
