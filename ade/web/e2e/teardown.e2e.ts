import { join } from "node:path";
import { mkdirSync } from "node:fs";
import { setTimeout as delay } from "node:timers/promises";
import { expect, seedIndex, test } from "./app";
import { browserHome, nativePages, openBrowser, removeHome, serve } from "./browser-helpers";

test.skip(process.platform !== "darwin", "the system web view of the Mac is what is quit here");

// A quit soon after a fresh start, with a page of the system's web view open: nothing may hold the app or end it early.
for (const round of [1, 2, 3]) {
  test(`the app quits cleanly 2.5 s after a fresh profile's window opens (${round})`, async ({ launch }) => {
    const home = browserHome();
    const cwd = join(home, "worktree");
    mkdirSync(cwd);
    seedIndex(home, [{ id: "a", title: "A", cwd, command: [], updated: 1 }]);
    const server = await serve(cwd, { "/": "<!doctype html><title>Open at the end</title>" });
    try {
      const app = await launch(home);
      const url = `http://localhost:${server.port}`;
      const pages = await nativePages(app.browser);
      const tab = await openBrowser(app.page);
      await tab.getByRole("textbox", { name: "Address" }).fill(url);
      await tab.getByRole("textbox", { name: "Address" }).press("Enter");
      await expect.poll(() => pages.title(url)).toBe("Open at the end");
      await delay(2_500);
      const begun = Date.now();
      expect(await app.quit()).toBe(0);
      expect(Date.now() - begun).toBeLessThan(5_000);
    } finally {
      server.child.kill();
      removeHome(home);
    }
  });
}
