import { expect, test } from "vitest";
import { densityFor, hiddenAt } from "./thread-details-density";
import { runsOf } from "./thread-details-blocks";
import { defaults, moveItem } from "./thread-details-prefs";
import { agentRuns } from "./thread-details-source";
import type { Thread } from "./thread";

test("a short window shows less, once each height is known", () => {
  expect(densityFor(0, { full: 900, compact: 0 })).toBe("full");
  expect(densityFor(500, { full: 0, compact: 0 })).toBe("full");
  expect(densityFor(500, { full: 500, compact: 0 })).toBe("full");
  expect(densityFor(500, { full: 600, compact: 0 })).toBe("compact");
  expect(densityFor(500, { full: 600, compact: 520 })).toBe("essential");
  expect(hiddenAt("full", "servers")).toBe(false);
  expect(hiddenAt("compact", "servers")).toBe(true);
  expect(hiddenAt("compact", "openIn")).toBe(false);
  expect(hiddenAt("essential", "openIn")).toBe(true);
});

test("neighbors of one group share a section, and one moved away starts another", () => {
  expect(runsOf(defaults).map((run) => run.items.length)).toEqual([4, 4, 1, 1, 1, 1, 1, 1, 1, 1, 1]);
  expect(runsOf(["environment", "tasks", "scripts"]).map((run) => run.items)).toEqual([
    ["environment"],
    ["tasks"],
    ["scripts"],
  ]);
});

test("a block lands after one it moves down to and before one it moves up to", () => {
  expect(moveItem(["environment", "workspace", "openIn"], "environment", "openIn")).toEqual([
    "workspace",
    "openIn",
    "environment",
  ]);
  expect(moveItem(["environment", "workspace", "openIn"], "openIn", "environment")).toEqual([
    "openIn",
    "environment",
    "workspace",
  ]);
});

test("a subagent left open by an older turn stopped; one of the turn that runs is running", () => {
  const call = (id: string, status: string) => ({
    id,
    title: id,
    kind: "subagent",
    status,
    input: { model: "opus" },
    content: [],
    output: null,
    started: 1,
  });
  const rows = [
    { id: 1, kind: "subagent", call: call("old", "in_progress"), steps: [] },
    { id: 2, kind: "subagent", call: call("new", "in_progress"), steps: [call("step", "completed")] },
    { id: 3, kind: "subagent", call: { ...call("done", "completed"), ended: 9 }, steps: [] },
    { id: 4, kind: "footer", started: 1, start: 1, costBefore: null, compacted: false, ended: null },
  ] as unknown as Thread["rows"];
  expect(agentRuns(rows).map(({ call, status, step }) => [call, status, step])).toEqual([
    ["old", "stopped", undefined],
    ["new", "running", "step"],
    ["done", "completed", undefined],
  ]);
});
