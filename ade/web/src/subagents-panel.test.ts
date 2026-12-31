import { expect, test } from "vitest";
import { pathTo } from "./subagents-panel";
import type { AgentRun } from "./thread-details-source";

const run = (call: string, rest: Partial<AgentRun> = {}): AgentRun => ({
  call,
  title: call,
  status: "completed",
  steps: 0,
  members: [],
  children: [],
  ...rest,
});

test("the path to a subagent opens the agents and phases it stands under", () => {
  const agents = [
    run("a", { children: [run("b", { children: [run("c")] })] }),
    run("w", { members: [run("w/1", { phase: "Review" }), run("w/2")] }),
  ];
  expect(pathTo(agents, "c")).toEqual(["a", "b", "c"]);
  expect(pathTo(agents, "w/1")).toEqual(["w", "w Review", "w/1"]);
  expect(pathTo(agents, "w/2")).toEqual(["w", "w/2"]);
  expect(pathTo(agents, "gone")).toBeNull();
});
