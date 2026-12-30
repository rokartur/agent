// Adding a local folder with nothing faked: the machine's own git, and the system's folder chooser behind "Open in
// Finder" and "Open WSL folder" (plans/ade-t3-evidence/chooser-w1.md). add-project.e2e.ts drives the palette itself, with
// an answer in the chooser's place.
import { existsSync, mkdirSync, realpathSync } from "node:fs";
import { basename, join, sep } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, readIndex, test } from "./app";
import { openBrowser } from "./browser-helpers";
import { chooserReady, nativeChooser } from "./native-chooser";

const SOON = { timeout: 30_000 };

const chat = (page: Page) => page.getByTestId("chat");
const records = (home: string) => (existsSync(join(home, ".agents", "app", "index.log")) ? readIndex(home) : []);
/** The added folders. The chooser of macOS calls /private/var by its other name, /var. */
const projects = (home: string) =>
  records(home)
    .filter((record) => record.kind === "project")
    .map((record) => realpathSync.native(String(record.path)));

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

/** A home for the system's chooser: Windows' own puts an error over itself where the Desktop is missing. */
function homeWithDesktop() {
  const home = newHome();
  mkdirSync(join(home, "Desktop"));
  return home;
}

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
