// Files on this computer in the browser tab (LOC-01..03): ade/tauri/src/local_page.rs serves a file's folder from
// 127.0.0.1 under an unguessable id, so the page's relative links, styles and images work while nothing outside the
// folder, nothing hidden and no other host name is served, and the address goes when the tab does.

import { request } from "node:http";
import { mkdirSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { expect, seedIndex, test } from "./app";
import { browserHome, nativePages, openBrowser, pickElement, removeHome } from "./browser-helpers";

/** One request to the preview server, with the headers a test chooses, as a browser could never send them. */
function fetchRaw(url: URL, method = "GET", headers: Record<string, string> = {}, path = url.pathname + url.search) {
  return new Promise<{ status: number; headers: Record<string, string | string[] | undefined>; body: string }>(
    (resolve, reject) => {
      const call = request({ host: url.hostname, port: url.port, path, method, headers }, (response) => {
        let body = "";
        response.setEncoding("utf8");
        response.on("data", (chunk: string) => (body += chunk));
        response.on("end", () => resolve({ status: response.statusCode ?? 0, headers: response.headers, body }));
      });
      call.on("error", reject);
      call.end();
    },
  );
}

/** The address of the open page with this title, empty while there is none. */
async function titled(pages: Awaited<ReturnType<typeof nativePages>>, title: string) {
  for (const { url } of await pages.targets()) if ((await pages.title(url)) === title) return url;
  return "";
}

test("a local file opens from its folder with its styles, images and links, and nothing else is served", async ({
  launch,
}) => {
  const home = browserHome();
  const cwd = join(home, "worktree");
  const site = join(cwd, "site");
  mkdirSync(join(site, "images"), { recursive: true });
  const file = join(site, "żółć #1.html");
  writeFileSync(join(site, "site.css"), "body { --loaded: yes }");
  writeFileSync(join(site, "images", "mark.svg"), '<svg xmlns="http://www.w3.org/2000/svg" width="17" height="9"/>');
  writeFileSync(join(site, "other.html"), "<!doctype html><title>Other</title>");
  writeFileSync(join(site, ".env"), "SECRET=1");
  writeFileSync(join(cwd, "secret.txt"), "outside");
  writeFileSync(
    file,
    `<!doctype html><link rel="stylesheet" href="site.css"><img src="images/mark.svg"><a id="other" href="other.html">x</a>
    <script>onload = () => document.title = getComputedStyle(document.body).getPropertyValue("--loaded").trim() + " " + document.images[0].naturalWidth</script>`,
  );
  seedIndex(home, [
    { id: "local", title: "Website", cwd, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 },
  ]);
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const tab = await openBrowser(app.page);
      const address = tab.getByRole("textbox", { name: "Address" });
      await address.fill(file);
      await address.press("Enter");

      // LOC-01: served from 127.0.0.1 under a 128-bit id, styles and images from the same folder.
      const loopback = /^http:\/\/127\.0\.0\.1:\d+\/[0-9a-f]{32}\//;
      let served = "";
      await expect
        .poll(async () => {
          served = (await pages.targets()).find((candidate) => loopback.test(candidate.url))?.url ?? "";
          return served && (await pages.title(served));
        })
        .toBe("yes 17");
      const root = loopback.exec(served)![0];
      const isolated = await pages.evaluate(
        root,
        `(async () => {
          if (!window.__TAURI_INTERNALS__) return true;
          try { await window.__TAURI_INTERNALS__.invoke("version"); return false; } catch { return true; }
        })()`,
      );
      expect(isolated).toBe(true);
      // The address bar shows the file, never the server; /tmp may be a link to /private/tmp.
      await expect(address).toHaveValue(pathToFileURL(realpathSync(file)).href);

      // LOC-02: relative links stay in the folder; nothing outside it or hidden in it is served.
      await pages.evaluate(root, `document.getElementById("other").click()`);
      await expect.poll(() => pages.title(root)).toBe("Other");
      await expect(address).toHaveValue(pathToFileURL(realpathSync(join(site, "other.html"))).href);
      // The page itself has an opaque origin (the policy's sandbox), so the paths go over a raw request: one a
      // browser would normalize first is sent as it is.
      for (const path of ["../secret.txt", "%2e%2e/secret.txt", "..%2fsecret.txt", ".env", "images/../../secret.txt"]) {
        const outside = await fetchRaw(new URL(`${root}x`), "GET", {}, `${new URL(root).pathname}${path}`);
        expect(outside.status, path).toBe(404);
        expect(outside.body, path).not.toContain("outside");
      }

      // LOC-02: the server answers only its own host name, only reads, and sandboxes what it serves.
      const page = new URL(`${root}other.html`);
      const plain = await fetchRaw(page);
      expect(plain.status).toBe(200);
      expect(plain.headers["content-security-policy"]).toContain("sandbox allow-scripts");
      expect(plain.headers["x-content-type-options"]).toBe("nosniff");
      expect(plain.headers["cache-control"]).toContain("no-store");
      expect((await fetchRaw(page, "GET", { Host: "evil.example" })).status).toBe(403);
      expect((await fetchRaw(page, "POST")).status).toBe(405);
      expect((await fetchRaw(page, "GET", { "Service-Worker": "script" })).status).toBe(403);
      const image = await fetchRaw(new URL(`${root}images/mark.svg`));
      expect(image.headers["content-type"]).toContain("image/svg+xml");
      expect(image.headers["content-security-policy"]).toContain("sandbox");

      // LOC-03: the address goes with the tab's page.
      await tab.getByRole("button", { name: "More browser actions" }).click();
      await app.page.getByRole("menuitem", { name: "Start page" }).click();
      await expect.poll(async () => (await fetchRaw(page)).status).toBe(404);
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    removeHome(home);
  }
});

test("a folder opens its index, and a folder without one or a hidden file is refused", async ({ launch }) => {
  const home = browserHome();
  const cwd = join(home, "worktree");
  mkdirSync(join(cwd, "docs"), { recursive: true });
  mkdirSync(join(cwd, "empty"), { recursive: true });
  writeFileSync(join(cwd, "docs", "index.html"), "<!doctype html><title>Docs index</title>");
  writeFileSync(join(cwd, ".hidden.html"), "<!doctype html><title>Hidden</title>");
  seedIndex(home, [
    { id: "local", title: "Website", cwd, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 },
  ]);
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const tab = await openBrowser(app.page);
      const address = tab.getByRole("textbox", { name: "Address" });
      await address.fill(join(cwd, "docs"));
      await address.press("Enter");
      await expect
        .poll(() => titled(pages, "Docs index"))
        .toMatch(/^http:\/\/127\.0\.0\.1:\d+\/[0-9a-f]{32}\/index\.html$/);
      await address.fill(join(cwd, "empty"));
      await address.press("Enter");
      await expect(tab.getByRole("alert")).toContainText("has no index.html to show.");
      await address.fill(join(cwd, ".hidden.html"));
      await address.press("Enter");
      await expect(tab.getByRole("alert")).toContainText("Agent does not show hidden files.");
      expect(await titled(pages, "Hidden")).toBe("");
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    removeHome(home);
  }
});

test("a picked element of a local file reaches the message with the file's address", async ({ launch }) => {
  const home = browserHome();
  const cwd = join(home, "worktree");
  mkdirSync(cwd);
  const file = join(cwd, "pick.html");
  writeFileSync(
    file,
    '<!doctype html><title>Pick</title><button id="pick-me" style="color: rgb(12, 34, 56)">Pick me</button>',
  );
  seedIndex(home, [
    { id: "local", title: "Website", cwd, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 },
  ]);
  try {
    const app = await launch(home);
    const pages = await nativePages(app.browser);
    try {
      const address = (await openBrowser(app.page)).getByRole("textbox", { name: "Address" });
      await address.fill(file);
      await address.press("Enter");
      let served = "";
      await expect
        .poll(async () => (served = await titled(pages, "Pick")), {
          timeout: 15_000,
        })
        .toMatch(/^http:\/\/127\.0\.0\.1:\d+\/[0-9a-f]{32}\/pick\.html$/);
      const note = await pickElement(app.page, pages, home, served, "pick-me");
      expect(note).toContain(`Page: \`${pathToFileURL(realpathSync(file)).href}\` (\`Pick\`)`);
      expect(note).toContain("rgb(12, 34, 56)");
      expect(note).not.toContain(new URL(served).origin);
    } finally {
      await pages.close().catch(() => undefined);
      await app.quit();
    }
  } finally {
    removeHome(home);
  }
});
