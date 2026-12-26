// WIN-26..40: the first run and the welcome page, each test on a home of its own. Fakes stand in for npm, Claude Code
// and the GitHub CLI, first on a PATH that has only the system's folders after them, so nothing installs, signs in or
// reaches a network, and `ADE_FAKE_BROWSER` takes every link Agent would open. `ADE_ONBOARDING: "on"` gives these
// launches the production first run that the other suites turn off.
import { execFileSync } from "node:child_process";
import {
  appendFileSync,
  truncateSync,
  utimesSync,
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import { delimiter, dirname, join } from "node:path";
import type { Page } from "@playwright/test";
import {
  enableThreadWindows,
  expect,
  invoke,
  newHome,
  poppedTab,
  readIndex,
  seedIndex,
  show,
  test,
  withPopup,
} from "./app";

const CLAUDE_INSTALL = "npm install -g @agentclientprotocol/claude-agent-acp @anthropic-ai/claude-code";
const SIGN_IN_PAGE = "https://claude.ai/oauth/authorize?code=true&state=e2e";

// Logs each call; fails like a registry that refuses, or, with `npm-hang`, runs until stopped.
const NPM = `echo "$*" >> "$ADE_TEST_DIR/npm.log"
if [ -f "$ADE_TEST_DIR/npm-hang" ]; then cat /proc/$$/winpid > "$ADE_TEST_DIR/npm.pid" 2>/dev/null || echo $$ > "$ADE_TEST_DIR/npm.pid"; echo "fetching packages"; exec sleep 60; fi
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

// npm puts a `.cmd` beside each script for a Unix shell, and Windows runs that one. The others install a program.
const NPM_MAKES = new Set<string>(["npm", "claude", "claude-agent-acp", "codex"] satisfies Fake[]);
let shell = "";
let program = "";

/** Lets Windows run `file`, a script for a Unix shell, by its name: with the shell that comes with Git. */
function runOnWindows(file: string, name: string) {
  shell ||= join(execFileSync("git", ["--exec-path"], { encoding: "utf8" }).trim(), "..", "..", "..", "bin", "sh.exe");
  if (NPM_MAKES.has(name)) return writeFileSync(`${file}.cmd`, `@"${shell}" "%~dp0${name}" %*\r\n`);
  if (!program) {
    program = join(newHome(), "run.exe");
    const source = `fn main() {
    let script = std::env::current_exe().unwrap().with_extension("");
    let ran = std::process::Command::new(r"${shell}").arg(script).args(std::env::args_os().skip(1)).status().unwrap();
    std::process::exit(ran.code().unwrap());
}`;
    execFileSync("rustc", ["--crate-name", "run", "-o", program, "-"], { input: source });
  }
  copyFileSync(program, `${file}.exe`);
}

/** The folders of the system's own programs, git among them. */
function systemFolders() {
  if (process.platform !== "win32") return ["/usr/bin", "/bin", "/usr/sbin", "/sbin"];
  const root = process.env.SystemRoot!;
  const git = execFileSync("where", ["git.exe"], { encoding: "utf8" }).split(/\r?\n/)[0]!;
  return [join(root, "System32"), root, join(root, "System32", "WindowsPowerShell", "v1.0"), dirname(git)];
}

type Fake = "agent" | "agy" | "codex" | "npm" | "claude" | "claude-agent-acp" | "gh";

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
    if (process.platform === "win32") runOnWindows(file, name);
  }
  const env = {
    ADE_ONBOARDING: "on",
    PATH: [bin, ...systemFolders()].join(delimiter),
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
// The app writes the file on the first change, and `expect.poll` stops at a read that throws.
const onboardingFile = (home: string) => {
  const path = join(home, ".agents", "app", "onboarding.json");
  return (existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : {}) as Record<string, unknown>;
};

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
  // Agent, Antigravity, Claude Code and Codex lead, in that order; none of them is installed, so none reads Ready.
  const rows = ["agent serve", "Antigravity", "Claude Code", "Codex"].map((name) =>
    agents(app.page).getByText(name, { exact: true }),
  );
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
  // Agent's own is the README's for this system: Windows has no sh to pipe install.sh into.
  await expect(agents(app.page).getByRole("button", { name: "Set up agent serve" })).toHaveAttribute(
    "title",
    process.platform === "win32"
      ? 'Runs powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://agent.rokartur.com/install.ps1 | iex"'
      : "Runs curl -fsSL https://agent.rokartur.com/install.sh | sh",
  );
  await expect(welcome(app.page).getByText("Projects · after your first agent is ready")).toBeVisible();
  // Phones are set aside for now: the page does not mention them.
  await expect(welcome(app.page).getByText(/phone/i)).toHaveCount(0);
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

test("DOC-01: on Windows a folder the installer adds to the saved PATH counts without a restart", async ({
  launch,
}) => {
  test.skip(process.platform !== "win32" || !process.env.CI, "Changes the user's saved PATH: only for a CI runner.");
  const key = "[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)";
  const read = `${key}.GetValue('Path', '', 'DoNotExpandEnvironmentNames')`;
  const powershell = (script: string, value = "") =>
    execFileSync("powershell.exe", ["-NoProfile", "-Command", script], {
      encoding: "utf8",
      env: { ...process.env, ADE_TEST_PATH: value },
    });
  // As install.ps1 does: the folder goes to the end of the saved PATH, not to that of any running program.
  const fake = setUp({
    npm: `echo "$*" >> "$ADE_TEST_DIR/npm.log"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$ADE_TEST_DIR/add.ps1"`,
  });
  const added = join(fake.home, "added");
  mkdirSync(added);
  for (const [name, body] of [
    ["claude", CLAUDE],
    ["claude-agent-acp", `echo "claude-agent-acp 0.5.0"`],
  ] as const) {
    writeFileSync(join(added, name), `#!/bin/sh\n${body}\n`);
    runOnWindows(join(added, name), name);
  }
  writeFileSync(join(fake.dir, "add.ps1"), `${key}.SetValue('Path', "$(${read});${added}", 'ExpandString')\n`);
  const saved = powershell(`[Console]::Out.Write(${read})`);
  try {
    const app = await launch(fake.home, fake.env);
    await expect.poll(() => route(app.page), { timeout: 20_000 }).toBe("#/welcome");
    const setUpClaude = agents(app.page).getByRole("button", { name: "Set up Claude Code" });
    await expect(setUpClaude).toHaveAttribute("title", `Runs ${CLAUDE_INSTALL}`);
    await setUpClaude.click();
    // The programs are there only through the new folder. The row goes on to the sign-in in the same window.
    const steps = agents(app.page).getByRole("list", { name: "Set up Claude Code" });
    await expect(steps.getByRole("button", { name: "Open claude.ai" })).toBeVisible({ timeout: 30_000 });
    expect(fake.lines("npm.log")).toHaveLength(1);
    await app.quit();
  } finally {
    powershell(`${key}.SetValue('Path', $env:ADE_TEST_PATH, 'ExpandString')`, saved);
  }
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

test("WIN-37 import skips invalid histories and resumes after the hundredth conversation", async ({ launch }) => {
  const fake = setUp({});
  const repo = join(fake.home, "code", "batch");
  repository(repo, "https://github.com/example/batch.git");
  const ids = Array.from({ length: 108 }, (_, i) => `0f1e2d3c-0000-4000-8000-${String(i).padStart(12, "0")}`);
  claudeSessions(fake.home, repo, ids);
  const file = (i: number) =>
    join(fake.home, ".claude", "projects", repo.replace(/[^A-Za-z0-9]/g, "-"), ids[i] + ".jsonl");
  writeFileSync(file(0), "");
  writeFileSync(file(1), "not json\n");
  appendFileSync(file(2), "{}\n".repeat(99999));
  const large =
    JSON.stringify({
      type: "user",
      cwd: repo,
      sessionId: ids[3],
      message: { role: "user", content: "x".repeat(1024 * 1024) },
    }) + "\n";
  appendFileSync(file(3), large.repeat(32));
  // Sparse on macOS. A reader that missed the size check would still stop after the record limit.
  appendFileSync(file(4), "{}\n".repeat(100000));
  if (process.platform === "darwin") truncateSync(file(4), 2 ** 32 + 1);
  appendFileSync(file(5), "{}\n".repeat(99998));
  const now = Date.now() / 1000 - 60;
  ids.forEach((_, i) => utimesSync(file(i), now - i, now - i));
  const app = await launch(fake.home, { ...fake.env, ADE_ONBOARDING: "off" });
  await expectHome(app.page);
  const run = () => invoke(app.page, "onboarding_import", { path: repo, sources: ["claudeAgent"] });
  expect(await run()).toMatchObject({ imported: 100 });
  expect(importedFrom(fake.home, ids[5]).size).toBe(1);
  expect(await run()).toMatchObject({ imported: 3, already: 100 });
  expect(await run()).toMatchObject({ imported: 0, already: 103 });
  const all = new Set(
    readIndex(fake.home)
      .map((entry) => entry.agent_session)
      .filter(Boolean),
  );
  expect(all).toEqual(new Set(ids.slice(5)));
  await app.quit();
});

test("WIN-37 the project byte budget counts a rejected file and resets on the next import", async ({ launch }) => {
  test.skip(process.platform !== "darwin", "Uses a sparse APFS file.");
  const fake = setUp({});
  const repo = join(fake.home, "code", "budget");
  repository(repo, "https://github.com/example/budget.git");
  const huge = "0f1e2d3c-0000-4000-8000-000000000001";
  const small = "0f1e2d3c-0000-4000-8000-000000000002";
  claudeSessions(fake.home, repo, [small, huge]);
  const path = join(fake.home, ".claude", "projects", repo.replace(/[^A-Za-z0-9]/g, "-"), huge + ".jsonl");
  appendFileSync(path, "{}\n".repeat(100000));
  truncateSync(path, 2 ** 32);
  const app = await launch(fake.home, { ...fake.env, ADE_ONBOARDING: "off" });
  await expectHome(app.page);
  const run = () => invoke(app.page, "onboarding_import", { path: repo, sources: ["claudeAgent"] });
  expect(await run()).toMatchObject({ imported: 0, skipped: 2 });
  truncateSync(path, 2 ** 32 + 1);
  expect(await run()).toMatchObject({ imported: 1, skipped: 1 });
  expect(importedFrom(fake.home, small).size).toBe(1);
  await app.quit();
});

test("WIN-38 imported prompts keep their order and the next turn resumes each provider's original id", async ({
  launch,
}) => {
  const bridge = `exec "${process.execPath}" "$ADE_TEST_DIR/bridge.cjs"`;
  const fake = setUp({ codex: bridge, "claude-agent-acp": bridge });
  const repo = join(fake.home, "code", "resume");
  repository(repo, "https://github.com/example/resume.git");
  const claude = "0f1e2d3c-0000-4000-8000-000000000001";
  const codex = "0199a213-81c0-7800-8aa1-bbab2a035a53";
  claudeSessions(fake.home, repo, [claude]);
  const dir = join(fake.home, ".codex", "sessions", "2026", "12", "01");
  mkdirSync(dir, { recursive: true });
  const messages = [
    "<environment_context>\n  <cwd>/hidden</cwd>\n</environment_context>",
    "First request",
    "Second request",
  ];
  const records = [
    { type: "session_meta", payload: { id: codex, cwd: repo, source: "cli" } },
    ...messages.map((text) => ({
      type: "response_item",
      payload: { type: "message", role: "user", content: [{ type: "input_text", text }] },
    })),
  ];
  writeFileSync(
    join(dir, `rollout-2026-12-01T10-00-00-${codex}.jsonl`),
    records.map((item) => JSON.stringify({ ...item, timestamp: new Date().toISOString() })).join("\n") + "\n",
  );
  writeFileSync(
    join(fake.dir, "bridge.cjs"),
    String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  require("node:fs").appendFileSync(__dirname+"/calls",line+"\n");
  const {id,method,params}=JSON.parse(line);
  if(id===undefined)return;
  if(method==="initialize")return send({id,result:{protocolVersion:params.protocolVersion,agentCapabilities:{sessionCapabilities:{resume:{}}}}});
  if(method==="thread/resume")return send({id,result:{thread:{id:params.threadId},model:"fixture"}});
  if(method==="model/list")return send({id,result:{data:[],nextCursor:null}});
  if(method==="turn/start"){
    const turn={id:"t1",status:"completed"};
    send({id,result:{turn}});
    return send({method:"turn/completed",params:{threadId:params.threadId,turn}});
  }
  if(method==="session/prompt")return send({id,result:{stopReason:"end_turn"}});
  send({id,result:{}});
});
`,
  );
  const app = await launch(fake.home, { ...fake.env, ADE_ONBOARDING: "off" });
  await expectHome(app.page);
  expect(await invoke(app.page, "onboarding_import", { path: repo, sources: ["claudeAgent", "codex"] })).toMatchObject({
    imported: 2,
  });
  await app.quit();
  const next = await launch(fake.home, { ...fake.env, ADE_ONBOARDING: "off" });
  const chat = next.page.getByTestId("chat");
  const calls = () => fake.lines("calls").map((line) => JSON.parse(line));
  for (const id of [codex, claude]) {
    const [thread] = importedFrom(fake.home, id);
    await next.page.locator(`[data-session="${thread}"]`).click();
    await expect(chat.locator('[data-row="user"]')).toHaveText(
      id === codex ? [/First request/, /Second request/] : [/Prompt of/],
    );
    await expect(chat).not.toContainText("environment_context");
    const composer = chat.getByRole("textbox", { name: "Message" });
    await composer.fill("Continue.");
    await composer.press("Enter");
    const key = id === codex ? "threadId" : "sessionId";
    for (const method of id === codex ? ["thread/resume", "turn/start"] : ["session/resume", "session/prompt"]) {
      await expect.poll(() => calls().find((call) => call.method === method)?.params[key]).toBe(id);
    }
  }
  expect(calls().some((call) => ["thread/start", "session/new"].includes(call.method))).toBe(false);
  await next.quit();
});

test("WIN-40 the star prompt waits for idle, leaves the draft focused and stays dismissed in a separate window", async ({
  launch,
}) => {
  test.setTimeout(90000);
  const fake = setUp({ gh: GH });
  seedIndex(fake.home, [
    { id: "first", title: "First", cwd: fake.home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(fake.home, { ...fake.env, ADE_ONBOARDING: "off" });
  const { page } = app;
  const message = (target: Page) => target.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true });
  await expect(message(page)).toBeVisible();
  await page.evaluate(() => localStorage.setItem("agent:github-star-prompt:sent", "5"));
  await message(page).fill("Sixth prompt");
  await message(page).press("Enter");
  await expect.poll(() => fake.lines("gh.log")).toEqual(["api /user/starred/rokartur/agent --silent"]);
  await message(page).fill("Draft remains");
  await message(page).press("End");
  await message(page).press("x");
  await expect(message(page)).toBeFocused();
  const toast = page.getByText("Enjoying Agent?", { exact: true });
  await expect(toast).toHaveCount(0);
  await expect(toast).toBeVisible({ timeout: 40000 });
  await expect(message(page)).toBeFocused();
  await expect(message(page)).toHaveValue("Draft remainsx");
  await page.getByRole("button", { name: "Dismiss", exact: true }).click();
  await expect(toast).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => localStorage.getItem("agent:github-star-prompt:dismissed"))).toBe("true");
  await expect.poll(() => onboardingFile(fake.home).github_star_prompt_dismissed).toBe(true);
  await enableThreadWindows(page);
  await page.evaluate(() => localStorage.removeItem("agent:github-star-prompt:dismissed"));
  await page.locator('[data-session="first"]').click({ button: "right" });
  await page.getByRole("menuitem", { name: "Pop out into window" }).click();
  const target = await poppedTab(app.port, "chat", 2);
  await withPopup(app.port, target, async (popup) => {
    await expect(message(popup)).toHaveValue("Draft remainsx");
    expect(await invoke(popup, "onboarding_state")).toMatchObject({ star_dismissed: true });
    await message(popup).press("Enter");
    await expect
      .poll(() => popup.evaluate(() => localStorage.getItem("agent:github-star-prompt:dismissed")))
      .toBe("true");
    await expect(popup.getByText("Enjoying Agent?", { exact: true })).toHaveCount(0);
  });
  expect(fake.lines("gh.log")).toHaveLength(1);
  expect(fake.opened()).toEqual([]);
  await app.quit();
});

test("WIN-26 cancelling leaves the welcome page empty and picking a folder starts the first session there", async ({
  launch,
}) => {
  const fake = setUp({});
  const folder = join(fake.home, "test project");
  mkdirSync(folder);
  const choose = (page: Page) => welcome(page).getByRole("button", { name: "Choose folder…" });
  const cancelled = await launch(fake.home, { ...fake.env, ADE_FAKE_PICKED_FOLDER: "" });
  await choose(cancelled.page).click();
  await expect(choose(cancelled.page)).toBeEnabled();
  expect(await route(cancelled.page)).toBe("#/welcome");
  expect(await invoke(cancelled.page, "sessions")).toEqual([]);
  expect(await invoke(cancelled.page, "onboarding_state")).toMatchObject({ completed_at: null });
  await cancelled.quit();
  const app = await launch(fake.home, { ...fake.env, ADE_FAKE_PICKED_FOLDER: folder });
  await choose(app.page).click();
  await expect.poll(() => route(app.page)).toBe("#/");
  const chat = app.page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", /.+/);
  const id = await chat.getAttribute("data-thread");
  const sessions = readIndex(fake.home).filter((record) => record.kind === undefined);
  expect([...new Set(sessions.map((record) => record.id))]).toEqual([id]);
  expect(sessions.at(-1)?.cwd).toBe(folder);
  expect(onboardingFile(fake.home).onboarding_completed_at).toBeTruthy();
  await app.quit();
});

test("WIN-35 Set up all runs one installer at a time and a failure does not block the next agent", async ({
  launch,
}) => {
  const fake = setUp({
    npm: `echo "start $*" >> "$ADE_TEST_DIR/order"
case "$*" in *claude*) sleep 1;; esac
echo "end $*" >> "$ADE_TEST_DIR/order"
exit 1`,
    // Agent and Antigravity are set up already: their installers would reach the network.
    agent: `[ "$1" = --version ] && echo "agent 9.9.9" && exit 0; exit 1`,
    agy: `[ "$1" = --version ] && echo "agy 9.9.9" && exit 0; exit 1`,
  });
  const profile = join(fake.home, ".agents", "app", "accounts", "Antigravity", ".default", "antigravity-acp");
  mkdirSync(profile, { recursive: true });
  writeFileSync(join(profile, "antigravity-oauth-token"), "fixture");
  writeFileSync(
    join(fake.home, ".agents", "accounts.json"),
    JSON.stringify({ openai: [{ name: "openai", type: "api_key", key: "fixture" }] }),
    { mode: 0o600 },
  );
  const app = await launch(fake.home, fake.env);
  await expect(agents(app.page).getByText("Ready", { exact: true })).toHaveCount(3);
  await welcome(app.page).getByRole("button", { name: "Set up all", exact: true }).click();
  const first = CLAUDE_INSTALL.replace(/^npm /, "");
  const second = "install -g @openai/codex";
  await expect
    .poll(() => fake.lines("order"), { timeout: 25000 })
    .toEqual([`start ${first}`, `end ${first}`, `start ${second}`, `end ${second}`]);
  await expect(agents(app.page).getByRole("alert").first()).toContainText("The installer exited with code 1");
  await welcome(app.page).getByRole("button", { name: "Start", exact: true }).click();
  await expectHome(app.page);
  expect(await invoke(app.page, "sessions")).toEqual([]);
  expect(fake.opened()).toEqual([]);
  await app.quit();
});

test("WIN-39: Phone opens direct pairing settings without enabling remote access", async ({ launch }) => {
  const fake = setUp({ npm: NPM });
  const app = await launch(fake.home, { ...fake.env, AGENT_FEATURE_FLAGS: "phones" });
  const page = app.page;
  await welcome(page)
    .getByRole("checkbox", { name: /pair a phone/ })
    .click();
  await welcome(page).getByRole("button", { name: "Start without an agent" }).click();
  const settings = page.getByRole("region", { name: "Settings", exact: true });
  await expect(settings.getByText("Turn client access on to pair a device.")).toBeVisible();
  await expect(settings.getByText(/T3 Connect/)).toHaveCount(0);
  const access = settings.getByRole("switch", { name: "Client access", exact: true });
  await expect(access).toHaveAttribute("aria-checked", "false");
  await access.click();
  await page.getByRole("dialog", { name: "Turn on client access?" }).getByRole("button", { name: "Turn on" }).click();
  await settings.getByRole("button", { name: "Create link" }).click();
  const dialog = page.getByRole("dialog", { name: "Create pairing link" });
  await dialog.getByLabel("Client label (optional)").fill("Phone");
  await dialog.getByRole("button", { name: "Read only" }).click();
  await dialog.getByRole("button", { name: "Create link" }).click();
  const ticket = page.getByRole("dialog", { name: "Pair a device" });
  await expect(ticket.getByRole("img", { name: "Pairing link. Scan to open on another device" })).toBeVisible();
  await expect(ticket.getByText("Pairing code", { exact: true })).toBeVisible();
  expect(fake.opened()).toEqual([]);
  await app.quit();
});

test("WIN-39: selecting a project opens the session before the phone settings", async ({ launch }) => {
  const fake = setUp({});
  const folder = join(fake.home, "phone project");
  mkdirSync(folder);
  const app = await launch(fake.home, { ...fake.env, ADE_FAKE_PICKED_FOLDER: folder, AGENT_FEATURE_FLAGS: "phones" });
  const page = app.page;
  await welcome(page)
    .getByRole("checkbox", { name: /pair a phone/ })
    .click();
  await welcome(page).getByRole("button", { name: "Choose folder…" }).click();
  const settings = page.getByRole("region", { name: "Settings", exact: true });
  await expect(settings.getByText("Turn client access on to pair a device.")).toBeVisible();
  expect(
    readIndex(fake.home)
      .filter((record) => record.kind === undefined)
      .at(-1)?.cwd,
  ).toBe(folder);
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", /.+/);
  await app.quit();
});
