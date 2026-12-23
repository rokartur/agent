// What the providers page and the limit banner compute from the window's answers, without rendering.
import { describe, expect, test } from "vitest";
import type { SessionReply_Serialize } from "./bindings";
import {
  ACTIONS_LISTED,
  accountLabel,
  authText,
  bannerShows,
  cliAccounts,
  cliModels,
  commandLines,
  confirmLines,
  diagnostics,
  effortsText,
  failureText,
  formatChecked,
  formatReset,
  limitTone,
  listedActions,
  methodLabel,
  moveIndex,
  outcomeText,
  promptLine,
  providerAgents,
  resendFailed,
  rowStatus,
  sessionLink,
  shownAccount,
  sourceLabel,
  suggestionText,
  usedPercent,
  windowName,
  type FailoverOutcome,
  type FailoverPolicy,
  type ProviderEntry,
  type ProviderStatus,
  type ProvidersView,
  type Resend,
  type SessionLimits,
} from "./providers";

const NOW = Date.UTC(2026, 11, 20, 12, 0, 0);
const SECONDS = NOW / 1000;

function entry(patch: Partial<ProviderEntry> = {}): ProviderEntry {
  return {
    id: "codex",
    name: "Codex",
    t3: "codex",
    custom: false,
    run: "codex",
    command: ["codex", "app-server"],
    runs: ["codex", "app-server"],
    program: "codex",
    path: "~/.local/bin/codex",
    install: "npm install -g @openai/codex",
    enabled: true,
    accounts_supported: true,
    accounts: ["work", "personal"],
    default_account: "work",
    can_login: true,
    can_logout: true,
    login_methods: ["device"],
    models: "codex",
    env: [],
    note: "",
    ...patch,
  };
}

function status(patch: Partial<ProviderStatus> = {}): ProviderStatus {
  return {
    id: "codex",
    account: "work",
    checked_at: NOW - 3 * 60_000,
    health: "ready",
    headline: "Signed in as dev@example.test · Pro",
    version: "0.179.0",
    auth: { state: "signed_in", method: "ChatGPT", email: "dev@example.test", plan: "Pro" },
    models: [],
    limits: null,
    steps: [],
    ...patch,
  };
}

const policy: FailoverPolicy = { mode: "ask", when_all_limited: "wait", resume: false, fallback: "" };

function limits(patch: Partial<SessionLimits> = {}): SessionLimits {
  return {
    session: "s1",
    agent: "Codex",
    account: "work",
    agent_cli: false,
    slash_commands: false,
    accounts_supported: true,
    chatgpt: false,
    limits: { windows: [{ window: "5h", used: 100, resets_at: SECONDS + 2 * 3600 }], credits: "", reached: true },
    seq: 7,
    resets_at: SECONDS + 2 * 3600,
    running: false,
    accounts: [
      { name: "work", current: true, limits: null, limited: true, resets_at: SECONDS + 2 * 3600 },
      { name: "personal", current: false, limits: null, limited: false, resets_at: 0 },
    ],
    policy,
    suggestion: { type: "switch_account", account: "personal" },
    ...patch,
  };
}

function stopped(patch: Partial<Resend> = {}): Resend {
  return { text: "go on", attachments: [], actions: [], draft: false, ...patch };
}

function reply(choices: { label: string; command: string }[], text = ""): SessionReply_Serialize {
  return {
    text,
    choices: choices.map((choice) => ({ ...choice, remove: null })),
    copy: null,
    draft: null,
    started: false,
    reloading: false,
    panel: null,
    document: null,
    session: null,
    cwd: null,
    host: null,
  };
}

describe("limit windows", () => {
  test("a window is named as the agents name it", () => {
    expect(windowName("5h")).toBe("5-hour window");
    expect(windowName("7d")).toBe("7-day window");
    expect(windowName("45m")).toBe("45-minute window");
    expect(windowName("weekly")).toBe("weekly window");
    expect(windowName("")).toBe("Window");
  });

  test("a reset is said from now, and an unknown one not at all", () => {
    expect(formatReset(0, NOW)).toBe("");
    expect(formatReset(SECONDS - 60, NOW)).toBe("resets now");
    expect(formatReset(SECONDS + 30 * 60, NOW)).toBe("resets in 30 min");
    expect(formatReset(SECONDS + 2 * 3600 + 5 * 60, NOW)).toBe("resets in 2 h 5 min");
    expect(formatReset(SECONDS + 3 * 3600, NOW)).toBe("resets in 3 h");
    expect(formatReset(SECONDS + 50 * 3600, NOW)).toBe("resets in 2 d 2 h");
  });

  test("the used percent is whole and stays between 0 and 100, a NaN the JSON nulled included", () => {
    expect(usedPercent({ window: "5h", used: 41.5, resets_at: 0 })).toBe(42);
    expect(usedPercent({ window: "5h", used: 104.6, resets_at: 0 })).toBe(100);
    expect(usedPercent({ window: "5h", used: -3, resets_at: 0 })).toBe(0);
    expect(usedPercent({ window: "5h", used: null, resets_at: 0 })).toBe(0);
    expect([limitTone(10), limitTone(80), limitTone(100)]).toEqual(["neutral", "warning", "danger"]);
  });
});

describe("the list", () => {
  test("a row says what settings and PATH know before any check, then the check", () => {
    expect(rowStatus(entry({ enabled: false }), status())).toEqual({ text: "Turned off", health: "disabled" });
    expect(rowStatus(entry({ path: null }), undefined)).toEqual({ text: "Not installed", health: "missing" });
    expect(rowStatus(entry(), undefined)).toEqual({ text: "Checking…", health: "unknown" });
    expect(rowStatus(entry(), undefined, "Codex did not answer within 20 s.")).toEqual({
      text: "Codex did not answer within 20 s.",
      health: "error",
    });
    expect(rowStatus(entry(), status())).toEqual({ text: "Signed in as dev@example.test · Pro", health: "ready" });
  });

  test("the agents a session can start are those on and installed, as the agent picker lists them", () => {
    const view: ProvidersView = {
      providers: [
        entry(),
        entry({ id: "kiro", name: "Kiro", enabled: false }),
        entry({ id: "fx", name: "fx", path: null }),
      ],
      failover: policy,
      providers_locked: false,
      agents_locked: false,
      max_mode: "",
    };
    expect(providerAgents(view)).toEqual([{ name: "Codex", command: ["codex", "app-server"] }]);
    const local = entry({
      name: "Local",
      id: "custom:Local",
      command: ["acp"],
      enabled: false,
      project_enabled: { "/work": true },
    });
    const enabled = entry({ project_enabled: { "/work": false } });
    expect(providerAgents({ ...view, providers: [local, enabled] }, "/work")).toEqual([
      { name: "Local", command: ["acp"] },
    ]);
    expect(providerAgents({ ...view, providers: [local, enabled] }, "/else")).toEqual([
      { name: "Codex", command: ["codex", "app-server"] },
    ]);
  });

  test("arrows, Home and End move within the list and other keys do nothing", () => {
    expect(moveIndex("ArrowDown", 0, 3)).toBe(1);
    expect(moveIndex("ArrowDown", 2, 3)).toBe(2);
    expect(moveIndex("ArrowUp", 0, 3)).toBe(0);
    expect(moveIndex("Home", 2, 3)).toBe(0);
    expect(moveIndex("End", 0, 3)).toBe(2);
    expect(moveIndex("a", 0, 3)).toBeNull();
    expect(moveIndex("ArrowDown", 0, 0)).toBeNull();
  });
});

describe("a provider", () => {
  test("the shown account is the picked one while it is listed, else the default", () => {
    expect(shownAccount(entry(), undefined)).toBe("work");
    expect(shownAccount(entry(), "personal")).toBe("personal");
    expect(shownAccount(entry(), "")).toBe("");
    expect(shownAccount(entry(), "removed")).toBe("work");
    expect(accountLabel("")).toBe("Default login");
  });

  test("a sign-in is said from what the probe found, never more", () => {
    expect(authText(undefined)).toBe("Not checked yet");
    expect(authText(status().auth)).toBe("Signed in as dev@example.test · Pro");
    expect(authText({ state: "signed_in", method: "API key", email: "", plan: "" })).toBe("Signed in with API key");
    expect(authText({ state: "signed_out", method: "", email: "", plan: "" })).toBe("Not signed in");
    expect(authText({ state: "unknown", method: "", email: "", plan: "" })).toContain("does not say");
    expect(methodLabel("device")).toBe("Sign in with a device code");
    expect(methodLabel("console")).toBe("Sign in with the Anthropic Console");
  });

  test("a variable shows where its value comes from, and a plain secret is flagged", () => {
    expect(sourceLabel({ name: "ANTHROPIC_API_KEY", source: "keychain", secret: true })).toBe("Keychain");
    expect(sourceLabel({ name: "OPENAI_API_KEY", source: "1password", secret: true })).toBe("1Password");
    expect(sourceLabel({ name: "HTTP_PROXY", source: "value", secret: false })).toBe("Value");
    expect(sourceLabel({ name: "LEGACY_TOKEN", source: "value", secret: true })).toContain("Keychain");
  });

  test("a model's efforts mark the default", () => {
    const model = { id: "gpt-5.5", name: "GPT-5.5", description: "", default: true, efforts: [], default_effort: "" };
    expect(effortsText(model)).toBe("");
    expect(effortsText({ ...model, efforts: ["low", "medium", "high"], default_effort: "medium" })).toBe(
      "Reasoning: low, medium (default), high",
    );
  });

  test("a local ACP command takes its arguments a line each, as written", () => {
    const command = commandLines(" dsh ", "--profile\r\nwork space\n\nacp\n");
    expect(command).toEqual(["dsh", "--profile", "work space", "acp"]);
    expect(commandLines("devin", "")).toEqual(["devin"]);
  });

  test("diagnostics hold what the window found and no variable's value", () => {
    const text = diagnostics(
      entry({ env: [{ name: "ANTHROPIC_API_KEY", source: "keychain", secret: true }] }),
      status({
        steps: [
          { name: "Program", ok: true, detail: "~/.local/bin/codex" },
          { name: "Start", ok: false, detail: "codex app-server exited with 1: [secret]" },
        ],
      }),
    );
    expect(text).toContain("Codex (codex, T3 codex)");
    expect(text).toContain("Program: ~/.local/bin/codex");
    expect(text).toContain("Account: work");
    expect(text).toContain("ok   Program: ~/.local/bin/codex");
    expect(text).toContain("fail Start: codex app-server exited with 1: [secret]");
    expect(text).not.toContain("ANTHROPIC_API_KEY");
    expect(diagnostics(entry({ path: null }), undefined)).toContain("codex is not on PATH");
    expect(formatChecked(NOW - 3 * 60_000, NOW)).toBe("checked 3 min ago");
    expect(formatChecked(NOW - 10_000, NOW)).toBe("checked just now");
  });
});

describe("Agent CLI's panels", () => {
  test("/account's choices become accounts, the current one marked", () => {
    const accounts = cliAccounts(
      reply([
        { label: "✓ openai · work · working", command: '/account ["openai","work"]' },
        { label: "anthropic · personal · limited", command: '/account ["anthropic","personal"]' },
        { label: "Add an account", command: "/login" },
        { label: "broken", command: "/account [nope" },
      ]),
    );
    expect(accounts).toEqual([
      { provider: "openai", name: "work", state: "working", current: true, command: '/account ["openai","work"]' },
      {
        provider: "anthropic",
        name: "personal",
        state: "limited",
        current: false,
        command: '/account ["anthropic","personal"]',
      },
    ]);
  });

  test("/model's choices are the models to pick", () => {
    const choices = [
      { label: "gpt-5.5", command: "/model set gpt-5.5" },
      { label: "Add a provider", command: "/login" },
    ];
    expect(cliModels(reply(choices))).toEqual([{ label: "gpt-5.5", command: "/model set gpt-5.5", remove: null }]);
  });
});

describe("the banner", () => {
  test("it shows for a reached limit until that record is dismissed", () => {
    expect(bannerShows(undefined, 0)).toBe(false);
    expect(bannerShows(limits(), 0)).toBe(true);
    expect(bannerShows(limits(), 7)).toBe(false);
    expect(bannerShows(limits({ seq: 8 }), 7)).toBe(true);
    expect(bannerShows(limits({ limits: { windows: [], credits: "", reached: false } }), 0)).toBe(false);
    expect(bannerShows(limits({ limits: null, seq: 0 }), 0)).toBe(false);
  });

  test("it words what the failover offers and what it did", () => {
    expect(suggestionText({ type: "switch_account", account: "" }, NOW)).toBe("Switch to Default login");
    expect(suggestionText({ type: "switch_agent", name: "Claude Code", command: ["claude"] }, NOW)).toBe(
      "Switch to Claude Code",
    );
    const waiting = suggestionText({ type: "wait", until: SECONDS + 600 }, NOW);
    expect(waiting).toBe("Every account is limited: resets in 10 min");
    expect(suggestionText({ type: "none" }, NOW)).toBe("");
    const moved: FailoverOutcome = {
      done: { type: "switched_account", from: "work", to: "personal" },
      resend: null,
      confirm: null,
      limits: limits(),
    };
    const there = "Moved to personal: the next prompt runs there.";
    expect(outcomeText(moved)).toBe(there);
    const resent = outcomeText({ ...moved, resend: stopped() });
    expect(resent).toBe(`${there} Sending the prompt the limit stopped once more.`);
    const confirmed = outcomeText({ ...moved, confirm: stopped({ actions: ["cargo test"] }) });
    expect(confirmed).toBe(`${there} The prompt the limit stopped goes once more only if you confirm it.`);
    const fallback: FailoverOutcome = { ...moved, done: { type: "switched_agent", name: "Claude Code" } };
    expect(outcomeText({ ...fallback, confirm: stopped({ draft: true }) })).toContain("only if you confirm it");
    const stayed: FailoverOutcome = {
      done: { type: "nothing", reason: "A turn is running." },
      resend: null,
      confirm: null,
      limits: limits(),
    };
    expect(outcomeText(stayed)).toBe("A turn is running.");
  });

  test("a stopped prompt that acted or meets a new draft says why it waits and lists what may happen twice", () => {
    expect(confirmLines(stopped())).toEqual([]);
    expect(confirmLines(stopped({ actions: ["cargo test"] }))).toEqual([
      "Its turn already did this before the limit stopped it, and sending it again may do it twice:",
    ]);
    expect(confirmLines(stopped({ draft: true }))).toEqual([
      "A new draft waits in the composer. Sending this prompt leaves it as it is.",
    ]);
    expect(confirmLines(stopped({ actions: ["cargo test"], draft: true }))).toHaveLength(2);
    const many = ["a", "b", "c", "d", "e", "f"];
    expect(listedActions(many)).toEqual(["a", "b", "c", "d", "and 2 more"]);
    expect(listedActions(many.slice(0, ACTIONS_LISTED))).toEqual(["a", "b", "c", "d"]);
    expect(listedActions([])).toEqual([]);
  });

  test("the stopped prompt is quoted by its first line, or by what it attached", () => {
    expect(promptLine(stopped({ text: "\n  fix the build \nthen push" }))).toBe("fix the build");
    expect(promptLine(stopped({ text: " ", attachments: ["/blobs/a.png"] }))).toBe("One attachment");
    expect(promptLine(stopped({ text: "", attachments: ["/blobs/a.png", "/blobs/b.png"] }))).toBe("2 attachments");
  });

  test("a send the window refused says why, once, and that nothing runs twice", () => {
    const after = "It is not retried, so nothing runs twice, and your draft stays as it is.";
    const busy = "A turn is running. Your draft is unchanged.";
    expect(resendFailed(busy)).toBe(`${busy} ${after}`);
    expect(resendFailed(new Error("no session s1"))).toBe(`no session s1. ${after}`);
    expect(resendFailed("  ")).toBe(`The window refused it. ${after}`);
    expect(failureText(new Error("gone"))).toBe("gone");
    expect(failureText("refused")).toBe("refused");
  });

  test("a session's link says whether its CLI takes slash commands", () => {
    expect(sessionLink(undefined)).toBeNull();
    expect(sessionLink(limits({ agent_cli: true, slash_commands: true, running: true }))).toEqual({
      id: "s1",
      agent: "Codex",
      account: "work",
      agentCli: true,
      slashCommands: true,
      running: true,
    });
  });
});
