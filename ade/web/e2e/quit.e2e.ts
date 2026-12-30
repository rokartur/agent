import { once } from "node:events";
import { expect, newHome, seedDocked, test, type Launch } from "./app";
import { composer, fakeAgent, FAST, front } from "./desktop-fixtures";

type App = Awaited<ReturnType<Launch>>;
const shortcut = "ControlOrMeta+q";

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
