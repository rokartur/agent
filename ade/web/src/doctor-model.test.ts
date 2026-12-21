// The Database section's arithmetic and wording without the app: T3 Code's byte units, the line `Agent doctor` prints,
// the order and tone of findings, which repairs the window runs, and what an `agent doctor` run came to.
import { describe, expect, test } from "vitest";
import type { AccountsReport, Finding, Repair, Report } from "./doctor-ipc";
import {
  ALL_PROVIDERS,
  accountsCommand,
  accountsDetail,
  accountsState,
  databaseBytes,
  descriptionLines,
  destructive,
  providerChoices,
  providerOf,
  repairGroups,
  sortedFindings,
  storeLine,
  storeState,
} from "./doctor-model";

const GIB = 1024 ** 3;

const finding = (severity: Finding["severity"], message: string): Finding => ({
  severity,
  kind: "copies",
  path: null,
  message,
});

const repair = (id: Repair["id"], recommended: boolean, needs_closed: boolean): Repair => ({
  id,
  title: id,
  description: `${id} does its part.`,
  recommended,
  needs_closed,
});

const report = (change: Partial<Report> = {}): Report => ({
  root: "/home/me/.agents/app",
  exists: true,
  store_bytes: 1_310_720,
  reclaimable_bytes: 0,
  sessions: 1,
  projects: 0,
  transcripts: 2,
  copies_bytes: 0,
  findings: [],
  repairs: [],
  command: "'/Applications/Agent.app/Contents/MacOS/Agent' doctor",
  providers: ["anthropic", "openrouter"],
  ...change,
});

const accounts = (change: Partial<AccountsReport>): AccountsReport => ({
  command: "agent doctor",
  outcome: "passed",
  code: 0,
  lines: [],
  summary: "",
  ...change,
});

describe("sizes", () => {
  test("bytes read as T3 Code's formatDatabaseBytes and the Rust doctor write them", () => {
    // The same cases as report::tests::bytes_read_as_t3_formats_them.
    expect(databaseBytes(0)).toBe("0 KiB");
    expect(databaseBytes(1)).toBe("1 KiB");
    expect(databaseBytes(1024 * 1023)).toBe("1023 KiB");
    expect(databaseBytes(1024 * 1024 - 1)).toBe("1.0 MiB");
    expect(databaseBytes(1024 * 1024)).toBe("1.0 MiB");
    expect(databaseBytes(1_310_720)).toBe("1.3 MiB");
    expect(databaseBytes(1_073_689_395)).toBe("1023.9 MiB");
    expect(databaseBytes(1_073_689_396)).toBe("1.00 GiB");
    expect(databaseBytes(5 * GIB + GIB / 2)).toBe("5.50 GiB");
  });

  test("the store line is the one Agent doctor prints", () => {
    expect(storeLine(report())).toBe("Store: 1.3 MiB, 0 KiB reclaimable. 1 session, 0 projects, 2 transcripts.");
    expect(storeLine(report({ sessions: 2, projects: 1, transcripts: 1, reclaimable_bytes: 2 * GIB }))).toBe(
      "Store: 1.3 MiB, 2.00 GiB reclaimable. 2 sessions, 1 project, 1 transcript.",
    );
  });
});

describe("findings and repairs", () => {
  test("errors come first, then warnings, then notes, each kept in the order found", () => {
    const found = [
      finding("info", "a note"),
      finding("warning", "first warning"),
      finding("error", "the error"),
      finding("warning", "second warning"),
    ];
    expect(sortedFindings(found).map((each) => each.message)).toEqual([
      "the error",
      "first warning",
      "second warning",
      "a note",
    ]);
  });

  test("the store's badge says the most pressing thing about it", () => {
    expect(storeState(report({ exists: false }))).toEqual({ label: "No store yet", tone: "neutral" });
    expect(storeState(report())).toEqual({ label: "Healthy", tone: "success" });
    expect(storeState(report({ findings: [finding("info", "journals")] })).label).toBe("Healthy");
    expect(storeState(report({ findings: [finding("warning", "copies")] })).label).toBe("Has warnings");
    expect(storeState(report({ repairs: [repair("reclaim", true, true)] })).label).toBe("Repair recommended");
    expect(storeState(report({ findings: [finding("error", "damaged")], repairs: [] }))).toEqual({
      label: "Needs repair",
      tone: "danger",
    });
  });

  test("the window runs the repairs its running store allows; the rest wait for Agent to close", () => {
    const all = [
      repair("permissions", true, false),
      repair("recover-index", true, true),
      repair("recover-sessions", true, false),
      repair("reclaim", false, true),
      repair("delete-copies", false, false),
    ];
    const groups = repairGroups(report({ repairs: all }));
    expect(groups.window.map((each) => each.id)).toEqual(["permissions", "recover-sessions", "delete-copies"]);
    expect(groups.closed.map((each) => each.id)).toEqual(["recover-index", "reclaim"]);
    expect(all.filter(destructive).map((each) => each.id)).toEqual(["delete-copies"]);
  });

  test("a description's second line, which the terminal indents, reads as its own line", () => {
    expect(descriptionLines("Rewrites index.log.\n  Agent does this itself.")).toEqual([
      "Rewrites index.log.",
      "Agent does this itself.",
    ]);
  });
});

describe("accounts", () => {
  test("the provider choice is all of them or the one agent doctor --provider takes", () => {
    expect(providerChoices(["anthropic"])).toEqual([
      { value: ALL_PROVIDERS, label: "All providers" },
      { value: "anthropic", label: "anthropic" },
    ]);
    expect(providerOf(ALL_PROVIDERS)).toBeUndefined();
    expect(providerOf("anthropic")).toBe("anthropic");
  });

  test("a run reads as its outcome, its last error line or how many answered, and its command with its exit code", () => {
    const passed = accounts({
      lines: [
        { state: "ok", account: "anthropic/work", detail: "claude-fable-5-2 in 1.2s" },
        { state: "ok", account: "openrouter/main", detail: "some-model in 0.4s" },
      ],
    });
    expect(accountsState(passed)).toEqual({ label: "Passed", tone: "success" });
    expect(accountsDetail(passed)).toBe("2 accounts answered.");
    expect(accountsCommand(passed)).toBe("agent doctor (exit 0)");
    const failed = accounts({
      command: "agent doctor --provider anthropic",
      outcome: "failed",
      code: 1,
      summary: "1 of 2 accounts failed.",
    });
    expect([accountsState(failed).tone, accountsDetail(failed), accountsCommand(failed)]).toEqual([
      "danger",
      "1 of 2 accounts failed.",
      "agent doctor --provider anthropic (exit 1)",
    ]);
    const stopped = accounts({
      outcome: "timed-out",
      code: null,
      summary: "agent doctor ran for over 60 seconds and was stopped.",
    });
    expect([accountsState(stopped).label, accountsCommand(stopped)]).toEqual(["Timed out", "agent doctor"]);
    expect(accountsState(accounts({ outcome: "no-account", code: 1 })).label).toBe("No saved account");
    expect(accountsState(accounts({ outcome: "missing", code: null })).label).toBe("Agent CLI not found");
  });
});
