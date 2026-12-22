import { describe, expect, test } from "vitest";
import { canHideUntilClear, dismiss, kinds, readHides, visibleWarnings, type Warning } from "./host-pressure-model";
import type { PressureKind } from "./diagnostics-bindings";
const now = new Date(2026, 2, 28, 21, 30, 46).getTime();
const report = (host: string, kind: PressureKind, since: number | null = 100): Warning => ({
  host,
  label: host,
  notices: [{ kind, since }],
  agents: [],
});
describe("BAR-68/70 pressure", () => {
  test("dismissing an episode never hides another issue or a different host", () => {
    for (const kind of kinds) {
      const current = report("a", kind);
      const hidden = dismiss([], [current], "clear", now);
      expect(visibleWarnings([current], hidden, now + 1)).toEqual([]);
      const unrelated = kinds.filter((k) => k !== kind).map((k) => report("a", k));
      expect(visibleWarnings([current, ...unrelated], hidden, now + 1)).toEqual(unrelated);
      const next = [report("a", kind, 101), report("b", kind)];
      expect(visibleWarnings(next, hidden, now + 1)).toEqual(next);
    }
  });
  test("hide all displayed kinds for a full hour, including a recurrence", () => {
    const shown = [report("a", "cpu"), report("b", "disk")];
    const saved = readHides(JSON.stringify(dismiss([], shown, "hour", now)));
    expect(visibleWarnings([report("a", "cpu", 555), shown[1]], saved, now + 3599999)).toEqual([]);
    expect(visibleWarnings(shown, saved, now + 3600000)).toEqual(shown);
    expect(visibleWarnings([report("b", "memory")], saved, now + 1)).toHaveLength(1);
  });
  test("tomorrow is 9 on the local calendar even on a clock change", () => {
    const shown = [report("a", "io")];
    const saved = dismiss([], shown, "tomorrow", now);
    expect(saved[0].until).toBe(new Date(2026, 2, 29, 9).getTime());
  });
  test("older hosts offer timed hides only and malformed local state is ignored", () => {
    const modern = report("a", "memory"),
      old = report("b", "disk", null);
    expect(canHideUntilClear([modern])).toBe(true);
    expect(canHideUntilClear([modern, old])).toBe(false);
    expect(dismiss([], [old], "clear", now)[0].until).toBe(now + 3600000);
    expect(readHides("{broken")).toEqual([]);
    expect(readHides('[null,{},{"kind":"io","host":"a","until":null}]')).toEqual([]);
  });
});
