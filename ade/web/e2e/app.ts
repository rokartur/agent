import { spawn } from "node:child_process";
import { chromium, test as base, type Page } from "@playwright/test";

const PORT = 9333;
// Every fake agent session streams this many chunks.
export const FAKE_CHUNKS = 200;

/** The built app, `ADE_APP`, with its window driven over CDP. */
export const test = base.extend<object, { app: Page }>({
  app: [
    // Playwright reads a fixture's dependencies from the pattern of its first parameter, so it must be `{}`.
    // oxlint-disable-next-line no-empty-pattern
    async ({}, use) => {
      const exe = process.env.ADE_APP;
      if (!exe) throw new Error("ADE_APP names the built app's executable");
      const app = spawn(exe, [`--remote-debugging-port=${PORT}`], {
        stdio: "inherit",
        env: { ...process.env, ADE_FAKE_CHUNKS: String(FAKE_CHUNKS), ADE_FAKE_RATE: "1000" },
      });
      const browser = await connect();
      const page = browser.contexts()[0]?.pages()[0];
      if (!page) throw new Error("the app has no window");
      // The window may still be loading its page when the port opens.
      await page.locator("#root > *").first().waitFor();
      await use(page);
      await browser.close();
      app.kill();
    },
    { scope: "worker" },
  ],
});

/** Opens `route` the way the app does, by its hash: the window runs on and keeps its state. */
export async function show(app: Page, route: string) {
  await app.evaluate((hash) => {
    location.hash = hash;
  }, `#${route}`);
}

/** CEF opens its DevTools port a moment after the process starts. */
async function connect() {
  const deadline = Date.now() + 30_000;
  for (;;) {
    try {
      return await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`);
    } catch (error) {
      if (Date.now() > deadline) throw error;
      await new Promise((resolve) => setTimeout(resolve, 250));
    }
  }
}

export { expect } from "@playwright/test";
