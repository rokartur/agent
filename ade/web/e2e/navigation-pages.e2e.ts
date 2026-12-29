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
    await expect(page.locator(selector)).toBeVisible();
    await expect(overlays(page)).toHaveCount(1);
    await page
      .getByRole("button", { name: label === "Usage" ? "Back to the session" : "Done", exact: true })
      .first()
      .click({ timeout: 3000 });
    await expect(overlays(page)).toHaveCount(0);
  }
  await field.focus();
  for (const [, command, selector] of pages) {
    await select(page, command);
    await expect(page.locator(selector)).toBeVisible();
    await expect(overlays(page)).toHaveCount(1);
  }
  await page.locator(".settings-close").click();
  await expect(field).toHaveValue("unsent");
  expect(await original.evaluate((el) => el.isConnected)).toBe(true);
  expect(await answer.evaluate((el) => el.isConnected)).toBe(true);
  expect(await screen.evaluate((el) => el.isConnected)).toBe(true);
});

test("NAV-22: hiding footer links persists without removing their palette commands or the Usage shortcut", async ({
  launch,
}) => {
  const { app, start } = await open(launch);
  const links = app.page.locator("#navigation-entries").getByRole("button", { name: /^Navigation entries:/ });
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
    await expect(page.locator(selector)).toBeVisible();
  }
  await page.keyboard.press("ControlOrMeta+,");
  await page.getByRole("tab", { name: "This device" }).click();
  await page.getByRole("button", { name: "Show all navigation entries" }).click({ timeout: 3000 });
  await page.locator(".settings-close").click();
  for (const name of ["Pull requests", "Issues", "Usage"])
    await expect(page.locator(".sidebar-tools").getByRole("button", { name, exact: true })).toBeVisible();
});
