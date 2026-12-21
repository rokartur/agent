import { paintedTheme } from "./theme";
// Usage reads real files: the Agent CLI's journals under `~/.agents/sessions`, its price catalog under
// `~/.agents/cache`, and the ADE session logs. Every test seeds those on a home of its own and drives the page, so a
// figure on screen is checked against the records that made it.
import AxeBuilder from "@axe-core/playwright";
import type { Locator, Page } from "@playwright/test";
import { chmodSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, seedSession, test as base, type Launch } from "./app";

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
      rmSync(home, { recursive: true, force: true, maxRetries: 5 });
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
const answers = (home: string) =>
  JSON.parse(readFileSync(accessFile(home), "utf8")).agents as Record<string, { access: string }>;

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
const pick = (scope: Locator, group: string, name: string) =>
  scope.getByRole("group", { name: group, exact: true }).getByRole("button", { name, exact: true });
async function choose(scope: Locator, name: "Cost" | "Tokens" | "Limits") {
  await pick(scope, "Show", name).click();
  await expect(pick(scope, "Show", name)).toHaveAttribute("aria-pressed", "true");
}

test("Cost shows the totals of the journals, with an unpriced model kept apart", async ({
  launch,
  usageHome: home,
}) => {
  seedUsage(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Cost");

  // $2.88 priced + $0.50 billed; one reply has no price, so the total is a floor and says so.
  await expect(page.getByLabel("Cost ≥ $3.38")).toBeVisible();
  await expect(page.getByText("3 sessions · 4 requests")).toBeVisible();
  await expect(page.getByText(/4K tokens \(<1%\) have no price, so their cost is unknown, not zero\./)).toBeVisible();

  const providers = page.getByRole("list", { name: "Cost by provider" });
  await expect(providers.getByRole("listitem")).toHaveCount(3);
  await expect(providers.getByRole("listitem").filter({ hasText: "Claude" })).toContainText("$2.88");
  await expect(providers.getByRole("listitem").filter({ hasText: "ChatGPT" })).toContainText("$0.50");
  await expect(providers.getByRole("listitem").filter({ hasText: "Openrouter" })).toContainText("Unpriced");

  const dl = page.locator("dl[aria-label='Totals']");
  await expect(dl).toContainText("Input204K");
  await expect(dl).toContainText("Cached input400K");
  await expect(dl).toContainText("Cache writes0");
  await expect(dl).toContainText("Output102K");
  // 400K cache reads at the difference between the input and cache read price: 4e-6 - 0.2e-6 per token.
  await expect(dl).toContainText("Cache savings$1.52");

  const models = page.getByRole("table", { name: "Usage by model" });
  await expect(models.getByRole("row", { name: /claude-opus-5-5/ })).toContainText("$2.88");
  await expect(models.getByRole("row", { name: /gpt-5\.5/ })).toContainText("$0.50");
  await expect(models.getByRole("row", { name: /mystery-model/ })).toContainText("Unpriced");

  await choose(page, "Tokens");
  await expect(page.getByLabel("Tokens 706K")).toBeVisible();
  await expect(page.getByRole("list", { name: "Tokens by provider" })).toContainText("Claude");
  await app.quit();
});

test("a price set for an unpriced model counts that model only, and persists", async ({ launch, usageHome: home }) => {
  seedUsage(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Cost");
  await page.getByRole("button", { name: "Set a price" }).click();
  const dialog = app.page.getByRole("dialog");
  await expect(dialog).toContainText("mystery-model");

  // Nothing is saved from a field that is not a price.
  await dialog.getByLabel("Input").fill("ten");
  await dialog.getByRole("button", { name: "Save price" }).click();
  await expect(dialog.getByText(/needs a price in dollars per million tokens/)).toBeVisible();

  for (const [label, value] of [
    ["Input", "10"],
    ["Output", "30"],
    ["Cache read", "0"],
    ["Cache write", "0"],
  ] as const) {
    await dialog.getByLabel(label).fill(value);
  }
  await dialog.getByRole("button", { name: "Save price" }).click();
  await expect(dialog).toBeHidden();
  // 3K input at $10 and 1K output at $30 per million: $0.06 on top of $3.38, no longer a floor.
  await expect(page.getByLabel("Cost $3.44")).toBeVisible();
  await expect(page.getByText(/have no price/)).toBeHidden();
  const stored = await app.page.evaluate(() => localStorage.getItem("ade:usage-prices:v1"));
  expect(JSON.parse(stored!)["mystery-model"]).toMatchObject({ input: 10, output: 30 });
  await app.quit();
});

test("hiding a provider removes it from the totals, and the choice is kept", async ({ launch, usageHome: home }) => {
  seedUsage(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Cost");
  await page.getByRole("button", { name: /^Providers, 3 of 3 shown/ }).click();
  await app.page.getByRole("checkbox", { name: /Claude/ }).click();
  await app.page.keyboard.press("Escape");
  await expect(page.getByLabel("Cost ≥ $0.50")).toBeVisible();
  await expect(page.getByRole("list", { name: "Cost by provider" }).getByRole("listitem")).toHaveCount(2);
  expect(await app.page.evaluate(() => localStorage.getItem("ade:usage:v1"))).toContain(
    '"hiddenProviders":["anthropic"]',
  );
  await app.quit();
});

test("Limits shows what an agent reported with when, and CLI accounts only by a masked tag", async ({
  launch,
  usageHome: home,
}) => {
  seedUsage(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Limits");

  const reported = page.getByRole("article").filter({ hasText: "Reported" });
  await expect(reported).toHaveCount(1);
  await expect(reported).toContainText("42% used");
  await expect(reported).toContainText("Credits: $5");
  await expect(reported.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "42");
  await expect(reported).toContainText(/Resets in 1h/);
  await expect(reported.getByRole("button", { name: "Open Beta" })).toBeVisible();

  const accounts = page.getByRole("region", { name: "Agent CLI accounts" });
  await expect(accounts).toContainText("…0001");
  expect(await page.innerText()).not.toContain("acct-secret");
  await app.quit();
});

test("the keyboard picks the view and the period, refreshes, and closes", async ({ launch, usageHome: home }) => {
  seedUsage(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  // The default view is Limits, as in T3.
  await expect(pick(page, "Show", "Limits")).toHaveAttribute("aria-pressed", "true");
  await app.page.keyboard.press("1");
  await expect(pick(page, "Show", "Cost")).toHaveAttribute("aria-pressed", "true");
  await expect(pick(page, "Period", "30 days")).toHaveAttribute("aria-pressed", "true");
  await app.page.keyboard.press("]");
  await expect(pick(page, "Period", "90 days")).toHaveAttribute("aria-pressed", "true");
  await app.page.keyboard.press("[");
  await app.page.keyboard.press("[");
  await expect(pick(page, "Period", "7 days")).toHaveAttribute("aria-pressed", "true");
  await app.page.keyboard.press("2");
  await expect(pick(page, "Show", "Tokens")).toHaveAttribute("aria-pressed", "true");
  await app.page.keyboard.press("r");
  await expect(page.getByLabel("Tokens 706K")).toBeVisible();
  // Past 24 hours has 24 hourly columns, each one a button of the chart.
  await pick(page, "Period", "Past 24h").click();
  await expect(page.getByRole("group", { name: /^Tokens per hour, 24 hours$/ }).getByRole("button")).toHaveCount(24);
  await app.page.keyboard.press("3");
  await expect(page.getByRole("group", { name: "Period", exact: true })).toBeHidden();
  // T3 Code's letters pick the same views.
  await app.page.keyboard.press("c");
  await expect(pick(page, "Show", "Cost")).toHaveAttribute("aria-pressed", "true");
  await app.page.keyboard.press("t");
  await expect(pick(page, "Show", "Tokens")).toHaveAttribute("aria-pressed", "true");
  await app.page.keyboard.press("l");
  await expect(pick(page, "Show", "Limits")).toHaveAttribute("aria-pressed", "true");
  await app.page.keyboard.press("Escape");
  await expect(page).toBeHidden();
  await app.quit();
});

test("a session row opens its session, and a CLI-only session says why it cannot", async ({
  launch,
  usageHome: home,
}) => {
  seedUsage(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Cost");
  await page
    .getByRole("group", { name: "Break down by" })
    .getByRole("button", { name: "Session", exact: true })
    .click();
  const sessions = page.getByRole("table", { name: "Usage by session" });
  await expect(sessions.getByRole("row")).toHaveCount(4);
  await expect(sessions.getByRole("row", { name: /Review/ })).toContainText("$0.50");
  const cliOnly = sessions.getByRole("row", { name: /Review/ }).getByRole("button");
  await expect(cliOnly).toBeDisabled();
  await sessions
    .getByRole("row", { name: /Fix login/ })
    .getByRole("button")
    .click();
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "ade-a");
  await app.quit();
});

test("a model's dialog shows its own figures", async ({ launch, usageHome: home }) => {
  seedUsage(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Cost");
  await page
    .getByRole("table", { name: "Usage by model" })
    .getByRole("row", { name: /claude-opus-5-5/ })
    .getByRole("button")
    .click();
  const dialog = app.page.getByRole("dialog");
  await expect(dialog).toContainText("claude-opus-5-5");
  await expect(dialog).toContainText("$2.88");
  await expect(dialog).toContainText("Cache hit rate");
  await app.page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  // Escape closed the dialog, not the page behind it.
  await expect(page).toBeVisible();
  await app.quit();
});

test("a narrow window swaps the segmented controls for selects and does not scroll sideways", async ({
  launch,
  usageHome: home,
}) => {
  seedUsage(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Cost");
  await app.page.setViewportSize({ width: 420, height: 800 });
  await expect(page.getByRole("group", { name: "Show", exact: true })).toBeHidden();
  await expect(page.getByRole("button", { name: "Refresh" })).toBeVisible();
  await expect(page.getByLabel("Cost ≥ $3.38")).toBeVisible();
  const overflow = await page.evaluate((node) => node.scrollWidth - node.clientWidth);
  expect(overflow).toBeLessThanOrEqual(0);
  await app.page.setViewportSize({ width: 1200, height: 800 });
  await expect(page.getByRole("group", { name: "Show", exact: true })).toBeVisible();
  await app.quit();
});

test("hundreds of sessions are listed through a virtual table, capped and counted", async ({
  launch,
  usageHome: home,
}) => {
  const now = Date.now();
  for (let n = 0; n < 620; n++) {
    journal(home, `s${String(n).padStart(4, "0")}`, [
      header(home, now - 2 * H),
      usage("m", now - H, n + 1, 1, { provider: "anthropic", billed: (n + 1) / 100 }),
    ]);
  }
  seedIndex(home, [session(home, "ade-a", now)]);
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Cost");
  await page
    .getByRole("group", { name: "Break down by" })
    .getByRole("button", { name: "Session", exact: true })
    .click();
  const sessions = page.getByRole("table", { name: "Usage by session" });
  await expect(sessions).toHaveAttribute("aria-rowcount", "501");
  expect(await sessions.getByRole("row").count()).toBeLessThan(60);
  await expect(page.getByText(/Showing 500 of 620 sessions/)).toBeVisible();
  // The totals count every journal, not only the rows shown.
  await expect(page.getByText("620 sessions · 620 requests")).toBeVisible();
  await app.quit();
});

test("an unreadable journal folder is said, not shown as no usage", async ({ launch, usageHome: home }) => {
  seedUsage(home);
  chmodSync(journalDir(home), 0o000);
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Cost");
  await expect(page.getByText(/Cannot read the Agent CLI sessions folder/)).toBeVisible();
  await expect(page.getByText(/Nothing was changed\. Check its permissions, then refresh\./)).toBeVisible();
  // The folder is back: Refresh reads it again.
  chmodSync(journalDir(home), 0o755);
  await page.getByRole("button", { name: "Refresh" }).click();
  await expect(page.getByLabel("Cost ≥ $3.38")).toBeVisible();
  await app.quit();
});

test("a home with no sessions shows an empty state that names the source", async ({ launch, usageHome: home }) => {
  seedIndex(home, [session(home, "ade-a", Date.now())]);
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Cost");
  await expect(page.getByText("No usage in this period")).toBeVisible();
  await expect(page.getByText(/no sessions folder on this computer yet/)).toBeVisible();
  await choose(page, "Limits");
  await expect(page.getByText("No limits reported yet")).toBeVisible();
  await app.quit();
});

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

test("Usage has no serious accessibility violations in light and dark", async ({ launch, usageHome: home }) => {
  seedUsage(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  for (const metric of ["Cost", "Limits"] as const) {
    await choose(page, metric);
    for (const colorScheme of ["light", "dark"] as const) {
      await paintedTheme(app.page, colorScheme);
      const { violations } = await new AxeBuilder({ page: app.page })
        .include('section[aria-label="Usage"]')
        .setLegacyMode()
        .analyze();
      expect(violations.filter(({ impact }) => impact === "serious" || impact === "critical")).toEqual([]);
    }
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

test("Allow reads the agents left on, and the answer is kept after a restart", async ({ launch, askedHome: home }) => {
  seedUsage(home);
  seedOutside(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  await allowSwitch(question(app.page), "Codex").click();
  await expect(allowSwitch(question(app.page), "Codex")).not.toBeChecked();
  await app.page.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(question(app.page)).toBeHidden();
  expect(answers(home)).toMatchObject({ claude: { access: "allowed" }, codex: { access: "denied" } });

  await choose(page, "Tokens");
  // 706K from the CLI and this window, and 18K from Claude Code's own history: Codex stays closed.
  await expect(page.getByLabel("Tokens 724K")).toBeVisible();
  const providers = page.getByRole("list", { name: "Tokens by provider" });
  await expect(providers.getByRole("listitem").filter({ hasText: "Claude Code" })).toContainText("18K");
  await expect(providers).not.toContainText("Codex");
  await choose(page, "Cost");
  // $3.38 and the $0.12 Claude Code's replies cost at the catalog price.
  await expect(page.getByLabel("Cost ≥ $3.50")).toBeVisible();
  await expect(page.getByText(/Codex is off, so its own history was not opened/)).toBeVisible();
  await expect(page.getByRole("table", { name: "Usage by model" })).not.toContainText("gpt-5.5-codex");
  await app.quit();

  const again = await start(launch, home);
  await open(again.page);
  await expect(question(again.page)).toBeHidden();
  await choose(again.page.getByRole("region", { name: "Usage", exact: true }), "Tokens");
  await expect(again.page.getByLabel("Tokens 724K")).toBeVisible();
  await again.quit();
});

test("Don't allow answers no for every agent, keeps the page's own figures and says what is off", async ({
  launch,
  askedHome: home,
}) => {
  seedUsage(home);
  seedOutside(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  await app.page.getByRole("button", { name: "Don't allow", exact: true }).click();
  await expect(question(app.page)).toBeHidden();
  expect(answers(home)).toMatchObject({ claude: { access: "denied" }, codex: { access: "denied" } });
  await choose(page, "Tokens");
  await expect(page.getByLabel("Tokens 706K")).toBeVisible();
  await expect(page.getByText(/Claude Code and Codex are off, so their own history was not opened/)).toBeVisible();
  await app.quit();
});

test("an answer can be taken back and given again from Usage access, and the agent leaves and returns at once", async ({
  launch,
  usageHome: home,
}) => {
  seedUsage(home);
  seedOutside(home);
  writeAnswers(home, { claude: "allowed", codex: "allowed" });
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Tokens");
  await expect(page.getByLabel("Tokens 747K")).toBeVisible();

  await page.getByRole("button", { name: "Usage access", exact: true }).click();
  const dialog = app.page.getByRole("dialog", { name: "Usage access" });
  await expect(allowSwitch(dialog, "Claude Code")).toBeChecked();
  await expect(allowSwitch(dialog, "Codex")).toBeChecked();
  // Revoking is one switch, and what the agent added leaves the totals without a Refresh.
  await allowSwitch(dialog, "Claude Code").click();
  await expect(allowSwitch(dialog, "Claude Code")).not.toBeChecked();
  await expect.poll(() => answers(home).claude.access).toBe("denied");
  await app.page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(page.getByLabel("Tokens 729K")).toBeVisible();
  await expect(page.getByRole("list", { name: "Tokens by provider" })).not.toContainText("Claude Code");
  await expect(page.getByText(/Claude Code is off, so its own history was not opened/)).toBeVisible();
  // The dialog's Escape closed the dialog, not the page.
  await expect(page).toBeVisible();

  await page.getByRole("button", { name: "Usage access", exact: true }).click();
  await allowSwitch(app.page.getByRole("dialog", { name: "Usage access" }), "Claude Code").click();
  await expect.poll(() => answers(home).claude.access).toBe("allowed");
  await app.page.keyboard.press("Escape");
  await expect(page.getByLabel("Tokens 747K")).toBeVisible();
  await app.quit();
});

test("Limits shows Codex's recorded percent with when, spending for both agents, and why Claude Code has no percent", async ({
  launch,
  usageHome: home,
}) => {
  seedUsage(home);
  seedOutside(home);
  writeAnswers(home, { claude: "allowed", codex: "allowed" });
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Limits");

  const codex = page.getByRole("article", { name: "Codex limits" });
  await expect(codex).toContainText("25% used");
  await expect(codex).toContainText("8% used");
  await expect(codex).toContainText(/Reported 2 h ago/);
  await expect(codex).toContainText(/Resets in 1h/);
  await expect(codex.getByRole("progressbar").first()).toHaveAttribute("aria-valuenow", "25");
  await expect(codex).toContainText("Codex history");

  const local = page.getByRole("region", { name: "Spending by agent run on its own" });
  await expect(local.getByRole("row", { name: /Claude Code/ })).toContainText("2");
  await expect(local.getByRole("row", { name: /Claude Code/ })).toContainText("18K");
  await expect(local.getByRole("row", { name: /Codex/ })).toContainText("23K");
  // No percent is made up for Claude Code: it says why there is none.
  await expect(page.getByRole("article", { name: "Claude Code limits" })).toHaveCount(0);
  await expect(page.getByText(/Claude Code does not write its limit percentages to its history/)).toBeVisible();
  expect(await page.innerText()).not.toMatch(/PRIVATE/);
  await app.quit();
});

test("when Usage access cannot be saved, the answers are kept, the failure says what to do, and Try again works", async ({
  launch,
  askedHome: home,
}) => {
  seedUsage(home);
  // A folder where the file belongs: it cannot be read as answers and nothing can replace it.
  mkdirSync(accessFile(home), { recursive: true });
  const app = await start(launch, home);
  const page = await open(app.page);
  await expect(question(app.page)).toBeVisible();
  await expect(app.page.getByText(/could not be read, so no other agent's history is read/)).toBeVisible();
  await app.page.getByRole("button", { name: "Allow", exact: true }).click();
  const failure = app.page.getByRole("alert").filter({ hasText: "Usage access was not saved" });
  await expect(failure).toContainText("earlier answers were kept");
  await expect(failure).toContainText("try again");
  // The question stays, with the switches as they were.
  await expect(allowSwitch(question(app.page), "Claude Code")).toBeChecked();
  rmSync(accessFile(home), { recursive: true });
  await failure.getByRole("button", { name: "Try again" }).click();
  await expect(question(app.page)).toBeHidden();
  expect(answers(home)).toMatchObject({ claude: { access: "allowed" }, codex: { access: "allowed" } });
  await choose(page, "Tokens");
  await expect(page.getByLabel("Tokens 706K")).toBeVisible();
  await app.quit();
});

test("answers from a newer Agent are left as they are: nothing outside is read and nothing is asked", async ({
  launch,
  askedHome: home,
}) => {
  seedUsage(home);
  seedOutside(home);
  mkdirSync(join(home, ".agents", "app"), { recursive: true });
  const text = JSON.stringify({ version: 2, agents: { claude: { access: "allowed" } } });
  writeFileSync(accessFile(home), text);
  const app = await start(launch, home);
  const page = await open(app.page);
  await expect(page.getByText(/written by a newer Agent/)).toBeVisible();
  await expect(question(app.page)).toBeHidden();
  await choose(page, "Tokens");
  await expect(page.getByLabel("Tokens 706K")).toBeVisible();
  await page.getByRole("button", { name: "Usage access", exact: true }).click();
  const dialog = app.page.getByRole("dialog", { name: "Usage access" });
  await expect(allowSwitch(dialog, "Claude Code")).toBeDisabled();
  const refusal = await invoke(app.page, "usage_access_set", {
    input: { choices: [{ agent: "claude", allowed: true }] },
  }).then(
    () => "accepted",
    (error: unknown) => String(error),
  );
  expect(refusal).toContain("left as it is");
  expect(readFileSync(accessFile(home), "utf8")).toBe(text);
  await app.quit();
});

test("the commands for usage access take only a known agent and keep the answers per agent", async ({
  launch,
  askedHome: home,
}) => {
  const app = await start(launch, home);
  const read = () => invoke(app.page, "usage_access") as Promise<{ agents: { agent: string; state: string }[] }>;
  expect((await read()).agents.map((row) => [row.agent, row.state])).toEqual([
    ["claude", "unanswered"],
    ["codex", "unanswered"],
  ]);
  const unknown = await invoke(app.page, "usage_access_set", {
    input: { choices: [{ agent: "cursor", allowed: true }] },
  }).then(
    () => "accepted",
    (error: unknown) => String(error),
  );
  expect(unknown).not.toBe("accepted");
  const none = await invoke(app.page, "usage_access_set", { input: { choices: [] } }).then(
    () => "accepted",
    (error: unknown) => String(error),
  );
  expect(none).toContain("Nothing was changed");
  expect(existsSync(accessFile(home))).toBe(false);
  await invoke(app.page, "usage_access_set", { input: { choices: [{ agent: "codex", allowed: true }] } });
  expect((await read()).agents.map((row) => [row.agent, row.state])).toEqual([
    ["claude", "unanswered"],
    ["codex", "allowed"],
  ]);
  await app.quit();
});

test("the question has no serious accessibility violations in light and dark, and Tab reaches every control", async ({
  launch,
  askedHome: home,
}) => {
  seedUsage(home);
  const app = await start(launch, home);
  await open(app.page);
  for (const colorScheme of ["light", "dark"] as const) {
    await paintedTheme(app.page, colorScheme);
    const { violations } = await new AxeBuilder({ page: app.page })
      .include('section[aria-label="Usage"]')
      .setLegacyMode()
      .analyze();
    expect(violations.filter(({ impact }) => impact === "serious" || impact === "critical")).toEqual([]);
  }
  const reached = new Set<string>();
  for (let step = 0; step < 24 && reached.size < 4; step++) {
    await app.page.keyboard.press("Tab");
    const name = await app.page.evaluate(() => {
      const element = document.activeElement;
      return element?.closest('[aria-labelledby="usage-access-title"]')
        ? (element.getAttribute("aria-label") ?? element.textContent ?? "")
        : "";
    });
    if (name) reached.add(name.trim());
  }
  expect([...reached].sort()).toEqual(["Allow", "Claude Code", "Codex", "Don't allow"]);
  await app.quit();
});
