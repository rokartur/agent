// Importing another browser's cookies into a browser profile (WEB-07): the wizard in the built app, against browsers
// made up in the test's own home. Their profiles, cookies and keys are written here; no browser of whoever runs this is
// looked at, and on macOS the key comes from a keychain of the test's own, which only its home's settings name. The
// page that says which cookies it was sent is a server on 127.0.0.1.

import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { release } from "node:os";
import { dirname, join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, seedIndex, test, type Launch } from "./app";
import { browserHome, browserSettings, listen, nativePages, openBrowser, removeHome } from "./browser-helpers";
import { makeDatabase } from "./database-fixture";

const { platform } = process;
/** What no file of Agent's and no line it prints may hold. */
const SECRET = "made-up-secret-9f27c1";
/** WebKit sends a secure cookie to an http://localhost page since macOS 27, and WebKitGTK does not. */
const SECURE = platform === "linux" || (platform === "darwin" && Number.parseInt(release()) < 27) ? 0 : 1;
const soon = Math.floor(Date.now() / 1000) + 30 * 86_400;

/** A home with one session, and the app's answer to where this system keeps things: inside that home. */
function throwaway() {
  const home = browserHome();
  const cwd = join(home, "worktree");
  mkdirSync(cwd);
  seedIndex(home, [{ id: "web", title: "Website", cwd, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 }]);
  const env = {
    APPDATA: join(home, "Roaming"),
    LOCALAPPDATA: join(home, "Local"),
    XDG_CONFIG_HOME: join(home, ".config"),
    CHROME_CONFIG_HOME: "",
    ADE_MEDIA_TOOLS: home,
  };
  return { home, env };
}

/** Launches the app and keeps what it prints. */
async function start(launch: Launch, home: string, env: Record<string, string>) {
  const app = await launch(home, env);
  let printed = "";
  app.process.stderr?.on("data", (chunk: Buffer) => (printed += chunk.toString()));
  return { ...app, printed: () => printed };
}

const write = (path: string, contents: string | Uint8Array) => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, contents);
};

const firefoxRoot = (home: string) =>
  platform === "darwin"
    ? join(home, "Library", "Application Support", "Firefox")
    : platform === "win32"
      ? join(home, "Roaming", "Mozilla", "Firefox")
      : join(home, ".mozilla", "firefox");

/** Firefox, or Zen under its own `root`, with one profile, "Main", whose cookies are for `*.shop.localhost` and for
 * three sites whose cookies stay behind: two keep theirs apart, and one named its cookie in Latin-1. */
async function makeFirefox(home: string, root = firefoxRoot(home)) {
  const profile = join(root, "Profiles", "a1b2c3d4.default-release");
  const ms = soon * 1000;
  write(join(root, "profiles.ini"), "[Profile0]\nName=Main\nIsRelative=1\nPath=Profiles/a1b2c3d4.default-release\n");
  write(
    join(profile, "cookies.sqlite"),
    await makeDatabase(`PRAGMA user_version = 17;
      CREATE TABLE moz_cookies (id INTEGER PRIMARY KEY, originAttributes TEXT NOT NULL DEFAULT '', name TEXT, value TEXT,
        host TEXT, path TEXT, expiry INTEGER, lastAccessed INTEGER, creationTime INTEGER, isSecure INTEGER,
        isHttpOnly INTEGER, inBrowserElement INTEGER DEFAULT 0, sameSite INTEGER DEFAULT 0, schemeMap INTEGER DEFAULT 0);
      INSERT INTO moz_cookies (originAttributes, name, value, host, path, expiry, isSecure, isHttpOnly, sameSite) VALUES
        ('', 'sid', '${SECRET}', '.shop.localhost', '/', ${ms}, ${SECURE}, 1, 1),
        ('', 'hosted', 'only-here', 'www.shop.localhost', '/', ${ms}, 0, 0, 2),
        ('', 'visit', 'until-quit', 'www.shop.localhost', '/', 0, 0, 0, 0),
        ('', 'stale', 'expired', 'www.shop.localhost', '/', 1000000000000, 0, 0, 0),
        ('^partitionKey=%28http%2Ctop.localhost%29', 'part', 'left', 'www.shop.localhost', '/', ${ms}, 0, 0, 0),
        ('^userContextId=2', 'boxed', 'left', '.work.localhost', '/', ${ms}, 0, 0, 0),
        ('', CAST(x'636166e9' AS TEXT), 'left', 'odd.localhost', '/', ${ms}, 0, 0, 0);`),
  );
  return profile;
}

/** A server that remembers what cookies each host's page was asked for with. */
async function shop() {
  const sent = new Map<string, string>();
  const server = await listen((request, response) => {
    if (request.url === "/") sent.set(request.headers.host!.split(":")[0]!, request.headers.cookie ?? "");
    response.setHeader("Content-Type", "text/html; charset=utf-8");
    response.end("<!doctype html><title>Shop</title><h1>Shop</h1>");
  });
  const named = (host: string) => (sent.get(host) ?? "").split("; ").filter(Boolean).toSorted();
  return { ...server, sent, named };
}

/** Opens Settings → Browser → Add profile, and gives the names the menu imports from. */
async function addProfile(page: Page) {
  const settings = await browserSettings(page);
  const row = settings.section.locator("#browser-profiles");
  await row.getByRole("button", { name: "Add profile" }).click();
  const menu = page.getByRole("menu");
  await expect(menu.getByText("Import from", { exact: true })).toBeVisible();
  await expect(menu.getByText("Looking for browsers…")).toHaveCount(0);
  return { ...settings, row, menu };
}

/** Every file under `folder` that holds `text`, but for those under `except`. */
function holding(folder: string, text: string, except: readonly string[]): string[] {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);
    if (except.includes(path) || entry.isSymbolicLink()) return [];
    if (entry.isDirectory()) return holding(path, text, except);
    return entry.isFile() && contents(path).includes(text) ? [path] : [];
  });
}

/** What the file holds; the web view may have deleted one of its own since the folder was read. */
function contents(path: string) {
  try {
    return readFileSync(path);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
    return Buffer.alloc(0);
  }
}

test("cookies come from Firefox into a new profile, without the partitioned ones, and into one there is", async ({
  launch,
}) => {
  const { home, env } = throwaway();
  const profile = await makeFirefox(home);
  const before = readFileSync(join(profile, "cookies.sqlite"));
  const server = await shop();
  const { sent, named } = server;
  const url = `http://www.shop.localhost:${server.port}/`;
  try {
    const app = await start(launch, home, env);
    const { page } = app;
    const pages = await nativePages(app.browser);
    try {
      const adding = await addProfile(page);
      // Only the browser this home has.
      await expect(adding.menu.getByRole("menuitem")).toHaveText(["Blank profile", "Firefox"]);
      await adding.menu.getByRole("menuitem", { name: "Firefox" }).click();
      const wizard = page.getByRole("dialog", { name: "Import from Firefox" });
      const from = wizard.getByRole("radiogroup", { name: "From" });
      const into = wizard.getByRole("radiogroup", { name: "Into" });
      await expect(from.getByRole("radio", { name: "Main", checked: true })).toHaveAccessibleDescription("Cookies: 5");
      await expect(into.getByRole("radio", { name: "New profile", checked: true })).toBeVisible();
      await expect(into.getByRole("radio", { name: "Default", checked: false })).toBeVisible();
      await wizard.getByRole("button", { name: "Import", exact: true }).click();

      const done = page.getByRole("dialog", { name: "Cookies imported: 3" });
      await expect(done).toContainText("Added to Firefox. Skipped: 3.");
      await expect(done).toContainText("www.shop.localhost, work.localhost, odd.localhost");
      await done.getByRole("button", { name: "Done", exact: true }).click();
      await expect(done).toHaveCount(0);
      const added = adding.row.locator('[data-browser-profile^="profile-"]');
      await expect(added.getByRole("textbox", { name: "Rename Firefox" })).toHaveValue("Firefox");
      const id = await added.getAttribute("data-browser-profile");

      // The default profile has none of them; the new one sends the page all three.
      await adding.close();
      await openBrowser(page);
      const tab = page.locator("[data-browser-tab]:visible");
      const visit = async () => {
        sent.clear();
        const address = tab.getByRole("textbox", { name: "Address" });
        await address.fill(url);
        await address.press("Enter");
        await expect.poll(() => sent.has("www.shop.localhost")).toBe(true);
      };
      const leave = async () => {
        await tab.getByRole("button", { name: "More browser actions" }).click();
        await page.getByRole("menuitem", { name: "Start page", exact: true }).click();
        await expect.poll(async () => (await pages.find(url)) === undefined).toBe(true);
      };
      await visit();
      expect(named("www.shop.localhost")).toEqual([]);
      await leave();
      let settings = await browserSettings(page);
      await added.getByRole("button", { name: "Firefox options" }).click();
      await page.getByRole("menuitem", { name: "Set as default", exact: true }).click();
      await expect(added).toContainText("Default");
      await settings.close();
      const imported = ["hosted=only-here", `sid=${SECRET}`, "visit=until-quit"];
      await visit();
      await expect(tab).toHaveAttribute("data-browser-profile", id!);
      expect(named("www.shop.localhost")).toEqual(imported);
      // The page's scripts see what they did in Firefox: not the one kept from them.
      expect(await pages.evaluate(url, "document.cookie")).toBe("hosted=only-here; visit=until-quit");
      await leave();
      // The one of the session lasts until the app ends, not until its page does.
      await visit();
      expect(named("www.shop.localhost")).toEqual(imported);
      await leave();

      // Again, into the profile that was there from the start.
      const again = await addProfile(page);
      await again.menu.getByRole("menuitem", { name: "Firefox" }).click();
      await into.getByRole("radio", { name: "Default" }).click();
      await wizard.getByRole("button", { name: "Import", exact: true }).click();
      await expect(done).toContainText("Added to Default. Skipped: 3.");
      await done.getByRole("button", { name: "Done", exact: true }).click();
      await expect(again.row.locator("[data-browser-profile]")).toHaveCount(2);
      const standard = again.row.locator('[data-browser-profile="default"]');
      await standard.getByRole("button", { name: "Default options" }).click();
      await page.getByRole("menuitem", { name: "Set as default", exact: true }).click();
      await expect(standard).toContainText(/Default\s*Default/);
      settings = again;
      await settings.close();
      await visit();
      await expect(tab).toHaveAttribute("data-browser-profile", "default");
      expect(named("www.shop.localhost")).toEqual(imported);
      // Cleared like any other profile's.
      await leave();
      settings = await browserSettings(page);
      await standard.getByRole("button", { name: "Default options" }).click();
      await page.getByRole("menuitem", { name: "Clear cookies and cache", exact: true }).click();
      await expect(again.row).toContainText("Cleared Default's cookies and cache");
      await settings.close();
      await visit();
      expect(named("www.shop.localhost")).toEqual([]);

      // The native side opens only what it listed itself, for whoever asks, and stores nothing that does not last.
      const ask = (directory: string, target: string) =>
        invoke(page, "browser_import_cookies", { source: "firefox", directory, profile: target });
      expect(await ask(home, "default")).toEqual({ kind: "blocked", reason: "unknownSourceProfile" });
      await expect(ask(profile, "incognito")).rejects.toThrow("incognito");
    } finally {
      await pages.close();
    }
    await app.quit();

    // Firefox's files are as they were; nothing of the cookies is left outside the browser's own stores.
    expect(readFileSync(join(profile, "cookies.sqlite")).equals(before)).toBe(true);
    expect(readdirSync(profile)).toEqual(["cookies.sqlite"]);
    expect(app.printed()).not.toContain(SECRET);
    expect(readdirSync(join(home, ".agents", "app")).filter((name) => name.startsWith("cookie-import-"))).toEqual([]);
    let stores: string[] = [];
    // On Windows the web view's processes end after the app, and lock their files until then.
    await expect(() => {
      stores = holding(home, SECRET, [firefoxRoot(home)]);
    }).toPass({ timeout: 15_000 });
    expect(
      stores.filter(
        (path) =>
          !/[\\/](browser(-profile-[^\\/]+)?|WebKit[\\/](ade|com\.rokartur\.agent)[\\/]WebsiteDataStore)[\\/]/.test(
            path,
          ),
      ),
    ).toEqual([]);
  } finally {
    await server.close();
    removeHome(home);
  }
});

/** What macOS says of the app's signature. */
const signature = () => spawnSync("/usr/bin/codesign", ["-dvvv", process.env.ADE_APP!], { encoding: "utf8" }).stderr;

/** Safari in `home`, with the cookies macOS wrote for the unit tests (ade/host/src/browser/import/fixtures). */
function makeSafari(home: string) {
  const cookies = join(home, "Library", "Containers", "com.apple.Safari", "Data", "Library", "Cookies");
  mkdirSync(cookies, { recursive: true });
  const fixture = join(import.meta.dirname, "../../host/src/browser/import/fixtures/safari.binarycookies");
  copyFileSync(fixture, join(cookies, "Cookies.binarycookies"));
  return cookies;
}

test("Safari's cookies wait for Full Disk Access, and come once it is given", async ({ launch }) => {
  test.skip(platform !== "darwin", "Safari is on macOS only");
  test.skip(/^CodeDirectory .*runtime/m.test(signature()), "A release's hardened runtime loads no library of a test's");
  const { home, env } = throwaway();
  const cookies = makeSafari(home);
  // The privacy settings are the user's, and no test changes them. A library in the app's process stands in for them:
  // opening this one file fails with the error macOS gives without the access, until the file `given` is there. The
  // kernel's own refusal of that kind is in the unit tests; Chromium's sandbox does not start under one.
  const given = join(home, "given");
  const source = join(home, "refuse.c");
  const library = join(home, "refuse.dylib");
  const c = (text: string) => JSON.stringify(text);
  write(
    source,
    `#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <string.h>
#include <unistd.h>
static int refuse(const char *path, int flags, ...) {
  va_list more;
  va_start(more, flags);
  int mode = flags & O_CREAT ? va_arg(more, int) : 0;
  va_end(more);
  if (path && !strcmp(path, ${c(join(cookies, "Cookies.binarycookies"))}) && access(${c(given)}, F_OK)) {
    errno = EPERM;
    return -1;
  }
  return open(path, flags, mode);
}
__attribute__((used, section("__DATA,__interpose"))) static const void *pair[] = {(void *)refuse, (void *)open};
`,
  );
  execFileSync("/usr/bin/cc", ["-dynamiclib", "-o", library, source]);
  try {
    const { page, quit } = await start(launch, home, { ...env, DYLD_INSERT_LIBRARIES: library });
    const { menu } = await addProfile(page);
    await menu.getByRole("menuitem", { name: "Safari" }).click();
    const ask = page.getByRole("dialog", { name: "Let Agent read Safari’s cookies" });
    await expect(ask).toContainText("You can revoke it again once the import is done.");
    const onward = ask.getByRole("button", { name: "Continue", exact: true });
    await expect(onward).toBeDisabled();
    // The button opens the page of System Settings; the test's folder says which, and nothing opens.
    await ask.getByRole("button", { name: "Allow", exact: true }).click();
    await expect.poll(() => readFileSync(join(home, "opened.log"), "utf8")).toContain("Privacy_AllFiles");
    expect(
      await invoke(page, "browser_import_cookies", { source: "safari", directory: cookies, profile: "default" }),
    ).toEqual({ kind: "blocked", reason: "needsFullDiskAccess" });
    await expect(onward).toBeDisabled();
    write(given, "");
    await expect(ask.getByText("Allowed", { exact: true })).toBeVisible();
    await onward.click();
    await page
      .getByRole("dialog", { name: "Import from Safari" })
      .getByRole("button", { name: "Import", exact: true })
      .click();
    await expect(page.getByRole("dialog", { name: "Cookies imported: 8" })).toContainText("Skipped: 1.");
    await quit();
  } finally {
    removeHome(home);
  }
});
