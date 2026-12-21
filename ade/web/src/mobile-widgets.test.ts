// Widgets (MOB-07, MOB-08): T3's homeWidget contract read safely, and taps applied by its rule: a tick reaches an item
// of a toggleable list that keeps its text and place, a count a counter that keeps its label and place. A tap waits
// on the device until a list from the computer, as new as its send, shows it (T3's mobile homeWidgets.ts).
import { describe, expect, it } from "vitest";
import {
  applyEdits,
  element,
  mergeEdits,
  parseWidgets,
  resetsIn,
  settleTaps,
  unsyncedEdits,
  usageWidget,
  versionOf,
  widgetSummary,
  type Edits,
  type Widget,
} from "./mobile-widgets";

const list = (id: string, elements: unknown[]) => ({ id, title: `Widget ${id}`, elements, threadId: "session-1" });

describe("widgets", () => {
  it("keeps the place of an element it cannot read, so taps still reach the right ones", () => {
    const [widget] = parseWidgets({
      widgets: [
        list("w1", [
          { type: "future-chart", data: [1, 2] },
          { type: "list", toggleable: true, items: [{ text: "Write tests", done: false }] },
          { type: "counter", label: "Cups", value: 2, step: 1 },
          { type: "text", text: "  padded  ", style: "title", tone: "accent" },
        ]),
        { id: "", title: "no id", elements: [] },
        "nonsense",
      ],
    });
    expect(widget?.elements.map((item) => item.type)).toEqual(["unknown", "list", "counter", "text"]);
    expect(widget?.elements[3]).toEqual({ type: "text", text: "padded", style: "title", tone: "accent" });
    expect(element({ type: "counter", label: "x", value: 1.5 })).toEqual({ type: "unknown" });
    expect(element({ type: "counter", label: "x", value: 1, step: 0 })).toEqual({ type: "unknown" });
    expect(element({ type: "list", items: Array.from({ length: 9 }, () => ({ text: "x" })) })).toEqual({
      type: "unknown",
    });
    expect(element({ type: "row", items: [] })).toEqual({ type: "unknown" });
  });

  it("applies a tap only to an item or counter that kept its text, label and place", () => {
    const widget = parseWidgets({
      widgets: [
        list("w1", [
          {
            type: "list",
            toggleable: true,
            items: [
              { text: "One", done: false },
              { text: "Two", done: false },
            ],
          },
          { type: "counter", label: "Cups", value: 2 },
        ]),
      ],
    })[0] as Widget;
    const edits = {
      items: [
        { element: 0, item: 1, text: "Two", done: true },
        { element: 0, item: 0, text: "Renamed", done: true },
      ],
      counters: [
        { element: 1, label: "Cups", value: 3 },
        { element: 0, label: "Cups", value: 9 },
      ],
    };
    const { widget: next, applied } = applyEdits(widget, edits);
    expect(applied).toBe(2);
    const fixed = { ...widget, elements: [{ ...widget.elements[0]!, toggleable: undefined }, widget.elements[1]!] };
    expect(applyEdits(fixed as Widget, { items: edits.items, counters: [] }).applied).toBe(0);
    expect(next.elements[0]).toMatchObject({
      items: [
        { text: "One", done: false },
        { text: "Two", done: true },
      ],
    });
    expect(next.elements[1]).toMatchObject({ value: 3 });
    expect(widget.elements[1]).toMatchObject({ value: 2 });
  });

  it("keeps the last tap per item and counter, by its place", () => {
    const first = {
      items: [
        { element: 0, item: 0, text: "One", done: true },
        { element: 0, item: 1, text: "Two", done: true },
      ],
      counters: [{ element: 1, label: "Cups", value: 3 }],
    };
    // The agent renamed both between the taps: the later ones replace what waits at the same place.
    const later = {
      items: [{ element: 0, item: 0, text: "Uno", done: false }],
      counters: [{ element: 1, label: "Mugs", value: 5 }],
    };
    const merged = mergeEdits(first, later);
    expect(merged.items).toEqual([later.items[0], first.items[1]]);
    expect(merged.counters).toEqual(later.counters);
  });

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

  it("counts a tap as waiting until the widget shows it, and drops one whose place is gone", () => {
    // T3's own case: an unchecked tap has landed on an item without a done flag.
    const shipped = checklist("2026-12-20T10:00:00.000Z");
    expect(unsyncedEdits(shipped, tick(false), true).items).toEqual([]);
    expect(unsyncedEdits(shipped, tick(false), false).items).toHaveLength(1);
    expect(unsyncedEdits(shipped, tick(true), true).items).toHaveLength(1);
    const count = { items: [], counters: [{ element: 1, label: "Cups", value: 2 }] };
    expect(unsyncedEdits(shipped, count, true).counters).toEqual([]);
    expect(unsyncedEdits(shipped, count, false).counters).toHaveLength(1);
    // Renamed, moved or made fixed by the agent: the computer would skip it, so it waits for nothing.
    const renamed = checklist("2026-12-20T10:00:00.000Z", undefined, [
      { type: "list", toggleable: true, items: [{ text: "Ship it" }] },
    ]);
    const fixed = checklist("2026-12-20T10:00:00.000Z", undefined, [{ type: "list", items: [{ text: "Ship" }] }]);
    const moved = checklist("2026-12-20T10:00:00.000Z", undefined, [
      { type: "text", text: "x" },
      { type: "list", toggleable: true, items: [{ text: "Ship" }] },
    ]);
    for (const widget of [renamed, fixed, moved]) expect(unsyncedEdits(widget, tick(true), false).items).toEqual([]);
    expect(
      unsyncedEdits(moved, { items: [], counters: [{ element: 1, label: "Cups", value: 9 }] }, false).counters,
    ).toEqual([]);
  });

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

  it("says what a widget holds in one line, as T3's settings list does", () => {
    const [widget] = parseWidgets({
      widgets: [
        list("w1", [
          { type: "text", text: "Before the tag" },
          { type: "list", items: [{ text: "Changelog" }, { text: "Version bump" }] },
          {
            type: "row",
            items: [
              { type: "gauge", label: "CI", value: 0.5 },
              { type: "button", label: "Open", action: { type: "url", url: "https://example.com" } },
            ],
          },
          { type: "counter", label: "Builds", value: 3 },
          { type: "future-chart" },
        ]),
      ],
    });
    expect(widgetSummary(widget!)).toBe("Before the tag · Changelog, Version bump · CI · Open · Builds 3");
  });

  it("builds Subscription usage from the computer's limits", () => {
    const now = Date.UTC(2026, 11, 20, 12);
    const widget = usageWidget(
      {
        read_at: now,
        groups: [
          {
            provider: "anthropic",
            session: null,
            title: "Test provider",
            observed_at: now,
            windows: [
              { window: "5h", used: 92, resets_at: now / 1000 + 3 * 3600 },
              { window: "week", used: 40, resets_at: 0 },
              { window: "month", used: null, resets_at: 0 },
            ],
            credits: null,
            reached: false,
          },
        ],
        accounts: [],
        local: [],
        sources: [],
      } as never,
      now,
    );
    expect(widget.elements).toEqual([
      { type: "gauge", label: "Test provider · 5h", value: 0.92, valueText: "92% · resets in 3 h", tone: "danger" },
      { type: "gauge", label: "Test provider · week", value: 0.4, valueText: "40%", tone: "success" },
    ]);
    expect(usageWidget(undefined, now).elements[0]).toMatchObject({ type: "text" });
    expect(resetsIn(now / 1000 + 30, now)).toBe("resets soon");
    expect(resetsIn(now / 1000 + 3 * 86_400, now)).toBe("resets in 3 d");
  });
});
