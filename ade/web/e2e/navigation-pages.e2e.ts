import type { Page } from "@playwright/test";
import { expect, newHome, seedIndex, seedSession, test, type Launch } from "./app";
import { morePage } from "./sidebar-helpers";

async function open(launch: Launch) {
  const home = newHome();
  seedIndex(home, [
    { id: "nav", title: "Navigation", cwd: home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  seedSession(home, "nav", [
    { seq: 0, at: 0, event: { type: "user", text: "Earlier prompt", attachments: [] } },
    { seq: 1, at: 1000, event: { type: "agent_text", text: "Earlier answer" } },
  ]);
  const start = async () => {
    const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "nav");
    return app;
  };
  return { start, app: await start() };
}

const pages = [
  ["Settings", "Open settings", "#navigation-entries"],
  ["Projects", "Browse projects", 'section[aria-label="Projects"]'],
  ["Show activity", "Show activity", 'section[aria-label="Activity"]'],
  ["Pull requests", "Show pull requests", '[role="tab"][aria-selected="true"]:text-is("Pull requests")'],
  ["Issues", "Show issues", '[role="tab"][aria-selected="true"]:text-is("Issues")'],
  ["Schedules", "Show schedules", "#settings-page-scheduled-tasks"],
  ["Usage", "Usage", '[role="region"][aria-label="Usage"]'],
  ["Import history", "Import Claude Code or Codex history", "#import-projects"],
] as const;

async function select(page: Page, command: string) {
  await page.keyboard.press("ControlOrMeta+k");
  await page.keyboard.type(command);
  await page.keyboard.press("Enter");
}
const modals = (page: Page) => page.locator(".page-modal");
const floating = (page: Page) =>
  page.locator(
    'section[aria-label="Projects"],section[aria-label="Activity"],section[aria-label="Pull requests and issues"]',
  );
const overlays = (page: Page) =>
  page.locator(
    '.settings-close, section[aria-label="Projects"],section[aria-label="Activity"],section[aria-label="Pull requests and issues"],[role="region"][aria-label="Usage"]',
  );

test("NAV-19: footer links and palette replace one page at a time without remounting chat or the terminal", async ({
  launch,
}) => {
  const {
    app: { page },
  } = await open(launch);
  await page.keyboard.press("ControlOrMeta+j");
  const shell = page.locator("[data-terminal]:visible .xterm-screen");
  await expect(shell).toBeVisible();
  const field = page.getByRole("textbox", { name: "Message" });
  await field.fill("unsent");
  const original = await page.getByTestId("chat").elementHandle();
  const answer = await page
    .getByTestId("chat")
    .getByText("Earlier answer", { exact: true })
    .elementHandle({ timeout: 3000 });
  const screen = await shell.elementHandle();
  for (const [label, , selector] of pages) {
    if (["Projects", "Schedules", "Import history"].includes(label)) await morePage(page, label);
    else {
      if (label === "Show activity") await page.getByRole("button", { name: "Notifications", exact: true }).click();
      await page.getByRole("button", { name: label, exact: true }).click({ timeout: 3000 });
    }
    await expect(page.locator(selector).first()).toBeVisible();
    await expect(overlays(page)).toHaveCount(1);
    await page.getByRole("button", { name: "Done", exact: true }).first().click({ timeout: 3000 });
    await expect(overlays(page)).toHaveCount(0);
  }
  await field.focus();
  for (const [at, [, command, selector]] of pages.entries()) {
    await select(page, command);
    await expect(page.locator(selector).first()).toBeVisible();
    // The settings and the usage lie in a modal, over the page that was open.
    await expect(modals(page)).toHaveCount(at > 0 && at < 5 ? 0 : 1);
    await expect(floating(page)).toHaveCount(at ? 1 : 0);
  }
  await page.locator(".settings-close").click();
  await expect(field).toHaveValue("unsent");
  expect(await original.evaluate((el) => el.isConnected)).toBe(true);
  expect(await answer.evaluate((el) => el.isConnected)).toBe(true);
  expect(await screen.evaluate((el) => el.isConnected)).toBe(true);
});

test("a narrow sidebar keeps every button of its footer inside", async ({ launch }) => {
  const {
    app: { page },
  } = await open(launch);
  const edge = (await page.getByLabel("Resize Sidebar", { exact: true }).boundingBox())!;
  await page.mouse.move(edge.x + edge.width / 2, edge.y + 200);
  await page.mouse.down();
  await page.mouse.move(edge.x - 40, edge.y + 200, { steps: 4 });
  await page.mouse.up();
  const footer = page.locator(".sidebar-tools");
  const right = async () => Math.round((await footer.boundingBox())!.x + (await footer.boundingBox())!.width);
  await expect.poll(right).toBeLessThan(edge.x - 20);
  for (const button of await footer.getByRole("button").all()) {
    const box = (await button.boundingBox())!;
    expect(box.x + box.width, (await button.getAttribute("id")) ?? "").toBeLessThanOrEqual(await right());
  }
  await morePage(page, "Projects");
  await expect(page.locator('section[aria-label="Projects"]')).toBeVisible();
});

test("NAV-22: hiding footer links persists without removing their palette commands or the Usage shortcut", async ({
  launch,
}) => {
  const { app, start } = await open(launch);
  const links = app.page
    .locator("#navigation-entries")
    .first()
    .getByRole("button", { name: /^Navigation entries:/ });
  await app.page.keyboard.press("ControlOrMeta+,");
  await app.page.getByRole("tab", { name: "This device" }).click();
  for (const [index, name] of ["Pull requests", "Issues", "Usage"].entries()) {
    await links.click({ timeout: 3000 });
    await app.page.getByRole("menuitemcheckbox", { name, exact: true }).click({ timeout: 3000 });
    if (await app.page.getByRole("menuitemcheckbox", { name, exact: true }).isVisible())
      await app.page.keyboard.press("Escape");
    await expect(links).toHaveAccessibleName(`Navigation entries: ${2 - index} of 3 on`);
  }
  await app.page.locator(".settings-close").click();
  const hidden = async (page: Page) => {
    for (const name of ["Pull requests", "Issues", "Usage"])
      await expect(page.locator(".sidebar-tools").getByRole("button", { name, exact: true })).toHaveCount(0);
    await expect(page.locator(".sidebar-tools").getByRole("button", { name: "Settings", exact: true })).toBeVisible();
  };
  await hidden(app.page);
  await app.quit();
  const { page } = await start();
  await hidden(page);
  await page.keyboard.press("ControlOrMeta+u");
  await expect(page.getByRole("region", { name: "Usage", exact: true })).toBeVisible();
  for (const [, command, selector] of [pages[3], pages[4], pages[6]]) {
    await select(page, command);
    await expect(page.locator(selector).first()).toBeVisible();
  }
  await page.keyboard.press("ControlOrMeta+,");
  await page.getByRole("tab", { name: "This device" }).click();
  await page.getByRole("button", { name: "Show all navigation entries" }).click({ timeout: 3000 });
  await page.locator(".settings-close").click();
  for (const name of ["Pull requests", "Issues", "Usage"])
    await expect(page.locator(".sidebar-tools").getByRole("button", { name, exact: true })).toBeVisible();
});

test("the settings and the usage lie over the session in a modal and give the keyboard back", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ id: "work", title: "Work", cwd: home, updated: 1, command: [] }]);
  const { page, quit } = await launch(home);
  const field = page.getByRole("textbox", { name: "Message" });
  await field.fill("unsent");
  await expect(field).toBeFocused();
  const modal = page.locator(".page-modal");
  await page.keyboard.press("ControlOrMeta+Comma");
  await expect(modal).toBeVisible();
  await expect(page.getByRole("dialog", { name: "Settings", exact: true })).toBeVisible();
  // It stops short of the window's edges and is no larger than its size.
  const [width, height] = await page.evaluate(() => [innerWidth, innerHeight]);
  await expect
    .poll(async () => {
      const box = (await modal.boundingBox())!;
      return [box.width, Math.round(box.x + box.width / 2)];
    })
    .toEqual([Math.min(1280, width - 2 * (width < 1024 ? 24 : 40)), Math.round(width / 2)]);
  expect((await modal.boundingBox())!.height).toBeLessThanOrEqual(Math.min(960, height - 48));
  // The keyboard stays in it.
  for (let at = 0; at < 60; at += 1) await page.keyboard.press("Tab");
  await expect(field).not.toBeFocused();
  await page.keyboard.press("Escape");
  await expect(modal).toHaveCount(0);
  await expect(field).toBeFocused();
  // One takes the place of the other, and a press beside it closes it.
  await page.keyboard.press("ControlOrMeta+Comma");
  await expect(modal).toBeVisible();
  await select(page, "Usage");
  await expect(page.getByRole("dialog", { name: "Usage", exact: true })).toBeVisible();
  await expect(modal).toHaveCount(1);
  await page.mouse.click(8, height - 8);
  await expect(modal).toHaveCount(0);
  await expect(field).toHaveValue("unsent");
  await expect(field).toBeFocused();
  await quit();
});
