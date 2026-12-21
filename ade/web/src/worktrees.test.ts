import { describe, expect, test } from "vitest";
import {
  actionCommand,
  actionsFor,
  afterwards,
  applyAll,
  applyEvent,
  availableModes,
  choiceReady,
  consentFor,
  cycleMode,
  describeFailure,
  filterRefs,
  initialChoice,
  lockedReason,
  mayStartAgent,
  newJob,
  paletteItems,
  previousWorktree,
  primaryAction,
  prunedMessage,
  readRemembered,
  relativeTime,
  remember,
  removalMessage,
  reusePrevious,
  scriptToApprove,
  sortEntries,
  sortRefs,
  statusOf,
  tail,
  toPick,
  workspacePath,
  LINES_SHOWN,
  type Action,
  type Entry,
  type Failure,
  type JobEvent,
  type Options,
  type Plan,
  type WorktreeEvent,
  type WorktreeInfo,
} from "./worktrees";

const info: WorktreeInfo = { repo: "/p", path: "/w/p/a", branch: "agent/a", base: "abc", start_from: "main" };

function options(patch: Partial<Options> = {}): Options {
  return {
    repo: "/p",
    repo_name: "p",
    blocked: null,
    detached: false,
    refs: [
      { name: "origin/main", kind: "remote", current: false },
      { name: "v1", kind: "tag", current: false },
      { name: "dev", kind: "local", current: false },
      { name: "main", kind: "local", current: true },
    ],
    start_from: "main",
    branch_prefix: "agent/",
    default_mode: "new",
    modes: ["local", "new", "existing"],
    existing: [],
    repositories: [],
    ...patch,
  };
}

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

describe("the choice", () => {
  test("a folder that is not a repository offers no worktree and starts local", () => {
    const only = options({ modes: ["local"], default_mode: "local" });
    expect(availableModes(only)).toEqual(["local"]);
    expect(initialChoice(only).mode).toBe("local");
    expect(cycleMode(only, "local")).toBeNull();
  });

  test("the default mode is the one the options name, or the first offered when that is gone", () => {
    expect(initialChoice(options()).mode).toBe("new");
    expect(initialChoice(options({ default_mode: "existing", modes: ["local", "new"] })).mode).toBe("local");
  });

  test("cycling goes through the offered modes in order and wraps both ways", () => {
    const all = options();
    expect(cycleMode(all, "local")).toBe("new");
    expect(cycleMode(all, "existing")).toBe("local");
    expect(cycleMode(all, "local", -1)).toBe("existing");
    expect(cycleMode(options({ modes: ["local", "existing"] }), "local")).toBe("existing");
  });

  test("a remembered base that is gone is dropped, and so is a repository", () => {
    const layout = options({
      repositories: [
        { path: "/p/a", name: "a", branch: "main", unborn: false, selected: true },
        { path: "/p/b", name: "b", branch: "main", unborn: false, selected: false },
      ],
    });
    expect(initialChoice(layout, { base: "dev", repositories: ["/p/b", "/gone"] })).toMatchObject({
      startFrom: "dev",
      repositories: ["/p/b"],
    });
    expect(initialChoice(layout, { base: "deleted", repositories: ["/gone"] })).toMatchObject({
      startFrom: "",
      repositories: ["/p/a"],
    });
  });

  test("the previous worktree is the newest one whose folder is still there", () => {
    const existing = [
      { path: "/w/old", branch: "o", made_by_agent: true, dirty: 0, in_use: false, prunable: false, modified: 1 },
      { path: "/w/gone", branch: "g", made_by_agent: true, dirty: 0, in_use: false, prunable: true, modified: 9 },
      { path: "/w/new", branch: "n", made_by_agent: true, dirty: 0, in_use: false, prunable: false, modified: 5 },
    ];
    expect(previousWorktree(options({ existing }))?.path).toBe("/w/new");
    expect(reusePrevious(options({ existing }), initialChoice(options()))).toMatchObject({
      mode: "existing",
      existingPath: "/w/new",
    });
    expect(reusePrevious(options(), initialChoice(options()))).toBeNull();
  });

  test("the pick has the shape the command takes, an empty prefix meaning the project's", () => {
    const choice = { ...initialChoice(options()), startFrom: "dev", prefix: "  ", repositories: ["/p"] };
    expect(toPick(choice)).toEqual({ mode: "new", start_from: "dev", prefix: null, repositories: ["/p"] });
    expect(toPick({ ...choice, prefix: "fix/" })).toMatchObject({ prefix: "fix/" });
    expect(toPick({ ...choice, mode: "local" })).toEqual({ mode: "local" });
    expect(toPick({ ...choice, mode: "existing", existingPath: "/w/a" })).toEqual({ mode: "existing", path: "/w/a" });
  });

  test("the controls say why they are locked instead of hiding", () => {
    expect(lockedReason(options(), false, false)).toMatch(/without a project/);
    expect(lockedReason(options(), true, true)).toMatch(/turn runs/);
    expect(lockedReason(options({ blocked: "The repository has no commit." }), false, true)).toBe(
      "The repository has no commit.",
    );
    expect(lockedReason(options(), false, true)).toBeNull();
  });

  test("an existing worktree must be picked and a layout needs a repository", () => {
    const base = initialChoice(options());
    expect(choiceReady(options(), { ...base, mode: "existing" }).ready).toBe(false);
    expect(choiceReady(options(), { ...base, mode: "existing", existingPath: "/w/a" }).ready).toBe(true);
    const layout = options({
      repositories: [{ path: "/p/a", name: "a", branch: "main", unborn: false, selected: true }],
    });
    expect(choiceReady(layout, { ...base, repositories: [] })).toEqual({
      ready: false,
      why: "Pick at least one repository.",
    });
    expect(choiceReady(options(), { ...base, repositories: [] }).ready).toBe(true);
  });

  test("refs list the current branch first, then local, remote, tags, and filter by every word in any order", () => {
    const refs = options().refs;
    expect(sortRefs(refs).map((ref) => ref.name)).toEqual(["main", "dev", "origin/main", "v1"]);
    expect(filterRefs(refs, "MAIN origin").map((ref) => ref.name)).toEqual(["origin/main"]);
    expect(filterRefs(refs, "").length).toBe(4);
    expect(filterRefs(refs, "nothing")).toEqual([]);
  });
});

describe("remembered choices", () => {
  function store() {
    const data = new Map<string, string>();
    return {
      getItem: (key: string) => data.get(key) ?? null,
      setItem: (key: string, value: string) => void data.set(key, value),
    };
  }

  test("a project's choice survives a write for another project", () => {
    const storage = store();
    remember(storage, "/a", { base: "dev" });
    remember(storage, "/b", { base: "main" });
    remember(storage, "/a", { repositories: ["/a/x"] });
    expect(readRemembered(storage, "/a")).toEqual({ base: "dev", repositories: ["/a/x"] });
    expect(readRemembered(storage, "/b")).toEqual({ base: "main" });
  });

  test("a broken record reads as nothing and is replaced by the next write", () => {
    const storage = store();
    storage.setItem("agent:worktree-choices:v1", "{not json");
    expect(readRemembered(storage, "/a")).toEqual({});
    remember(storage, "/a", { base: "dev" });
    expect(readRemembered(storage, "/a")).toEqual({ base: "dev" });
  });
});

describe("a creation job", () => {
  test("events add up in order", () => {
    let state = newJob("j");
    state = applyEvent(state, at(0, { kind: "step", text: "Creating the worktree" }));
    state = applyEvent(state, at(1, { kind: "output", line: "installing" }));
    state = applyEvent(state, at(2, { kind: "warning", stage: "copy", text: "skipped .env" }));
    state = applyEvent(state, at(3, { kind: "ready", worktree: info, wait_for_setup: true }));
    expect(state).toMatchObject({
      last: 3,
      steps: ["Creating the worktree"],
      lines: ["installing"],
      warnings: ["skipped .env"],
      ready: info,
    });
    expect(statusOf(state)).toBe("running");
  });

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

  test("the screen keeps the last lines only", () => {
    const events = Array.from({ length: LINES_SHOWN + 50 }, (_, index) =>
      at(index, { kind: "output", line: `line ${index}` }),
    );
    const state = applyAll(newJob("j"), events);
    expect(state.lines).toHaveLength(LINES_SHOWN);
    expect(state.lines.at(-1)).toBe(`line ${LINES_SHOWN + 49}`);
  });

  test("the agent starts when the worktree is ready only if setup does not have to finish first", () => {
    const waiting = applyEvent(newJob("j"), at(0, { kind: "ready", worktree: info, wait_for_setup: true }));
    expect(mayStartAgent(waiting)).toBe(false);
    const async = applyEvent(newJob("j"), at(0, { kind: "ready", worktree: info, wait_for_setup: false }));
    expect(mayStartAgent(async)).toBe(true);
    expect(
      mayStartAgent(
        applyEvent(
          waiting,
          at(1, { kind: "done", outcome: { kind: "created", worktree: info, setup_failure: null, log: null } }),
        ),
      ),
    ).toBe(true);
    expect(
      mayStartAgent(
        applyEvent(
          waiting,
          at(1, { kind: "done", outcome: { kind: "failed", failure: failure({ stage: "worktree" }) } }),
        ),
      ),
    ).toBe(false);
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

  test("a failure names the exit code, the signal or the time limit, and where the log is", () => {
    expect(describeFailure(failure({ exit_code: 3, log: "/l.log", tail: ["npm ERR!"] }))).toEqual({
      title: "Running the setup script failed: the script exited with code 3",
      detail: ["npm ERR!"],
      log: "/l.log",
    });
    expect(describeFailure(failure({ signal: 9 })).title).toMatch(/signal 9 \(SIGKILL\)/);
    expect(describeFailure(failure({ signal: 40 })).title).toMatch(/signal 40$/);
    expect(describeFailure(failure({ timed_out: true })).title).toMatch(/time limit/);
    expect(describeFailure(failure({ cancelled: true })).title).toMatch(/cancelled/);
    expect(describeFailure(failure({ stage: "worktree", message: "a\nb" }))).toMatchObject({ detail: ["a", "b"] });
  });

  test("a failure with nothing created says so and keeps the draft", () => {
    expect(afterwards({ kind: "failed", failure: failure() }, true)).toBe(
      "Nothing was created. Your draft is kept. Fix the cause and retry.",
    );
    expect(afterwards(null, true)).toBeNull();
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

  test("consent is the exact text on approve and nothing otherwise", () => {
    expect(consentFor("approve", script)).toBe("bun install");
    expect(consentFor("skip", script)).toBeNull();
    expect(consentFor("approve", null)).toBeNull();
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

  test("what needs a decision is listed first, the newest first within a kind", () => {
    const sorted = sortEntries([
      entry("foreign"),
      entry("orphan", { modified: 1, path: "/o1" }),
      entry("unmarked"),
      entry("orphan", { modified: 5, path: "/o5" }),
    ]);
    expect(sorted.map((each) => each.path)).toEqual(["/w/unmarked", "/o5", "/o1", "/w/foreign"]);
  });

  test("messages say what was lost or kept", () => {
    expect(removalMessage({ removed: true, confirm: [], notice: null })).toBe("Removed.");
    expect(removalMessage({ removed: true, confirm: [], notice: "exit 1" })).toBe(
      "Removed. The cleanup script failed: exit 1",
    );
    expect(removalMessage({ removed: false, confirm: ["a", "b"], notice: null })).toBe(
      "Removing it would lose 2 things. Nothing was removed.",
    );
    expect(removalMessage({ removed: false, confirm: ["a"], notice: null })).toMatch(/1 thing\./);
    expect(prunedMessage({ entries: 2, deleted: ["x"], kept: ["y: has commits"] })).toBe(
      "Forgot 2 missing worktrees, deleted x, kept y: has commits.",
    );
    expect(prunedMessage({ entries: 0, deleted: [], kept: [] })).toBe("Forgot 0 missing worktrees.");
  });

  test("time reads relative to now and a missing time reads as nothing", () => {
    const now = 10 * 24 * 3600_000;
    expect(relativeTime(0, now)).toBe("");
    expect(relativeTime(now - 20_000, now)).toBe("just now");
    expect(relativeTime(now - 5 * 60_000, now)).toBe("5 min ago");
    expect(relativeTime(now - 3 * 3600_000, now)).toBe("3 h ago");
    expect(relativeTime(now - 4 * 24 * 3600_000, now)).toBe("4 days ago");
    expect(relativeTime(now + 60_000, now)).toBe("just now");
  });

  test("a path shows its last part, with either separator and a trailing one", () => {
    expect(tail("/a/b/c/")).toBe("c");
    expect(tail("C:\\a\\b")).toBe("b");
    expect(tail("x")).toBe("x");
  });
});

describe("project actions", () => {
  const action = (id: string, patch: Partial<Action> = {}): Action => ({
    id,
    name: id,
    command: `run ${id}`,
    icon: "play",
    run_on_worktree_create: false,
    wait_for_setup: true,
    run_on_settle: false,
    stop_on_settle: false,
    preview_url: null,
    auto_open_preview: false,
    source: "t3.json",
    ...patch,
  });

  test("scripts that run on their own are not in the palette: they are not run by hand", () => {
    const actions = [
      action("dev"),
      action("setup", { run_on_worktree_create: true }),
      action("stop", { run_on_settle: true }),
      action("test"),
    ];
    expect(paletteItems(actions).map((item) => item.id)).toEqual(["script.dev.run", "script.test.run"]);
    expect(paletteItems(actions)[0]).toEqual({ id: "script.dev.run", label: "Run dev", description: "run dev" });
    expect(actionCommand(action("x"))).toBe("script.x.run");
  });

  test("the primary action is the first one run by hand, then any that is not a settle script, else none", () => {
    expect(primaryAction([action("setup", { run_on_worktree_create: true }), action("dev")])?.id).toBe("dev");
    expect(
      primaryAction([action("stop", { run_on_settle: true }), action("setup", { run_on_worktree_create: true })])?.id,
    ).toBe("setup");
    expect(primaryAction([action("stop", { run_on_settle: true })])).toBeNull();
    expect(primaryAction([])).toBeNull();
  });
});
