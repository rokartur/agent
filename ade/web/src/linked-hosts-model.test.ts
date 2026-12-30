// What the linked environments view means for the owner: each state of a link in words, the addresses the forms take,
// pull request sharing on both sides, the load balancing weights, the map's layout and moves, and what a linked
// computer's session records become. Pure functions, so each case is a line.
import { describe, expect, test } from "vitest";
import { NOW } from "./linked-hosts-fixtures";
import {
  ACCESSES,
  accessTitle,
  accessWidth,
  addressProblem,
  mergeLines,
  readUpdates,
  tighterAccess,
} from "./linked-hosts-model";

describe("access", () => {
  test("the tighter of two accesses wins, and a line thickens with what a link may do", () => {
    expect(tighterAccess("full-access", "ask")).toBe("ask");
    expect(tighterAccess("read-only", "auto")).toBe("read-only");
    const widths = ACCESSES.map(accessWidth);
    expect(widths).toEqual([...widths].sort((first, second) => first - second));
    expect(new Set(widths).size).toBe(ACCESSES.length);
    expect(accessTitle("accept-edits")).toBe("Auto-accept edits");
  });
});

describe("addresses", () => {
  test("https goes anywhere; plain http only to this computer or inside a tailnet", () => {
    for (const address of [
      "https://build-box.example.com",
      "https://studio.example.ts.net:8443",
      "http://localhost:4000",
      "http://127.0.0.1:4000",
      "http://127.1:4000",
      "http://[::1]:4000",
      "http://100.64.0.1:4000",
      "http://100.127.255.254",
      "http://[fd7a:115c:a1e0::1]:4000",
      "http://studio.tail1234.ts.net",
    ])
      expect(addressProblem(address), address).toBe("");
  });
});

describe("a linked computer's sessions", () => {
  const record = (seq: number, event: Record<string, unknown>) => ({ seq, at: NOW, event });

  test("updates take the followed session's records only, and merge each once in order", () => {
    const data = JSON.stringify([
      { session: "s1", record: record(9, { type: "agent_text", text: "done" }) },
      { session: "s2", record: record(10, { type: "agent_text", text: "another session" }) },
      { session: "s1", record: record(11, { type: "turn_end", stop_reason: "end_turn" }) },
    ]);
    const updates = readUpdates(data, "s1");
    expect(updates.lines.map((line) => line.seq)).toEqual([9, 11]);
    expect(updates.working).toBe(false);
    expect(readUpdates("not json", "s1")).toEqual({ lines: [], working: null });
    expect(
      readUpdates(JSON.stringify([{ session: "s1", record: record(12, { type: "user", text: "hi" }) }]), "s1").working,
    ).toBeNull();
    const merged = mergeLines(
      [
        { seq: 3, kind: "user", text: "a" },
        { seq: 9, kind: "agent", text: "old" },
      ],
      updates.lines,
    );
    expect(merged.map((line) => [line.seq, line.text])).toEqual([
      [3, "a"],
      [9, "done"],
      [11, "end_turn"],
    ]);
  });
});
