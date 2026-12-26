// The desktop shell in the built app (plans/ade-t3-evidence/desktop.md, WIN-01…08, WIN-15, WIN-16): the application
// menu as it was built, what its items do when the page asks for them, zoom, reload, "Paste as Text", the Alt-tap menu,
// the middle-click switch and the `agent` command row. Every home is the harness's own under /tmp.
//
// The keys here are the page's (CDP puts them into the page, never into the OS), so this file proves the path Windows
// and Linux take and the page's half on macOS. The menu bar's own half, with keys the OS delivers, is in
// desktop-native.e2e.ts. No test reads or writes the desktop's clipboard: `ADE_DESKTOP_FAKE_PASTE=count` makes the app
// count its native paste, and the test hands the page a paste event of its own.

import { execFileSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, pageTargets, seedIndex, test } from "./app";
import { nativePages, openBrowser, serve } from "./browser-helpers";
import {
  chat,
  cliState,
  composer,
  desktopHome,
  desktopState,
  fakeAgent,
  FAST,
  front,
  menuAction,
  sent,
  toasts,
  transcript,
} from "./desktop-fixtures";

/** One step of T3 Code's zoom: half of one of Chromium's levels, each of which is 1.2 times the last. */
const STEP = 1.2 ** 0.5;

const MAC_MENU = [
  "Agent",
  "Agent › About Agent",
  "Agent › Check for Updates...",
  "Agent › ---",
  "Agent › Settings...",
  "Agent › ---",
  "Agent › Services",
  "Agent › ---",
  "Agent › Hide Agent",
  "Agent › Hide Others",
  "Agent › Show All",
  "Agent › ---",
  "Agent › Quit Agent",
  "File",
  "File › Close Window",
  "Edit",
  "Edit › Undo",
  "Edit › Redo",
  "Edit › ---",
  "Edit › Cut",
  "Edit › Copy",
  "Edit › Paste",
  "Edit › Paste as Text",
  "Edit › Delete",
  "Edit › ---",
  "Edit › Select All",
  "Edit › ---",
  "Edit › Speech",
  "Edit › Speech › Start Speaking",
  "Edit › Speech › Stop Speaking",
  "View",
  "View › Reload",
  "View › Force Reload",
  "View › Use Custom Frontend…",
  "View › ---",
  "View › Actual Size",
  "View › Zoom In",
  "View › Zoom Out",
  "View › ---",
  "View › Toggle Full Screen",
  "Window",
  "Window › Minimize",
  "Window › Zoom",
  "Window › ---",
  "Window › Bring All to Front",
  "Help",
  "Help › Check for Updates...",
];

const otherMenu = (quit: "Exit" | "Quit") => [
  "File",
  "File › Settings...",
  "File › ---",
  `File › ${quit}`,
  "Edit",
  "Edit › Undo",
  "Edit › Redo",
  "Edit › ---",
  "Edit › Cut",
  "Edit › Copy",
  "Edit › Paste",
  "Edit › Paste as Text",
  "Edit › Delete",
  "Edit › ---",
  "Edit › Select All",
  "View",
  "View › Reload",
  "View › Force Reload",
  "View › Use Custom Frontend…",
  "View › ---",
  "View › Actual Size",
  "View › Zoom In",
  "View › Zoom Out",
  "View › ---",
  "View › Toggle Full Screen",
  "Window",
  "Window › Minimize",
  "Help",
  "Help › Check for Updates...",
];

const settings = (page: Page) => page.getByRole("region", { name: "Settings" });
const ratio = (page: Page) => page.evaluate(() => devicePixelRatio);
const savedDesktop = (home: string) =>
  JSON.parse(readFileSync(join(home, ".agents", "app", "desktop.json"), "utf8")) as { zoom: number; frontend: unknown };

/** A key with the platform's command key, put into the page without the editing command the OS would add to it. */
async function commandKey(page: Page, key: string, code: string, shift = false) {
  const cdp = await page.context().newCDPSession(page);
  const modifiers = (process.platform === "darwin" ? 4 : 2) | (shift ? 8 : 0);
  const windowsVirtualKeyCode = key.toUpperCase().charCodeAt(0);
  for (const type of ["rawKeyDown", "keyUp"] as const) {
    await cdp.send("Input.dispatchKeyEvent", { type, modifiers, key, code, windowsVirtualKeyCode });
  }
  await cdp.detach();
}

test("WIN-01: the application menu is T3 Code's, and Settings and Check for Updates open in the window", async ({
  launch,
}) => {
  const home = desktopHome();
  // "Check for Updates" reads this folder in place of the releases on GitHub, so the check reaches no network.
  mkdirSync(join(home, "feed"));
  writeFileSync(join(home, "feed", "releases.json"), "[]");
  const app = await launch(home, { ...FAST, ADE_UPDATE_FEED_DIR: join(home, "feed") });
  await front(app.page, "a");
  const state = await desktopState(app.page);
  // What the app built, read back from the menu itself; the accelerators are in the unit test of its template.
  const expected = { darwin: MAC_MENU, win32: otherMenu("Exit") }[process.platform as string] ?? otherMenu("Quit");
  const menu = [...expected];
  if (state.devtools) {
    menu.splice(menu.indexOf("Edit") - 1, 0, "File › Close Developer Tools");
    menu.splice(menu.indexOf("View › Force Reload") + 1, 0, "View › Toggle Developer Tools");
  }
  expect(state.menu).toEqual(menu);
  expect(state.development, "a packaged build names its bundled frontend").toBe(false);

  const current = settings(app.page)
    .getByRole("navigation", { name: "Settings breadcrumb" })
    .locator('[aria-current="page"]');
  await menuAction(app.page, "settings");
  await expect(settings(app.page)).toBeVisible();
  await expect(current).not.toHaveText("About");
  await menuAction(app.page, "check-for-updates");
  await expect(current).toHaveText("About");
  await app.quit();
});

test("WIN-05, WIN-06: zoom steps the window by half a level, is kept for the next launch, and leaves a browser tab's page alone", async ({
  launch,
}) => {
  const home = desktopHome([]);
  const cwd = join(home, "worktree");
  mkdirSync(cwd);
  seedIndex(home, [{ id: "a", title: "A", cwd, updated: 1, command: fakeAgent() }]);
  const server = await serve(cwd, { "/": "<!doctype html><title>Inner page</title><h1>Inner page</h1>" });
  try {
    let app = await launch(home, FAST);
    await front(app.page, "a");
    const actual = await ratio(app.page);
    const zoom = async () => (await desktopState(app.page)).zoom;
    const shown = async () => Math.round(((await ratio(app.page)) / actual) * 1000);
    const at = (steps: number) => Math.round(STEP ** steps * 1000);
    expect(await zoom()).toBe(0);

    // The menu's items, as a click on them asks.
    await menuAction(app.page, "zoom-in");
    await expect.poll(shown).toBe(at(1));
    expect(await zoom()).toBe(0.5);
    expect(savedDesktop(home).zoom).toBe(0.5);
    await menuAction(app.page, "zoom-out");
    await menuAction(app.page, "zoom-out");
    await expect.poll(shown).toBe(at(-1));
    await menuAction(app.page, "zoom-reset");
    await expect.poll(shown).toBe(at(0));

    // The keys, T3 Code's hidden accelerators included: each is one step, never two.
    await composer(app.page).click();
    for (const [key, level] of [
      ["ControlOrMeta+Equal", 0.5],
      ["ControlOrMeta+Shift+Equal", 1],
      ["ControlOrMeta+NumpadAdd", 1.5],
      ["ControlOrMeta+Minus", 1],
      ["ControlOrMeta+NumpadSubtract", 0.5],
      ["ControlOrMeta+Equal", 1],
      ["ControlOrMeta+Digit0", 0],
      ["ControlOrMeta+Minus", -0.5],
    ] as const) {
      await app.page.keyboard.press(key);
      await expect.poll(zoom, { message: `after ${key}` }).toBe(level);
    }
    // Playwright's Numpad0 is the key with NumLock off, which is Insert.
    await commandKey(app.page, "0", "Numpad0");
    await expect.poll(zoom).toBe(0);

    // Chromium shows 25% to 500%: the steps stop inside that.
    for (let step = 0; step < 20; step++) await menuAction(app.page, "zoom-in");
    expect(await zoom()).toBe(8.5);
    for (let step = 0; step < 40; step++) await menuAction(app.page, "zoom-out");
    expect(await zoom()).toBe(-7.5);
    await menuAction(app.page, "zoom-reset");
    await expect.poll(shown).toBe(at(0));

    // A browser tab's page is another web view of the same window. It keeps its own size while the window zooms,
    // and the shell's commands still reach the window with it open.
    const pages = await nativePages(app.browser);
    const url = `http://127.0.0.1:${server.port}`;
    const tab = await openBrowser(app.page);
    const address = tab.getByRole("textbox", { name: "Address" });
    await address.fill(`127.0.0.1:${server.port}`);
    await address.press("Enter");
    await expect.poll(() => pages.title(url)).toBe("Inner page");
    const inner = () => pages.evaluate(url, "devicePixelRatio") as Promise<number>;
    const innerActual = await inner();
    await menuAction(app.page, "zoom-in");
    await menuAction(app.page, "zoom-in");
    await expect.poll(shown).toBe(at(2));
    expect(await zoom()).toBe(1);
    expect(await inner(), "the nested page is not zoomed by the window's zoom").toBe(innerActual);
    // The tab's own zoom key, pressed in its page, zooms the tab and not the window.
    await pages.press(url, "=", "Equal");
    await expect(tab.getByRole("button", { name: "Reset zoom (110%)" })).toBeVisible();
    expect(await zoom(), "the window keeps its zoom").toBe(1);
    await expect.poll(shown).toBe(at(2));
    await pages.close();
    expect(savedDesktop(home).zoom).toBe(1);
    await app.quit();

    // The next launch starts at the saved size.
    app = await launch(home, FAST);
    await front(app.page, "a");
    expect((await desktopState(app.page)).zoom).toBe(1);
    await expect.poll(async () => Math.round(((await ratio(app.page)) / actual) * 1000)).toBe(at(2));
    await app.quit();
  } finally {
    server.child.kill();
  }
});

test("WIN-03: Reload and Force Reload save what the page holds first, so the draft and a running turn survive", async ({
  launch,
}) => {
  const app = await launch(desktopHome(), FAST);
  const { page } = app;
  await front(page, "a");
  // The fake agent holds a prompt of "hold" until it is cancelled.
  await composer(page).fill("hold");
  await composer(page).press("Enter");
  await expect(chat(page).getByRole("button", { name: "Stop" })).toBeVisible({ timeout: 20_000 });
  // The optimistic Stop action appears before the ACP child acknowledges the turn.
  await expect
    .poll(async () => (await transcript(page, "a")).records.some((r) => r.event.type === "turn_start"))
    .toBe(true);
  await composer(page).fill("a draft the reload must keep");

  const loaded = () =>
    page.evaluate(() => (window as unknown as { __load?: string }).__load ?? null).catch(() => "reloading");
  for (const [action, mark] of [
    ["reload", "first"],
    ["force-reload", "second"],
  ] as const) {
    await page.evaluate((mark) => Object.assign(window, { __load: mark }), mark);
    await menuAction(page, action);
    // A new page has none of the old one's variables.
    await expect.poll(loaded, { message: `${action} loads the page again`, timeout: 20_000 }).toBeNull();
    await front(page, "a");
    await expect(composer(page)).toHaveValue("a draft the reload must keep");
    await expect(chat(page).getByRole("button", { name: "Stop" })).toBeVisible();
    expect((await transcript(page, "a")).working, "the turn went on through the reload").toBe(true);
  }
  expect((await sent(page, "a")).map((record) => record.event)).toHaveLength(1);
  await expect(toasts(page).getByText("Agent did not reload")).toHaveCount(0);
  await chat(page).getByRole("button", { name: "Stop" }).click();
  await expect.poll(async () => (await transcript(page, "a")).working).toBe(false);
  await app.quit();
});

test("WIN-04: mod+W closes a tab of the window and never the window", async ({ launch }) => {
  const app = await launch(desktopHome(), FAST);
  await front(app.page, "a");
  const windows = (await pageTargets(app.port)).length;
  // On a tab the dock lets go of, here the browser, the key closes that tab.
  const tab = await openBrowser(app.page);
  const heading = app.page.locator('[data-tab^="browser"]');
  await heading.click();
  await app.page.keyboard.press("ControlOrMeta+w");
  await expect(heading).toHaveCount(0);
  await expect(tab).toHaveCount(0);
  // With nothing left to close it closes nothing, however often it is pressed.
  for (let press = 0; press < 4; press++) await app.page.keyboard.press("ControlOrMeta+w");
  const state = await desktopState(app.page);
  // T3 Code gives the key to "Close Developer Tools" too. A build without developer tools has no such item, and
  // says so when asked for it; one with them closes only the tools.
  if (state.devtools) await menuAction(app.page, "close-dev-tools");
  else {
    expect(state.menu).not.toContain("File › Close Developer Tools");
    await expect(menuAction(app.page, "close-dev-tools")).rejects.toThrow(
      "Developer tools are not part of this build of Agent.",
    );
  }
  // The window and its page are still there and still answer.
  await expect(app.page.locator("main.workspace")).toBeVisible();
  await expect.poll(async () => (await pageTargets(app.port)).length).toBe(windows);
  expect((await desktopState(app.page)).menu).toContain("View › Reload");
  await app.quit();
});

test("WIN-07: Paste as Text puts a large clipboard text into the field as it is, where a plain paste attaches it", async ({
  launch,
}) => {
  const home = desktopHome();
  const app = await launch(home, { ...FAST, ADE_DESKTOP_FAKE_PASTE: "count" });
  const { page } = app;
  await front(page, "a");
  const field = composer(page);
  await field.click();
  // More than the 32 KiB a plain paste turns into an attachment, with a line an inspector would stop at.
  const block = `export TOKEN=ghp_${"x".repeat(36)}\n${"a line of pasted text\n".repeat(2_000)}`;
  expect(block.length).toBeGreaterThan(32 * 1024);
  const pastes = async () => (await desktopState(page)).text_pastes;

  /** The paste event the OS sends after the app's paste, here with the test's own text. */
  const paste = (text: string) =>
    page.evaluate((text) => {
      const data = new DataTransfer();
      data.setData("text/plain", text);
      const event = new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true });
      document.activeElement?.dispatchEvent(event);
    }, text);
  /** The same event, sent as soon as the page has asked the app for its paste. */
  const pasteWhenAsked = (text: string) =>
    page.evaluate((text) => {
      const send = () => {
        const data = new DataTransfer();
        data.setData("text/plain", text);
        const event = new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true });
        document.activeElement?.dispatchEvent(event);
      };
      addEventListener("agent:paste-as-text", () => setTimeout(send, 0), { once: true, capture: true });
    }, text);

  // From the menu's item.
  await pasteWhenAsked(block);
  await menuAction(page, "paste-as-text");
  await expect.poll(pastes).toBe(1);
  await expect(field).toHaveValue(block);
  const attached = chat(page).locator('[data-slot="attachment"]');
  await expect(attached).toHaveCount(0);

  // From the key, in the page. The app is asked once more; the paste again goes in as text.
  await field.fill("");
  await pasteWhenAsked("second\tpaste\n  kept as typed");
  await commandKey(page, "V", "KeyV", true);
  await expect.poll(pastes).toBe(2);
  await expect(field).toHaveValue("second\tpaste\n  kept as typed");

  // The control: without Paste as Text the same block becomes an attachment and the field stays empty.
  await field.fill("");
  await expect(field).toHaveValue("");
  // The second request's window has closed by now: a paste a second later is a plain one.
  await page.waitForTimeout(1_100);
  await paste(block);
  await expect(attached).toHaveCount(1);
  await expect(attached).toHaveAttribute("data-state", "done");
  await expect(attached).toContainText("pasted-text.txt");
  const blobs = join(home, ".agents", "app", "blobs");
  const uploads = readdirSync(blobs, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile());
  expect(uploads.some((file) => readFileSync(join(file.parentPath, file.name), "utf8") === block)).toBe(true);
  await expect(field).toHaveValue("");
  expect(await pastes(), "a plain paste asks the app for nothing").toBe(2);
  expect((await desktopState(page)).tab_text_pastes).toBe(0);
  expect(await sent(page, "a")).toHaveLength(0);
  await app.quit();
});

test("WIN-02: off macOS a lone Alt tap asks for the menu; a chord, a click or a lost focus does not", async ({
  launch,
}) => {
  const app = await launch(desktopHome(), { ...FAST, ADE_DESKTOP_FAKE_PLATFORM: "linux" });
  const { page } = app;
  await front(page, "a");
  expect((await desktopState(page)).platform).toBe("linux");
  const popups = async () => (await desktopState(page)).menu_popups;
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());

  await page.keyboard.press("Alt");
  await expect.poll(popups).toBe(1);
  // Alt with a letter is a chord.
  await page.keyboard.down("Alt");
  await page.keyboard.press("KeyF");
  await page.keyboard.up("Alt");
  // Another modifier held first.
  await page.keyboard.down("Shift");
  await page.keyboard.press("Alt");
  await page.keyboard.up("Shift");
  // A click while Alt is down.
  await page.keyboard.down("Alt");
  await page.mouse.click(5, 300);
  await page.keyboard.up("Alt");
  // The window loses the keyboard while Alt is down: the release that follows opens nothing.
  await page.keyboard.down("Alt");
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await page.keyboard.up("Alt");
  await page.waitForTimeout(300);
  expect(await popups(), "only the lone tap asked").toBe(1);
  await page.keyboard.press("Alt");
  await expect.poll(popups).toBe(2);
  await app.quit();

  // On macOS the menu is in the menu bar, and Alt alone is nobody's key.
  if (process.platform !== "darwin") return;
  const mac = await launch(desktopHome(), FAST);
  await front(mac.page, "a");
  expect((await desktopState(mac.page)).platform).toBe("macos");
  await mac.page.keyboard.press("Alt");
  await mac.page.waitForTimeout(300);
  expect((await desktopState(mac.page)).menu_popups).toBe(0);
  await mac.quit();
});

test("WIN-08: where the desktop turns the middle-click paste off, a middle click pastes nothing", async ({
  launch,
}) => {
  /** Whether the page let each mouse button's release through: `[button, default prevented]`. */
  const releases = async (page: Page) => {
    await page.evaluate(() => {
      const seen: [number, boolean][] = [];
      Object.assign(window, { __releases: seen });
      document.addEventListener("mouseup", (event) => seen.push([event.button, event.defaultPrevented]));
    });
    await composer(page).click({ button: "middle" });
    await composer(page).click();
    return page.evaluate(() => (window as unknown as { __releases: [number, boolean][] }).__releases);
  };

  const off = await launch(desktopHome(), { ...FAST, ADE_DESKTOP_FAKE_PRIMARY_PASTE: "off" });
  await front(off.page, "a");
  expect((await desktopState(off.page)).primary_paste).toBe(false);
  expect(await releases(off.page)).toEqual([
    [1, true],
    [0, false],
  ]);
  await expect(composer(off.page)).toHaveValue("");
  await off.quit();

  // macOS and Windows have no selection a middle click could paste, so the page guards nothing there.
  if (process.platform === "linux") return;
  const app = await launch(desktopHome(), FAST);
  await front(app.page, "a");
  expect((await desktopState(app.page)).primary_paste).toBe(true);
  expect(await releases(app.page)).toEqual([
    [1, false],
    [0, false],
  ]);
  await expect(composer(app.page)).toHaveValue("");
  await app.quit();
});

test("WIN-08: on macOS and Windows a middle click pastes neither the selection nor the clipboard, in the composer or the terminal", async ({
  launch,
}) => {
  test.skip(process.platform === "linux", "Linux pastes the primary selection: primary-paste.e2e.ts");
  const home = desktopHome();
  const { page, quit } = await launch(home, { ...FAST, SHELL: "/bin/sh" });
  await front(page, "a");
  // Text a wrong paste would show. The user's own is as good, and stays.
  await page.evaluate(async () => {
    if (!(await navigator.clipboard.readText())) await navigator.clipboard.writeText("clipboard words");
  });
  await composer(page).fill("selected words");
  await composer(page).selectText();
  const selection = await composer(page).evaluate((node: HTMLTextAreaElement) => [
    node.selectionStart,
    node.selectionEnd,
  ]);
  expect(selection).toEqual([0, "selected words".length]);
  await composer(page).click({ button: "middle" });
  await page.waitForTimeout(500);
  await expect(composer(page)).toHaveValue("selected words");

  await page.keyboard.press("ControlOrMeta+j");
  const terminal = page.locator("[data-terminal]:visible .xterm");
  await expect(terminal.locator(".xterm-helper-textarea")).toBeFocused();
  await terminal.click({ button: "middle" });
  await page.waitForTimeout(500);
  await page.keyboard.type("echo typed > typed-proof");
  await page.keyboard.press("Enter");
  // Pasted text would stand before the command. Windows PowerShell writes the file in UTF-16.
  const typed = join(home, "typed-proof");
  const proof = () =>
    existsSync(typed) &&
    readFileSync(typed, "utf8")
      .replace(/[^\x20-\x7e]/g, "")
      .trim();
  await expect.poll(proof, { timeout: 30_000 }).toBe("typed");
  await expect(composer(page)).toHaveValue("selected words");
  await quit();
});

function script(path: string, body: string) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, `#!/bin/sh\n${body}\n`);
  chmodSync(path, 0o755);
}

async function cliRow(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  await settings(page)
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "About", exact: true })
    .click();
  const row = settings(page).locator("#cli-command");
  await expect(row).toBeVisible();
  return row;
}

test("WIN-15, WIN-16: the CLI command row links the bundled agent, adds its folder to PATH and removes only its own link", async ({
  launch,
}) => {
  test.skip(
    process.platform === "win32",
    "the row has no install on Windows; desktop-cli-row.test.tsx covers its text",
  );
  const home = desktopHome();
  const bundled = join(home, "bundle", "agent");
  script(bundled, 'echo "agent 9.9.9"');
  const link = join(home, ".local", "bin", "agent");
  const launcher = join(home, ".agents", "app", "bin", "agent");
  const env = {
    ...FAST,
    ADE_DESKTOP_FAKE_CLI: bundled,
    SHELL: "/bin/zsh",
    ZDOTDIR: "",
    XDG_CONFIG_HOME: "",
    PATH: "/usr/bin:/bin",
  };
  const app = await launch(home, env);
  const { page } = app;
  await front(page, "a");
  const row = await cliRow(page);
  await expect(row).toContainText("Run Agent's CLI as `agent` from any terminal.");
  await expect(row.getByRole("button", { name: "Add to PATH" })).toHaveCount(0);

  await row.getByRole("button", { name: "Install", exact: true }).click();
  await expect(row).toContainText(`Installed at ${link}, which is not on your PATH yet.`);
  expect(readlinkSync(link)).toBe(launcher);
  expect(readFileSync(launcher, "utf8")).toContain("Written by Agent: runs the desktop app's bundled agent CLI.");
  expect(execFileSync(link, ["--version"], { encoding: "utf8" }).trim()).toBe("agent 9.9.9");
  expect(existsSync(join(home, ".zshrc")), "Install alone writes no startup file").toBe(false);

  await row.getByRole("button", { name: "Add to PATH" }).click();
  await expect(row).toContainText(`Installed at ${link} and added to PATH in ~/.zshrc. Open a new terminal to use it.`);
  expect(readFileSync(join(home, ".zshrc"), "utf8")).toBe('\n# Added by Agent\nexport PATH="$PATH:$HOME/.local/bin"\n');
  await expect(row.getByRole("button", { name: "Add to PATH" })).toHaveCount(0);

  // Check resolution by a fresh interactive shell, including the startup file written above.
  if (process.platform === "darwin") {
    const version = execFileSync("/bin/zsh", ["-d", "-i", "-c", "agent --version"], {
      cwd: home,
      encoding: "utf8",
      env: { HOME: home, ZDOTDIR: home, PATH: env.PATH, TERM: "dumb" },
    });
    expect(version.trim()).toBe("agent 9.9.9");
  }

  // Remove takes the link away and nothing else: the launcher and the startup file are the person's to keep.
  await row.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(row.getByRole("button", { name: "Install", exact: true })).toBeEnabled();
  expect(existsSync(link)).toBe(false);
  expect(existsSync(launcher)).toBe(true);

  // A file of someone else's under the same name is never replaced: the link goes to the other folder.
  writeFileSync(link, "#!/bin/sh\necho mine\n");
  chmodSync(link, 0o644);
  await row.getByRole("button", { name: "Install", exact: true }).click();
  const second = join(home, "bin", "agent");
  await expect(row).toContainText(`Installed at ${second}`);
  expect(readFileSync(link, "utf8")).toBe("#!/bin/sh\necho mine\n");
  expect(lstatSync(link).isSymbolicLink()).toBe(false);
  expect(readlinkSync(second)).toBe(launcher);

  // With that one taken too, Install says so and replaces nothing.
  await row.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(row.getByRole("button", { name: "Install", exact: true })).toBeEnabled();
  writeFileSync(second, "#!/bin/sh\necho also mine\n");
  chmodSync(second, 0o644);
  await row.getByRole("button", { name: "Install", exact: true }).click();
  await expect(toasts(page).getByText("Could not install agent").first()).toBeVisible();
  await expect(
    toasts(page)
      .getByText(
        `Another agent command is already in ~/.local/bin and ~/bin, or neither is writable. Nothing was replaced. Run the launcher directly at ${launcher}.`,
      )
      .first(),
  ).toBeVisible();
  expect(readFileSync(second, "utf8")).toBe("#!/bin/sh\necho also mine\n");
  expect((await cliState(page)).installed_path).toBeNull();
  await app.quit();
});

test("WIN-15: an agent CLI that already runs first is left alone, and the row says where it is", async ({ launch }) => {
  test.skip(
    process.platform === "win32",
    "the row has no install on Windows; desktop-cli-row.test.tsx covers its text",
  );
  const home = desktopHome();
  const bundled = join(home, "bundle", "agent");
  script(bundled, 'echo "agent 9.9.9"');
  const existing = join(home, "tools", "agent");
  script(existing, 'echo "agent 0.1.149"');
  const env = {
    ...FAST,
    ADE_DESKTOP_FAKE_CLI: bundled,
    SHELL: "/bin/zsh",
    ZDOTDIR: "",
    XDG_CONFIG_HOME: "",
    PATH: `${join(home, "tools")}:/usr/bin:/bin`,
  };
  const app = await launch(home, env);
  await front(app.page, "a");
  const row = await cliRow(app.page);
  await expect(row).toContainText(
    `The agent command is already installed at ${existing} (version 0.1.149). Agent leaves it in place and adds no second one.`,
  );
  await expect(row.getByRole("button", { name: "Install", exact: true })).toBeDisabled();
  expect(existsSync(join(home, ".local", "bin", "agent"))).toBe(false);
  expect(existsSync(join(home, "bin", "agent"))).toBe(false);
  expect(readFileSync(existing, "utf8")).toBe('#!/bin/sh\necho "agent 0.1.149"\n');
  await app.quit();
});
