// WIN-26..40: the first run and the welcome page, each test on a home of its own. Fakes stand in for npm, Claude Code
// and the GitHub CLI, first on a PATH that has only the system's folders after them, so nothing installs, signs in or
// reaches a network, and `ADE_FAKE_BROWSER` takes every link Agent would open. `ADE_ONBOARDING: "on"` gives these
// launches the production first run that the other suites turn off.
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, readIndex, show, test } from "./app";

const CLAUDE_INSTALL = "npm install -g @agentclientprotocol/claude-agent-acp @anthropic-ai/claude-code";
const SIGN_IN_PAGE = "https://claude.ai/oauth/authorize?code=true&state=e2e";

// Logs each call; fails like a registry that refuses, or, with `npm-hang`, runs until stopped.
const NPM = `echo "$*" >> "$ADE_TEST_DIR/npm.log"
if [ -f "$ADE_TEST_DIR/npm-hang" ]; then echo $$ > "$ADE_TEST_DIR/npm.pid"; echo "fetching packages"; exec sleep 60; fi
echo "npm ERR! code E403" >&2
echo "npm ERR! 403 Forbidden: the test registry refuses installs" >&2
exit 1`;

// Claude Code as the probe and the sign-in call it: signed out until the sign-in gets the right code.
const CLAUDE = `case "$1 $2" in
"--version "*) echo "2.1.0 (Claude Code)" ;;
"auth status") if [ -f "$ADE_TEST_DIR/claude-in" ]; then echo '{"loggedIn": true, "authMethod": "claude.ai"}'; else echo '{"loggedIn": false}'; fi ;;
"auth login") "$BROWSER" '${SIGN_IN_PAGE}'; echo 'Browser did not open? Visit: ${SIGN_IN_PAGE}'; read code; [ "$code" = good-code ] && touch "$ADE_TEST_DIR/claude-in" && exit 0; echo "Invalid code" >&2; exit 1 ;;
*) exit 2 ;;
esac`;

// The GitHub CLI's check and star, on Agent's repository only: not starred until a star succeeds.
const GH = `echo "$*" >> "$ADE_TEST_DIR/gh.log"
case "$*" in
"api /user/starred/rokartur/agent --silent") [ -f "$ADE_TEST_DIR/starred" ] && exit 0; echo "gh: Not Found (HTTP 404)" >&2; exit 1 ;;
"api --method PUT /user/starred/rokartur/agent --silent") [ -f "$ADE_TEST_DIR/star-fails" ] && exit 1; touch "$ADE_TEST_DIR/starred"; exit 0 ;;
esac
exit 2`;

type Fake = "npm" | "claude" | "claude-agent-acp" | "gh";

/** A home with `fakes` first on PATH, and the launch environment for it. */
function setUp(fakes: Partial<Record<Fake, string>>, home = newHome()) {
  const bin = join(home, "fake-bin");
  const dir = join(home, "test");
  mkdirSync(bin, { recursive: true });
  mkdirSync(dir, { recursive: true });
  for (const [name, body] of Object.entries(fakes)) {
    const file = join(bin, name);
    writeFileSync(file, `#!/bin/sh\n${body}\n`);
    chmodSync(file, 0o755);
  }
  const env = {
    ADE_ONBOARDING: "on",
    PATH: [bin, "/usr/bin", "/bin", "/usr/sbin", "/sbin"].join(":"),
    ADE_FAKE_BROWSER: join(home, "browser.log"),
    ADE_TEST_DIR: dir,
  };
  const read = (name: string) => (existsSync(join(dir, name)) ? readFileSync(join(dir, name), "utf8") : "");
  const lines = (name: string) => read(name).split("\n").filter(Boolean);
  const opened = () =>
    existsSync(env.ADE_FAKE_BROWSER) ? readFileSync(env.ADE_FAKE_BROWSER, "utf8").split("\n").filter(Boolean) : [];
  return { home, dir, env, read, lines, opened };
}

const route = (page: Page) => page.evaluate(() => location.hash);
async function expectHome(page: Page) {
  // A fresh CEF location has no fragment until TanStack navigates. Check the
  // actual landing surface, including completion of the asynchronous gate.
  await expect(page.getByRole("button", { name: "Start without a project" })).toBeVisible({ timeout: 20_000 });
  expect(await route(page)).toMatch(/^(?:#\/)?$/);
}
const welcome = (page: Page) => page.getByRole("main", { name: "Welcome" });
const agents = (page: Page) => welcome(page).getByRole("region", { name: "Agents" });
const settingsFile = (home: string) => join(home, ".agents", "app", "settings.json");
const settingsNow = (home: string) =>
  existsSync(settingsFile(home)) ? readFileSync(settingsFile(home), "utf8") : null;
const onboardingFile = (home: string) =>
  JSON.parse(readFileSync(join(home, ".agents", "app", "onboarding.json"), "utf8")) as Record<string, unknown>;

function alive(pid: number) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

test("WIN-26, WIN-30, WIN-31: a clean install opens the welcome page; Start without an agent enters the app and stays", async ({
  launch,
}) => {
  const fake = setUp({ npm: NPM });
  let app = await launch(fake.home, fake.env);
  await expect.poll(() => route(app.page), { timeout: 20_000 }).toBe("#/welcome");
  await expect(welcome(app.page).getByRole("heading", { level: 1 })).toHaveText(
    "Set up your agents. Install, sign in, paste a code.",
  );
  // Claude Code, Codex and Antigravity lead, in that order; none of them is installed, so none reads Ready.
  const rows = ["Claude Code", "Codex", "Antigravity"].map((name) => agents(app.page).getByText(name, { exact: true }));
  const tops: number[] = [];
  for (const row of rows) tops.push((await row.first().boundingBox())!.y);
  expect(tops).toEqual([...tops].sort((a, b) => a - b));
  await expect(agents(app.page).getByText("Ready", { exact: true })).toHaveCount(0);
  await expect(agents(app.page).getByRole("button", { name: "Add more agents" })).toBeVisible();
  // WIN-32: the install line shows before anything runs.
  await expect(agents(app.page).getByRole("button", { name: "Set up Claude Code" })).toHaveAttribute(
    "title",
    `Runs ${CLAUDE_INSTALL}`,
  );
  await expect(welcome(app.page).getByText("Projects · after your first agent is ready")).toBeVisible();
  expect(fake.lines("npm.log")).toEqual([]);

  await welcome(app.page).getByRole("button", { name: "Start without an agent" }).click();
  await expect.poll(() => route(app.page)).toBe("#/");
  await expect(welcome(app.page)).toHaveCount(0);
  expect(onboardingFile(fake.home).onboarding_completed_at).toMatch(/^\d{4}-\d{2}-\d{2}T/);
  // WIN-26: leaving without a project leaves no empty session behind.
  expect(await invoke(app.page, "sessions")).toEqual([]);
  expect(fake.opened()).toEqual([]);
  await app.quit();

  app = await launch(fake.home, fake.env);
  await expectHome(app.page);
  await expect(welcome(app.page)).toHaveCount(0);

  // Settings → About opens it again.
  await app.page.keyboard.press("ControlOrMeta+Comma");
  const settings = app.page.getByRole("region", { name: "Settings" });
  // About is one of this device's pages; with no project there is only this device to pick.
  const device = settings.getByRole("tab", { name: "This device" });
  if ((await device.count()) > 0) await device.click();
  await settings.getByRole("button", { name: "About", exact: true }).click();
  await settings.getByRole("button", { name: "Open: Welcome page" }).click();
  await expect.poll(() => route(app.page)).toBe("#/welcome");
  await expect(welcome(app.page).getByRole("heading", { level: 1 })).toBeVisible();
  await app.quit();
});

test("WIN-32, WIN-34: a failing installer shows its output and Retry; Cancel closes the step and changes no settings", async ({
  launch,
}) => {
  const fake = setUp({ npm: NPM });
  const app = await launch(fake.home, fake.env);
  await expect.poll(() => route(app.page), { timeout: 20_000 }).toBe("#/welcome");
  const setUpClaude = agents(app.page).getByRole("button", { name: "Set up Claude Code" });
  await expect(setUpClaude).toBeEnabled();
  const before = settingsNow(fake.home);

  await setUpClaude.click();
  const steps = agents(app.page).getByRole("list", { name: "Set up Claude Code" });
  await expect(steps.getByRole("alert")).toContainText("The installer exited with code 1", { timeout: 20_000 });
  await expect(steps.getByLabel("Claude Code installer output")).toContainText("npm ERR! 403 Forbidden");
  expect(fake.lines("npm.log")).toEqual([CLAUDE_INSTALL.replace(/^npm /, "")]);
  await steps.getByRole("button", { name: "Show command" }).click();
  await expect(steps.getByLabel("Claude Code install command")).toHaveText(CLAUDE_INSTALL);

  await steps.getByRole("button", { name: "Retry" }).click();
  await expect.poll(() => fake.lines("npm.log").length, { timeout: 20_000 }).toBe(2);
  await expect(steps.getByRole("alert")).toContainText("The installer exited with code 1");

  await agents(app.page).getByRole("button", { name: "Cancel setup: Claude Code" }).click();
  await expect(steps).toHaveCount(0);
  await expect(setUpClaude).toBeVisible();
  expect(settingsNow(fake.home)).toEqual(before);
  expect(fake.opened()).toEqual([]);
  await app.quit();
});

test("WIN-34: Cancel stops an install that is still running", async ({ launch }) => {
  const fake = setUp({ npm: NPM });
  writeFileSync(join(fake.dir, "npm-hang"), "");
  const app = await launch(fake.home, fake.env);
  await expect.poll(() => route(app.page), { timeout: 20_000 }).toBe("#/welcome");
  await agents(app.page).getByRole("button", { name: "Set up Claude Code" }).click();
  await expect.poll(() => fake.read("npm.pid").trim(), { timeout: 20_000 }).not.toBe("");
  const pid = Number(fake.read("npm.pid").trim());
  expect(alive(pid)).toBe(true);

  await agents(app.page).getByRole("button", { name: "Cancel setup: Claude Code" }).click();
  await expect.poll(() => alive(pid), { timeout: 10_000 }).toBe(false);
  await expect(agents(app.page).getByRole("button", { name: "Set up Claude Code" })).toBeVisible();
  expect(fake.lines("npm.log")).toHaveLength(1);
  await app.quit();
});

test("WIN-33: the sign-in page opens only on a click, and the pasted code signs Claude Code in", async ({ launch }) => {
  const fake = setUp({ claude: CLAUDE, "claude-agent-acp": `echo "claude-agent-acp 0.5.0"` });
  const app = await launch(fake.home, fake.env);
  await expect.poll(() => route(app.page), { timeout: 20_000 }).toBe("#/welcome");
  const setUpClaude = agents(app.page).getByRole("button", { name: "Set up Claude Code" });
  await expect(setUpClaude).toBeEnabled({ timeout: 20_000 });
  await setUpClaude.click();

  const steps = agents(app.page).getByRole("list", { name: "Set up Claude Code" });
  const open = steps.getByRole("button", { name: "Open claude.ai" });
  await expect(open).toBeVisible({ timeout: 20_000 });
  await steps.getByRole("button", { name: "Other ways to sign in" }).click();
  await expect(steps.getByRole("button", { name: "Use a terminal" })).toBeVisible();
  // The CLI asked for a browser, but the link waits for the click.
  await app.page.waitForTimeout(1_000);
  expect(fake.opened()).toEqual([]);
  await open.click();
  await expect.poll(() => fake.opened()).toEqual([SIGN_IN_PAGE]);

  await steps.getByLabel("Code from claude.ai").fill("good-code");
  await steps.getByRole("button", { name: "Finish" }).click();
  await expect(agents(app.page).getByText("Ready", { exact: true })).toBeVisible({ timeout: 20_000 });
  await expect(welcome(app.page).getByRole("heading", { level: 1 })).toContainText("You're set.");
  // A ready agent opens the projects, which still wait for the user to ask before reading any history.
  await expect(welcome(app.page).getByRole("button", { name: "Find my projects" })).toBeVisible();
  expect(fake.opened()).toEqual([SIGN_IN_PAGE]);
  await app.quit();
});

/** A git repository at `dir` whose origin is `remote`. */
function repository(dir: string, remote: string) {
  mkdirSync(dir, { recursive: true });
  execFileSync("git", ["init", "-q", dir]);
  execFileSync("git", ["-C", dir, "remote", "add", "origin", remote]);
}

/** Claude Code sessions in `cwd`, as Claude Code writes them under `~/.claude/projects`, active an hour ago. */
function claudeSessions(home: string, cwd: string, ids: string[]) {
  const dir = join(home, ".claude", "projects", cwd.replace(/[^A-Za-z0-9]/g, "-"));
  mkdirSync(dir, { recursive: true });
  const at = new Date(Date.now() - 60 * 60 * 1000).toISOString();
  for (const id of ids) {
    const records = [
      { type: "user", sessionId: id, cwd, timestamp: at, message: { role: "user", content: `Prompt of ${id}` } },
      {
        type: "assistant",
        sessionId: id,
        cwd,
        timestamp: at,
        message: { role: "assistant", model: "claude-x", content: [{ type: "text", text: `Answer of ${id}` }] },
      },
    ];
    writeFileSync(join(dir, `${id}.jsonl`), records.map((record) => JSON.stringify(record)).join("\n") + "\n");
  }
}

/** The store's sessions imported from Claude Code session `id`, by their own id. */
function importedFrom(home: string, id: string) {
  try {
    return new Set(
      readIndex(home)
        .filter((record) => record.agent_session === id)
        .map((record) => record.id),
    );
  } catch {
    return new Set();
  }
}

test("WIN-36, WIN-37, WIN-38: Settings' import finds recent repositories, skips Downloads, imports once and keeps the ids", async ({
  launch,
}) => {
  const fake = setUp({});
  const repo = join(fake.home, "code", "app");
  const downloads = join(fake.home, "Downloads", "dl");
  repository(repo, "https://github.com/example/app.git");
  repository(downloads, "https://github.com/example/dl.git");
  const ids = [
    "0f1e2d3c-0000-4000-8000-000000000001",
    "0f1e2d3c-0000-4000-8000-000000000002",
    "0f1e2d3c-0000-4000-8000-000000000003",
  ];
  claudeSessions(fake.home, repo, ids);
  claudeSessions(fake.home, downloads, ["0f1e2d3c-0000-4000-8000-0000000000d1"]);
  // A store in use: the page opens only from Settings, for review.
  const app = await launch(fake.home, { ...fake.env, ADE_ONBOARDING: "off" });
  await expectHome(app.page);
  await show(app.page, "/welcome?review=1");
  const projects = welcome(app.page).getByRole("region", { name: "Projects" });
  const pick = projects.getByRole("checkbox", { name: "example/app" });
  await expect(pick).toBeChecked({ timeout: 20_000 });
  await projects.getByRole("button", { name: "Hide", exact: true }).click();
  await expect(pick).toHaveCount(0);
  await projects.getByRole("button", { name: "Review all 1", exact: true }).click();
  await expect(pick).toBeChecked();
  await expect(projects.getByText("example/dl")).toHaveCount(0);
  await expect(projects.getByRole("status").filter({ hasText: "selected" })).toHaveText("1 of 1 selected");

  await welcome(app.page).getByRole("button", { name: "Start without an agent" }).click();
  await expect.poll(() => route(app.page), { timeout: 30_000 }).toBe("#/");
  for (const id of ids) expect(importedFrom(fake.home, id).size).toBe(1);
  const project = readIndex(fake.home).filter((record) => record.kind === "project");
  expect(project.map((record) => record.path)).toContain(repo);
  await expect(app.page.locator(".add-project-toasts")).toContainText("Imported 3 threads");

  // Once added, the project is not picked again by itself; picking it imports nothing twice.
  await show(app.page, "/welcome?review=1");
  const again = welcome(app.page)
    .getByRole("region", { name: "Projects" })
    .getByRole("checkbox", { name: "example/app" });
  await expect(again).not.toBeChecked({ timeout: 20_000 });
  await again.click();
  await expect(again).toBeChecked();
  await welcome(app.page).getByRole("button", { name: "Start without an agent" }).click();
  await expect.poll(() => route(app.page), { timeout: 30_000 }).toBe("#/");
  for (const id of ids) expect(importedFrom(fake.home, id).size).toBe(1);
  await app.quit();
});

test("WIN-40: the star prompt's check, Star and Dismiss name Agent's repository only and close it for good", async ({
  launch,
}) => {
  const fake = setUp({ gh: GH });
  const app = await launch(fake.home, { ...fake.env, ADE_ONBOARDING: "off" });
  await expectHome(app.page);
  expect(await invoke(app.page, "onboarding_star", { action: "check" })).toEqual({
    dismissed: false,
    starred: false,
    opened: false,
  });
  expect(await invoke(app.page, "onboarding_state")).toMatchObject({ star_dismissed: false });

  // A star the CLI cannot make opens the repository's page instead, and that too closes the prompt.
  writeFileSync(join(fake.dir, "star-fails"), "");
  expect(await invoke(app.page, "onboarding_star", { action: "star" })).toEqual({
    dismissed: true,
    starred: false,
    opened: true,
  });
  expect(fake.opened()).toEqual(["https://github.com/rokartur/agent"]);
  expect(onboardingFile(fake.home).github_star_prompt_dismissed).toBe(true);
  expect(await invoke(app.page, "onboarding_state")).toMatchObject({ star_dismissed: true });
  expect(fake.lines("gh.log")).toEqual([
    "api /user/starred/rokartur/agent --silent",
    "api --method PUT /user/starred/rokartur/agent --silent",
  ]);
  await app.quit();

  // A star that works thanks without opening anything; an account that starred already is found by the check.
  const other = setUp({ gh: GH });
  const second = await launch(other.home, { ...other.env, ADE_ONBOARDING: "off" });
  await expectHome(second.page);
  expect(await invoke(second.page, "onboarding_star", { action: "star" })).toEqual({
    dismissed: true,
    starred: true,
    opened: false,
  });
  expect(await invoke(second.page, "onboarding_star", { action: "check" })).toEqual({
    dismissed: true,
    starred: true,
    opened: false,
  });
  expect(other.opened()).toEqual([]);
  await second.quit();
});
