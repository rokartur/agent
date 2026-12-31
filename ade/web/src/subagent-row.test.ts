import { expect, test } from "vitest";
import { factsOf, summaryOf } from "./subagent-row";
import type { AgentRun } from "./thread-details-source";

test("the footer counts each state that is there, and all of them", () => {
  expect(summaryOf(["completed"])).toBe("1 done · 1 subagent");
  expect(summaryOf(["completed", "running", "completed", "failed"])).toBe(
    "1 working · 2 done · 1 failed · 4 subagents",
  );
});

test("a row says what an agent does now, or what it answered", () => {
  const agent = (status: AgentRun["status"]): AgentRun => ({
    call: "a",
    title: "A",
    status,
    step: "Read file",
    steps: 1,
    result: "All\nfine",
    started: 1000,
    ended: 4000,
    members: [],
    children: [],
  });
  expect(factsOf(agent("running"), false, 6000)).toMatchObject({ preview: "Read file", took: 5000 });
  expect(factsOf(agent("completed"), false, 9000)).toMatchObject({ preview: "All fine", took: 3000, ended: 4000 });
  expect(factsOf(agent("completed"), true, 9000).preview).toBeUndefined();
});
