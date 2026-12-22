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
const toasts = (page: Page) => page.locator(".add-project-toasts");

/** Only the front toast is interactive until the pointer opens the stack. Ignore a leaving copy. */
async function retryClone(page: Page, name: string) {
  const list = toasts(page).locator("ol");
  await list.hover();
  await expect(list).toHaveAttribute("data-expanded", "true");
  const failed = list.locator("li:not([inert])").filter({ hasText: "Failed to clone " + name });
  await failed.getByRole("button", { name: "Retry", exact: true }).click();
}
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
  const field = dialog.locator('input[role="combobox"]');
  await expect(field).toBeFocused();
  return { dialog, field, options: dialog.getByRole("listbox").getByRole("option") };
}

/** Add project from Home's button, where a window without sessions starts. */
async function openFromHome(page: Page) {
  await chat(page).getByRole("button", { name: "Add project" }).click();
  return palette(page);
}

/** Add project again from the command palette, once a project is open. */
async function openFromCommands(page: Page) {
  await page.keyboard.press("ControlOrMeta+k");
  await page.keyboard.type("Add project");
  await page.keyboard.press("Enter");
  return palette(page);
}

test("Add project opens from Home with nothing highlighted; the keys walk its sources, a flow and back out", async ({
  launch,
}) => {
  const { home, env } = sandbox();
  const app = await launch(home, env, { inheritEnv: false });
  const { dialog, field, options } = await openFromHome(app.page);
  await expect(field).toHaveAccessibleName("Search...");
  await expect(options).toHaveText([/^New project/, /^Local folder/, /^Git URL/, /^GitHub repository/]);
  await expect(dialog.locator('[role="option"][aria-selected="true"]')).toHaveCount(0);
  const footer = dialog.locator(".ap-footer");
  await expect(footer).toHaveText(/^Navigate\s*Enter\s*Select\s*Backspace\s*Back\s*Esc\s*Back$/);

  // gh without a login: GitHub is off, says how to set it up, and a click on it does nothing.
  const github = options.filter({ hasText: "GitHub repository" });
  await expect(github.getByRole("button", { name: /^Setup Required: Run `gh auth login`/ })).toBeVisible();
  await expect(github).toHaveAttribute("aria-disabled", "true");
  await github.getByText("GitHub repository", { exact: true }).click();
  await expect(field).toHaveAccessibleName("Search...");

  await field.press("ArrowDown");
  await expect(options.nth(0)).toHaveAttribute("aria-selected", "true");
  await field.press("ArrowDown");
  await expect(options.nth(1)).toHaveAttribute("aria-selected", "true");
  await field.press("ArrowUp");
  await field.press("ArrowUp");
  // Above the first row the highlight wraps to the last one it can take: Git URL, as GitHub is off.
  await expect(options.nth(2)).toHaveAttribute("aria-selected", "true");

  // Typing clears the highlight; Enter still takes the first match.
  await field.pressSequentially("url");
  await expect(options).toHaveText([/^Git URL/]);
  await expect(dialog.locator('[role="option"][aria-selected="true"]')).toHaveCount(0);
  await field.press("Enter");
  await expect(field).toHaveAccessibleName("Enter Git clone URL");
  await expect(field).toHaveValue("");
  await expect(dialog.getByText("Enter a Git clone URL and press Enter to continue.")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Continue (Enter)" })).toBeDisabled();
  await expect(footer).toHaveText(/^Navigate\s*Enter\s*Continue\s*Backspace\s*Back\s*Esc\s*Back$/);

  // Backspace in an empty field and Escape step back to the sources and the query they had.
  await field.press("Backspace");
  await expect(field).toHaveAccessibleName("Search...");
  await expect(field).toHaveValue("url");
  await field.press("Enter");
  await expect(field).toHaveAccessibleName("Enter Git clone URL");
  await field.press("Escape");
  await expect(field).toHaveAccessibleName("Search...");
  await expect(field).toHaveValue("url");
  await field.fill("");
  await expect(options).toHaveCount(4);
  // Escape on the sources leaves Add project for the command palette it belongs to.
  await field.press("Escape");
  await expect(dialog).toHaveCount(0);
  await app.quit();
});

test("Local folder lists home, matches as you type, completes with Tab and adds the folder with Mod+Enter", async ({
  launch,
}) => {
  const { home, env } = sandbox();
  for (const name of ["alpha/src", "alpine", "beta"]) mkdirSync(join(home, "code", name), { recursive: true });
  const app = await launch(home, env, { inheritEnv: false });
  const { dialog, field, options } = await openFromHome(app.page);
  await options.filter({ hasText: "Local folder" }).click();
  await expect(field).toHaveValue("~/");
  await expect(field).toHaveAccessibleName("Enter path (e.g. ~/projects/my-app)");
  await expect(dialog.locator(".ap-group-label")).toHaveText("Directories");
  await expect(dialog.getByRole("option", { name: "code", exact: true })).toBeVisible();
  // Home itself has no parent row.
  await expect(dialog.getByRole("option", { name: "..", exact: true })).toHaveCount(0);
  await expect(dialog.getByRole("button", { name: /^Open in (Finder|Explorer|Files)$/ })).toBeVisible();

  await field.pressSequentially("code/al");
  await expect(options).toHaveText(["..", "alpha", "alpine"]);
  await field.press("Tab");
  await expect(field).toHaveValue("~/code/alp");
  await field.press("h");
  await field.press("Tab");
  await expect(field).toHaveValue("~/code/alpha/");
  await expect(options).toHaveText(["..", "src"]);
  await expect(dialog.getByRole("button", { name: "Add (Enter)" })).toBeVisible();

  // A highlighted row takes Enter and Tab, so the typed path's button asks for the modifier.
  await field.press("ArrowDown");
  await expect(dialog.getByRole("option", { name: "..", exact: true })).toHaveAttribute("aria-selected", "true");
  await expect(dialog.getByRole("button", { name: /^Add \((⌘|Ctrl) Enter\)$/ })).toBeVisible();
  await field.press("Tab");
  await expect(field).toHaveValue("~/code/");
  await expect(options).toHaveText(["..", "alpha", "alpine", "beta"]);
  await field.press("ArrowDown");
  await field.press("ArrowDown");
  await expect(dialog.getByRole("option", { name: "alpha", exact: true })).toHaveAttribute("aria-selected", "true");
  await field.press("Enter");
  await expect(field).toHaveValue("~/code/alpha/");
  await field.press("ArrowDown");
  await field.press("ControlOrMeta+Enter");
  await expect(dialog).toHaveCount(0);
  await expect.poll(() => projects(home)).toContain(join(home, "code", "alpha"));
  await expect(chat(app.page).getByRole("button", { name: "Add project" })).toHaveCount(0);
  await expect(composer(app.page)).toBeVisible();
  await app.quit();
});

test("Local folder makes a missing folder, and refuses a file and a relative path", async ({ launch }) => {
  const { home, env } = sandbox();
  writeFileSync(join(home, "notes.txt"), "not a folder\n");
  const app = await launch(home, env, { inheritEnv: false });
  const { dialog, field, options } = await openFromHome(app.page);
  await options.filter({ hasText: "Local folder" }).click();
  await expect(field).toHaveValue("~/");

  await field.fill("./nested");
  await expect(dialog.getByText("Relative paths require an active project.")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Add (Enter)" })).toBeDisabled();

  await field.fill("~/notes.txt");
  await expect(dialog.getByRole("button", { name: "Create & Add (Enter)" })).toBeVisible();
  await field.press("Enter");
  await expect(toasts(app.page).getByText("Failed to add project").first()).toBeVisible();
  const notFolder = `Workspace root is not a directory: ${join(home, "notes.txt")}`;
  await expect(toasts(app.page).getByText(notFolder).first()).toBeVisible();
  await expect(dialog).toBeVisible();
  expect(readFileSync(join(home, "notes.txt"), "utf8")).toBe("not a folder\n");

  await field.fill("~/fresh/new-app");
  await expect(dialog.getByRole("button", { name: "Create & Add (Enter)" })).toBeVisible();
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  const made = join(home, "fresh", "new-app");
  expect(existsSync(made)).toBe(true);
  await expect.poll(() => projects(home)).toContain(made);
  await app.quit();
});

test("Open in Finder adds the folder the native chooser returns", async ({ launch }) => {
  const { home, env } = sandbox({ picked: true });
  const app = await launch(home, env, { inheritEnv: false });
  const { dialog, options } = await openFromHome(app.page);
  // The sources list browses nothing, so it has no chooser.
  await expect(dialog.getByRole("button", { name: /^Open in / })).toHaveCount(0);
  await options.filter({ hasText: "Local folder" }).click();
  await dialog.getByRole("button", { name: /^Open in (Finder|Explorer|Files)$/ }).click();
  await expect(dialog).toHaveCount(0);
  await expect.poll(() => projects(home)).toContain(join(home, "picked"));
  await expect(composer(app.page)).toBeVisible();
  await app.quit();
});

test("New project makes a repository with a first commit, or says it could not commit without a Git identity", async ({
  launch,
}) => {
  const { home, env } = sandbox();
  const root = join(home, ".agents", "app", "projects");
  const app = await launch(home, env, { inheritEnv: false });
  let { dialog, field, options } = await openFromHome(app.page);
  await options.filter({ hasText: "New project" }).click();
  await expect(field).toHaveAccessibleName("Project name");
  const summary = dialog.locator(".ap-summary");
  await expect(summary).toContainText("New project");
  await expect(summary).toContainText(`Goes in ${root}`);
  await expect(dialog.getByRole("button", { name: "Create (Enter)" })).toBeDisabled();

  // Its one row leads back to adding an existing project.
  await expect(options).toHaveText([/^Add existing project\s*Open a folder or clone a repository$/]);
  await field.press("ArrowDown");
  await expect(options.first()).toHaveAttribute("aria-selected", "true");
  await field.press("Enter");
  await expect(field).toHaveAccessibleName("Search...");

  await options.filter({ hasText: "New project" }).click();
  await field.pressSequentially("Demo App");
  const made = join(root, "demo-app");
  await expect(summary).toContainText(`Creates ${made}`);
  await expect(dialog.getByRole("button", { name: "Create (Enter)" })).toBeEnabled();
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(toasts(app.page).getByText("Created Demo App", { exact: true }).first()).toBeVisible();
  await expect.poll(() => projects(home)).toContain(made);
  expect(git(made, "log", "-1", "--format=%s").trim()).toBe("Initial commit");
  expect(readFileSync(join(made, "README.md"), "utf8")).toContain("# Demo App");
  await expect(composer(app.page)).toBeVisible();

  identity(home, false);
  ({ dialog, field, options } = await openFromCommands(app.page));
  await options.filter({ hasText: "New project" }).click();
  await field.fill("No Identity");
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(toasts(app.page).getByText("Created No Identity without a first commit").first()).toBeVisible();
  await expect(
    toasts(app.page)
      .getByText(/Git has no name or email on this machine\./)
      .first(),
  ).toBeVisible();
  const uncommitted = join(root, "no-identity");
  await expect.poll(() => projects(home)).toContain(uncommitted);
  expect(existsSync(join(uncommitted, ".git"))).toBe(true);
  expect(() => git(uncommitted, "rev-parse", "--verify", "HEAD")).toThrow();
  await app.quit();
});

test("Git URL clones a local fixture after the palette closes, and a folder with files in it is refused", async ({
  launch,
}) => {
  const { home, env } = sandbox();
  const source = join(home, "fixtures", "demo");
  fixtureRepository(source, "# Demo fixture\n");
  mkdirSync(join(home, "taken"));
  writeFileSync(join(home, "taken", "notes.txt"), "mine\n");
  const app = await launch(home, env, { inheritEnv: false });
  let { dialog, field, options } = await openFromHome(app.page);
  await options.filter({ hasText: "Git URL" }).click();
  await field.fill(`file://${source}`);
  await expect(dialog.getByRole("button", { name: "Continue (Enter)" })).toBeEnabled();
  await field.press("Enter");

  // The destination step: the repository above, the folder the clone makes at the end of the path.
  await expect(field).toHaveValue("~/demo");
  await expect(field).toHaveAccessibleName("Enter path (e.g. ~/projects/my-app)");
  const summary = dialog.locator(".ap-summary");
  await expect(summary).toContainText("Repository");
  await expect(summary).toContainText(`file://${source}`);
  await expect(dialog.locator(".ap-group-label").last()).toHaveText("Select where to clone");

  // A folder with files in it is not the clone's to fill.
  await field.fill("~/taken");
  await expect(dialog.getByRole("button", { name: "Clone (Enter)" })).toBeVisible();
  await field.press("Enter");
  await expect(toasts(app.page).getByText("Clone failed").first()).toBeVisible();
  await expect(toasts(app.page).getByText("Destination path already exists and is not empty.").first()).toBeVisible();
  await expect(dialog).toBeVisible();
  expect(readFileSync(join(home, "taken", "notes.txt"), "utf8")).toBe("mine\n");

  await field.fill("~/demo");
  await expect(dialog.getByRole("button", { name: "Create & Clone (Enter)" })).toBeVisible();
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  const clone = join(home, "demo");
  await expect.poll(() => projects(home)).toContain(clone);
  await expect.poll(() => existsSync(join(clone, "README.md")), { timeout: 30_000 }).toBe(true);
  expect(readFileSync(join(clone, "README.md"), "utf8")).toBe("# Demo fixture\n");
  await expect.poll(() => invoke(app.page, "project_clone_block_reason", { path: clone })).toBeNull();
  await expect(composer(app.page)).toBeVisible();

  // The second Add project of the window starts from the command palette.
  ({ dialog, field, options } = await openFromCommands(app.page));
  await expect(options).toHaveCount(4);
  await field.press("Escape");
  await expect(dialog).toHaveCount(0);
  await app.quit();
});

test("GitHub repository looks the name up with gh and clones it, after saying what is missing or wrong", async ({
  launch,
}) => {
  // PRJ-23: missing gh and a signed-out gh need different recovery instructions.
  const missingCli = sandbox();
  rmSync(join(missingCli.home, "bin", "gh"));
  const withoutCli = await launch(missingCli.home, missingCli.env, { inheritEnv: false });
  const source = (await openFromHome(withoutCli.page)).options.filter({ hasText: "GitHub repository" });
  await expect(
    source.getByRole("button", { name: /^Setup Required: Install the GitHub command-line tool/ }),
  ).toBeVisible();
  await expect(source).toHaveAttribute("aria-disabled", "true");
  await withoutCli.quit();

  const { home, env } = sandbox({ github: true });
  fixtureRepository(join(home, "fixtures", "demo"), "# octo/demo\n");
  const app = await launch(home, env, { inheritEnv: false });
  const { dialog, field, options } = await openFromHome(app.page);
  const github = options.filter({ hasText: "GitHub repository" });
  await expect(github).not.toHaveAttribute("aria-disabled", "true");
  await expect(github.getByText("Setup Required")).toHaveCount(0);
  await github.click();
  await expect(field).toHaveAccessibleName("Enter GitHub repository (owner/repo)");
  await expect(dialog.getByText("Enter a repository path and press Enter to look it up.")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Lookup (Enter)" })).toBeDisabled();

  // An owner alone is not a repository yet.
  await field.fill("octo/");
  await field.press("Enter");
  await expect(toasts(app.page).getByText("Repository name incomplete").first()).toBeVisible();
  await expect(toasts(app.page).getByText("Enter the full owner/repository name.").first()).toBeVisible();
  await field.fill("octo/missing");
  await field.press("Enter");
  await expect(toasts(app.page).getByText("Repository lookup failed").first()).toBeVisible();
  const missing = /Could not resolve to a Repository with the name 'octo\/missing'/;
  await expect(toasts(app.page).getByText(missing).first()).toBeVisible();
  await expect(field).toHaveAccessibleName("Enter GitHub repository (owner/repo)");

  await field.fill("octo/demo");
  await field.press("Enter");
  await expect(field).toHaveValue("~/demo");
  const summary = dialog.locator(".ap-summary");
  await expect(summary).toContainText("octo/demo");
  await expect(summary).toContainText("https://github.com/octo/demo");
  await expect(dialog.getByRole("button", { name: "Create & Clone (Enter)" })).toBeVisible();
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  const clone = join(home, "demo");
  await expect.poll(() => existsSync(join(clone, "README.md")), { timeout: 30_000 }).toBe(true);
  expect(readFileSync(join(clone, "README.md"), "utf8")).toBe("# octo/demo\n");
  await expect.poll(() => projects(home)).toContain(clone);
  await app.quit();
});

test("a clone that fails says why and retries, and a running clone cancels and empties its folder", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const { home, env } = sandbox();
  fixtureRepository(join(home, "fixtures", "demo"), "# Demo fixture\n");
  const app = await launch(home, env, { inheritEnv: false });
  let { dialog, field, options } = await openFromHome(app.page);
  await options.filter({ hasText: "Git URL" }).click();
  const later = join(home, "fixtures", "later");
  await field.fill(`file://${later}`);
  await field.press("Enter");
  await expect(field).toHaveValue("~/later");
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);

  // Nothing is at the URL yet: the clone fails, and its toast and the project's banner say so.
  const failed = toasts(app.page).getByText("Failed to clone later").first();
  await expect(failed).toBeVisible();
  await expect(banner(app.page).getByRole("alert")).toContainText("Failed to clone later");
  await expect.poll(() => invoke(app.page, "project_clone_block_reason", { path: join(home, "later") })).toBeTruthy();
  fixtureRepository(later, "# Later\n");
  await retryClone(app.page, "later");
  await expect.poll(() => existsSync(join(home, "later", "README.md")), { timeout: 30_000 }).toBe(true);
  await expect.poll(() => invoke(app.page, "project_clone_block_reason", { path: join(home, "later") })).toBeNull();

  // A clone held mid-way cancels from the banner, leaves its folder empty, and retries from there.
  writeFileSync(join(home, "git-hold"), "");
  ({ dialog, field, options } = await openFromCommands(app.page));
  await options.filter({ hasText: "Git URL" }).click();
  await field.fill(`file://${join(home, "fixtures", "demo")}`);
  await field.press("Enter");
  await field.fill("~/slow");
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  const slow = join(home, "slow");
  await banner(app.page).getByRole("button", { name: "Cancel clone" }).click();
  await expect(banner(app.page)).toContainText("Cancelled cloning slow");
  await expect(toasts(app.page).getByText("Cancelled cloning slow").first()).toBeVisible();
  expect(existsSync(slow)).toBe(true);
  expect(readdirSync(slow)).toEqual([]);
  rmSync(join(home, "git-hold"));
  await banner(app.page).getByRole("button", { name: "Retry clone" }).click();
  await expect.poll(() => existsSync(join(slow, "README.md")), { timeout: 30_000 }).toBe(true);
  await app.quit();
});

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

test("a folder of 500 folders renders only the rows in view and scrolls to the row the keys reach", async ({
  launch,
}) => {
  const { home, env } = sandbox();
  for (let index = 0; index < 500; index++) {
    mkdirSync(join(home, "many", `folder-${String(index).padStart(3, "0")}`), { recursive: true });
  }
  const app = await launch(home, env, { inheritEnv: false });
  const { dialog, field, options } = await openFromHome(app.page);
  await options.filter({ hasText: "Local folder" }).click();
  await expect(field).toHaveValue("~/");
  await field.fill("~/many/");
  await expect(dialog.getByRole("option", { name: "folder-000", exact: true })).toBeVisible();
  expect(await options.count()).toBeLessThan(60);

  // Up from no highlight reaches the last folder, which scrolls into view.
  await field.press("ArrowUp");
  const last = dialog.getByRole("option", { name: "folder-499", exact: true });
  await expect(last).toHaveAttribute("aria-selected", "true");
  await expect(last).toBeInViewport();
  expect(await options.count()).toBeLessThan(60);
  await field.press("ArrowDown");
  const up = dialog.getByRole("option", { name: "..", exact: true });
  await expect(up).toHaveAttribute("aria-selected", "true");
  await expect(up).toBeInViewport();

  await field.pressSequentially("folder-499");
  await expect(options.nth(1)).toHaveText("folder-499");
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect.poll(() => projects(home)).toContain(join(home, "many", "folder-499"));
  await app.quit();
});

test("Add project offers the configured hosts and clones the selected Bitbucket repository via Git", async ({
  launch,
}) => {
  const { home, env } = sandbox();
  fixtureRepository(join(home, "fixtures", "demo"), "# Bitbucket demo\n");
  const directory = join(home, ".agents", "app");
  mkdirSync(directory, { recursive: true });
  writeFileSync(
    join(directory, "forge.json"),
    JSON.stringify({
      offered: ["gitlab", "bitbucket", "forgejo"],
      hosts: [{ host: "gitlab.com", provider: "gitlab", disabled: true }],
    }),
  );
  const app = await launch(home, env, { inheritEnv: false });
  const { dialog, field, options } = await openFromHome(app.page);
  await expect(options).toHaveText([
    /^New project/,
    /^Local folder/,
    /^Git URL/,
    /^Forgejo repository/,
    /^Bitbucket repository/,
  ]);
  await options.filter({ hasText: "Bitbucket repository" }).click();
  await expect(field).toHaveAccessibleName("Enter Bitbucket repository (owner/repo)");
  await field.fill("octo/demo");
  await field.press("Enter");
  await expect(dialog.locator(".ap-summary")).toContainText("https://bitbucket.org/octo/demo.git");
  await expect(field).toHaveValue("~/demo");
  await field.press("Enter");
  await expect.poll(() => existsSync(join(home, "demo", "README.md")), { timeout: 30000 }).toBe(true);
  expect(readFileSync(join(home, "demo", "README.md"), "utf8")).toBe("# Bitbucket demo\n");
  await app.quit();
});

test("Bitbucket distinguishes token types, offers scopes and adds the source after saving", async ({ launch }) => {
  const { home, env } = sandbox();
  const app = await launch(home, { ...env, AGENT_BITBUCKET_API_TOKEN: "fixture-only" }, { inheritEnv: false });
  await expect(chat(app.page).getByRole("button", { name: "Add project" })).toBeVisible();
  await app.page.keyboard.press("ControlOrMeta+Comma");
  const settings = app.page.getByRole("region", { name: "Settings", exact: true });
  await settings.getByRole("tab", { name: "This device" }).click();
  await settings.getByRole("button", { name: "Source control", exact: true }).click();
  const hosts = settings.getByRole("list", { name: "Hosts", exact: true });
  await expect(hosts.getByRole("listitem")).toHaveCount(8);
  const bb = hosts.getByRole("listitem", { name: "bitbucket.org" });
  await expect(bb.getByText(/An Atlassian API token needs your Atlassian account email/)).toBeVisible();
  await expect(bb.getByRole("button", { name: "Create an API token with the required scopes" })).toBeVisible();
  await expect(bb.getByLabel("Bitbucket access token reference")).toHaveValue("");
  await expect(bb.getByLabel("Atlassian API token reference")).toHaveValue("");
  await bb.getByRole("checkbox", { name: "Offer in Clone", exact: true }).check();
  await expect
    .poll(
      () =>
        existsSync(join(home, ".agents", "app", "forge.json")) &&
        JSON.parse(readFileSync(join(home, ".agents", "app", "forge.json"), "utf8")).offered,
    )
    .toContain("bitbucket");
  await settings.getByRole("button", { name: "Rescan", exact: true }).click();
  await expect(settings.getByRole("button", { name: "Rescan", exact: true })).toBeEnabled();
  await settings.getByRole("button", { name: "Done", exact: true }).click();
  const { options } = await openFromHome(app.page);
  await expect(options.filter({ hasText: "Bitbucket repository" })).toHaveCount(1);
  await app.quit();
});

test("PRJ-22: cancelling the native chooser keeps the typed directory and adds no project", async ({ launch }) => {
  const { home, env } = sandbox();
  const app = await launch(home, { ...env, ADE_FAKE_PICKED_FOLDER: "" }, { inheritEnv: false });
  const { dialog, field, options } = await openFromHome(app.page);
  await options.filter({ hasText: "Local folder" }).click();
  await expect(field).toHaveValue("~/");
  await field.fill("~/bin/");
  const chooser = dialog.getByRole("button", { name: /^Open in (Finder|Explorer|Files)$/ });
  await chooser.click();
  await expect(chooser).toBeEnabled();
  await expect(dialog).toBeVisible();
  await expect(field).toHaveValue("~/bin/");
  expect(projects(home)).toEqual([]);
  await app.quit();
});

test("PRJ-24: discard keeps the project and pauses queued messages until explicit resume", async ({ launch }) => {
  const { home, env } = sandbox();
  const source = join(home, "fixtures", "demo");
  fixtureRepository(source, "# Demo fixture\n");
  writeFileSync(join(home, "git-hold"), "");
  writeScript(join(home, "bin", "agent"), `#!/bin/sh\nexec "${process.env.ADE_APP}" --fake-agent\n`);
  seedSettings(home, { agents: { "agent serve": { command: [process.env.ADE_APP!, "--fake-agent"] } } });
  env.ADE_FAKE_REPLY = "After discard";
  const app = await launch(home, env, { inheritEnv: false });
  const { page } = app;
  const { dialog, field, options } = await openFromHome(page);
  await options.filter({ hasText: "Git URL" }).click();
  await field.fill(`file://${source}`);
  await field.press("Enter");
  await field.fill("~/partial");
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(banner(page)).toContainText("Cloning");
  await composer(page).fill("Inspect README");
  await composer(page).press("Enter");
  await expect(chat(page).getByText("Your message will send when cloning finishes.")).toBeVisible();
  await banner(page).getByRole("button", { name: "Cancel clone" }).click();
  const discard = banner(page).getByRole("button", { name: "Discard clone" });
  await discard.click();
  const confirm = page.getByRole("dialog", { name: "Discard unfinished clone?" });
  const path = join(home, "partial");
  await expect(confirm).toContainText(path);
  await confirm.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect.poll(() => invoke(page, "project_clone_block_reason", { path })).toBeTruthy();
  await discard.click();
  await confirm.getByRole("button", { name: "Discard clone" }).click();
  await expect(banner(page)).toHaveCount(0);
  await expect.poll(() => invoke(page, "project_clone_block_reason", { path })).toBeNull();
  expect(readdirSync(path)).toEqual([]);
  expect(projects(home)).toContain(path);
  await expect(page.locator("[data-queue-paused]")).toBeVisible();
  await expect(chat(page).locator('[data-row="user"]')).toHaveCount(0);
  await page.getByRole("button", { name: "Resume", exact: true }).click();
  await expect(chat(page).locator('[data-row="text"]')).toHaveText([/After discard/], { timeout: 30000 });
  await app.quit();
});

test("PRJ-03: clone into the configured ghq hierarchy from a GitHub URL", async ({ launch }) => {
  const { home, env } = sandbox();
  fixtureRepository(join(home, "fixtures", "demo"), "# Nested demo\n");
  seedSettings(home, { addProjectBaseDirectory: "src", ghqCloneLayout: true });
  mkdirSync(join(home, "src"), { recursive: true });
  const app = await launch(home, env, { inheritEnv: false });
  const { dialog, field, options } = await openFromHome(app.page);
  await options.filter({ hasText: "Local folder" }).click();
  await expect(field).toHaveValue("~/src/");
  await field.press("Escape");
  await options.filter({ hasText: "Git URL" }).click();
  await field.fill("https://github.com/octo/demo.git");
  await field.press("Enter");
  await expect(field).toHaveValue("~/src/github.com/octo/demo");
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  const target = join(home, "src", "github.com", "octo", "demo");
  await expect.poll(() => existsSync(join(target, "README.md")), { timeout: 30000 }).toBe(true);
  expect(readFileSync(join(target, "README.md"), "utf8")).toBe("# Nested demo\n");
  expect(projects(home)).toContain(target);
  await app.quit();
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

test("PRJ-01: an unborn parent identifies its root before any folder or project is created", async ({ launch }) => {
  const { home, env } = sandbox(),
    root = join(home, "unborn"),
    child = join(root, "child");
  mkdirSync(child, { recursive: true });
  git(root, "init", "--quiet", "--initial-branch=main");
  const app = await launch(home, env, { inheritEnv: false });
  const { field, options } = await openFromHome(app.page);
  await options.filter({ hasText: "Local folder" }).click();
  await expect(field).toHaveValue("~/");
  await field.fill("~/unborn/child/");
  await field.press("ControlOrMeta+Enter");
  const error = toasts(app.page)
    .getByText(/parent repository at .*unborn has no commits/)
    .first();
  await expect(error).toContainText("Add that root folder or make its first commit");
  await expect(invoke(app.page, "add_project", { path: child })).rejects.toThrow(/has no commits/);
  const missing = join(root, "new");
  await expect(invoke(app.page, "project_add_folder", { path: missing, create: true, cwd: null })).rejects.toThrow(
    /has no commits/,
  );
  expect(existsSync(missing)).toBe(false);
  expect(projects(home)).not.toContain(child);
  expect(await invoke(app.page, "add_project", { path: root })).toBe(root);
  git(root, "commit", "--allow-empty", "-qm", "first");
  expect(await invoke(app.page, "add_project", { path: child })).toBe(child);
  expect(readIndex(home).filter((entry) => entry.kind === undefined)).toEqual([]);
  await app.quit();
});
