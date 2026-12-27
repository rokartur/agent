import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { createServer } from "node:http";
import { paintedTheme } from "./theme";
// Usage reads real files: the Agent CLI's journals under `~/.agents/sessions`, its price catalog under
// `~/.agents/cache`, and the ADE session logs. Every test seeds those on a home of its own and drives the page, so a
// figure on screen is checked against the records that made it.
import AxeBuilder from "@axe-core/playwright";
import type { Locator, Page } from "@playwright/test";
import { chmodSync, existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, removeHome, seedIndex, seedSession, test as base, type Launch } from "./app";
import { POWERSHELL } from "./native-chooser";

const H = 3_600_000;
const DAY = 24 * H;

/** Takes the right to read `path` from the app; the answer gives it back. */
async function unreadable(path: string) {
  if (process.platform !== "win32") {
    const { mode } = statSync(path);
    chmodSync(path, 0o000);
    return () => chmodSync(path, mode);
  }
  // A mode takes nothing away on Windows, and a CI runner reads folders past their access list, with the right to back
  // them up. No one opens what another handle does not share.
  const holder = spawn("powershell.exe", [...POWERSHELL, "hold", path], { stdio: ["pipe", "pipe", "inherit"] });
  await once(holder.stdout, "data");
  return async () => {
    holder.stdin.end();
    await once(holder, "exit");
  };
}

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

  const dl = page.getByRole("list", { name: "Totals" });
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
  await expect(reported).toContainText("58% remaining");
  await expect(reported).toContainText("Credits: $5");
  await expect(reported.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "58");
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
  const restore = await unreadable(journalDir(home));
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Cost");
  await expect(page.getByText(/Cannot read the Agent CLI sessions folder/)).toBeVisible();
  await expect(page.getByText(/Nothing was changed\. Check its permissions, then refresh\./)).toBeVisible();
  // The folder is back: Refresh reads it again.
  await restore();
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
  await expect(page.getByText("No local limits reported yet")).toBeVisible();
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
  await expect(codex).toContainText("75% remaining");
  await expect(codex).toContainText("92% remaining");
  await expect(codex).toContainText(/Reported 2 h ago/);
  await expect(codex).toContainText(/Resets in 1h/);
  await expect(codex.getByRole("progressbar").first()).toHaveAttribute("aria-valuenow", "75");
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

test("USE-11 a failed refresh keeps the last limits until the log can be read again", async ({
  launch,
  usageHome: home,
}) => {
  seedUsage(home);
  const app = await start(launch, home);
  const page = await open(app.page);
  const report = page.getByRole("article").filter({ hasText: "Reported" });
  await expect(report).toContainText("58% remaining");
  const path = join(home, ".agents", "app", "sessions", "ade-b.log");
  const saved = readFileSync(path);
  const restore = await unreadable(path);
  try {
    await page.getByRole("button", { name: "Refresh" }).click();
    // Query retries at 1, 2 and 4 seconds before reporting a failed refresh.
    await expect(page.getByText("Nothing was changed. Refresh to try again.", { exact: false })).toBeVisible({
      timeout: 15000,
    });
    await expect(report).toContainText("58% remaining");
  } finally {
    await restore();
  }
  expect(readFileSync(path)).toEqual(saved);
  await page.getByRole("button", { name: "Retry", exact: true }).click();
  await expect(page.getByText("Showing the last read")).toBeHidden();
  await expect(report).toContainText("58% remaining");
  await app.quit();
});

test("USE-10 day boundaries separate cached tokens, cost and unpriced requests by model", async ({
  launch,
  usageHome: home,
}) => {
  const today = new Date().setHours(0, 0, 0, 0);
  const yesterday = new Date(today);
  yesterday.setDate(yesterday.getDate() - 1);
  seedIndex(home, [session(home, "ade-a", Date.now())]);
  journal(home, "daily", [
    header(home, today - H),
    usage("a", today - 1, 4, 2, { cache_read: 8, billed: 0.31 }),
    usage("a", today, 1, 7, { cache_read: 5, billed: 0.22 }),
    usage("b", today, 6, 9, { cache_read: 2 }),
  ]);
  const app = await start(launch, home);
  const edges = [+yesterday, today, new Date(today).setDate(new Date(today).getDate() + 1)];
  const summary = (await invoke(app.page, "usage_summary", { input: { edges } })) as { buckets: unknown[] };
  expect(summary.buckets).toHaveLength(3);
  for (const [index, model, uncached_input, output, cached_input, cost_usd] of [
    [0, "a", 4, 2, 8, 0.31],
    [1, "a", 1, 7, 5, 0.22],
    [1, "b", 6, 9, 2, 0],
  ]) {
    expect(summary.buckets).toContainEqual(
      expect.objectContaining({
        index,
        model,
        cost_usd,
        unpriced_records: model === "b" ? 1 : 0,
        tokens: { uncached_input, output, cached_input, cache_creation: 0 },
      }),
    );
  }
  await app.quit();
});

test("USE-01 shortcuts select views and periods and billed requests without cache prices show unavailable savings", async ({
  launch,
  usageHome: home,
}) => {
  const now = Date.now();
  seedIndex(home, [session(home, "ade-a", now)]);
  journal(home, "cached", [header(home, now - H), usage("unknown", now - 1000, 3, 4, { billed: 2, cache_read: 7 })]);
  const app = await start(launch, home);
  const mac = process.platform === "darwin";
  const mod = mac ? "Meta" : "Control";
  await app.page.keyboard.press(mod + "+u");
  const page = app.page.getByRole("region", { name: "Usage", exact: true });
  await expect(page).toBeVisible();
  await app.page.keyboard.press("c");
  await expect(pick(page, "Show", "Cost")).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByText("Unavailable", { exact: true })).toBeVisible();
  for (const [index, name] of ["Past 24h", "7 days", "30 days", "90 days"].entries()) {
    const modifier = mac && index >= 2 ? "Alt" : "Shift";
    await app.page.keyboard.press(mod + "+" + modifier + "+Digit" + (index + 1));
    await expect(pick(page, "Period", name)).toHaveAttribute("aria-pressed", "true");
  }
  await app.page.keyboard.press("t");
  await expect(pick(page, "Show", "Tokens")).toHaveAttribute("aria-pressed", "true");
  await app.page.keyboard.press("l");
  await expect(pick(page, "Show", "Limits")).toHaveAttribute("aria-pressed", "true");
  await app.quit();
});

test("USE-04 Map to uses the target price, survives a restart and can be removed or replaced with a zero price", async ({
  launch,
  usageHome: home,
}) => {
  seedUsage(home);
  let app = await start(launch, home);
  let page = await open(app.page);
  await choose(page, "Cost");
  await page.getByRole("button", { name: "Set a price" }).click();
  let dialog = app.page.getByRole("dialog");
  await dialog.getByLabel("Map to").fill("mystery-model");
  await dialog.getByRole("button", { name: "Save mapping" }).click();
  await expect(dialog.getByRole("alert")).toContainText("cannot lead back to itself");
  await dialog.getByLabel("Map to").fill(" claude-opus-5-5 ");
  await dialog.getByRole("button", { name: "Save mapping" }).click();
  await expect(page.getByLabel("Cost $3.41", { exact: true })).toBeVisible();
  await expect(page.getByRole("table", { name: "Usage by model" })).not.toContainText("mystery-model");
  await app.quit();
  app = await start(launch, home);
  page = await open(app.page);
  await expect(page.getByLabel("Cost $3.41", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Model prices" }).click();
  dialog = app.page.getByRole("dialog");
  await expect(dialog.getByLabel("Map to")).toHaveValue("claude-opus-5-5");
  await dialog.getByRole("button", { name: "Remove mapping" }).click();
  await expect(page.getByLabel("Cost ≥ $3.38")).toBeVisible();
  await page.getByRole("button", { name: "Set a price" }).click();
  for (const label of ["Input", "Output", "Cache read", "Cache write"])
    await dialog.getByLabel(label, { exact: true }).fill("0");
  await dialog.getByRole("button", { name: "Save price" }).click();
  await expect(page.getByLabel("Cost $3.38", { exact: true })).toBeVisible();
  await expect(page.getByRole("row", { name: /mystery-model/ })).toContainText("$0.00");
  await expect(page.getByText(/have no price/)).toHaveCount(0);
  await app.quit();
});

test("USE-05 filter original model IDs and providers before mapping and skip malformed selectors", async ({
  launch,
  usageHome: home,
}) => {
  seedUsage(home);
  const now = Date.now();
  journal(home, "same-name", [
    header(home, now - H),
    usage("mystery-model", now - 1000, 1000000, 0, { provider: "anthropic" }),
  ]);
  const settings = join(home, ".agents", "app", "settings.json");
  const filter = (value: unknown) =>
    writeFileSync(
      settings,
      JSON.stringify({
        ...(existsSync(settings) ? JSON.parse(readFileSync(settings, "utf8")) : {}),
        usageModelFilter: value,
      }),
    );
  filter({
    include: [null, { model: " mystery-model " }, { model: " " }],
    exclude: [
      { model: "mystery-model", provider: "anthropic" },
      { model: "mystery-model", provider: 3 },
    ],
  });
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Cost");
  await expect(page.getByText(/1 session · 1 request/)).toBeVisible();
  await page.getByRole("button", { name: "Set a price" }).click();
  const dialog = app.page.getByRole("dialog");
  await dialog.getByLabel("Map to").fill("claude-opus-5-5");
  await dialog.getByRole("button", { name: "Save mapping" }).click();
  await expect(page.getByLabel("Cost $0.03", { exact: true })).toBeVisible();
  await expect(page.getByRole("table", { name: "Usage by model" })).toContainText("claude-opus-5-5");
  await pick(page, "Break down by", "Session").click();
  await expect(page.getByRole("row", { name: /Session cli-c/ })).toContainText("$0.03");
  filter({ include: ["bad", {}], exclude: "bad" });
  await page.getByRole("button", { name: "Refresh", exact: true }).click();
  await expect(page.getByLabel("Cost $7.41", { exact: true })).toBeVisible();
  await expect(page.getByText("4 sessions · 5 requests")).toBeVisible();
  await app.quit();
});

test("USE-03 limit direction persists across restarts and resets to the remaining allowance", async ({
  launch,
  usageHome: home,
}) => {
  seedUsage(home);
  let app = await start(launch, home);
  const settings = async () => {
    await app.page.keyboard.press(process.platform === "darwin" ? "Meta+," : "Control+,");
    await app.page.locator("nav.settings-nav").getByRole("button", { name: "General", exact: true }).click();
    await app.page.getByRole("tab", { name: "This device" }).click();
    return app.page.getByRole("switch", { name: "Show usage consumed" });
  };
  const toggle = await settings();
  await expect(toggle).not.toBeChecked();
  await toggle.click();
  await expect(toggle).toBeChecked();
  await app.quit();
  app = await start(launch, home);
  const view = await open(app.page);
  await choose(view, "Limits");
  const bar = view.getByRole("article").filter({ hasText: "Reported" }).getByRole("progressbar");
  await expect(bar).toHaveAttribute("aria-valuetext", "42% used");
  const filled = async () => {
    const [part, whole] = [await bar.locator("#fill").boundingBox(), await bar.boundingBox()];
    return Math.round((100 * part!.width) / whole!.width);
  };
  await expect.poll(filled).toBe(42);
  const saved = await settings();
  await expect(saved).toBeChecked();
  await app.page.getByRole("button", { name: "Reset usage limit bar direction to default" }).click();
  await expect(saved).not.toBeChecked();
  await app.page.keyboard.press("Escape");
  await open(app.page);
  await expect(bar).toHaveAttribute("aria-valuetext", "58% remaining");
  await expect.poll(filled).toBe(58);
  await app.quit();
});

test("USE-03 retention applies before aggregation and unlimited restores old records without rewriting the journal", async ({
  launch,
  usageHome: home,
}) => {
  const now = Date.now();
  journal(home, "retention", [
    header(home, now - 100 * DAY),
    ...[93, 91, 2, 0].map((days) => usage("sample", now - days * DAY - H, 5, 1)),
  ]);
  const path = join(journalDir(home), "retention.jsonl");
  const before = readFileSync(path, "utf8");
  const app = await start(launch, home);
  const count = async (days?: unknown) => {
    if (days !== undefined) {
      const file = join(home, ".agents", "app", "settings.json");
      writeFileSync(
        file,
        JSON.stringify({
          ...(existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : {}),
          usageHistoryRetentionDays: days,
        }),
      );
    }
    const result = (await invoke(app.page, "usage_summary", {
      input: { edges: [now - 100 * DAY, now + H] },
    })) as { sessions: { records: number }[] };
    return result.sessions[0]?.records;
  };
  expect(await count()).toBe(3);
  expect(await count(1)).toBe(1);
  expect(await count("unlimited")).toBe(4);
  expect(await count(0)).toBe(3);
  expect(readFileSync(path, "utf8")).toBe(before);
  await app.quit();
});

test("USE-06 pool distinct accounts across hosts once, hide API-only bars and retain only masked tags", async ({
  launch,
  usageHome: home,
}) => {
  const now = Date.now();
  const report = (id: string, host: string, account: string, minutes: number, used?: number) => {
    const at = now - minutes * 60_000;
    seedSession(home, id, [
      {
        seq: 0,
        at,
        event: {
          type: "limits",
          limits: {
            windows: used === undefined ? [] : [{ window: "5h", used, resets_at: Math.floor((now + H) / 1000) }],
          },
        },
      },
    ]);
    return session(home, id, at, {
      command: [join(home, "fixture"), "serve", "--on", host],
      account,
    });
  };
  seedIndex(home, [
    report("older", "one", "private-1111", 25, 99),
    report("recent", "two", "private-1111", 5, 20),
    report("other", "one", "private-2222", 10, 60),
    report("api", "two", "private-3333", 3),
  ]);
  const app = await start(launch, home);
  const page = await open(app.page);
  await choose(page, "Limits");
  const pool = page.getByRole("progressbar", { name: "Fixture · 5-hour window · 2 accounts" });
  await expect(pool).toHaveAttribute("aria-valuetext", "60% remaining");
  await expect(page.getByRole("article")).toHaveCount(2);
  const latest = page.getByRole("article", { name: "Fixture limits …1111" });
  await expect(latest).toContainText("80% remaining");
  await expect(latest.getByRole("button", { name: "Open recent" })).toBeVisible();
  await expect(page.getByRole("article", { name: "Fixture limits …2222" })).toContainText("40% remaining");
  const snapshot = (await invoke(app.page, "usage_limits")) as { groups: { session: string; account: string }[] };
  expect(JSON.stringify(snapshot)).not.toContain("private-");
  expect(snapshot.groups.map(({ session, account }) => [session, account])).toEqual([
    ["recent", "…1111"],
    ["other", "…2222"],
  ]);
  await app.quit();
});

test("USE-09 a failing HTTP source leaves a separate authenticated quota readable", async ({
  launch,
  usageHome: home,
}) => {
  const paths: string[] = [];
  const server = createServer((req, res) => {
    paths.push(req.url ?? "");
    if (req.url === "/broken") {
      res.writeHead(302, { Location: "/forbidden" });
      res.end();
    } else if (req.headers.authorization !== "Bearer fixture-quota") {
      res.writeHead(401);
      res.end();
    } else {
      res.end(
        JSON.stringify({
          version: 1,
          accounts: [
            {
              id: "work",
              label: "Orchard allowance",
              providerInstanceId: "work-codex",
              windows: [
                {
                  id: "month",
                  kind: "monthly",
                  label: "Fruit budget",
                  usedPercent: 35,
                  resetsAt: "2027-01-01T00:00:00Z",
                },
              ],
            },
          ],
        }),
      );
    }
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  try {
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("Missing quota port");
    const base = "http://127.0.0.1:" + address.port;
    seedIndex(home, [
      {
        id: "quota",
        title: "Quota test",
        command: [process.env.ADE_APP!, "--fake-agent"],
        account: "work-codex",
        cwd: home,
        updated: 1,
      },
    ]);
    const settings = join(home, ".agents", "app", "settings.json");
    writeFileSync(
      settings,
      JSON.stringify({ thread_details: false, sidebar: { threadDetailsItems: { usage: true } } }),
    );
    const app = await start(launch, home);
    const { page } = app;
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Emulation.setDeviceMetricsOverride", {
      width: 2200,
      height: 840,
      deviceScaleFactor: 1,
      mobile: false,
    });
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    for (const path of ["/broken", "/quota"]) {
      await page.getByRole("button", { name: "Add HTTP source" }).click();
      await page.getByLabel("Quota endpoint").fill(base + path);
      if (path === "/quota") await page.getByLabel("Bearer token (optional)").fill("fixture-quota");
      await page.getByRole("button", { name: "Save source" }).click();
      await expect(page.getByText(base + path, { exact: true })).toBeVisible();
    }
    expect(JSON.stringify(await invoke(page, "quota_sources", {}))).not.toContain("fixture-quota");
    expect(readFileSync(join(home, ".agents", "app", "quota-sources.json"), "utf8")).not.toContain("fixture-quota");
    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: "Toggle thread details panel", exact: true }).click();
    const details = page.getByRole("region", { name: "Thread details", exact: true });
    const limits = details.getByRole("region", { name: "Usage limits", exact: true });
    await expect(limits).toContainText("Orchard allowance");
    await expect(limits).toContainText("Fruit budget");
    const usage = await open(page);
    await choose(usage, "Limits");
    const account = usage.getByRole("region", { name: "Orchard allowance" });
    await expect(account).toContainText("work-codex");
    await expect(account).toContainText(/65% remaining|35% used/);
    await expect(usage.getByText(/Could not read quota/)).toBeVisible();
    expect(paths).not.toContain("/forbidden");
    await app.quit();
  } finally {
    server.close();
  }
});

test("DOC-02: the owner CLI reports cached limits, tokens and cost without granting access", async ({
  launch,
  askedHome: home,
}) => {
  test.skip(process.platform === "win32", "Requires the Unix owner socket");
  seedUsage(home);
  seedOutside(home);
  const app = await start(launch, home);
  await invoke(app.page, "usage_access", {});
  const root = join(home, ".agents", "app");
  const run = (...args: string[]) =>
    spawnSync(process.env.ADE_APP!, ["usage", ...args], {
      env: {
        HOME: home,
        CFFIXED_USER_HOME: home,
        TMPDIR: join(home, "tmp"),
        PATH: process.env.PATH,
        T3CODE_HOME: root,
      },
      encoding: "utf8",
      timeout: 15_000,
    });
  const read = (...args: string[]) => {
    const response = run(...args);
    expect(response.status, response.stderr).toBe(0);
    expect(response.stdout.trim().split("\n")).toHaveLength(1);
    expect(response.stdout).not.toContain("acct-secret");
    return JSON.parse(response.stdout);
  };
  const date = (ms: number) => new Date(ms).toLocaleDateString("sv-SE");
  const range = ["--since", date(Date.now() - 2 * DAY), "--until", date(Date.now())];
  const tokens = read("tokens", ...range);
  expect(tokens.totalTokens).toBe(706_000);
  expect(tokens.totals).toMatchObject({
    cachedInputTokens: 400_000,
    uncachedInputTokens: 204_000,
    outputTokens: 102_000,
  });
  const cost = read("cost", "--base-dir", root, ...range);
  expect(cost.costUsd).toBeCloseTo(3.38);
  expect(cost.cacheSavingsUsd).toBeCloseTo(1.52);
  expect(cost.cacheSavingsStatus).toBe("complete");
  expect(cost.unpricedRecords).toBe(1);
  expect(cost.accessRequests).toHaveLength(2);
  expect(read("limits")).toMatchObject({
    cached: true,
    accounts: [{ limits: { windows: [{ label: "5h", usedPercent: 42, remainingPercent: 58, kind: "session" }] } }],
  });
  expect(cost.buckets).toEqual(
    expect.arrayContaining([
      expect.objectContaining({
        day: expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/),
        model: "mystery-model",
        unpricedTokens: 4000,
        costSource: "unpriced",
        sessions: 1,
      }),
      expect.objectContaining({ model: "gpt-5.5", costSource: "providerReported" }),
    ]),
  );
  expect(cost.pricing).toMatchObject({ knownModels: 1, status: "cached" });
  expect(existsSync(accessFile(home))).toBe(false);
  for (const flags of [
    ["--since", "2026-02-29"],
    ["--until", "2020-01-02", "--since", "2020-01-03"],
  ]) {
    const bad = run("cost", ...flags);
    expect(bad.status).toBe(1);
    expect(bad.stdout).toBe("");
  }
});
