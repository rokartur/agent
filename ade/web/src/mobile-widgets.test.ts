// Widgets (MOB-07, MOB-08): T3's homeWidget contract read safely, and taps applied by its rule: a tick reaches an item
// of a toggleable list that keeps its text and place, a count a counter that keeps its label and place. A tap waits
// on the device until a list from the computer, as new as its send, shows it (T3's mobile homeWidgets.ts).
import { describe, expect, it } from "vitest";
import { parseWidgets, settleTaps, versionOf, type Edits, type Widget } from "./mobile-widgets";

const list = (id: string, elements: unknown[]) => ({ id, title: `Widget ${id}`, elements, threadId: "session-1" });

describe("widgets", () => {
  const checklist = (updatedAt: string, done?: boolean, elements?: unknown[]) =>
    parseWidgets({
      widgets: [
        {
          ...list(
            "w1",
            elements ?? [
              { type: "list", toggleable: true, items: [{ text: "Ship", ...(done === undefined ? {} : { done }) }] },
              { type: "counter", label: "Cups", value: 2 },
            ],
          ),
          createdAt: "2026-12-20T10:00:00.000Z",
          updatedAt,
        },
      ],
    })[0] as Widget;
  const tick = (done: boolean): Edits => ({ items: [{ element: 0, item: 0, text: "Ship", done }], counters: [] });

  it("settles a widget's taps as T3's sync pass does", () => {
    const before = checklist("2026-12-20T10:00:00.000Z", false);
    const after = checklist("2026-12-20T10:00:00.005Z", true);
    const reset = checklist("2026-12-20T10:00:00.009Z", false);
    const sent = "2026-12-20T10:00:00.005Z";
    // Never sent: a live list that shows the tap confirms it; one that does not gets it sent.
    expect(settleTaps(after, tick(true), undefined, true)).toEqual({ drop: true, send: null, caughtUp: true });
    expect(settleTaps(before, tick(true), undefined, true)).toEqual({ drop: false, send: tick(true), caughtUp: true });
    // Sent at a version: a list older than it confirms nothing, so the tap goes again; values are absolute.
    expect(settleTaps(before, tick(true), sent, true)).toEqual({ drop: false, send: tick(true), caughtUp: false });
    expect(settleTaps(after, tick(true), sent, true)).toEqual({ drop: true, send: null, caughtUp: true });
    // An agent set the item back after the send: the device's tap goes again, so the widget never steps back.
    expect(settleTaps(reset, tick(true), sent, true)).toEqual({ drop: false, send: tick(true), caughtUp: true });
    // A failed send may have landed at a version never learned: nothing confirms it until it goes again.
    expect(settleTaps(after, tick(true), null, true)).toEqual({ drop: false, send: tick(true), caughtUp: false });
    // A saved copy confirms nothing, and a widget missing from it may still be on the computer.
    expect(settleTaps(after, tick(true), undefined, false)).toEqual({ drop: false, send: tick(true), caughtUp: true });
    expect(settleTaps(undefined, tick(true), sent, false)).toEqual({ drop: false, send: null, caughtUp: false });
    // Gone from a live list, or left with taps whose places are gone: nothing waits any more.
    expect(settleTaps(undefined, tick(true), sent, true)).toEqual({ drop: true, send: null, caughtUp: false });
    const renamed = checklist("2026-12-20T10:00:00.009Z", undefined, [
      { type: "list", toggleable: true, items: [{ text: "Ship it" }] },
    ]);
    expect(settleTaps(renamed, tick(true), undefined, true)).toEqual({ drop: true, send: null, caughtUp: true });
    expect(versionOf({ applied: 1, updatedAt: sent })).toBe(sent);
    expect(versionOf({ applied: 0 })).toBeUndefined();
  });
});
