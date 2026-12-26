// The presentational parts of worktrees.tsx rendered to a string: what the user reads and which buttons exist.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import {
  ApprovalsView,
  InventoryView,
  JobView,
  PlanSummary,
  PrefixField,
  PreviousWorktreeList,
  ProjectActionsView,
  RefList,
  RepositoryPicker,
  ScriptApprovalBody,
  WorkspaceModePicker,
} from "./worktrees.tsx";
import {
  applyAll,
  newJob,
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
const noop = () => {};
const html = (node: Parameters<typeof renderToStaticMarkup>[0]) => renderToStaticMarkup(node);

/** The buttons of a rendered string: their attribute text and their visible text, as the ui kit nests spans inside. */
function buttons(markup: string) {
  return [...markup.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)].map((found) => ({
    attrs: found[1] ?? "",
    text: (found[2] ?? "").replace(/<[^>]+>/g, ""),
    disabled: /\sdisabled=""/.test(found[1] ?? ""),
  }));
}

function run(events: WorktreeEvent[]) {
  return applyAll(
    newJob("j"),
    events.map((event, seq): JobEvent => ({ job: "j", seq, event })),
  );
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

const options = { modes: ["local", "new", "existing"], refs: [], start_from: "main" } as unknown as Options;

describe("the mode picker", () => {
  test("offers the modes of the folder as radios and marks the chosen one", () => {
    const out = html(<WorkspaceModePicker options={options} mode="new" onChange={noop} />);
    expect(out).toContain('role="radiogroup"');
    expect(out.match(/role="radio"/g)).toHaveLength(3);
    expect(buttons(out).map((button) => [button.text, button.attrs.includes('aria-checked="true"')])).toEqual([
      ["Local", false],
      ["New worktree", true],
      ["Existing worktree", false],
    ]);
  });

  test("a folder without Git offers Local only", () => {
    const out = html(<WorkspaceModePicker options={{ ...options, modes: ["local"] }} mode="local" onChange={noop} />);
    expect(out.match(/role="radio"/g)).toHaveLength(1);
    expect(out).not.toContain("New worktree");
  });

  test("while locked every radio is disabled and the reason is the tooltip", () => {
    const out = html(
      <WorkspaceModePicker
        options={options}
        mode="local"
        onChange={noop}
        locked="The branch cannot change while a turn runs in this checkout."
      />,
    );
    expect(out).toContain('title="The branch cannot change while a turn runs in this checkout."');
    expect(buttons(out).every((button) => button.disabled)).toBe(true);
  });
});

describe("refs and worktrees", () => {
  const refs = [
    { name: "main", kind: "local", current: true },
    { name: "origin/main", kind: "remote", current: false },
  ] as const;

  test("a ref list shows the current one first and says so", () => {
    const out = html(<RefList refs={[...refs].reverse()} query="" selected="main" onSelect={noop} />);
    expect(out.indexOf("origin/main")).toBeGreaterThan(out.indexOf(">main<"));
    expect(out).toContain("current");
    expect(out).toContain('aria-selected="true"');
  });

  test("a typed SHA precedes partial ref matches and a configured ref survives a missing fetch", () => {
    const choices = [{ name: "feature/abcd", kind: "local" as const, current: false }];
    const render = (query: string) =>
      html(<RefList refs={choices} query={query} selected="origin/main" configured="origin/main" onSelect={noop} />);
    expect(render("")).toContain(">origin/main<");
    expect(render("abcd")).toContain(">abcd<");
    expect(render("abcd").indexOf(">abcd<")).toBeLessThan(render("abcd").indexOf(">feature/abcd<"));
    expect(render("abc")).not.toContain(">abc<");
    expect(render("12gg")).not.toContain(">12gg<");
  });

  test("a filter without a match says so instead of an empty list", () => {
    expect(html(<RefList refs={[...refs]} query="zzz" selected="" onSelect={noop} />)).toContain(
      "No branch or tag matches “zzz”.",
    );
  });

  test("a worktree in use by another session cannot be picked", () => {
    const out = html(
      <PreviousWorktreeList
        now={1_000_000}
        selected=""
        onSelect={noop}
        worktrees={[
          {
            path: "/w/busy",
            branch: "busy",
            made_by_agent: true,
            dirty: 0,
            in_use: true,
            prunable: false,
            modified: 1,
          },
          {
            path: "/w/free",
            branch: "free",
            made_by_agent: true,
            dirty: 2,
            in_use: false,
            prunable: false,
            modified: 1,
          },
          {
            path: "/w/theirs",
            branch: "theirs",
            made_by_agent: false,
            dirty: 0,
            in_use: false,
            prunable: false,
            modified: 1,
          },
        ]}
      />,
    );
    expect(out).toContain("In use by another session");
    expect(out).toContain("2 uncommitted changes");
    expect(out).toContain("not made by Agent");
    expect(buttons(out).map((button) => [button.disabled])).toEqual([[true], [false], [false]]);
  });

  test("no worktree yet points at the way to make one", () => {
    expect(html(<PreviousWorktreeList worktrees={[]} selected="" now={0} onSelect={noop} />)).toContain(
      "Pick “New worktree”",
    );
  });

  test("the repository picker only shows for a layout and disables a repository without a commit", () => {
    const one = [{ path: "/p/a", name: "a", branch: "main", unborn: false, selected: true }];
    expect(html(<RepositoryPicker repositories={one} selected={["/p/a"]} onChange={noop} />)).toBe("");
    const two = [...one, { path: "/p/b", name: "b", branch: "main", unborn: true, selected: false }];
    const out = html(<RepositoryPicker repositories={two} selected={["/p/a"]} onChange={noop} />);
    expect(out).toContain("no commit yet");
    expect(out.match(/checked=""/g)).toHaveLength(1);
    expect(out.match(/disabled=""/g)).toHaveLength(1);
  });
});

describe("the prefix", () => {
  test("a rejected prefix is an alert with a suggestion, a free name is shown as it will be", () => {
    const bad = html(
      <PrefixField
        prefix="a..b/"
        placeholder="agent/"
        preview={{ name: "", error: "A branch name cannot hold “..”.", taken: false, suggestion: "a-b/" }}
        onChange={noop}
      />,
    );
    expect(bad).toContain('role="alert"');
    expect(bad).toContain("Try a-b/.");
    const free = html(
      <PrefixField
        prefix="fix/"
        placeholder="agent/"
        preview={{ name: "fix/session", error: null, taken: false, suggestion: null }}
        onChange={noop}
      />,
    );
    expect(free).toContain("fix/session");
    expect(free).not.toContain('role="alert"');
    const taken = html(
      <PrefixField
        prefix=""
        placeholder="agent/"
        preview={{ name: "agent/session", error: null, taken: true, suggestion: "agent/session-2" }}
        onChange={noop}
      />,
    );
    expect(taken).toContain("exists already");
    expect(taken).toContain("agent/session-2");
  });
});

describe("the plan", () => {
  const plan = {
    mode: "new",
    branch: "agent/a",
    path: "/w/p/a",
    start_from: "main",
    base_commit: "0123456789abcdef",
    setup: { script: "bun i", file: "agent.json", hash: "h", approved: false },
    copies: [".env"],
    copies_total: 3,
    shared: [{ name: "node_modules", present: false }],
    submodules: "recursive",
    problems: [],
    warnings: ["No setup log."],
  } as unknown as Plan;

  test("lists where, from what, how many files and that the script needs approval", () => {
    const out = html(<PlanSummary plan={plan} />);
    expect(out).toContain("agent/a");
    expect(out).toContain("/w/p/a");
    expect(out).toContain("01234567");
    expect(out).toContain("3 ignored files (first 1 listed)");
    expect(out).toContain("node_modules (missing)");
    expect(out).toContain("checked out recursively");
    expect(out).toContain("needs your approval");
    expect(out).toContain("No setup log.");
  });

  test("problems are an alert", () => {
    expect(html(<PlanSummary plan={{ ...plan, problems: ["The folder exists."] }} />)).toMatch(
      /role="alert"[^>]*>The folder exists\./,
    );
  });
});

describe("the script approval", () => {
  const script = {
    script: "rm -rf build && bun install",
    file: "agent.json",
    hash: "0123456789abcdef0123",
    approved: false,
  };

  test("shows the exact text, its file and a short fingerprint with three ways out", () => {
    const out = html(<ScriptApprovalBody script={script} onApprove={noop} onSkip={noop} onCancel={noop} />);
    expect(out).toContain("rm -rf build &amp;&amp; bun install");
    expect(out).toContain("agent.json");
    expect(out).toContain("0123456789");
    expect(out).not.toContain("0123456789abcdef0123");
    expect(out).toContain("Approve and run");
    expect(out).toContain("Create without running it");
    expect(out).toContain("Cancel");
  });

  test("writes out a character that would hide or reorder what runs", () => {
    const hiding = { ...script, script: "echo ok\r\nprintf '\u001b[1m' \u202e\u2028\u200d\tdone" };
    const out = html(<ScriptApprovalBody script={hiding} onApprove={noop} onSkip={noop} onCancel={noop} />);
    expect(out).toContain("echo ok\\u{000d}\nprintf &#x27;\\u{001b}[1m&#x27; \\u{202e}\\u{2028}\\u{200d}\tdone");
  });
});

describe("the job panel", () => {
  test("a running job shows its last step, the log region and a Cancel, but no Retry", () => {
    const out = html(
      <JobView
        state={run([
          { kind: "step", text: "Creating the worktree" },
          { kind: "step", text: "Running the setup script" },
          { kind: "output", line: "installing <b>" },
        ])}
        onCancel={noop}
        onRetry={noop}
      />,
    );
    expect(out).toContain('aria-busy="true"');
    expect(out).toContain("Running the setup script");
    expect(out).toContain('role="log"');
    expect(out).toContain("installing &lt;b&gt;");
    expect(out).toContain("Cancel");
    expect(out).not.toContain("Retry");
  });

  test("a failed script shows the exit code, the output tail, the log path, Retry and that the draft is kept", () => {
    const out = html(
      <JobView
        state={run([
          {
            kind: "done",
            outcome: {
              kind: "failed",
              failure: failure({ exit_code: 7, tail: ["npm ERR! missing"], log: "/logs/j.log" }),
            },
          },
        ])}
        onRetry={noop}
      />,
    );
    expect(out).toContain('role="alert"');
    expect(out).toContain("the script exited with code 7");
    expect(out).toContain("npm ERR! missing");
    expect(out).toContain("/logs/j.log");
    expect(out).toContain("Retry");
    expect(out).toContain("Your draft is kept.");
    expect(out).not.toContain(">Cancel<");
  });

  test("a created worktree whose setup failed is still reported as created", () => {
    const out = html(
      <JobView
        state={run([
          {
            kind: "done",
            outcome: {
              kind: "created",
              worktree: info,
              setup_failure: failure({ exit_code: 1, log: "/l" }),
              log: "/l",
            },
          },
        ])}
        onRetry={noop}
      />,
    );
    expect(out).toContain("Created, setup failed");
    expect(out).toContain("exited with code 1");
  });

  test("a cancelled job says what became of the folder", () => {
    const out = html(
      <JobView
        state={run([
          {
            kind: "done",
            outcome: {
              kind: "cancelled",
              cancelled: { rolled_back: true, kept_at: null, note: "The worktree was removed." },
              log: null,
            },
          },
        ])}
      />,
    );
    expect(out).toContain("Creation cancelled");
    expect(out).toContain("The worktree was removed. Your draft is kept.");
  });

  test("a clean success is quiet", () => {
    const out = html(
      <JobView
        state={run([{ kind: "done", outcome: { kind: "created", worktree: info, setup_failure: null, log: null } }])}
      />,
    );
    expect(out).toContain(">Created<");
    expect(out).not.toContain('role="alert"');
  });
});

describe("recovery", () => {
  const entry = (kind: Entry["kind"], patch: Partial<Entry> = {}): Entry => ({
    kind,
    path: `/w/${kind}`,
    branch: `b-${kind}`,
    risk: [],
    in_use: false,
    modified: 0,
    ...patch,
  });

  test("each kind gets exactly the buttons recovery allows", () => {
    const out = html(
      <InventoryView
        entries={[entry("unmarked"), entry("orphan"), entry("foreign"), entry("active")]}
        now={0}
        onRemove={noop}
        onAdopt={noop}
        onPrune={noop}
      />,
    );
    expect(out.match(/>Take over</g)).toHaveLength(1);
    expect(out.match(/>Remove</g)).toHaveLength(2);
    expect(out).not.toContain("Forget missing");
    expect(out).toContain("Yours");
    expect(out).toContain("In use by a session");
  });

  test("a missing folder offers to forget the record, and says how much the user would lose elsewhere", () => {
    const out = html(
      <InventoryView
        entries={[entry("missing"), entry("orphan", { risk: ["a.txt", "b.txt"] })]}
        now={0}
        onRemove={noop}
        onAdopt={noop}
        onPrune={noop}
      />,
    );
    expect(out).toContain("Forget missing worktrees");
    expect(out).toContain("2 things would be lost");
  });

  test("the buttons are disabled while an action runs", () => {
    const out = html(
      <InventoryView entries={[entry("orphan")]} now={0} busy onRemove={noop} onAdopt={noop} onPrune={noop} />,
    );
    expect(buttons(out).map((button) => [button.text, button.disabled])).toEqual([["Remove", true]]);
  });

  test("an empty inventory says so", () => {
    expect(html(<InventoryView entries={[]} now={0} onRemove={noop} onAdopt={noop} onPrune={noop} />)).toContain(
      "No worktrees besides the main checkout.",
    );
  });
});

describe("approvals and project actions", () => {
  test("an approved script offers to revoke it and one that is not offers to approve it", () => {
    const base = {
      kind: "setup",
      name: "setup",
      script: "bun i",
      file: "agent.json",
      hash: "0123456789abcdef",
    } as const;
    const out = html(
      <ApprovalsView
        scripts={[
          { ...base, approved: true },
          { ...base, name: "cleanup", kind: "cleanup", approved: false },
        ]}
        onApprove={noop}
        onRevoke={noop}
      />,
    );
    expect(out).toContain("Revoke approval");
    expect(out).toContain(">Approve<");
    expect(html(<ApprovalsView scripts={[]} onApprove={noop} onRevoke={noop} />)).toContain("no scripts");
  });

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

  test("nothing to run by hand renders nothing; one action is a single button", () => {
    expect(
      html(<ProjectActionsView actions={[action("setup", { run_on_worktree_create: true })]} onRun={noop} />),
    ).toBe("");
    const out = html(<ProjectActionsView actions={[action("dev")]} onRun={noop} />);
    expect(out).toContain("dev");
    expect(out).not.toContain("More actions");
  });

  test("several actions add a menu", () => {
    expect(html(<ProjectActionsView actions={[action("dev"), action("test")]} onRun={noop} />)).toContain(
      "More actions",
    );
  });
});
