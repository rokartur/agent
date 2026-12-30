import { describe, expect, test } from "vitest";
import {
  actionsFor,
  afterwards,
  applyAll,
  applyEvent,
  newJob,
  scriptToApprove,
  statusOf,
  workspacePath,
  type Entry,
  type Failure,
  type JobEvent,
  type Plan,
  type WorktreeEvent,
  type WorktreeInfo,
} from "./worktrees";

const info: WorktreeInfo = { repo: "/p", path: "/w/p/a", branch: "agent/a", base: "abc", start_from: "main" };

function failure(patch: Partial<Failure> = {}): Failure {
  return {
    stage: "setup",
    message: "boom",
    exit_code: null,
    signal: null,
    timed_out: false,
    cancelled: false,
    tail: [],
    log: null,
    ...patch,
  };
}

const at = (seq: number, event: WorktreeEvent): JobEvent => ({ job: "j", seq, event });

describe("a creation job", () => {
  test("an event applied twice changes nothing, and one from another job is ignored", () => {
    let state = applyEvent(newJob("j"), at(0, { kind: "output", line: "a" }));
    expect(applyEvent(state, at(0, { kind: "output", line: "a" }))).toBe(state);
    expect(applyEvent(state, { job: "other", seq: 1, event: { kind: "output", line: "x" } })).toBe(state);
    state = applyEvent(state, at(1, { kind: "output", line: "b" }));
    expect(state.lines).toEqual(["a", "b"]);
  });

  test("an event that skips ahead is held back and marks a gap, then a replay fills it in order", () => {
    const first = applyEvent(newJob("j"), at(0, { kind: "output", line: "a" }));
    const skipped = applyEvent(first, at(2, { kind: "output", line: "c" }));
    expect(skipped.gap).toBe(true);
    expect(skipped.lines).toEqual(["a"]);
    // The backend replays what follows `last`, in any order the transport delivers it.
    const replayed = applyAll(skipped, [at(2, { kind: "output", line: "c" }), at(1, { kind: "output", line: "b" })]);
    expect(replayed.lines).toEqual(["a", "b", "c"]);
    expect(replayed.gap).toBe(false);
  });

  test("a failed setup keeps the worktree: the session may start in it", () => {
    const done = applyEvent(
      newJob("j"),
      at(0, {
        kind: "done",
        outcome: { kind: "created", worktree: info, setup_failure: failure({ exit_code: 2 }), log: "/l" },
      }),
    );
    expect(statusOf(done)).toBe("created");
    expect(workspacePath(done)).toBe(info.path);
    expect(afterwards(done.outcome, true)).toMatch(/setup script failed.*draft is kept/s);
  });

  test("cancelling says what happened to the folder and keeps the draft", () => {
    const rolledBack = {
      kind: "cancelled",
      cancelled: { rolled_back: true, kept_at: null, note: "The worktree was removed." },
      log: null,
    } as const;
    expect(afterwards(rolledBack, true)).toBe("The worktree was removed. Your draft is kept.");
    expect(workspacePath(applyEvent(newJob("j"), at(0, { kind: "done", outcome: rolledBack })))).toBeNull();
    const kept = {
      kind: "cancelled",
      cancelled: { rolled_back: false, kept_at: "/w/p/a", note: "Kept: the script wrote files." },
      log: null,
    } as const;
    expect(workspacePath(applyEvent(newJob("j"), at(0, { kind: "done", outcome: kept })))).toBe("/w/p/a");
  });
});

describe("approval", () => {
  const plan = (setup: Plan["setup"]) => ({ setup }) as Plan;
  const script = { script: "bun install", file: "agent.json", hash: "0123456789abcdef", approved: false };

  test("only a script that is not approved is asked about", () => {
    expect(scriptToApprove(plan(script))).toBe(script);
    expect(scriptToApprove(plan({ ...script, approved: true }))).toBeNull();
    expect(scriptToApprove(plan(null))).toBeNull();
    expect(scriptToApprove(null)).toBeNull();
  });
});

describe("recovery", () => {
  const entry = (kind: Entry["kind"], patch: Partial<Entry> = {}): Entry => ({
    kind,
    path: `/w/${kind}`,
    branch: kind,
    risk: [],
    in_use: false,
    modified: 0,
    ...patch,
  });

  test("an entry only gets the actions its kind allows; the user's own and the active ones get none", () => {
    expect(actionsFor(entry("orphan"))).toEqual(["remove"]);
    expect(actionsFor(entry("unmarked"))).toEqual(["adopt", "remove"]);
    expect(actionsFor(entry("missing"))).toEqual(["prune"]);
    expect(actionsFor(entry("stale_branch"))).toEqual(["prune"]);
    expect(actionsFor(entry("foreign"))).toEqual([]);
    expect(actionsFor(entry("active"))).toEqual([]);
  });

  test("a worktree a session uses is never offered for removal", () => {
    expect(actionsFor(entry("orphan", { in_use: true }))).toEqual([]);
    expect(actionsFor(entry("unmarked", { in_use: true }))).toEqual([]);
  });
});
