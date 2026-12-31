import { expect, test } from "vitest";
import { crewAfter, crewCounts, crewGoesOn, NO_CREW, standingOf, waitsOn } from "./crew";
import type { Event, Status } from "./ipc";

const crew = (...events: Event[]) => events.reduce(crewAfter, NO_CREW);
const task = (name: string, after: string[] = []): Event => ({ type: "task", name, after, prompt: "Go." });
const given = (name: string): Event => ({ type: "dispatched", task: name, session: `${name}-session` });
const report = (name: string): Event => ({
  type: "report",
  session: `${name}-session`,
  title: name,
  text: "Done.",
});

test("a task stands where its session does until it reports", () => {
  const events = [task("api"), task("ui"), task("lost"), task("docs", ["api", "ui"])];
  const all = crew(...events, given("api"), given("ui"), given("lost"), report("api"));
  // A session that just reported may still be shown at work.
  const sessions = new Map<string, Status>([
    ["api-session", "working"],
    ["ui-session", "needs_you"],
  ]);
  const standings = all.tasks.map((each) => standingOf(each, sessions));
  expect(standings).toEqual(["done", "needs_you", "idle", null]);
  expect(crewCounts(standings)).toEqual([
    ["{count} waiting for you", 1],
    ["{count} idle", 1],
    ["{count} queued", 1],
    ["{count} done", 1],
  ]);
  expect(waitsOn(all, all.tasks[3]!)).toEqual(["ui"]);
});

test("a crew goes on until every task reported and no question is open", () => {
  expect(crewGoesOn(NO_CREW)).toBe(false);
  expect(crewGoesOn(crew(task("api"), given("api")))).toBe(true);
  expect(crewGoesOn(crew(task("api"), given("api"), report("api")))).toBe(false);
  const gate: Event = { type: "gate", question: "Ship it?", options: ["Ship", "Hold"] };
  const asked = crew(gate, { type: "decided" }, gate);
  expect(asked.gate).toEqual({ number: 2, question: "Ship it?", options: ["Ship", "Hold"] });
  expect(crewGoesOn(asked)).toBe(true);
  expect(crew({ type: "gate", question: "Ship it?" }).gate!.options).toEqual([]);
});
