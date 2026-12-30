// The browser tab in the built app (plans/ade-t3-evidence/browser.md, BRW-*, PICK-01, SHOT-*, PAGE-01): every page
// comes from a fixture server on 127.0.0.1 in the test's own home under /tmp/ade-t3-6517-browser2-*; nothing leaves
// this computer. The native page is reached over the app's DevTools port (browser-helpers.ts).

import { existsSync, mkdirSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, seedIndex, test } from "./app";
import { browserHome, nativePages, openBrowser, removeHome, serve, UNDER_POPUP } from "./browser-helpers";

const page = (title: string, body = "") => `<!doctype html><title>${title}</title><h1>${title}</h1>${body}`;

/** A home with one session in a worktree of its own, where the fixture server runs. */
function worktree() {
  const home = browserHome();
  const cwd = join(home, "worktree");
  mkdirSync(cwd);
  seedIndex(home, [{ id: "web", title: "Website", cwd, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 }]);
  return { home, cwd };
}

/** Whether the page in the browser tab is shown. Its view comes and goes just after what covers it, and Chromium keeps the
 *  state of before for good when another DevTools session attaches at that very moment, as each look of a test does. */
async function expectVisibility(
  window: Page,
  pages: Awaited<ReturnType<typeof nativePages>>,
  url: string,
  state: "visible" | "hidden",
) {
  await window.waitForTimeout(1000);
  await expect.poll(() => pages.evaluate(url, "document.visibilityState")).toBe(state);
}

test("the page stays out of the app: no IPC, no permissions, no popups, no downloads, no app pages", async ({
  launch,
}) => {
  const { home, cwd } = worktree();
  const probe = page("Probe", '<a id="popup" href="/next" target="_blank">popup</a>');
  const server = await serve(cwd, { "/": probe, "/next": page("Second page") });
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const url = `http://127.0.0.1:${server.port}`;
      const tab = await openBrowser(app.page);
      const address = tab.getByRole("textbox", { name: "Address" });
      await address.fill(`${url}/`);
      await address.press("Enter");
      await expect.poll(() => pages.title(url)).toBe("Probe");

      // BRW-10: whatever the runtime puts in the page, the app's commands refuse a remote origin.
      const ipc = await pages.evaluate(
        url,
        `(async () => {
          const tauri = window.__TAURI_INTERNALS__;
          if (!tauri) return "absent";
          try { await tauri.invoke("version"); return "allowed"; } catch { return "refused"; }
        })()`,
      );
      expect(ipc).not.toBe("allowed");
      // BRW-10: no permission is granted. The runtime's notification plugin puts its own Notification in every
      // webview, whose request the app's commands refuse to a remote origin; Chromium's own requests are denied.
      const permissions = (await pages.evaluate(
        url,
        `(async () => {
          const outcome = (promise) => promise.then(String, (error) => "refused: " + (error?.name ?? String(error)));
          return {
            camera: navigator.mediaDevices
              ? await outcome(navigator.mediaDevices.getUserMedia({ video: true }).then(() => "granted"))
              : "absent",
            microphone: navigator.mediaDevices
              ? await outcome(navigator.mediaDevices.getUserMedia({ audio: true }).then(() => "granted"))
              : "absent",
            notifications: await outcome(Promise.resolve().then(() => Notification.requestPermission())),
            shown: typeof Notification === "undefined" ? "absent" : String(Notification.permission),
            geolocation: await new Promise((done) =>
              navigator.geolocation.getCurrentPosition(() => done("granted"), () => done("denied"), { timeout: 5000 })),
          };
        })()`,
      )) as Record<string, string>;
      expect(permissions.geolocation).toBe("denied");
      expect(permissions.notifications).toMatch(/^(denied|default|refused: .+)$/);
      expect(permissions.shown).not.toBe("granted");
      expect(permissions.camera).not.toBe("granted");
      expect(permissions.microphone).not.toBe("granted");

      // BRW-05: a popup opens in the same tab, never in a window of its own.
      const before = (await pages.targets()).length;
      await pages.evaluate(url, `document.getElementById("popup").click()`);
      await expect.poll(() => pages.title(url)).toBe("Second page");
      expect((await pages.targets()).length).toBe(before);

      // BRW-06: a download is refused and offered to the user's browser instead.
      await address.fill(`${url}/download`);
      await address.press("Enter");
      await expect(tab.getByRole("status").filter({ hasText: "Download not saved" })).toBeVisible();
      await expect(tab.getByRole("button", { name: "Open in your browser" })).toBeVisible();
      expect(existsSync(join(home, "Downloads", "fixture.bin"))).toBe(false);
      await tab.getByRole("button", { name: "Dismiss" }).click();

      // BRW-04: other schemes are refused with a reason, the input never repeated. The native window has no address of
      // its own to refuse.
      await address.fill("javascript:alert(document.cookie)");
      await address.press("Enter");
      await expect(tab.getByRole("alert")).toContainText("not javascript: links");
      await expect(tab.getByRole("alert")).not.toContainText("document.cookie");

      // The narrow dock is itself a dialog, but its own page must remain visible.
      await app.page.setViewportSize({ width: 940, height: 780 });
      await expect(app.page.getByRole("dialog", { name: "Workspace panel" })).toBeVisible();

      // BRW-03: a menu shows over the page (UNDER_POPUP).
      await expectVisibility(app.page, pages, url, "visible");
      await tab.getByRole("button", { name: "More browser actions" }).click();
      await expectVisibility(app.page, pages, url, UNDER_POPUP);
      await app.page.keyboard.press("Escape");
      await expectVisibility(app.page, pages, url, "visible");
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    server.child.kill();
    removeHome(home);
  }
});
