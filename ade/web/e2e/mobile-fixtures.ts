// Shared steps of the paired device's end-to-end tests: a fake computer per test, and pairing through the screen.
import { test as base, expect, type Page } from "@playwright/test";
import { join } from "node:path";
import { ALL_SCOPES, FakeHost } from "./mobile-host";

const DIST = join(import.meta.dirname, "../dist");

export const test = base.extend<{ host: FakeHost; problems: string[] }>({
  host: async ({ baseURL }, use) => {
    if (baseURL) throw new Error("The paired device fixture supplies its own isolated host.");
    const host = new FakeHost(DIST);
    await host.start();
    try {
      await use(host);
    } finally {
      await host.stop();
    }
  },
  // Errors the page logs: a test that expects none checks this list.
  problems: async ({ page }, use) => {
    const problems: string[] = [];
    page.on("pageerror", (error) => problems.push(`pageerror: ${error.message}`));
    page.on("console", (message) => {
      if (message.type() === "error") problems.push(`console: ${message.text()}`);
    });
    await use(problems);
  },
});
export { expect };

/** Opens the computer's pairing link, confirms, and continues to the session list. */
export async function pair(page: Page, host: FakeHost, scopes: string[] = ALL_SCOPES) {
  await page.goto(`${host.origin}/mobile.html#token=${host.code(scopes)}`);
  await expect(page.getByRole("heading", { name: "Pair this device?" })).toBeVisible();
  await page.getByRole("button", { name: "Pair", exact: true }).click();
  await expect(page.getByRole("heading", { name: `Paired with ${host.name}` })).toBeVisible();
  await page.getByRole("button", { name: "Continue" }).click();
  await expect(page.getByRole("navigation", { name: "Main" })).toBeVisible();
}

/** Everything the page keeps in IndexedDB and localStorage, as text. */
export async function deviceData(page: Page) {
  return page.evaluate(async () => {
    const parts: string[] = [JSON.stringify({ ...localStorage })];
    const db = await new Promise<IDBDatabase | null>((resolve) => {
      const request = indexedDB.open("agent-mobile");
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => resolve(null);
    });
    if (db) {
      for (const name of Array.from(db.objectStoreNames)) {
        const all = await new Promise<unknown[]>((resolve) => {
          const request = db.transaction(name).objectStore(name).getAll();
          request.onsuccess = () => resolve(request.result);
          request.onerror = () => resolve([]);
        });
        const keys = await new Promise<IDBValidKey[]>((resolve) => {
          const request = db.transaction(name).objectStore(name).getAllKeys();
          request.onsuccess = () => resolve(request.result);
          request.onerror = () => resolve([]);
        });
        parts.push(JSON.stringify(keys), JSON.stringify(all));
      }
      db.close();
    }
    return parts.join("\n");
  });
}
