// Settings → Diagnostics → Database rendered to a string: the store's line and badge, the findings, the repairs the
// window runs beside the command for the ones that need Agent closed, the last repair, and an `agent doctor` run.
// The answers here are made up in the shape the app sends; no command is called.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { AccountsReport, Report } from "./doctor-ipc";
import { DoctorSettingsView, type DoctorActions, type DoctorState } from "./doctor-settings";

const COMMAND = "'/Applications/Agent.app/Contents/MacOS/Agent' doctor";

const REPORT: Report = {
  root: "/home/me/.agents/app",
  exists: true,
  store_bytes: 1_310_720,
  reclaimable_bytes: 0,
  sessions: 1,
  projects: 0,
  transcripts: 2,
  copies_bytes: 0,
  findings: [
    {
      severity: "info",
      kind: "cli-journals",
      path: "/home/me/.agents/sessions",
      message: "Agent CLI keeps 3 conversations (2 KiB) in /home/me/.agents/sessions. The doctor only reads them.",
    },
    {
      severity: "error",
      kind: "damaged-log",
      path: "/home/me/.agents/app/sessions/a.log",
      message:
        "/home/me/.agents/app/sessions/a.log ends in 10 bytes that are no whole record: a write cut short. Agent cuts them off at its next start, after a copy to index.log.corrupt.",
    },
  ],
  repairs: [
    {
      id: "recover-sessions",
      title: "Repair session transcripts",
      description:
        "Copies 1 transcript to <transcript>.corrupt, then keeps every whole record. The 10 bytes in no whole record stay only in the copies.",
      recommended: true,
      needs_closed: false,
    },
    {
      id: "reclaim",
      title: "Reclaim index space",
      description:
        "Rewrites index.log without 12 records newer ones replaced: 2 KiB -> 1 KiB. Copies it to index.log.pre-repair first.\n  Agent does this itself once the index holds over 4 times as many records as it lists.",
      recommended: true,
      needs_closed: true,
    },
    {
      id: "delete-copies",
      title: "Delete copies",
      description: "Frees 1 KiB in 1 copy: index.log.corrupt.",
      recommended: false,
      needs_closed: false,
    },
  ],
  command: COMMAND,
  providers: ["anthropic", "openai-codex", "openrouter", "github-copilot", "xai-grok", "usagefleet"],
};

const IDLE: DoctorState = {
  report: REPORT,
  checking: false,
  checkError: null,
  outcome: null,
  repairError: null,
  accounts: null,
  accountsRunning: false,
  accountsError: null,
};

const ACTIONS: DoctorActions = {
  check: () => {},
  repair: async () => {},
  copy: async () => true,
  checkAccounts: () => {},
};

const html = (state: Partial<DoctorState>) =>
  renderToStaticMarkup(<DoctorSettingsView state={{ ...IDLE, ...state }} actions={ACTIONS} />);
const text = (markup: string) =>
  markup
    .replace(/<br\/?>/g, "\n")
    .replace(/<[^>]+>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/&#x27;/g, "'")
    .replace(/&quot;/g, '"')
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/[ \t]+/g, " ")
    .trim();
const labels = (markup: string) => [...markup.matchAll(/aria-label="([^"]*)"/g)].map((found) => found[1]);
const headings = (markup: string) => [...markup.matchAll(/<h2[^>]*>([^<]*)<\/h2>/g)].map((found) => found[1]);

describe("the store", () => {
  test("shows the line Agent doctor prints, a badge, the folder, and the findings with the error first", () => {
    const markup = html({});
    const shown = text(markup);
    expect(headings(markup)).toEqual(["Database", "Repairs", "Accounts"]);
    expect(shown).toContain("Store: 1.3 MiB, 0 KiB reclaimable. 1 session, 0 projects, 2 transcripts.");
    expect(shown).toContain("Needs repair");
    expect(shown).toContain("/home/me/.agents/app");
    expect(shown.indexOf("ends in 10 bytes")).toBeLessThan(shown.indexOf("Agent CLI keeps 3 conversations"));
    expect(labels(markup)).toContain("Findings");
  });

  test("says it is checking before the first answer, and why a check failed", () => {
    expect(text(html({ report: null, checking: true }))).toContain("Checking the store…");
    const failed = text(
      html({ report: null, checkError: "The check stopped early (cancelled). Nothing was changed. Check again." }),
    );
    expect(failed).toContain("The check stopped early");
    expect(failed).not.toContain("Checking the store…");
  });

  test("a home without a store offers no repair", () => {
    const markup = html({ report: { ...REPORT, exists: false, findings: [], repairs: [] } });
    expect(text(markup)).toContain("No Agent store in /home/me/.agents/app yet. Nothing to check.");
    expect(headings(markup)).toEqual(["Database", "Accounts"]);
  });
});

describe("repairs", () => {
  test("the window runs what its store allows and gives the command for what needs Agent closed", () => {
    const markup = html({});
    const names = labels(markup);
    expect(names).toContain("Run Repair session transcripts");
    expect(names).toContain("Run Delete copies");
    expect(names).not.toContain("Run Reclaim index space");
    expect(names).toContain("Copy the command for Reclaim index space");
    const shown = text(markup);
    expect(shown).toContain("Needs Agent closed");
    expect(shown).toContain(`Quit Agent, then run in a terminal: ${COMMAND}`);
    expect(shown).toContain("Copies it to index.log.pre-repair first.\nAgent does this itself");
    expect(shown).not.toContain("Nothing to repair.");
  });

  test("with nothing to repair it says so", () => {
    expect(text(html({ report: { ...REPORT, findings: [], repairs: [] } }))).toContain("Nothing to repair.");
  });

  test("the last repair's lines and why it stopped stay in view", () => {
    const shown = text(
      html({
        outcome: {
          done: ["recover-sessions"],
          lines: ["Copied sessions/a.log to a.log.corrupt and kept its 2 whole records."],
          error: "The store changed after it was checked. Check it again.",
          report: REPORT,
        },
        repairError: "The repair stopped early (cancelled). Check the store again to see what changed.",
      }),
    );
    expect(shown).toContain("Copied sessions/a.log to a.log.corrupt and kept its 2 whole records.");
    expect(shown).toContain("The store changed after it was checked. Check it again.");
    expect(shown).toContain("The repair stopped early");
  });
});

describe("accounts", () => {
  test("nothing runs until asked, and the provider can be chosen first", () => {
    const markup = html({});
    expect(text(markup)).toContain("Not checked yet.");
    expect(text(markup)).toContain("Check accounts");
    expect(labels(markup)).toContain("Provider");
    expect(labels(markup)).not.toContain("Account results");
  });

  test("a run shows its outcome, command, exit code and one line per account", () => {
    const accounts: AccountsReport = {
      command: "agent doctor --provider anthropic",
      outcome: "failed",
      code: 1,
      lines: [
        { state: "ok", account: "anthropic/work", detail: "claude-fable-5-2 in 1.2s" },
        { state: "failed", account: "anthropic/home", detail: "401 Unauthorized (token [secret])" },
      ],
      summary: "1 of 2 accounts failed.",
    };
    const markup = html({ accounts });
    const shown = text(markup);
    expect(shown).toContain("Failed");
    expect(shown).toContain("1 of 2 accounts failed.");
    expect(shown).toContain("agent doctor --provider anthropic (exit 1)");
    expect(shown).toMatch(/OK anthropic\/work claude-fable-5-2 in 1\.2s/);
    expect(shown).toMatch(/FAIL anthropic\/home 401 Unauthorized \(token \[secret\]\)/);
    expect(labels(markup)).toContain("Account results");
  });
});
