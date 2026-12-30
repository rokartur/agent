// Add project from Home, as T3 Code's palette page: its sources and keys, the folder browser with matching and Tab
// completion, a folder made on the way, the native chooser, a new repository with and without a Git identity, clones of
// local fixtures (by Git URL, and by GitHub name through a fake gh), a conflict, a failure and its retry, a cancel, a
// clone an app quit cut short, and a folder of 500 folders. Every home is /tmp/ade-t3-6517-add-project-*; the app's git
// may only read local files, and its gh answers from the script below, so nothing here reaches a network or an account.
import { execFileSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import type { Page } from "@playwright/test";
import { expect, invoke, readIndex, removeHome, test } from "./app";
import { seedSettings } from "./sidebar-helpers";

test.skip(process.platform === "win32", "the fake git and gh are sh scripts");

// Read as the file loads, so on Windows, which has no /bin/sh, it must not stop the whole suite.
const REAL_GIT =
  process.platform === "win32" ? "git" : execFileSync("/bin/sh", ["-c", "command -v git"], { encoding: "utf8" }).trim();
const homes: string[] = [];

function removeHomes() {
  for (const home of homes) removeHome(home);
}

test.afterAll(async () => {
  // A clone a test held gives up once git-stop exists, so no git outlives the suite.
  for (const home of homes) if (existsSync(home)) writeFileSync(join(home, "git-stop"), "");
  await delay(300);
  // CEF can write into a home for a moment after its app quit.
  await expect
    .poll(
      async () => {
        removeHomes();
        await delay(100);
        return homes.filter((home) => existsSync(home));
      },
      { message: "the add-project homes are gone", timeout: 15_000 },
    )
    .toEqual([]);
});

type Sandbox = { home: string; env: Record<string, string> };

/** A home of its own with a known Git identity, a git that reaches only local files, and a gh that answers here. */
function sandbox(options: { github?: boolean; picked?: boolean } = {}): Sandbox {
  const home = mkdtempSync("/tmp/ade-t3-6517-add-project-");
  // A worker Playwright replaces after a failure skips afterAll; its exit still takes the homes along.
  if (homes.length === 0) process.once("exit", removeHomes);
  homes.push(home);
  const bin = join(home, "bin");
  mkdirSync(bin);
  const fixture = join(home, "fixtures", "demo");
  writeScript(
    join(bin, "git"),
    `#!/bin/sh
# The real git, but a clone waits while git-hold exists (and fails once git-stop does), and the GitHub fixture's URLs
# clone its local copy.
if [ "$1" = clone ]; then
  while [ -e "${home}/git-hold" ]; do
    if [ -e "${home}/git-stop" ]; then echo "fatal: the test stopped this clone" >&2; exit 128; fi
    sleep 0.1
  done
  for arg do
    shift
    case "$arg" in
      https://github.com/octo/demo|https://github.com/octo/demo.git|git@github.com:octo/demo.git|https://bitbucket.org/octo/demo.git) arg="${fixture}" ;;
    esac
    set -- "$@" "$arg"
  done
fi
exec "${REAL_GIT}" "$@"
`,
  );
  writeScript(
    join(bin, "gh"),
    `#!/bin/sh
# GitHub CLI as the test sets it: signed in while gh-ready exists, and one repository, octo/demo.
if [ "$1" = --version ]; then echo "gh version 2.83.0 (2025-11-04)"; exit 0; fi
if [ "$1" = auth ] && [ "$2" = status ]; then
  if [ -e "${home}/gh-ready" ]; then
    echo '{"hosts":{"github.com":[{"state":"success","active":true,"host":"github.com","login":"octo","tokenSource":"keyring"}]}}'
    exit 0
  fi
  echo '{"hosts":{}}'
  exit 1
fi
if [ "$1" = repo ] && [ "$2" = create ]; then
  echo "$*" > "${home}/gh-create"
  echo "https://github.com/octo/$3"
  exit 0
fi
if [ "$1" = repo ] && [ "$2" = view ] && [ "$3" = octo/demo ]; then
  echo '{"nameWithOwner":"octo/demo","url":"https://github.com/octo/demo","sshUrl":"git@github.com:octo/demo.git"}'
  exit 0
fi
if [ "$1" = repo ] && [ "$2" = view ]; then
  echo "GraphQL: Could not resolve to a Repository with the name '$3'. (repository)" >&2
  exit 1
fi
echo "gh: this test answers only --version, auth status and repo view" >&2
exit 1
`,
  );
  if (options.github) writeFileSync(join(home, "gh-ready"), "");
  identity(home, true);
  const env: Record<string, string> = {
    PATH: `${bin}:/usr/bin:/bin`,
    GIT_ALLOW_PROTOCOL: "file",
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_CONFIG_GLOBAL: join(home, ".gitconfig"),
    XDG_CONFIG_HOME: join(home, ".config"),
  };
  if (options.picked) {
    mkdirSync(join(home, "picked"));
    env.ADE_FAKE_PICKED_FOLDER = join(home, "picked");
  }
  return { home, env };
}

function writeScript(path: string, text: string) {
  writeFileSync(path, text);
  chmodSync(path, 0o755);
}

/** The app's Git identity: a name and email, or none, with Git told not to guess one from the machine. */
function identity(home: string, known: boolean) {
  const user = known ? "\tname = Agent Test\n\temail = agent-test@example.invalid\n" : "\tuseConfigOnly = true\n";
  writeFileSync(join(home, ".gitconfig"), `[user]\n${user}[commit]\n\tgpgsign = false\n`);
}

const FIXTURE_ENV = {
  PATH: "/usr/bin:/bin",
  GIT_CONFIG_NOSYSTEM: "1",
  GIT_CONFIG_GLOBAL: "/dev/null",
  GIT_AUTHOR_NAME: "Fixture",
  GIT_AUTHOR_EMAIL: "fixture@example.invalid",
  GIT_COMMITTER_NAME: "Fixture",
  GIT_COMMITTER_EMAIL: "fixture@example.invalid",
};

/** The real git in `cwd`, with none of the user's configuration. */
function git(cwd: string, ...args: string[]) {
  return execFileSync(REAL_GIT, args, { cwd, env: { ...FIXTURE_ENV, HOME: cwd }, encoding: "utf8", stdio: "pipe" });
}

/** A repository with one commit at `path`, the fixture a clone copies. */
function fixtureRepository(path: string, readme: string) {
  mkdirSync(path, { recursive: true });
  git(path, "init", "--quiet", "--initial-branch=main");
  writeFileSync(join(path, "README.md"), readme);
  git(path, "add", "README.md");
  git(path, "commit", "--quiet", "--no-gpg-sign", "--message", "Fixture");
}

const chat = (page: Page) => page.getByTestId("chat");
const composer = (page: Page) => chat(page).getByRole("textbox", { name: "Message", exact: true });
const toasts = (page: Page) => page.locator("#toasts");

/** The banner over the composer of a project whose clone has not finished. */
const banner = (page: Page) => page.getByRole("region", { name: "Repository clone" });

/** The projects the store registered, from its index; none while the index is being written. */
function projects(home: string): unknown[] {
  try {
    return readIndex(home)
      .filter((record) => record.kind === "project")
      .map((record) => record.path);
  } catch {
    return [];
  }
}

async function palette(page: Page) {
  const dialog = page.getByRole("dialog", { name: "Add project" });
  await expect(dialog).toBeVisible();
  const field = dialog.locator('input[role="combobox"]').first();
  await expect(field).toBeFocused();
  return { dialog, field, options: dialog.getByRole("listbox").getByRole("option") };
}

/** Add project from Home's button, where a window without sessions starts. */
async function openFromHome(page: Page) {
  await chat(page).getByRole("button", { name: "Add project" }).click();
  return palette(page);
}

test("CHAT-63: a prompt waits for the clone and is delivered exactly once", async ({ launch }) => {
  test.setTimeout(90000);
  const { home, env } = sandbox();
  const source = join(home, "fixtures", "demo");
  fixtureRepository(source, "# Demo fixture\n");
  writeFileSync(join(home, "git-hold"), "");
  writeScript(join(home, "bin", "agent"), `#!/bin/sh\nexec "${process.env.ADE_APP}" --fake-agent\n`);
  seedSettings(home, { agents: { "agent serve": { command: [process.env.ADE_APP!, "--fake-agent"] } } });
  env.ADE_FAKE_REPLY = "Clone ready";
  const first = await launch(home, env, { inheritEnv: false });
  const { dialog, field, options } = await openFromHome(first.page);
  await options.filter({ hasText: "Git URL" }).click();
  await field.fill(`file://${source}`);
  await field.press("Enter");
  await field.fill("~/held");
  await expect(dialog.getByRole("button", { name: "Create & Clone (Enter)" })).toBeVisible();
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  const { page } = first;
  await expect(banner(page)).toContainText("Cloning");
  await composer(page).fill("Inspect README");
  await composer(page).press("Enter");
  await expect(chat(page).getByText("Your message will send when cloning finishes.")).toBeVisible();
  await expect(chat(page).locator('[data-row="user"]')).toHaveCount(0);
  rmSync(join(home, "git-hold"));
  await expect(chat(page).locator('[data-row="text"]')).toHaveText([/Clone ready/], { timeout: 30000 });
  await expect(chat(page).locator('[data-row="user"]')).toHaveText([/Inspect README/]);
  expect(existsSync(join(home, "held", "README.md"))).toBe(true);
  await first.quit();
});

test("a clone the app quit during stays blocked after a restart, says why, and retries", async ({ launch }) => {
  test.setTimeout(120_000);
  const { home, env } = sandbox();
  const source = join(home, "fixtures", "demo");
  fixtureRepository(source, "# Demo fixture\n");
  writeFileSync(join(home, "git-hold"), "");
  const first = await launch(home, env, { inheritEnv: false });
  const { dialog, field, options } = await openFromHome(first.page);
  await options.filter({ hasText: "Git URL" }).click();
  await field.fill(`file://${source}`);
  await field.press("Enter");
  await field.fill("~/held");
  await expect(dialog.getByRole("button", { name: "Create & Clone (Enter)" })).toBeVisible();
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  const held = join(home, "held");
  // The store writes the clone down before git starts, so a restart still knows about it.
  const ledger = join(home, ".agents", "app", "project-clones.json");
  await expect.poll(() => existsSync(ledger) && readFileSync(ledger, "utf8").includes(held)).toBe(true);
  await expect(banner(first.page).getByRole("button", { name: "Cancel clone" })).toBeVisible();
  expect(await invoke(first.page, "project_clone_block_reason", { path: held })).toBeTruthy();
  await first.quit();
  // The held git outlives its app: let it fail first, so it cannot clone behind the restarted app's back.
  writeFileSync(join(home, "git-stop"), "");
  await delay(500);
  rmSync(join(home, "git-hold"));
  rmSync(join(home, "git-stop"));
  expect(readdirSync(held)).toEqual([]);

  const second = await launch(home, env, { inheritEnv: false });
  await expect(toasts(second.page).getByText("Failed to clone held").first()).toBeVisible();
  await expect(toasts(second.page).getByText("Agent quit before the clone finished.").first()).toBeVisible();
  expect(await invoke(second.page, "project_clone_block_reason", { path: held })).toBeTruthy();
  await toasts(second.page).getByRole("button", { name: "Retry" }).first().click();
  await expect.poll(() => existsSync(join(held, "README.md")), { timeout: 30_000 }).toBe(true);
  await expect.poll(() => invoke(second.page, "project_clone_block_reason", { path: held })).toBeNull();
  await expect.poll(() => existsSync(ledger)).toBe(false);
  await second.quit();
});

for (const publish of [false, true])
  test(`PRJ-02: exact project path and private publication after ${publish ? "confirmation" : "cancellation"}`, async ({
    launch,
  }) => {
    const { home, env } = sandbox({ github: true });
    const base = join(home, ".agents", "app", "projects");
    mkdirSync(join(base, "taken"), { recursive: true });
    const app = await launch(home, env, { inheritEnv: false });
    const { dialog, field, options } = await openFromHome(app.page);
    await options.filter({ hasText: "New project" }).click();
    await field.fill("Taken");
    await field.press("Enter");
    await expect(
      toasts(app.page)
        .getByText(/already exists.*different project name/)
        .first(),
    ).toBeVisible();
    expect(readdirSync(join(base, "taken"))).toEqual([]);
    expect(existsSync(join(base, "taken-2"))).toBe(false);
    await field.fill("Private Demo");
    const host = dialog.getByRole("combobox", { name: "Publish repository" });
    await expect(host).toHaveValue("");
    await host.selectOption("github");
    await field.press("Enter");
    const ask = app.page.getByRole("alertdialog", { name: "Publish private-demo as private?" });
    await expect(ask).toContainText("private repository private-demo on GitHub");
    const made = join(base, "private-demo"),
      marker = join(home, "gh-create");
    expect(existsSync(marker)).toBe(false);
    expect(readFileSync(join(made, "README.md"), "utf8")).toContain("# Private Demo");
    expect(existsSync(join(made, "assets", "icon.svg"))).toBe(true);
    await ask.getByRole("button", { name: publish ? "Confirm" : "Cancel" }).click();
    await expect(composer(app.page)).toBeVisible();
    expect(projects(home)).toContain(made);
    if (publish)
      expect(readFileSync(marker, "utf8").trim()).toBe(
        "repo create private-demo --private --source=. --remote=origin --push",
      );
    else expect(existsSync(marker)).toBe(false);
    await app.quit();
  });
