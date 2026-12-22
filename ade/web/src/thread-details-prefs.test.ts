import { expect, it } from "vitest";
import { defaults, readDetails } from "./thread-details-prefs";

it("keeps all 17 entries, appends the missing ones, and preserves future IDs and flags through a reorder", () => {
  const prefs = readDetails({
    threadDetailsOrder: ["unknown", "context", "usage", "context", "future", 42],
    threadDetailsItems: { future: false, unknown: true, context: true },
  });
  expect(prefs.order).toHaveLength(17);
  expect(prefs.order.slice(0, 3)).toEqual(["context", "usage", "environment"]);
  expect(prefs.encode(defaults).slice(0, 5)).toEqual(["unknown", "environment", "workspace", "future", "openIn"]);
  expect(prefs.flags).toMatchObject({ future: false, unknown: true });
  expect(prefs.visible("context")).toBe(true);
});

it("respects legacy usage, gives explicit item preferences priority and tolerates malformed values", () => {
  expect(readDetails({ threadDetailsUsageEnabled: true }).visible("usage")).toBe(true);
  expect(readDetails({ threadDetailsUsageEnabled: true, threadDetailsItems: { usage: false } }).visible("usage")).toBe(
    false,
  );
  const prefs = readDetails({ threadDetailsItems: { environment: 0, usage: "no" }, threadDetailsOrder: 42 });
  expect(prefs.order).toEqual(defaults);
  expect(prefs.visible("environment")).toBe(true);
  expect(prefs.visible("usage")).toBe(false);
  expect(prefs.order.filter((id) => !prefs.visible(id))).toEqual([
    "gitActions",
    "tasks",
    "usage",
    "context",
    "machineLoad",
    "pace",
  ]);
});
