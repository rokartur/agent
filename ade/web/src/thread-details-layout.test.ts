import { expect, test } from "vitest";
import { densityFor, hiddenAt } from "./thread-details-density";
import { runsOf } from "./thread-details-blocks";
import { defaults, moveItem } from "./thread-details-prefs";
import { agentRuns } from "./thread-details-source";
import type { Event } from "./ipc";
import { storedThread, type Thread } from "./thread";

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

const agentThread = (...events: object[]) =>
  storedThread(
    events.map((event, seq) => ({ seq, at: seq, event: event as Event })),
    null,
  );
const toolCall = (id: string, kind: string, parent = "") => ({
  type: "tool_call",
  id,
  title: id,
  kind,
  status: "in_progress",
  input: {},
  content: [],
  parent,
});
const agentsOf = (id: string, status: string, more: object = {}) => ({
  type: "agents",
  id,
  name: "",
  task: "",
  status,
  phases: [],
  agents: [],
  ...more,
});
const member = (id: string, status: string, phase: number | null = null) => ({
  id,
  label: `agent ${id}`,
  status,
  phase,
  steps: 0,
});

test("a subagent's own subagents are listed under it", () => {
  const { rows } = agentThread(
    { type: "turn_start" },
    toolCall("a", "subagent"),
    toolCall("b", "subagent", "a"),
    toolCall("c", "subagent", "b"),
    toolCall("read", "read", "c"),
    toolCall("d", "subagent"),
  );
  const [a, d, ...rest] = agentRuns(rows);
  expect([a!.call, a!.children[0]!.call, a!.children[0]!.children[0]!.call, d!.call]).toEqual(["a", "b", "c", "d"]);
  expect(a!.children[0]!.children[0]!.step).toBe("read");
  expect(rest).toEqual([]);
});

test("a workflow outlives its call and turn, and stops with the agent's process", () => {
  const phases = [
    { index: 0, title: "Find" },
    { index: 1, title: "Fix" },
  ];
  const events = [
    { type: "turn_start" },
    toolCall("w", "other"),
    agentsOf("w", "running", { name: "audit", task: "wf-1", phases, agents: [member("0", "running", 0)] }),
    { type: "tool_update", id: "w", status: "completed" },
    { type: "turn_end", stop_reason: "end_turn" },
    agentsOf("w", "running", { agents: [member("0", "completed", 0), member("1", "running", 1)] }),
  ];
  const [run] = agentRuns(agentThread(...events).rows);
  expect([run!.title, run!.status, run!.stop]).toEqual(["audit", "running", "/workflows stop wf-1"]);
  expect(run!.members.map(({ title, status, phase }) => [title, status, phase])).toEqual([
    ["agent 0", "completed", "Find"],
    ["agent 1", "running", "Fix"],
  ]);
  const [ended] = agentRuns(agentThread(...events, { type: "started", version: "1", resumed: true }).rows);
  expect([ended!.status, ...ended!.members.map(({ status }) => status)]).toEqual(["stopped", "completed", "stopped"]);
});

test("a call for one plain agent is that agent", () => {
  const group = agentsOf("c", "running", { task: "sa-1", agents: [member("sa-1", "running")] });
  const [run] = agentRuns(agentThread(toolCall("c", "other"), group).rows);
  expect([run!.call, run!.title, run!.stop, run!.members]).toEqual(["c", "agent sa-1", "/tasks stop agent sa-1", []]);
});
