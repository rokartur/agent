// The welcome page's rules (WIN-30..37), against T3 Code's `welcomePage`, `welcomeSetup` and `projectImport` logic.
import { describe, expect, test } from "vitest";
import type { AuthFlow, ProjectCandidate } from "./onboarding-ipc";
import {
  ageLabel,
  agentState,
  agentSteps,
  asksAfterPrompts,
  defaultKeys,
  enqueueSetup,
  groupAgents,
  groupProjects,
  headline,
  importLabel,
  importSources,
  importWarning,
  isStoredSelection,
  landingProject,
  newProjectTest,
  NO_MARKS,
  NO_PROJECT_ID,
  newSessionEntries,
  openSetupAgent,
  recentProjects,
  selectedProjects,
  setupStep,
  sourcesLabel,
  splitProjectPath,
  STAR_DISMISSED_KEY,
  STAR_SENT_KEY,
  starPromptSession,
  startLabel,
  withKeys,
  type Agent,
  type StarPromptDeps,
} from "./onboarding-model";
import type { ProviderEntry, ProviderStatus } from "./providers";

const NOW = Date.UTC(2026, 11, 20, 12, 0, 0);
const DAY = 24 * 60 * 60 * 1000;

function entry(id: string, patch: Partial<ProviderEntry> = {}): ProviderEntry {
  return {
    id,
    name: { claudeAgent: "Claude Code", codex: "Codex", antigravity: "Antigravity", pi: "Pi" }[id] ?? id,
    t3: id,
    custom: false,
    run: "acp",
    command: [id],
    runs: [id],
    program: id,
    path: `/usr/local/bin/${id}`,
    install: `npm install -g ${id}`,
    enabled: true,
    accounts_supported: false,
    accounts: [],
    default_account: "",
    can_login: true,
    can_logout: true,
    login_methods: [],
    models: "session",
    env: [],
    note: "",
    ...patch,
  };
}

function status(health: ProviderStatus["health"], auth: ProviderStatus["auth"]["state"] = "signed_in"): ProviderStatus {
  return {
    id: "x",
    account: "",
    checked_at: NOW,
    health,
    headline: health,
    version: "1.0.0",
    auth: { state: auth, method: "", email: "", plan: "" },
    models: [],
    limits: null,
    steps: [],
  };
}

const agent = (id: string, patch: Partial<ProviderEntry> = {}, checked?: ProviderStatus, failure?: string): Agent => ({
  entry: entry(id, patch),
  status: checked,
  failure,
});

function flow(patch: Partial<AuthFlow>): AuthFlow {
  return {
    id: "codex-1",
    provider: "codex",
    method: "chatgpt",
    methods: [
      { id: "chatgpt", name: "ChatGPT account" },
      { id: "apiKey", name: "API key" },
    ],
    phase: "starting",
    interaction: null,
    message: "",
    ...patch,
  };
}

function candidate(path: string, patch: Partial<ProjectCandidate> = {}): ProjectCandidate {
  return {
    path,
    title: path.split("/").pop() ?? path,
    git: { remote_key: `github.com/me/${path.split("/").pop()}`, repository: `me/${path.split("/").pop()}` },
    thread_count: 3,
    last_active_at: NOW - DAY,
    sources: ["codex"],
    added: false,
    ...patch,
  };
}

describe("WIN-31: agents", () => {
  test("an agent's state follows its catalog entry, then its check", () => {
    expect(agentState(agent("codex", { enabled: false }))).toBe("disabled");
    expect(agentState(agent("codex", { path: null }))).toBe("install");
    expect(agentState(agent("codex"))).toBe("checking");
    expect(agentState(agent("codex", {}, undefined, "probe failed"))).toBe("attention");
    expect(agentState(agent("codex", {}, status("ready", "signed_out")))).toBe("signIn");
    expect(agentState(agent("codex", {}, status("ready")))).toBe("ready");
    expect(agentState(agent("codex", {}, status("warning", "unknown")))).toBe("attention");
    expect(agentState(agent("codex", {}, status("missing")))).toBe("install");
  });

  test("Agent, Antigravity, Claude Code and Codex lead in that order; the others sort by state, then name", () => {
    const agents = [
      agent("zed", {}, status("ready")),
      agent("codex", { path: null }),
      agent("kiro", {}, status("ready", "signed_out")),
      agent("antigravity", { path: null, install: "" }),
      agent("aider", {}, status("ready")),
      agent("claudeAgent", {}, status("ready")),
      agent("agent-serve", { path: null }),
      agent("gemini", { path: null }),
      agent("fx", {}),
    ];
    const groups = groupAgents(agents);
    expect(groups.firstClass.map((a) => a.entry.id)).toEqual(["agent-serve", "antigravity", "claudeAgent", "codex"]);
    expect(groups.found.map((a) => a.entry.id)).toEqual(["aider", "zed", "kiro"]);
    // Not installed, and still being checked: with the ones to add, by name.
    expect(groups.available.map((a) => a.entry.id)).toEqual(["fx", "gemini"]);
    expect(groups.readyCount).toBe(3);
    expect(groups.checking).toBe(true);
  });

  test("the headline counts ready agents", () => {
    expect(headline(0)).toEqual(["Set up your agents.", "Install, sign in, paste a code."]);
    expect(headline(1)).toEqual(["You're set.", "1 agent ready."]);
    expect(headline(2)).toEqual(["You're set.", "2 agents ready."]);
  });
});

describe("WIN-31..34: Set up", () => {
  test("each state leads to its step; a missing CLI with no install line goes to Settings", () => {
    expect(setupStep(agent("codex", { enabled: false }))).toBe("turnOn");
    expect(setupStep(agent("codex"))).toBe("wait");
    expect(setupStep(agent("codex", { path: null }))).toBe("install");
    expect(setupStep(agent("antigravity", { path: null, install: "" }))).toBe("done");
    expect(setupStep(agent("codex", {}, status("ready", "signed_out")))).toBe("signIn");
    expect(setupStep(agent("claudeAgent", {}, status("ready", "signed_out")))).toBe("signIn");
    expect(setupStep(agent("codex", {}, status("ready")))).toBe("done");
  });

  test("an agent that checks credentials on first use still gets a sign-in, Antigravity’s on the page", () => {
    expect(setupStep(agent("antigravity", {}, status("warning", "unknown")))).toBe("signIn");
    expect(setupStep(agent("goose", {}, status("warning", "unknown")))).toBe("terminalSignIn");
    expect(setupStep(agent("goose", { can_login: false }, status("warning", "unknown")))).toBe("done");
    // Claude Code and Codex say when they are signed out, so their failed check is not a missing sign-in.
    expect(setupStep(agent("codex", {}, status("error", "unknown")))).toBe("done");
    // A check that failed altogether offers no sign-in either.
    expect(setupStep(agent("antigravity", {}, undefined, "probe failed"))).toBe("done");
  });

  test("install is step one; the sign-in's page and its code follow once the CLI prints them", () => {
    const installing = agentSteps({ phase: "install", flow: null, marks: NO_MARKS, signsInHere: true });
    expect(installing.steps.map((step) => step.kind)).toEqual(["install", "signIn"]);
    expect(installing.current).toBe(0);
    const starting = agentSteps({
      phase: "signIn",
      flow: flow({ phase: "starting" }),
      marks: NO_MARKS,
      signsInHere: true,
    });
    expect(starting.steps[1]).toEqual({ kind: "signIn", status: "starting", message: null });
    expect(starting.current).toBe(1);
    const browser = flow({
      phase: "waiting",
      interaction: {
        kind: "browser",
        url: "https://claude.ai/oauth",
        host: "claude.ai",
        accepts_code: true,
        opened: false,
      },
    });
    const page = agentSteps({ phase: "signIn", flow: browser, marks: NO_MARKS, signsInHere: true });
    expect(page.steps.map((step) => step.kind)).toEqual(["install", "openPage", "pasteCode"]);
    expect(page.current).toBe(1);
    // Opening the page moves on to its code; the user's click is the only thing that opens it.
    expect(agentSteps({ phase: "signIn", flow: browser, marks: { opened: true }, signsInHere: true }).current).toBe(2);
    const loopback = flow({
      phase: "waiting",
      interaction: {
        kind: "browser",
        url: "https://auth.openai.com/x",
        host: "auth.openai.com",
        accepts_code: false,
        opened: false,
      },
    });
    expect(
      agentSteps({ phase: "signIn", flow: loopback, marks: { opened: true }, signsInHere: true }).steps.map(
        (s) => s.kind,
      ),
    ).toEqual(["install", "openPage"]);
  });

  test("a key, a failure, a stop and a finished sign-in each show as such", () => {
    const key = flow({
      phase: "waiting",
      interaction: { kind: "credentials", fields: [{ name: "apiKey", label: "OpenAI API key", secret: true }] },
    });
    expect(agentSteps({ phase: "signIn", flow: key, marks: NO_MARKS, signsInHere: true }).steps[1]?.kind).toBe(
      "credentials",
    );
    const failed = agentSteps({
      phase: "signIn",
      flow: flow({ phase: "failed", message: "Codex stopped." }),
      marks: NO_MARKS,
      signsInHere: true,
    });
    expect(failed.steps[1]).toEqual({ kind: "signIn", status: "failed", message: "Codex stopped." });
    const stopped = agentSteps({
      phase: "signIn",
      flow: flow({ phase: "cancelled" }),
      marks: NO_MARKS,
      signsInHere: true,
    });
    expect(stopped.steps[1]).toEqual({ kind: "signIn", status: "stopped", message: null });
    const finished = agentSteps({
      phase: "signIn",
      flow: flow({ phase: "succeeded" }),
      marks: NO_MARKS,
      signsInHere: true,
    });
    expect(finished.steps[1]).toEqual({ kind: "signIn", status: "verifying", message: null });
    expect(agentSteps({ phase: "done", flow: null, marks: NO_MARKS, signsInHere: true }).current).toBe(2);
  });

  test("an agent that signs in from a terminal shows that step from the start", () => {
    const steps = agentSteps({ phase: "install", flow: null, marks: NO_MARKS, signsInHere: false });
    expect(steps.steps.map((step) => step.kind)).toEqual(["install", "terminalSignIn"]);
  });

  test("WIN-35: Set up all queues in order; the open agent is the first that still needs work", () => {
    const queue = enqueueSetup(enqueueSetup([], ["codex"]), ["claudeAgent", "codex", "antigravity"]);
    expect(queue).toEqual(["codex", "claudeAgent", "antigravity"]);
    expect(openSetupAgent(queue, (id) => id !== "codex")).toBe("claudeAgent");
    expect(openSetupAgent(queue, () => false)).toBeNull();
  });
});

describe("WIN-36: projects found in agent history", () => {
  test("the scan reads the history of the agents that are on, and the page names them", () => {
    const entries = [
      entry("claudeAgent"),
      entry("codex", { enabled: false }),
      entry("codex-terminal"),
      entry("pi", { enabled: false }),
    ];
    expect(importSources(entries)).toEqual(["claudeAgent", "codex"]);
    expect(sourcesLabel(["claudeAgent", "codex", "pi"])).toBe("Claude Code, Codex, and Pi");
    expect(sourcesLabel(["codex"])).toBe("Codex");
  });

  test("git repositories active in the last 30 days with three threads are recent", () => {
    const found = [
      candidate("/w/app"),
      candidate("/w/two-threads", { thread_count: 2 }),
      candidate("/w/old", { last_active_at: NOW - 31 * DAY }),
      candidate("/w/plain", { git: null }),
      candidate("/w/future", { last_active_at: NOW + DAY }),
    ];
    expect(recentProjects(found, NOW).map((c) => c.path)).toEqual(["/w/app"]);
  });

  test("the picks: recent new ones by default, the user's among those they saw, none after opting out", () => {
    const candidates = withKeys([candidate("/w/a"), candidate("/w/b"), candidate("/w/c")]);
    const recent = new Set(["/w/a", "/w/b"]);
    expect(selectedProjects(candidates, recent, null).map((c) => c.key)).toEqual(["/w/a", "/w/b"]);
    const saw = { known_keys: ["/w/a", "/w/b"], keys: ["/w/b"], opted_out: false };
    // /w/c was found after the user chose, so it gets the default: not recent, not picked.
    expect(selectedProjects(candidates, new Set([...recent, "/w/c"]), saw).map((c) => c.key)).toEqual(["/w/b", "/w/c"]);
    expect(selectedProjects(candidates, recent, { ...saw, opted_out: true })).toEqual([]);
    expect(isStoredSelection(null)).toBe(false);
    expect(isStoredSelection({ known_keys: [], keys: [], opted_out: false })).toBe(false);
    expect(isStoredSelection({ known_keys: [], keys: [], opted_out: true })).toBe(true);
  });

  test("the master checkbox picks recent new projects, else new ones, else everything", () => {
    const candidates = withKeys([candidate("/w/a"), candidate("/w/b")]);
    const isNew = (c: { key: string }) => c.key === "/w/b";
    expect(defaultKeys(candidates, [candidates[0]!], isNew)).toEqual(["/w/a"]);
    expect(defaultKeys(candidates, [], isNew)).toEqual(["/w/b"]);
    expect(defaultKeys(candidates, [], () => false)).toEqual(["/w/a", "/w/b"]);
  });

  test("the live project list says what is new, whatever the scan said", () => {
    const isNew = newProjectTest([{ path: "/w/a/" }]);
    expect(isNew(candidate("/w/a"))).toBe(false);
    expect(isNew(candidate("/w/b", { added: true }))).toBe(true);
    expect(newProjectTest(undefined)(candidate("/w/b", { added: true }))).toBe(false);
  });

  test("checkouts of one repository group together, newest first; folders outside Git are other folders", () => {
    const { repositories, other } = groupProjects([
      candidate("/w/app", {
        git: { remote_key: "github.com/me/app", repository: "me/app" },
        last_active_at: NOW - 3 * DAY,
      }),
      candidate("/w/app-2", {
        git: { remote_key: "github.com/me/app", repository: "me/app" },
        thread_count: 4,
        last_active_at: NOW - DAY,
      }),
      candidate("/w/lib", { git: { remote_key: null, repository: null }, last_active_at: NOW - 2 * DAY }),
      candidate("/w/notes", { git: null }),
    ]);
    expect(repositories.map((group) => [group.label, group.candidates.length, group.threadCount])).toEqual([
      ["me/app", 2, 7],
      ["lib", 1, 3],
    ]);
    expect(other.map((c) => c.path)).toEqual(["/w/notes"]);
  });

  test("rows show the folder's parent and name, and how long ago it was active", () => {
    expect(splitProjectPath("/Users/me/work/app/")).toEqual({ parent: "/Users/me/work/", name: "app" });
    expect(splitProjectPath("C:\\")).toEqual({ parent: "", name: "C:\\" });
    expect(splitProjectPath("app")).toEqual({ parent: "", name: "app" });
    expect([
      ageLabel(NOW - 30_000, NOW),
      ageLabel(NOW - 5 * 60_000, NOW),
      ageLabel(NOW - 3 * 3_600_000, NOW),
      ageLabel(NOW - 12 * DAY, NOW),
    ]).toEqual(["now", "5m", "3h", "12d"]);
  });

  test("the words of the import's checkbox and Start", () => {
    expect(importLabel(0)).toBe("Import projects and their threads");
    expect(importLabel(1)).toBe("Import 1 project and its threads");
    expect(importLabel(2)).toBe("Import 2 projects and their threads");
    expect(startLabel({ importing: false, selected: 0, newCount: 0 })).toBe("Start");
    expect(startLabel({ importing: false, selected: 2, newCount: 1 })).toBe("Import 1 project and start");
    expect(startLabel({ importing: false, selected: 2, newCount: 2 })).toBe("Import 2 projects and start");
    expect(startLabel({ importing: false, selected: 1, newCount: 0 })).toBe("Import threads and start");
    expect(startLabel({ importing: true, selected: 1, newCount: 1 })).toBe("Importing…");
    expect(startLabel({ importing: true, selected: 0, newCount: 0 })).toBe("Starting…");
  });
});

describe("WIN-37: the import's report and landing", () => {
  test("what was left behind is said, with what came in", () => {
    expect(importWarning({ imported: 4, skipped: 0, complete: true })).toBe("");
    expect(importWarning({ imported: 4, skipped: 2, complete: false })).toBe(
      "Imported 4 threads. 2 threads could not be imported.",
    );
    expect(importWarning({ imported: 0, skipped: 1, complete: false })).toBe("1 thread could not be imported.");
    expect(importWarning({ imported: 1, skipped: 0, complete: false })).toBe(
      "Imported 1 thread. Some thread history could not be imported.",
    );
    expect(importWarning({ imported: 0, skipped: 0, complete: false })).toBe("Could not import thread history.");
  });

  test("the page lands in the first picked project that got history, else the first finished", () => {
    const withHistory = new Map([["/w/b", "B"]]);
    const completed = new Map([
      ["/w/a", "A"],
      ["/w/b", "B"],
    ]);
    expect(landingProject(["/w/a", "/w/b"], withHistory, completed)).toBe("B");
    expect(landingProject(["/w/a", "/w/b"], new Map(), completed)).toBe("A");
    expect(landingProject(["/w/c"], withHistory, completed)).toBeUndefined();
  });
});

describe("WIN-27: New session without a project in view", () => {
  test("lists the projects with No project after the first, as T3 Code places it with nothing pinned", () => {
    const rows = newSessionEntries([
      { name: "web", path: "/w/web" },
      { name: "", path: "/w/api/" },
    ]);
    expect(rows.map((row) => [row.id, row.label, row.path])).toEqual([
      ["project:/w/web", "web", "/w/web"],
      [NO_PROJECT_ID, "No project", ""],
      ["project:/w/api/", "api", "/w/api/"],
    ]);
    expect(newSessionEntries([]).map((row) => row.id)).toEqual([NO_PROJECT_ID]);
  });
});

/** A star prompt session over fakes: storage, Agent's record, the GitHub CLI's answer, the idle wait and the toast. */
function starHarness(
  answers: { stored?: boolean | null; starred?: boolean | null; dismissWhileIdle?: boolean } = {},
  overrides: Partial<StarPromptDeps> = {},
) {
  const items = new Map<string, string>();
  const calls: string[] = [];
  let stored = answers.stored === undefined ? false : answers.stored;
  const deps: StarPromptDeps = {
    storage: { getItem: (key) => items.get(key) ?? null, setItem: (key, value) => void items.set(key, value) },
    storedDismissal: async () => {
      calls.push("stored");
      return stored;
    },
    starred: async () => {
      calls.push("check");
      return answers.starred === undefined ? false : answers.starred;
    },
    idle: async () => {
      calls.push("idle");
      if (answers.dismissWhileIdle) stored = true;
    },
    show: () => {
      calls.push("show");
      return true;
    },
    ...overrides,
  };
  const session = starPromptSession(deps);
  const send = async (times: number) => {
    for (let index = 0; index < times; index += 1) await session.recordPromptSent();
  };
  return { session, items, calls, send };
}

describe("WIN-40: the star prompt", () => {
  test("asks only after more than five prompts", () => {
    expect([5, 6].map(asksAfterPrompts)).toEqual([false, true]);
  });

  test("checks Agent's record and the star after the sixth prompt, waits for idle, then asks once per session", async () => {
    const star = starHarness();
    await star.send(5);
    expect(star.calls).toEqual([]);
    expect(star.items.get(STAR_SENT_KEY)).toBe("5");
    await star.send(1);
    expect(star.calls).toEqual(["stored", "check", "idle", "stored", "show"]);
    await star.send(3);
    expect(star.calls.filter((call) => call === "show")).toHaveLength(1);
    expect(star.session.wasShown()).toBe(true);
  });

  test("an account that starred Agent already is never asked, and the dismissal stays", async () => {
    const star = starHarness({ starred: true });
    await star.send(6);
    expect(star.calls).toEqual(["stored", "check"]);
    expect(star.items.get(STAR_DISMISSED_KEY)).toBe("true");
    await star.send(4);
    expect(star.calls).toEqual(["stored", "check"]);
  });

  test("a dismissal from another window, before or during the wait, keeps it from asking", async () => {
    const before = starHarness({ stored: true });
    await before.send(6);
    expect(before.calls).toEqual(["stored"]);
    expect(before.session.isDismissed()).toBe(true);

    const during = starHarness({ dismissWhileIdle: true });
    await during.send(6);
    expect(during.calls).toEqual(["stored", "check", "idle", "stored"]);
    expect(during.session.isDismissed()).toBe(true);
    expect(during.session.wasShown()).toBe(false);
  });

  test("when the star or the record cannot be read, or storage fails, it never asks", async () => {
    const unknown = starHarness({ starred: null });
    await unknown.send(6);
    expect(unknown.calls).toEqual(["stored", "check"]);
    expect(unknown.session.isDismissed()).toBe(false);

    const unreadable = starHarness({ stored: null });
    await unreadable.send(6);
    expect(unreadable.calls).toEqual(["stored"]);

    const broken = starHarness(
      {},
      {
        storage: {
          getItem: () => {
            throw new Error("denied");
          },
          setItem: () => undefined,
        },
      },
    );
    await broken.send(8);
    expect(broken.calls).toEqual([]);
    const none = starHarness({}, { storage: null });
    await none.send(8);
    expect(none.calls).toEqual([]);
  });

  test("a prompt with no window to show it in can ask on a later prompt", async () => {
    let mounted = false;
    const star = starHarness({}, { show: () => mounted });
    await star.send(6);
    expect(star.session.wasShown()).toBe(false);
    mounted = true;
    await star.send(1);
    expect(star.session.wasShown()).toBe(true);
  });
});
