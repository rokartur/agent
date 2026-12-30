import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import { expect, invoke, newHome, seedDocked, test, type Launch } from "./app";
import { chat, composer, desktopHome, fakeAgent, FAST, front, menuAction } from "./desktop-fixtures";

type App = Awaited<ReturnType<Launch>>;
const shortcut = "ControlOrMeta+q";
const hint = ({ page }: App) => page.getByRole("alertdialog", { name: "Quitting" });

async function preference({ page }: App, mode: "direct" | "hold" | "double-click") {
  await page.evaluate((confirmQuit) => {
    const key = "agent.settings.device.v1";
    const current = JSON.parse(localStorage.getItem(key) ?? "{}");
    const newValue = JSON.stringify({ ...current, version: 1, confirmQuit });
    localStorage.setItem(key, newValue);
    window.dispatchEvent(new StorageEvent("storage", { key, newValue }));
  }, mode);
}

async function exits(app: App, action: () => Promise<unknown>) {
  const exit = once(app.process, "exit");
  await action().catch((error: unknown) => {
    if (!(error instanceof Error && error.message.includes("Target page, context or browser has been closed")))
      throw error;
  });
  expect(await exit).toEqual([0, null]);
}

test("WIN-09: a direct quit saves the selected panel and unsent draft before leaving", async ({ launch }) => {
  const home = newHome();
  seedDocked(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const app = await launch(home, FAST);
  const { page } = app;
  await front(page, "a");
  await preference(app, "direct");
  await composer(page).fill("preserve on direct quit");
  await page.locator('[data-tab="files"]').click();
  await exits(app, () => page.keyboard.press(shortcut));
  const next = await launch(home, FAST);
  await front(next.page, "a");
  await expect(next.page.locator('[data-tab="files"]')).toHaveAttribute("aria-selected", "true");
  await expect(composer(next.page)).toHaveValue("preserve on direct quit");
  await next.quit();
});

test("WIN-09: the menu quits in all modes including during a turn", async ({ launch }) => {
  for (const mode of ["direct", "hold", "double-click"] as const) {
    const app = await launch(desktopHome(), FAST);
    const { page } = app;
    await front(page, "a");
    await preference(app, mode);
    await composer(page).fill("hold");
    await composer(page).press("Enter");
    await expect(chat(page).getByRole("button", { name: "Stop" })).toBeVisible();
    await exits(app, () => menuAction(page, "quit"));
  }
});

test("WIN-10: default hold cancels on release without interrupting the turn or draft and accepts two taps", async ({
  launch,
}) => {
  const app = await launch(desktopHome(), FAST);
  const { page } = app;
  await front(page, "a");
  await composer(page).fill("hold");
  await composer(page).press("Enter");
  await expect(chat(page).getByRole("button", { name: "Stop" })).toBeVisible();
  await composer(page).fill("unsent");
  await page.keyboard.press(shortcut);
  await expect(hint(app)).toHaveCount(0);
  await page.waitForTimeout(1300);
  expect(await invoke(page, "working")).toBe(true);
  await expect(composer(page)).toHaveValue("unsent");
  await page.keyboard.press(shortcut);
  await exits(app, () => page.keyboard.press(shortcut));
});

test("WIN-10: even idle, holding the shortcut shows progress and quits at 1200 ms", async ({ launch }) => {
  const app = await launch(desktopHome(), FAST);
  const { page } = app;
  await front(page, "a");
  let left = 0;
  app.process.once("exit", () => (left = Date.now()));
  await page.keyboard.down(process.platform === "darwin" ? "Meta" : "Control");
  const pressed = Date.now();
  await exits(app, async () => {
    await page.keyboard.down("q");
    await expect(hint(app)).toBeVisible();
    // Off macOS a held key is known by its repeats.
    while (process.platform !== "darwin" && app.process.exitCode === null) {
      await page.keyboard.down("q").catch(() => {});
      await delay(50);
    }
  });
  // The app counts from the press, which is after `pressed`, and exits after its last save.
  expect(left - pressed).toBeGreaterThanOrEqual(1200);
});

test("WIN-10: holding the shortcut erases the window and letting go gives it back", async ({ launch }) => {
  const app = await launch(desktopHome(), FAST);
  const { page } = app;
  await front(page, "a");
  const cover = page.locator("[data-erased]");
  /** The part of the window the quit front has erased, 0 to 1. */
  const erased = async () => Number(await cover.getAttribute("data-erased"));
  const mod = process.platform === "darwin" ? "Meta" : "Control";
  await page.keyboard.down(mod);
  await page.keyboard.down("q");
  await expect(cover).toHaveCount(1);
  await expect.poll(erased, { intervals: [50] }).toBeGreaterThan(0.2);
  await page.keyboard.up("q");
  await page.keyboard.up(mod);
  await expect(hint(app)).toHaveCount(0);
  await expect(cover).toHaveCount(0);
  expect(await app.quit()).toBe(0);
});

test("WIN-11: a single press shows a hint, times out after 500 ms and only a fresh pair quits", async ({ launch }) => {
  const app = await launch(desktopHome(), FAST);
  const { page } = app;
  await front(page, "a");
  await preference(app, "double-click");
  const pressed = Date.now();
  await page.keyboard.press(shortcut);
  await expect(hint(app)).toContainText("again to quit");
  await expect(hint(app)).toHaveCount(0);
  expect(Date.now() - pressed).toBeGreaterThanOrEqual(500);
  await page.keyboard.press(shortcut);
  await expect(hint(app)).toBeVisible();
  await exits(app, () => page.keyboard.press(shortcut));
});

test("WIN-09: the native menu can quit from the welcome screen before the workspace mounts", async ({ launch }) => {
  const app = await launch(newHome(), { ADE_ONBOARDING: "on" });
  await expect(app.page.getByRole("main", { name: "Welcome" })).toBeVisible();
  await app.page.keyboard.down(process.platform === "darwin" ? "Meta" : "Control");
  await app.page.keyboard.down("q");
  await expect(hint(app)).toBeVisible();
  await app.page.keyboard.up("q");
  await expect(hint(app)).toHaveCount(0);
  await exits(app, () => menuAction(app.page, "quit"));
});

test("WIN-11: General persists the selected quit shortcut and restores the default", async ({ launch }) => {
  const home = desktopHome();
  const open = async () => {
    const app = await launch(home, FAST);
    const { page } = app;
    await front(page, "a");
    await page.keyboard.press("ControlOrMeta+Comma");
    const settings = page.getByRole("region", { name: "Settings", exact: true });
    await settings.getByRole("tab", { name: "This device" }).click();
    const row = settings.locator("#quit-confirmation");
    const select = row.getByRole("combobox", { name: "Quit shortcut" });
    return { app, page, row, select };
  };
  const first = await open();
  await expect(first.select).toContainText("Hold or press twice");
  await first.select.click();
  await first.page.getByRole("option", { name: "Press twice", exact: true }).click();
  await expect(first.select).toContainText("Press twice");
  await first.app.quit();
  const next = await open();
  await expect(next.select).toContainText("Press twice");
  await next.row.getByRole("button", { name: "Reset quit shortcut to default" }).click();
  await expect(next.select).toContainText("Hold or press twice");
  await next.app.quit();
});
