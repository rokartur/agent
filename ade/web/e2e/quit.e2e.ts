import { once } from "node:events";
import { expect, invoke, newHome, test, type Launch } from "./app";
import { chat, composer, desktopHome, FAST, front, menuAction } from "./desktop-fixtures";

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
  const home = desktopHome();
  const app = await launch(home, FAST);
  const { page } = app;
  await front(page, "a");
  await preference(app, "direct");
  const clock = Date.now();
  await page.clock.install({ time: clock });
  await page.clock.pauseAt(clock + 1000);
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
  const clock = Date.now();
  await page.clock.install({ time: clock });
  await page.clock.pauseAt(clock + 1000);
  await page.keyboard.down(process.platform === "darwin" ? "Meta" : "Control");
  await page.keyboard.down("q");
  await expect(hint(app)).toBeVisible();
  await page.clock.fastForward(1199);
  await expect(hint(app)).toBeVisible();
  await exits(app, () => page.clock.fastForward(1));
});

/** The part of the window the quit front has erased, 0 to 1. */
const erased = ({ page }: App) =>
  page.evaluate(() => {
    const canvas = document.querySelector<HTMLCanvasElement>("canvas:has(+ [aria-label='Quitting'])");
    if (!canvas?.width) return 0;
    const { data } = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height);
    let filled = 0;
    for (let alpha = 3; alpha < data.length; alpha += 4) if (data[alpha]) filled++;
    return filled / (data.length / 4);
  });

test("WIN-10: holding the shortcut erases the window and letting go gives it back", async ({ launch }) => {
  const app = await launch(desktopHome(), FAST);
  const { page } = app;
  await front(page, "a");
  const mod = process.platform === "darwin" ? "Meta" : "Control";
  await page.keyboard.down(mod);
  await page.keyboard.down("q");
  await expect.poll(() => erased(app), { intervals: [50] }).toBeGreaterThan(0.2);
  await page.keyboard.up("q");
  await page.keyboard.up(mod);
  await expect(hint(app)).toHaveCount(0);
  await expect(page.locator("main > canvas[width='0']")).toHaveCount(1);
  expect(await app.quit()).toBe(0);
});

test("WIN-11: a single press shows a hint, times out after 500 ms and only a fresh pair quits", async ({ launch }) => {
  const app = await launch(desktopHome(), FAST);
  const { page } = app;
  await front(page, "a");
  await preference(app, "double-click");
  const clock = Date.now();
  await page.clock.install({ time: clock });
  await page.clock.pauseAt(clock + 1000);
  await page.keyboard.press(shortcut);
  await page.clock.fastForward(499);
  await expect(hint(app)).toContainText("again to quit");
  await page.clock.fastForward(2);
  await expect(hint(app)).toHaveCount(0);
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
