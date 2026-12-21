// The only entry point is ade-transcript.sh. ADE's half of the transcript comparison with the T3 Code 6517 reference
// shots (reference-data/shots, made by states.cjs and never written here): the same synthetic agent (acp-agent.mjs,
// through ade-transcript-acp.mjs), the same messages, window sizes, scale and themes, and the same order of steps.
// Homes, workspace, logs and shots live under ADE_TRANSCRIPT_RUN; the reference data is only read.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { CDPSession, Page } from "@playwright/test";
import { expect, readSession, seedIndex, test } from "../../web/e2e/app";

const L = require("./lib.cjs");
const run = realpathSync(process.env.ADE_TRANSCRIPT_RUN!);
const port = Number(process.env.ADE_TRANSCRIPT_PORT);
const only = (process.env.ADE_TRANSCRIPT_STATES ?? "long,stream,deny,error").split(",");
const shots = join(run, "adeshots");
const logs = join(run, "logs");
const gate = join(logs, "stream.hold");
const repo = join(run, "workspace", "colours-demo");

/** The fixture of setup.sh: the same package, files and first commit, in a repository of this run. */
function workspace() {
  if (existsSync(repo)) return;
  mkdirSync(join(repo, "src"), { recursive: true });
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=Reference Fixture", "-c", "user.email=fixture@example.invalid", ...args], {
      cwd: repo,
    });
  git("init", "-q", "--template=", "-b", "main");
  writeFileSync(
    join(repo, "package.json"),
    '{ "name": "colours-demo", "version": "0.0.1", "private": true, "type": "module" }\n',
  );
  writeFileSync(
    join(repo, "README.md"),
    "# colours-demo\n\nA throwaway fixture for the 6517 reference scenarios. Synthetic data only.\n",
  );
  writeFileSync(
    join(repo, "src", "palette.ts"),
    'export type Colour = { name: string; hue: number };\n\nexport const palette: Colour[] = [\n  { name: "Red", hue: 0 },\n  { name: "Green", hue: 120 },\n  { name: "Blue", hue: 240 },\n];\n',
  );
  writeFileSync(
    join(repo, "src", "palette.test.ts"),
    'import { palette } from "./palette";\nconsole.assert(palette.length === 3, "three colours");\n',
  );
  git("add", "-A");
  git("commit", "-q", "--no-gpg-sign", "-m", "fixture: initial palette");
}

type Ctx = { page: Page; cdp: CDPSession; shots: string };

/** The scheme as ADE shows it: the system appearance, emulated as states.cjs does for T3 Code. */
async function scheme(ctx: Ctx, value: "light" | "dark") {
  await ctx.cdp.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value }] });
  await expect.poll(() => ctx.page.evaluate(() => document.documentElement.dataset.theme)).toBe(value);
  await ctx.page.waitForTimeout(500);
}

/** Where the transcript and its rows are, for the lane crop of ade-transcript.compare.cjs. Only read. */
function rows() {
  const box = (element: Element | null) => {
    if (!element) return null;
    const r = element.getBoundingClientRect();
    return { x: +r.x.toFixed(2), y: +r.y.toFixed(2), w: +r.width.toFixed(2), h: +r.height.toFixed(2) };
  };
  const log = document.querySelector('[role="log"][aria-label="Thread"]');
  const lane = log?.querySelector("[data-row] > div");
  const composer = document.querySelector('[data-testid="chat"] form') ?? document.querySelector("form");
  return {
    log: box(log),
    lane: box(lane ?? null),
    composer: box(composer),
    rows: [...(log?.querySelectorAll("[data-row]") ?? [])].map((row) => ({
      kind: row.getAttribute("data-row"),
      box: box(row.firstElementChild),
      text: (row.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 60),
    })),
  };
}

/** states.cjs `scrollEnd`: every scroller to its end. */
async function scrollEnd(page: Page) {
  await page.evaluate(() => {
    for (const el of document.querySelectorAll("*")) {
      if (el.scrollHeight > el.clientHeight + 50 && /(auto|scroll)/.test(getComputedStyle(el).overflowY))
        el.scrollTop = el.scrollHeight;
    }
  });
  await page.waitForTimeout(400);
}

/** T3 Code opens a thread with its right panel closed; ADE opens its workspace panel on a Git project. The
 * comparison closes it, so both chat columns get the window's width (reported as a difference of the workspace). */
async function closePanel(page: Page) {
  const panel = page.getByRole("button", { name: "Right panel", exact: true });
  if ((await panel.count()) && (await panel.getAttribute("aria-pressed")) === "true") {
    await panel.click();
    await expect(panel).toHaveAttribute("aria-pressed", "false");
  }
  await expect(page.getByRole("region", { name: "Workspace panel" })).toHaveCount(0);
}

/** lib.cjs `matrix` for ADE: each size, each scheme, a hook before each shot, the same names. */
async function matrix(ctx: Ctx, prefix: string, extra: object, before?: () => Promise<void>) {
  for (const [width, height] of L.SIZES as [number, number][]) {
    await L.viewport(ctx, width, height);
    for (const value of L.THEMES as ("light" | "dark")[]) {
      await scheme(ctx, value);
      await closePanel(ctx.page);
      await before?.();
      const actualTheme = await ctx.page.evaluate(() => document.documentElement.dataset.theme);
      const transcript = await ctx.page.evaluate(rows);
      await L.shot(ctx, `${prefix}-${width}x${height}-${value}`, { ...extra, actualTheme, transcript });
    }
  }
}

/** Turns that ended, from the session's log on disk; none while the app is mid-write. */
function ended(home: string, id: string) {
  try {
    return readSession(home, id).filter((record) => (record.event as { type?: string }).type === "turn_end").length;
  } catch {
    return 0;
  }
}

async function send(page: Page, text: string) {
  const box = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  await box.click();
  await page.keyboard.type(text);
  await page.keyboard.press("Enter");
}

const thread = (page: Page) => page.getByRole("log", { name: "Thread" });

test.describe.configure({ mode: "serial" });

for (const state of only) {
  test(`transcript ${state}: ADE beside the T3 Code 6517 reference`, async ({ launch }) => {
    workspace();
    mkdirSync(logs, { recursive: true });
    const home = join(run, `home-${state}`);
    rmSync(home, { recursive: true, force: true });
    mkdirSync(home, { recursive: true });
    const id = `transcript-${state}`;
    const agent = [
      process.execPath,
      join(__dirname, "ade-transcript-acp.mjs"),
      join(__dirname, "acp-agent.mjs"),
      join(logs, `agent-${state}.jsonl`),
      gate,
    ];
    const first = {
      long: "Describe the palette module, turn 1.",
      stream: "Stream slowly, please.",
      deny: "Run the tests please.",
      error: "Fail now.",
    }[state]!;
    seedIndex(home, [{ id, title: first, cwd: repo, updated: Date.now(), command: agent }]);
    const app = await launch(home, { LANG: "en_US.UTF-8", LC_ALL: "en_US.UTF-8" }, { preferredPort: port });
    const { page } = app;
    page.setDefaultTimeout(30_000);
    const cdp = await page.context().newCDPSession(page);
    const ctx: Ctx = { page, cdp, shots };
    await L.viewport(ctx, 1100, 780);
    await scheme(ctx, "light");
    await expect(page.getByTestId("chat").getByRole("textbox", { name: "Message" })).toBeVisible();
    await closePanel(page);

    if (state === "long") {
      for (let turn = 1; turn <= 14; turn += 1) {
        await send(page, `Describe the palette module, turn ${turn}.`);
        await expect.poll(() => ended(home, id), { timeout: 60_000 }).toBe(turn);
      }
      await expect(thread(page)).toHaveAttribute("aria-busy", "false");
      await expect(thread(page).getByText("Turn 14: notes on the palette module")).toBeVisible();
      await scrollEnd(page);
      await matrix(ctx, "long", { scenario: "long-thread", turns: 14 }, () => scrollEnd(page));
    }

    if (state === "stream") {
      writeFileSync(gate, "hold");
      try {
        await send(page, "Stream slowly, please.");
        await page.waitForFunction(() => document.body.innerText.includes("Paragraph 8."), null, { timeout: 60_000 });
        // Each shot is taken while the turn runs, as in states.cjs.
        const midStream = async () => {
          await expect(thread(page)).toHaveAttribute("aria-busy", "true", { timeout: 1_000 });
        };
        await matrix(ctx, "stream", { scenario: "streaming" }, midStream);
      } finally {
        rmSync(gate, { force: true });
      }
      await expect.poll(() => ended(home, id), { timeout: 240_000 }).toBe(1);
      await expect(thread(page)).toHaveAttribute("aria-busy", "false");
      await L.viewport(ctx, 1100, 780);
      await scheme(ctx, "light");
      await closePanel(page);
      const transcript = await page.evaluate(rows);
      await L.shot(ctx, "stream-finished-1100x780-light", { scenario: "stream-finished", actualTheme: "light", transcript });
    }

    if (state === "deny") {
      await send(page, "Run the tests please.");
      const reject = page.getByRole("button", { name: "Reject", exact: true });
      await expect(reject).toBeVisible({ timeout: 60_000 });
      await matrix(ctx, "deny-pending", { scenario: "permission-pending" });
      await reject.click();
      await expect.poll(() => ended(home, id), { timeout: 60_000 }).toBe(1);
      await expect(page.getByText(/permission was denied/).first()).toBeVisible();
      await matrix(ctx, "deny-result", { scenario: "permission-denied" });
    }

    if (state === "error") {
      await send(page, "Fail now.");
      await expect.poll(() => ended(home, id), { timeout: 60_000 }).toBe(1);
      await expect(thread(page)).toHaveAttribute("aria-busy", "false");
      await expect(page.getByText(/Synthetic provider failure/).first()).toBeVisible();
      await matrix(ctx, "error", { scenario: "provider-error" });
    }

    await cdp.detach();
    expect(await app.quit()).toBe(0);
  });
}
