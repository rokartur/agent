// Importing another browser's cookies into a browser profile (WEB-07): the wizard in the built app, against browsers
// made up in the test's own home. Their profiles, cookies and keys are written here; no browser of whoever runs this is
// looked at, and on macOS the key comes from a keychain of the test's own, which only its home's settings name. The
// page that says which cookies it was sent is a server on 127.0.0.1.

import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createCipheriv, createHash, pbkdf2Sync, randomBytes } from "node:crypto";
import { once } from "node:events";
import { copyFileSync, mkdirSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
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

const zenRoot = (home: string) =>
  platform === "darwin"
    ? join(home, "Library", "Application Support", "zen")
    : join(home, platform === "win32" ? "Roaming" : ".config", "zen");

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

test("cookies come from Zen, and the window goes on with all it did before", async ({ launch }) => {
  const { home, env } = throwaway();
  await makeFirefox(home, zenRoot(home));
  const picked = join(home, "picked");
  mkdirSync(picked);
  try {
    const app = await start(launch, home, { ...env, ADE_FAKE_PICKED_FOLDER: picked, ADE_FAKE_PICKED_VOICE_MODEL: "" });
    const { page } = app;
    // What asks the system for something on the window's behalf. A second page in the window must not get in its way,
    // be it the one an import leaves open, which nobody sees, or a browser tab.
    const works = async () => {
      expect(await invoke(page, "project_pick_folder", { initialPath: null })).toBe(picked);
      expect(await invoke(page, "voice_model_import")).toBeNull();
      expect(await invoke(page, "snapshot_watch", { modifiers: [] })).toBeNull();
      await expect(invoke(page, "snapshot_take", { flash: false, includeAccessibility: false })).rejects.toThrow(
        "No pending snapshot.",
      );
      const login = invoke(page, "provider_acp_login", { id: "custom:none", request: { action: "discover" } });
      await expect(login).rejects.toThrow("Choose an enabled local ACP provider.");
    };
    await works();
    const { menu, row, close } = await addProfile(page);
    await expect(menu.getByRole("menuitem")).toHaveText(["Blank profile", "Zen"]);
    await menu.getByRole("menuitem", { name: "Zen" }).click();
    const wizard = page.getByRole("dialog", { name: "Import from Zen" });
    await expect(wizard.getByRole("radio", { name: "Main", checked: true })).toBeVisible();
    await wizard.getByRole("button", { name: "Import", exact: true }).click();
    const done = page.getByRole("dialog", { name: "Cookies imported: 3" });
    await expect(done).toContainText("Added to Zen. Skipped: 3.");
    await done.getByRole("button", { name: "Done", exact: true }).click();
    await expect(row.getByRole("textbox", { name: "Rename Zen" })).toHaveValue("Zen");
    await close();
    await works();

    // Folders dropped from Finder, which the system hands to the window (sidebar-drop.swift).
    const helper = platform === "darwin" && process.env.ADE_TEST_NATIVE_DROP;
    if (helper) {
      const sidebar = page.getByRole("complementary", { name: "Sessions" });
      const box = (await sidebar.boundingBox())!;
      const at = [box.x + box.width / 2, box.y + box.height - 80].map(String);
      execFileSync(helper, [String(app.process.pid), ...at, picked], { timeout: 10_000 });
      await expect
        .poll(() => invoke(page, "projects"))
        .toEqual(expect.arrayContaining([expect.objectContaining({ path: picked })]));
    }

    await openBrowser(page);
    await works();
    await app.quit();
  } finally {
    removeHome(home);
  }
});

test("a browser that runs is to be quit first, and one that quit is read without starting over", async ({ launch }) => {
  const { home, env } = throwaway();
  const profile = await makeFirefox(home);
  // What Firefox holds while it runs: on Windows a file nobody else may open, elsewhere a link that names its process.
  const lock = join(profile, platform === "win32" ? "parent.lock" : "lock");
  const firefox =
    platform === "win32"
      ? spawn("powershell.exe", [
          "-NoProfile",
          "-Command",
          `$file = [IO.File]::Open('${lock}', 'OpenOrCreate', 'ReadWrite', 'None'); 'held'; [Console]::In.ReadLine()`,
        ])
      : spawn("cat");
  if (platform === "win32") await once(firefox.stdout!, "data");
  else symlinkSync(`127.0.0.1:${firefox.pid}`, lock);
  try {
    const app = await start(launch, home, env);
    const { page } = app;
    const { menu, row } = await addProfile(page);
    await menu.getByRole("menuitem", { name: "Firefox" }).click();
    const quit = page.getByRole("dialog", { name: "Quit Firefox to import" });
    await expect(quit).toContainText("Firefox is open, so its cookies can’t be read yet.");
    // It still runs, whatever the user says; and the native side does not take the window's word either.
    await quit.getByRole("button", { name: "I’ve quit it" }).click();
    await expect(quit).toBeVisible();
    expect(
      await invoke(page, "browser_import_cookies", { source: "firefox", directory: profile, profile: "default" }),
    ).toEqual({ kind: "blocked", reason: "browserRunning" });
    firefox.kill("SIGKILL");
    await once(firefox, "exit");
    await quit.getByRole("button", { name: "I’ve quit it" }).click();
    const wizard = page.getByRole("dialog", { name: "Import from Firefox" });
    await expect(wizard.getByRole("radio", { name: "Main", checked: true })).toBeVisible();
    // Changed their mind: nothing is imported and no profile is made.
    await wizard.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(wizard).toHaveCount(0);
    await expect(row.locator("[data-browser-profile]")).toHaveCount(1);
    await app.quit();
  } finally {
    firefox.kill("SIGKILL");
    removeHome(home);
  }
});

/** The browsers made from Chromium: where each keeps its profiles, and under what names a system keeps its password. */
const CHROMIUMS = [
  {
    name: "Chrome",
    folder: { darwin: ["Google", "Chrome"], linux: ["google-chrome"], win32: [] },
    item: { service: "Chrome Safe Storage", account: "Chrome", application: "chrome" },
  },
  {
    name: "Helium",
    folder: { darwin: ["net.imput.helium"], linux: ["net.imput.helium"], win32: ["imput", "Helium", "User Data"] },
    item: { service: "Helium Storage Key", account: "Helium", application: "chromium" },
  },
];

/** `key` as Windows wraps it for the user who runs this. */
function wrapped(key: Buffer) {
  const script = `Add-Type -AssemblyName System.Security
    $key = [Convert]::FromBase64String('${key.toString("base64")}')
    [Convert]::ToBase64String([Security.Cryptography.ProtectedData]::Protect($key, $null, 'CurrentUser'))`;
  const answer = execFileSync("powershell.exe", ["-NoProfile", "-Command", script], { encoding: "utf8" });
  return Buffer.from(answer.trim(), "base64");
}

for (const { name: browser, folder: folders, item } of CHROMIUMS)
  test(`${browser}'s cookies open with the key its keychain has, and only once it has it`, async ({ launch }) => {
    const windows = platform === "win32";
    test.skip(windows && browser === "Chrome", "Chrome on Windows gives its cookies to no other program");
    const { home, env } = throwaway();
    const mac = platform === "darwin";
    // On Linux Chromium has a fixed password unless the desktop has a keyring, which a runner's does not. Where one was
    // started for this test the cookies are sealed as Chrome seals them there, with what the keyring keeps.
    const keyring = !mac && !!process.env.ADE_E2E_KEYRING;
    const password = mac || keyring ? "made-up password" : "peanuts";
    // Windows keeps the key itself, in the browser's own settings, wrapped for the user.
    const key = windows ? randomBytes(32) : pbkdf2Sync(password, "saltysalt", mac ? 1003 : 1, 16, "sha1");
    const seal = (host: string, value: string) => {
      const bound = Buffer.concat([createHash("sha256").update(host).digest(), Buffer.from(value)]);
      if (windows) {
        const nonce = randomBytes(12);
        const cipher = createCipheriv("aes-256-gcm", key, nonce);
        const sealed = [cipher.update(bound), cipher.final()];
        return Buffer.concat([Buffer.from("v10"), nonce, ...sealed, cipher.getAuthTag()]).toString("hex");
      }
      const cipher = createCipheriv("aes-128-cbc", key, Buffer.alloc(16, " "));
      return Buffer.concat([Buffer.from(keyring ? "v11" : "v10"), cipher.update(bound), cipher.final()]).toString(
        "hex",
      );
    };
    const root = mac
      ? join(home, "Library", "Application Support", ...folders.darwin)
      : windows
        ? join(home, "Local", ...folders.win32)
        : join(home, ".config", ...folders.linux);
    const expires = (BigInt(soon) + 11_644_473_600n) * 1_000_000n;
    const row = (host: string, name: string, value: string, site: string) =>
      `('${host}', '${site}', '${name}', '', x'${seal(host, value)}', '/', ${expires}, ${SECURE}, 1, 1)`;
    write(
      join(root, "Local State"),
      JSON.stringify({
        profile: { info_cache: { "Profile 1": { name: "Work" }, Default: { name: "Person 1" } } },
        ...(windows && {
          os_crypt: { encrypted_key: Buffer.concat([Buffer.from("DPAPI"), wrapped(key)]).toString("base64") },
        }),
      }),
    );
    for (const [folder, value] of [
      ["Default", SECRET],
      ["Profile 1", "of-work"],
    ] as const) {
      write(
        join(root, folder, "Network", "Cookies"),
        await makeDatabase(`CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT); INSERT INTO meta VALUES ('version', '24');
        CREATE TABLE cookies (host_key TEXT, top_frame_site_key TEXT, name TEXT, value TEXT, encrypted_value BLOB,
          path TEXT, expires_utc INTEGER, is_secure INTEGER, is_httponly INTEGER, samesite INTEGER);
        INSERT INTO cookies VALUES ${row(".shop.localhost", "sid", value, "")},
          ${row("embed.localhost", "part", "left", "https://top.localhost")};`),
      );
    }
    const server = await shop();
    if (mac) makeKeychain(home);
    try {
      const app = await start(launch, home, env);
      const { page } = app;
      const { menu, row: profiles, close } = await addProfile(page);
      await expect(menu.getByRole("menuitem")).toHaveText(["Blank profile", browser]);
      await menu.getByRole("menuitem", { name: browser }).click();
      const wizard = page.getByRole("dialog", { name: `Import from ${browser}` });
      await expect(wizard.getByRole("radiogroup", { name: "From" }).getByRole("radio")).toHaveCount(2);
      await expect(wizard.getByRole("radio", { name: "Person 1", checked: true })).toBeVisible();
      await wizard.getByRole("button", { name: "Import", exact: true }).click();
      if (mac || keyring) {
        // The keychain has no item of the browser's yet.
        const blocked = page.getByRole("dialog", { name: `Couldn’t import from ${browser}` });
        await expect(blocked).toContainText(/Keychain|keyring/);
        await expect(profiles.locator("[data-browser-profile]")).toHaveCount(1);
        if (mac) keepInKeychain(home, item, password);
        else {
          const stored = ["store", `--label=${item.service}`, "application", item.application];
          execFileSync("secret-tool", stored, { input: password });
        }
        await blocked.getByRole("button", { name: "Try again" }).click();
      }
      const done = page.getByRole("dialog", { name: "Cookies imported: 1" });
      await expect(done).toContainText(`Added to ${browser}. Skipped: 1.`);
      await expect(done).toContainText("embed.localhost");
      await done.getByRole("button", { name: "Done", exact: true }).click();
      const added = profiles.locator('[data-browser-profile^="profile-"]');
      await added.getByRole("button", { name: `${browser} options` }).click();
      await page.getByRole("menuitem", { name: "Set as default", exact: true }).click();
      await expect(added).toContainText("Default");
      await close();
      await openBrowser(page);
      const address = page.locator("[data-browser-tab]:visible").getByRole("textbox", { name: "Address" });
      await address.fill(`http://a.shop.localhost:${server.port}/`);
      await address.press("Enter");
      await expect.poll(() => server.named("a.shop.localhost")).toEqual([`sid=${SECRET}`]);
      await app.quit();
      expect(app.printed()).not.toContain(SECRET);
      expect(app.printed()).not.toContain(password);
    } finally {
      await server.close();
      removeHome(home);
    }
  });

const security = (home: string, ...args: string[]) =>
  execFileSync("/usr/bin/security", args, { env: { ...process.env, HOME: home, CFFIXED_USER_HOME: home } });

/** What macOS says of the app's signature. */
const signature = () => spawnSync("/usr/bin/codesign", ["-dvvv", process.env.ADE_APP!], { encoding: "utf8" }).stderr;

const keychainOf = (home: string) => join(home, "Library", "Keychains", "fixture.keychain-db");

/** An empty keychain in `home`, the only one a program with that home sees. */
function makeKeychain(home: string) {
  const keychain = keychainOf(home);
  mkdirSync(dirname(keychain), { recursive: true });
  mkdirSync(join(home, "Library", "Preferences"), { recursive: true });
  security(home, "create-keychain", "-p", "fixture", keychain);
  security(home, "default-keychain", "-s", keychain);
  security(home, "list-keychains", "-s", keychain);
  security(home, "set-keychain-settings", keychain);
  security(home, "unlock-keychain", "-p", "fixture", keychain);
}

/** The browser's item, which the keychain gives the app under test without a question: nobody is here to answer one. */
function keepInKeychain(home: string, { service, account }: { service: string; account: string }, password: string) {
  const keychain = keychainOf(home);
  const item = ["-s", service, "-a", account];
  security(home, "add-generic-password", "-A", ...item, "-w", password, keychain);
  const hash = /^CDHash=(\w+)$/m.exec(signature())?.[1];
  const allowed = `apple-tool:,apple:,cdhash:${hash}`;
  security(home, "set-generic-password-partition-list", "-S", allowed, ...item, "-k", "fixture", keychain);
}

/** Safari in `home`, with the cookies macOS wrote for the unit tests (ade/host/src/browser/import/fixtures). */
function makeSafari(home: string) {
  const cookies = join(home, "Library", "Containers", "com.apple.Safari", "Data", "Library", "Cookies");
  mkdirSync(cookies, { recursive: true });
  const fixture = join(import.meta.dirname, "../../host/src/browser/import/fixtures/safari.binarycookies");
  copyFileSync(fixture, join(cookies, "Cookies.binarycookies"));
  return cookies;
}

test("Safari's cookies come over but for the partitioned one", async ({ launch }) => {
  test.skip(platform !== "darwin", "Safari is on macOS only");
  const { home, env } = throwaway();
  makeSafari(home);
  try {
    const app = await start(launch, home, env);
    const { page } = app;
    const { menu, row } = await addProfile(page);
    await expect(menu.getByRole("menuitem")).toHaveText(["Blank profile", "Safari"]);
    await menu.getByRole("menuitem", { name: "Safari" }).click();
    await page
      .getByRole("dialog", { name: "Import from Safari" })
      .getByRole("button", { name: "Import", exact: true })
      .click();
    const done = page.getByRole("dialog", { name: "Cookies imported: 8" });
    await expect(done).toContainText("Added to Safari. Skipped: 1.");
    await done.getByRole("button", { name: "Done", exact: true }).click();
    await expect(row.getByRole("textbox", { name: "Rename Safari" })).toHaveValue("Safari");
    await app.quit();
  } finally {
    removeHome(home);
  }
});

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

/** Where an administrator's policy goes (ade/core/src/policy.rs). */
const POLICY =
  {
    darwin: "/Library/Application Support/Agent/policy.json",
    win32: String.raw`C:\ProgramData\Agent\policy.json`,
  }[platform as string] ?? "/etc/agent/policy.json";

/** Writes the policy, as root where this user may not; `null` takes it away. */
function setPolicy(policy: object | null) {
  try {
    if (policy) write(POLICY, JSON.stringify(policy));
    else rmSync(POLICY, { force: true });
  } catch {
    const sudo = (args: string[], input = "") => execFileSync("sudo", ["-n", ...args], { input });
    if (policy) {
      sudo(["mkdir", "-p", dirname(POLICY)]);
      sudo(["tee", POLICY], JSON.stringify(policy));
    } else sudo(["rm", "-f", POLICY]);
  }
}

test("a policy against it leaves no way to import, in the menu or past it", async ({ launch }) => {
  test.skip(
    !process.env.GITHUB_ACTIONS && !process.env.ADE_E2E_POLICY,
    "It changes the whole computer: only where that is thrown away",
  );
  const { home, env } = throwaway();
  const profile = await makeFirefox(home);
  setPolicy({ schemaVersion: 1, organization: "Orchard", limits: { browserCookieImport: false } });
  try {
    const app = await start(launch, home, env);
    const { page } = app;
    const { menu, row } = await addProfile(page);
    const why = "Orchard's policy does not allow importing browser cookies.";
    await expect(menu.getByRole("menuitem")).toHaveText(["Blank profile", why]);
    await expect(menu.getByRole("menuitem", { name: why })).toBeDisabled();
    // Asked directly, as a changed window could, the native side looks for no browser and reads none.
    expect(await invoke(page, "browser_import_sources", { only: null })).toEqual({ deniedBy: "Orchard", sources: [] });
    const refused = invoke(page, "browser_import_cookies", {
      source: "firefox",
      directory: profile,
      profile: "default",
    });
    await expect(refused).rejects.toThrow(why);
    // A profile without another browser's cookies is not what the policy is about.
    await menu.getByRole("menuitem", { name: "Blank profile" }).click();
    await expect(row.locator("[data-browser-profile]")).toHaveCount(2);
    await app.quit();
  } finally {
    setPolicy(null);
    removeHome(home);
  }
});
