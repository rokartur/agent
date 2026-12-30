// Usage reads real files: the Agent CLI's journals under `~/.agents/sessions`, its price catalog under
// `~/.agents/cache`, and the ADE session logs. Every test seeds those on a home of its own and drives the page, so a
// figure on screen is checked against the records that made it.
import type { Locator, Page } from "@playwright/test";
import { chmodSync, existsSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, type Launch, newHome, removeHome, seedIndex, seedSession, test as base } from "./app";

const H = 3_600_000;
const DAY = 24 * H;

/** Every home here is artificial: nothing in it comes from the machine's own agents or accounts. */
function usageHomeFixture(answered: "denied" | null) {
  // oxlint-disable-next-line no-empty-pattern
  return async ({}, use: (home: string) => Promise<void>) => {
    const home = newHome();
    mkdirSync(join(home, "project", "web"), { recursive: true });
    if (answered) writeAnswers(home, { claude: answered, codex: answered });
    try {
      await use(home);
    } finally {
      // A test may leave the sessions folder unreadable on purpose.
      try {
        chmodSync(journalDir(home), 0o755);
      } catch {
        // It was never made.
      }
      removeHome(home);
    }
  };
}

const test = base.extend<{ usageHome: string; askedHome: string }>({
  // The existing scenarios are about the page's own sources: the outside agents are answered "no" up front.
  usageHome: usageHomeFixture("denied"),
  // A home nobody has been asked about yet.
  askedHome: usageHomeFixture(null),
});

const accessFile = (home: string) => join(home, ".agents", "app", "usage-access.json");
function writeAnswers(home: string, answers: Record<string, "allowed" | "denied">) {
  mkdirSync(join(home, ".agents", "app"), { recursive: true });
  const agents = Object.fromEntries(Object.entries(answers).map(([agent, access]) => [agent, { access, at: 1 }]));
  writeFileSync(accessFile(home), JSON.stringify({ version: 1, agents }));
}

/** The app on `home` with the outside agents' folders pointed into it, whatever the machine's own variables say. */
const start = (launch: Launch, home: string) =>
  launch(home, { CLAUDE_CONFIG_DIR: join(home, ".claude"), CODEX_HOME: join(home, ".codex") });

const journalDir = (home: string) => join(home, ".agents", "sessions");
function journal(home: string, id: string, lines: unknown[]) {
  mkdirSync(journalDir(home), { recursive: true });
  writeFileSync(join(journalDir(home), `${id}.jsonl`), `${lines.map((line) => JSON.stringify(line)).join("\n")}\n`);
}
const header = (home: string, at: number, cwd = "project/web") => ({
  type: "session",
  id: "x",
  cwd: join(home, cwd),
  model: "claude-opus-5-5",
  timestamp: at,
});
const usage = (model: string, at: number, input: number, output: number, more: Record<string, unknown> = {}) => ({
  type: "usage",
  model,
  timestamp: at,
  input,
  output,
  cache_read: 0,
  cache_write: 0,
  ...more,
});
/** Prices in dollars per token, as the CLI's catalog holds them: input, output, cache read, cache write. */
function catalog(home: string, id: string, base: number[]) {
  mkdirSync(join(home, ".agents", "cache"), { recursive: true });
  writeFileSync(
    join(home, ".agents", "cache", "models.json"),
    JSON.stringify([
      {
        provider: "openrouter",
        id,
        name: id,
        context_window: 1,
        max_tokens: 1,
        accounts: [],
        price: { base, long_prompt: [] },
        async_tools: false,
        default_effort: null,
        efforts: [],
      },
    ]),
  );
}
const session = (home: string, id: string, updated: number, more: Record<string, unknown> = {}) => ({
  id,
  title: id,
  cwd: join(home, "project"),
  updated,
  // Never launch an installed provider for a test of the page: the fake agent answers nothing.
  command: [process.env.ADE_APP!, "--fake-agent"],
  ...more,
});

/**
 * Three providers, five replies, three sessions:
 *  - Claude: two replies of 100K input, 50K output, 200K cache reads on a catalog price: 2 × $1.44 = $2.88.
 *  - ChatGPT: one reply the provider billed at $0.50.
 *  - OpenRouter: one reply of a model no source prices: 3K input, 1K output, cost unknown.
 */
function seedUsage(home: string, now = Date.now()) {
  catalog(home, "anthropic/claude-opus-5.5", [4e-6, 20e-6, 0.2e-6, 5e-6]);
  const claude = { provider: "anthropic", account: "acct-secret-0001" };
  journal(home, "cli-a", [
    header(home, now - 3 * H),
    { type: "session_info", name: "Fix login" },
    usage("claude-opus-5-5", now - 3 * H, 100_000, 50_000, { ...claude, cache_read: 200_000 }),
    usage("claude-opus-5-5", now - 2 * H, 100_000, 50_000, { ...claude, cache_read: 200_000 }),
  ]);
  journal(home, "cli-b", [
    header(home, now - 2 * H),
    { type: "session_info", name: "Review" },
    usage("gpt-5.5", now - 90 * 60_000, 1_000, 1_000, { provider: "openai-codex", billed: 0.5 }),
  ]);
  journal(home, "cli-c", [
    header(home, now - H),
    usage("mystery-model", now - 30 * 60_000, 3_000, 1_000, { provider: "openrouter" }),
  ]);
  seedIndex(home, [
    session(home, "ade-a", now - 3 * H, { title: "Fix login", agent_session: "cli-a" }),
    session(home, "ade-b", now - H, { title: "Beta" }),
  ]);
  // A report an agent made in a session here: the only source of a subscription percent.
  seedSession(home, "ade-b", [
    {
      seq: 0,
      at: now - 20 * 60_000,
      event: {
        type: "limits",
        limits: {
          windows: [{ window: "5h", used: 42, resets_at: Math.floor((now + 2 * H) / 1000) }],
          credits: "$5",
          reached: false,
        },
      },
    },
  ]);
}

/**
 * The history Claude Code and Codex keep of their own, on artificial data: Claude Code two replies (18K tokens, $0.12 at
 * the catalog price of seedUsage), Codex one request (23K tokens, a model no catalog prices) that also wrote a limit
 * report of 25 percent. Every line holds a text the page must never show.
 */
function seedOutside(home: string, now = Date.now()) {
  const iso = (at: number) => new Date(at).toISOString();
  const claude = join(home, ".claude", "projects", "-work-shop");
  mkdirSync(claude, { recursive: true });
  const reply = (id: string, at: number, input: number, output: number) => ({
    type: "assistant",
    sessionId: "claude-s1",
    cwd: join(home, "project", "web"),
    requestId: id,
    timestamp: iso(at),
    message: {
      id,
      model: "claude-opus-5-5",
      content: [{ type: "text", text: "PRIVATE reply text" }],
      usage: { input_tokens: input, output_tokens: output, cache_read_input_tokens: 0, cache_creation_input_tokens: 0 },
    },
  });
  writeFileSync(
    join(claude, "claude-s1.jsonl"),
    [reply("m1", now - 2 * H, 10_000, 2_000), reply("m2", now - H, 5_000, 1_000)]
      .map((line) => `${JSON.stringify(line)}\n`)
      .join(""),
  );
  const codex = join(home, ".codex", "sessions", "2026", "12", "20");
  mkdirSync(codex, { recursive: true });
  const usageOf = (input: number, cached: number, output: number) => ({
    input_tokens: input,
    cached_input_tokens: cached,
    output_tokens: output,
    reasoning_output_tokens: 0,
    total_tokens: input + output,
  });
  const lines = [
    {
      timestamp: iso(now - 3 * H),
      type: "session_meta",
      payload: { id: "codex-s1", cwd: join(home, "project", "web"), instructions: "PRIVATE instructions" },
    },
    { timestamp: iso(now - 3 * H + 1000), type: "turn_context", payload: { model: "gpt-5.5-codex" } },
    {
      timestamp: iso(now - 2 * H),
      type: "event_msg",
      payload: {
        type: "token_count",
        info: { last_token_usage: usageOf(20_000, 8_000, 3_000), total_token_usage: usageOf(20_000, 8_000, 3_000) },
        rate_limits: {
          primary: { used_percent: 25, window_minutes: 300, resets_at: Math.floor((now + 2 * H) / 1000) },
          secondary: { used_percent: 8, window_minutes: 10_080, resets_at: Math.floor((now + 3 * DAY) / 1000) },
        },
      },
    },
  ];
  writeFileSync(join(codex, "rollout-codex-s1.jsonl"), lines.map((line) => `${JSON.stringify(line)}\n`).join(""));
}

async function open(page: Page) {
  await page.getByRole("button", { name: "Usage", exact: true }).click();
  const usagePage = page.getByRole("region", { name: "Usage", exact: true });
  await expect(usagePage).toBeVisible();
  return usagePage;
}

test("the commands return only aggregates and refuse malformed windows", async ({ launch, usageHome: home }) => {
  seedUsage(home);
  const app = await start(launch, home);
  const now = Date.now();
  const edges = [now - DAY, now - DAY / 2, now + H];
  const summary = (await invoke(app.page, "usage_summary", { input: { edges } })) as {
    buckets: { index: number; provider: string }[];
    sources: { kind: string; status: string }[];
    sessions: { id: string; title: string }[];
  };
  expect(summary.sources.map((source) => [source.kind, source.status])).toEqual([
    ["agent_cli", "ok"],
    ["ade_sessions", "ok"],
    ["claude_code", "off"],
    ["codex_cli", "off"],
  ]);
  expect(summary.buckets.every((bucket) => bucket.index >= 0 && bucket.index < 2)).toBe(true);
  expect(summary.sessions.map((row) => row.title).sort()).toEqual(["Fix login", "Review", "Session cli-c"].sort());
  const text = JSON.stringify(summary) + JSON.stringify(await invoke(app.page, "usage_limits"));
  // No account id, no folder path of the user's, no message text leaves Rust.
  expect(text).not.toContain("acct-secret");
  expect(text).not.toContain(home);

  for (const bad of [[1], [], [5, 5], [10, 5], [0, 401 * DAY]]) {
    const refusal = await invoke(app.page, "usage_summary", { input: { edges: bad } }).then(
      () => "accepted",
      (error: unknown) => String(error),
    );
    expect(refusal).toContain("Nothing was read");
  }
  await app.quit();
});

type Scope = Page | Locator;
const question = (scope: Scope) => scope.getByRole("region", { name: "Show agent usage?" });
const allowSwitch = (scope: Scope, name: string) => scope.getByRole("switch", { name, exact: true });

test("asks before reading Claude Code and Codex, and opens none of their history until it is answered", async ({
  launch,
  askedHome: home,
}) => {
  seedUsage(home);
  seedOutside(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  await expect(question(app.page)).toBeVisible();
  await expect(app.page.getByRole("heading", { name: "Show agent usage?" })).toBeVisible();
  await expect(app.page.getByText(/never from its sign-in/)).toBeVisible();
  for (const name of ["Claude Code", "Codex"]) {
    await expect(allowSwitch(question(app.page), name)).toBeChecked();
  }
  await expect(app.page.getByText("Session history. Its sign-in is never read.").first()).toBeVisible();
  // The question stands in place of the figures, and nothing is read or recorded while it waits.
  await expect(page.getByRole("article")).toHaveCount(0);
  expect(await page.innerText()).not.toMatch(/PRIVATE|gpt-5\.5-codex/);
  expect(existsSync(accessFile(home))).toBe(false);
  // Rust holds the line itself: even a read asked for directly leaves the folders closed, with the files in place.
  const now = Date.now();
  const summary = (await invoke(app.page, "usage_summary", { input: { edges: [now - DAY, now + H] } })) as {
    buckets: { provider: string }[];
    sources: { kind: string; status: string; scanned_files: number }[];
  };
  expect(summary.buckets.map((bucket) => bucket.provider).sort()).not.toContain("claude");
  expect(summary.buckets.map((bucket) => bucket.provider)).not.toContain("codex");
  expect(summary.sources.filter((source) => source.kind === "claude_code" || source.kind === "codex_cli")).toEqual(
    [
      { kind: "claude_code", status: "off", scanned_files: 0 },
      { kind: "codex_cli", status: "off", scanned_files: 0 },
    ].map((expected) => expect.objectContaining(expected)),
  );
  // Closing without an answer asks again next time.
  await app.page.keyboard.press("Escape");
  await expect(page).toBeHidden();
  await open(app.page);
  await expect(question(app.page)).toBeVisible();
  await app.quit();
});
