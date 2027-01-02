import { describe, expect, it } from "vitest";
import { metaPlaces, wasInterrupted } from "./reply-meta";
import type { Row } from "./thread";

const user: Row = { id: 0, kind: "user", text: "go", attachments: [] };
const text: Row = { id: 1, kind: "text", text: "done" };
const banner: Row = { id: 2, kind: "banner", text: "429", rateLimit: true };
const footer = (reason: string): Row => ({
  id: 3,
  kind: "footer",
  started: 0,
  start: 1,
  costBefore: null,
  compacted: false,
  ended: { at: 1, reason, tokens: null, cost: null },
});

describe("metaPlaces", () => {
  it("puts a reply's meta row under what follows it in its turn", () => {
    const rows = [user, text, banner, user, text];
    expect([...metaPlaces({ rows, source: [0, 1, 2, 3, 4], live: null }, new Set([1, 4]))]).toEqual([
      [2, 1],
      [4, 4],
    ]);
  });
  it("skips a reply that is not the turn's last", () => {
    expect(metaPlaces({ rows: [user, text], source: [0, 1], live: null }, new Set()).size).toBe(0);
  });
});

describe("wasInterrupted", () => {
  it("reads the turn's own end", () => {
    expect(wasInterrupted([user, footer("cancelled"), text], 2)).toBe(true);
    expect(wasInterrupted([user, footer("end_turn"), text], 2)).toBe(false);
    expect(wasInterrupted([footer("cancelled"), user, text], 2)).toBe(false);
  });
});
