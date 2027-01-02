import { describe, expect, it } from "vitest";
import type { Question, Run } from "./automations-ipc";
import { filterRows, matching, nextWaiting, phaseOf, queueRows, runRows, trackFilled } from "./workflow-inbox-model";

const run = (id: string, patch: Partial<Run> = {}) =>
  ({
    id,
    title: `Run ${id}`,
    workflow: "release",
    status: "running",
    created_at: 1,
    started_at: 2,
    ended_at: null,
    question: null,
    ...patch,
  }) as Run;
const asking = (id: string, asked_at: number, kind_label = "Approval") =>
  run(id, {
    status: "waiting",
    question: { id: `q-${id}`, title: `Ship ${id}?`, asked_at, kind_label, choices: [] } as unknown as Question,
  });
const ids = (rows: readonly { run: Run }[]) => rows.map((row) => row.run.id);

describe("the workflows queue", () => {
  const runs = [
    asking("b", 20),
    run("busy"),
    asking("a", 10, "Review"),
    run("held", { status: "held", created_at: 30 }),
  ];

  it("lists what waits on the user, oldest or newest first", () => {
    const rows = queueRows(runs, new Map());
    expect(ids(filterRows(rows, { text: "", kind: null, oldest: true }))).toEqual(["a", "b", "held"]);
    expect(ids(filterRows(rows, { text: "", kind: null, oldest: false }))).toEqual(["held", "b", "a"]);
  });

  it("narrows by kind and by every word of the filter", () => {
    const rows = queueRows(runs, new Map());
    expect(ids(filterRows(rows, { text: "", kind: "Review", oldest: true }))).toEqual(["a"]);
    expect(ids(matching(rows, "SHIP release b"))).toEqual(["b"]);
  });

  it("keeps an answered run in its place and moves on to the next that waits", () => {
    const answers = new Map([["q-a", { run: runs[2], choice: "Yes" }]]);
    const rows = filterRows(queueRows([runs[0], run("a"), runs[3]], answers), { text: "", kind: null, oldest: true });
    expect(ids(rows)).toEqual(["a", "b", "held"]);
    expect(rows[0]).toMatchObject({ answered: "Yes", question: null });
    expect(nextWaiting(rows, "a")).toBe("b");
    expect(nextWaiting(rows, "held")).toBe("b");
    expect(nextWaiting(rows.slice(0, 1), "a")).toBeNull();
  });

  it("asks again when an answered run has a new question", () => {
    const again = asking("a", 40);
    const answers = new Map([["q-old", { run: again, choice: "Yes" }]]);
    expect(queueRows([again], answers)).toEqual([{ run: again, question: again.question, answered: null }]);
    expect(runRows([again], answers)[0].answered).toBeNull();
  });
});

describe("a run in one row", () => {
  it("names the step it is on, and its state once it ended", () => {
    const checkpoint = { name: "run-tests", history: { plan: 1, build: 1 } };
    expect(phaseOf(run("a", { checkpoint }))).toMatchObject({ text: "run tests", since: 2 });
    expect(phaseOf(run("a", { checkpoint, status: "failed", ended_at: 9 }))).toEqual({
      text: "Failed",
      tone: "danger",
      since: 9,
    });
  });

  it("fills a dot for each finished step, all but one while it goes on", () => {
    const history = Object.fromEntries(Array.from({ length: 12 }, (_, step) => [step, true]));
    expect(trackFilled(run("a", { checkpoint: { history } }))).toBe(7);
    expect(trackFilled(run("a", { checkpoint: { history }, status: "succeeded" }))).toBe(8);
    expect(trackFilled(run("a"))).toBe(0);
  });
});
