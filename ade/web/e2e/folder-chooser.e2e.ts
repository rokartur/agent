// Adding a local folder with nothing faked: the machine's own git, and the system's folder chooser behind "Open in
// Finder" and "Open WSL folder" (plans/ade-t3-evidence/chooser-w1.md). add-project.e2e.ts drives the palette itself, with
// an answer in the chooser's place.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, realpathSync, rmSync } from "node:fs";
import { basename, join, sep } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, readIndex, test } from "./app";
import { openBrowser } from "./browser-helpers";
import { sent } from "./desktop-fixtures";
import { chooserReady, nativeChooser } from "./native-chooser";
import { seedSettings } from "./sidebar-helpers";

const SOON = { timeout: 30_000 };
/** The WSL distribution of this Windows machine that the test may write to. */
const DISTRO = process.env.ADE_TEST_WSL;

const chat = (page: Page) => page.getByTestId("chat");
const toasts = (page: Page) => page.locator(".add-project-toasts");
const git = (cwd: string, ...args: string[]) =>
  execFileSync(
    "git",
    ["-c", "safe.directory=*", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", ...args],
    { cwd, stdio: "pipe" },
  );
const records = (home: string) => (existsSync(join(home, ".agents", "app", "index.log")) ? readIndex(home) : []);
/** The added folders. The chooser of macOS calls /private/var by its other name, /var. */
const projects = (home: string) =>
  records(home)
    .filter((record) => record.kind === "project")
    .map((record) => realpathSync.native(String(record.path)));
/** An index record without a kind is a session; the palette leaves the empty composer of the project it added. */
const threads = (home: string) => records(home).filter((record) => record.kind === undefined);
async function expectNoTurn(page: Page, home: string) {
  for (const { id } of threads(home)) expect(await sent(page, String(id))).toEqual([]);
}

async function localFolder(page: Page) {
  const dialog = page.getByRole("dialog", { name: "Add project" });
  const field = dialog.locator('input[role="combobox"]');
  await expect(field).toBeFocused();
  await dialog.getByRole("option").filter({ hasText: "Local folder" }).click();
  await expect(field).toHaveAccessibleName(/^Enter path/);
  return { dialog, field, finder: dialog.getByRole("button", { name: /^Open in (Finder|Explorer|Files)$/ }) };
}

async function fromHome(page: Page) {
  await chat(page).getByRole("button", { name: "Add project" }).click();
  return localFolder(page);
}

async function fromCommands(page: Page) {
  await page.keyboard.press("ControlOrMeta+k");
  await page.keyboard.type("Add project");
  await page.keyboard.press("Enter");
  return localFolder(page);
}

/** An unborn repository at `root`: its subfolder is refused by the root's name, until the first commit. */
async function unbornParent(page: Page, home: string, root: string) {
  const child = join(root, "child");
  mkdirSync(child, { recursive: true });
  git(root, "init", "--quiet");
  const { dialog, field } = await fromCommands(page);
  await field.fill(child);
  await field.press("ControlOrMeta+Enter");
  const refusal = `The parent repository at ${root} has no commits. Add that root folder or make its first commit, then try again.`;
  await expect(toasts(page).getByText(refusal).first()).toBeVisible(SOON);
  await expect(dialog).toBeVisible();
  expect(projects(home)).not.toContain(child);
  git(root, "-c", "commit.gpgsign=false", "commit", "--allow-empty", "--quiet", "-m", "First");
  await field.press("ControlOrMeta+Enter");
  await expect(dialog).toHaveCount(0);
  await expect.poll(() => projects(home), SOON).toContain(child);
}

/** A home for the system's chooser: Windows' own puts an error over itself where the Desktop is missing. */
function homeWithDesktop() {
  const home = newHome();
  mkdirSync(join(home, "Desktop"));
  return home;
}

test("PRJ-01: a local folder starts at the base folder, becomes a project without a session, and an unborn parent names its root", async ({
  launch,
}) => {
  const home = newHome();
  const base = join(home, "work");
  mkdirSync(join(base, "app"), { recursive: true });
  seedSettings(home, { addProjectBaseDirectory: base });
  const app = await launch(home);
  const { page } = app;
  const { dialog, field } = await fromHome(page);
  await expect(field).toHaveValue(base + sep);
  await expect(dialog.getByRole("option", { name: "app", exact: true })).toBeVisible();
  await field.pressSequentially("app");
  await field.press("ControlOrMeta+Enter");
  await expect(dialog).toHaveCount(0);
  await expect.poll(() => projects(home)).toEqual([join(base, "app")]);
  await unbornParent(page, home, join(home, "unborn"));
  await expectNoTurn(page, home);
  // The command alone adds nothing but the project.
  const before = threads(home).length;
  mkdirSync(join(base, "other"));
  await invoke(page, "add_project", { path: join(base, "other") });
  expect(projects(home)).toContain(join(base, "other"));
  expect(threads(home)).toHaveLength(before);
  await app.quit();
});

test("PRJ-22: the system's chooser opens at the typed folder, one at a time, and adds only what it returns", async ({
  launch,
}) => {
  test.skip(
    !chooserReady,
    "needs macOS Accessibility and desktop-native.swift, Windows, or xdotool on its own display",
  );
  test.setTimeout(180_000);
  const home = homeWithDesktop();
  const [code, other] = [join(home, "code"), join(home, "other")];
  mkdirSync(code);
  mkdirSync(other);
  const app = await launch(home);
  const { page } = app;
  const chooser = nativeChooser(app.process.pid!);
  const shown = async (folder: string) => {
    const wanted = process.platform === "linux" ? undefined : basename(folder);
    await expect.poll(() => chooser.open().map((open) => open.folder && basename(open.folder)), SOON).toEqual([wanted]);
    return chooser.open()[0]!;
  };

  const { dialog, field, finder } = await fromHome(page);
  await field.fill("~/code/");
  await expect(finder).toBeEnabled();
  await finder.click();
  const first = await shown(code);
  if (process.platform === "darwin")
    expect(first.buttons).toEqual(expect.arrayContaining(["New Folder", "Cancel", "Open"]));
  // Another request while it is open: no answer, and no second chooser.
  expect(await invoke(page, "project_pick_folder", { initialPath: home })).toBeNull();
  await shown(code);
  chooser.cancel();
  await expect.poll(chooser.open, SOON).toEqual([]);
  await expect(finder).toBeEnabled();
  await expect(dialog).toBeVisible();
  await expect(field).toHaveValue("~/code/");
  expect(projects(home)).toEqual([]);

  // The folder made in it is the project.
  await finder.click();
  await shown(code);
  const made = join(code, "made here");
  chooser.newFolder("made here");
  await expect.poll(() => existsSync(made), SOON).toBe(true);
  chooser.choose();
  await expect(dialog).toHaveCount(0, SOON);
  await expect.poll(() => projects(home), SOON).toEqual([made]);

  // The folder shown is taken as it stands; a browser tab beside the chat changes nothing.
  await openBrowser(page);
  const again = await fromCommands(page);
  await again.field.fill(other + sep);
  await again.finder.click();
  await shown(other);
  chooser.choose();
  await expect(again.dialog).toHaveCount(0, SOON);
  await expect.poll(() => projects(home), SOON).toEqual([made, other]);
  await app.quit();
});

test("PRJ-01: Open WSL folder opens the chooser at the distribution, whose folder is added by its share", async ({
  launch,
}) => {
  test.skip(process.platform !== "win32" || !DISTRO, "needs Windows with a WSL distribution named in ADE_TEST_WSL");
  test.setTimeout(240_000);
  const share = `\\\\wsl.localhost\\${DISTRO}`;
  const work = `${share}\\ade-e2e`;
  mkdirSync(work);
  try {
    const home = homeWithDesktop();
    const app = await launch(home);
    const { page } = app;
    expect(await invoke(page, "environment_wsl_distros")).toContainEqual(
      expect.objectContaining({ name: DISTRO, default: true }),
    );
    const chooser = nativeChooser(app.process.pid!);
    const { dialog } = await fromHome(page);
    await dialog.getByRole("button", { name: "Open WSL folder", exact: true }).click();
    await expect
      .poll(() => chooser.open().map((open) => open.folder?.replace(/\\$/, "")), { timeout: 90_000 })
      .toEqual([share]);
    chooser.newFolder("ade-e2e-app");
    chooser.choose();
    await expect(dialog).toHaveCount(0, SOON);
    await expect.poll(() => projects(home), SOON).toEqual([`${share}\\ade-e2e-app`]);
    // Every repository on the share belongs to another owner for Windows' git.
    await unbornParent(page, home, `${work}\\unborn`);
    await expectNoTurn(page, home);
    await app.quit();
  } finally {
    rmSync(work, { recursive: true, force: true });
    rmSync(`${share}\\ade-e2e-app`, { recursive: true, force: true });
  }
});
