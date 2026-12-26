// Settings → Keybindings in a browser (e2e/keys-settings-browser.config.ts), measured against T3 Code's
// KeybindingsSettings.tsx at 3f4e5a2 (plans/ade-t3-evidence/keyrules.md, CFG-11): the rows as T3 Code draws them, its
// command picker, its Escape in the search and in a recording, and the edits keybindings.json gets. The page is the
// editor alone (e2e/keys-settings-harness.ts); the app behind it is `installApp`, a stub of keybindings.json the test
// reads, so nothing reaches a real app or a real home.
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { paintedTheme } from "./theme";

interface KeyApp {
  /** keybindings.json as the app holds it; null while there is no file. */
  text: string | null;
  /** A hand edit that lands between the window's read and its next write, as an editor's save can. */
  race: string | null;
  calls: { cmd: string; args: Record<string, unknown> }[];
}

type AppWindow = Window & { keysApp: KeyApp };

/** Where the screenshots of the editor go, when asked for. */
const shots = process.env.KEYS_SETTINGS_SHOTS;

/** Runs in the page before its modules: the app's keybindings.json commands, answered from a model the test reads. */
function installApp(text: string | null) {
  const app: KeyApp = { text, race: null, calls: [] };
  const PATH = "/home/.agents/app/keybindings.json";
  const file = () => ({ path: PATH, text: app.text });
  const handlers: Record<string, (args: Record<string, unknown>) => unknown> = {
    keybinding_file: file,
    // As the app's own: a write over text other than the file's is refused, and the file stays.
    write_keybinding_file: ({ expected, text }) => {
      if (app.race !== null) {
        app.text = app.race;
        app.race = null;
      }
      if ((expected ?? null) !== app.text) throw new Error("keybindings.json changed on disk");
      app.text = String(text);
      return file();
    },
    open_keybinding_file: () => null,
    project_clones: () => [],
    "plugin:event|listen": () => 1,
    "plugin:event|unlisten": () => null,
  };
  let callbacks = 0;
  Object.assign(window, {
    keysApp: app,
    __TAURI_INTERNALS__: {
      metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
      transformCallback: () => ++callbacks,
      unregisterCallback: () => undefined,
      convertFileSrc: (path: string) => path,
      invoke: (cmd: string, args: Record<string, unknown> = {}) => {
        app.calls.push({ cmd, args: JSON.parse(JSON.stringify(args)) as Record<string, unknown> });
        const handler = handlers[cmd];
        if (!handler) return Promise.reject(`not stubbed: ${cmd}`);
        try {
          return Promise.resolve(JSON.parse(JSON.stringify(handler(args) ?? null)));
        } catch (error) {
          return Promise.reject(error instanceof Error ? error.message : String(error));
        }
      },
    },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => undefined },
  });
}

/** Loads the editor over `text` as keybindings.json and returns the settings page around it. */
async function open(page: Page, text: string | null = null): Promise<Locator> {
  const problems: string[] = [];
  page.on("pageerror", (error) => problems.push(String(error)));
  await page.addInitScript(installApp, text);
  // The harness is the app's own index.html with another entry: Vite serves and transforms both.
  await page.route("**/keys-settings-harness.html*", async (route) => {
    const response = await route.fetch({ url: new URL("/index.html", route.request().url()).href });
    const html = (await response.text()).replace("/src/main.tsx", "/e2e/keys-settings-harness.ts");
    await route.fulfill({ response, body: html });
  });
  await page.goto("/keys-settings-harness.html");
  const settings = page.getByRole("region", { name: "Settings", exact: true });
  try {
    await expect(row(settings, "ade::ToggleSidebar")).toHaveCount(1, { timeout: 60_000 });
  } catch (error) {
    throw new Error(
      `${error instanceof Error ? error.message : String(error)}\nThe page said:\n${problems.join("\n")}`,
      {
        cause: error,
      },
    );
  }
  return settings;
}

const row = (settings: Locator, command: string) => settings.locator(`[data-keybinding-row="${command}"]`);
const capture = (scope: Locator) => scope.locator("[data-keybinding-capture]");
const saved = (page: Page) =>
  page.evaluate(() => {
    const text = (window as unknown as AppWindow).keysApp.text;
    return text === null ? null : (JSON.parse(text) as unknown);
  });
const writes = (page: Page) =>
  page.evaluate(
    () => (window as unknown as AppWindow).keysApp.calls.filter((call) => call.cmd === "write_keybinding_file").length,
  );

/** How visible the row's actions are: T3 Code shows them while the row is pointed at or holds the focus. */
const actionsOpacity = (trigger: Locator) =>
  trigger.evaluate((element) => {
    let node: Element | null = element;
    let opacity = 1;
    while (node && !node.hasAttribute("data-keybinding-row")) {
      opacity *= Number(getComputedStyle(node).opacity);
      node = node.parentElement;
    }
    return opacity;
  });

/** Axe's serious and critical findings on the page as it is now, in both themes. */
async function expectAccessible(page: Page) {
  for (const colorScheme of ["light", "dark"] as const) {
    await paintedTheme(page, colorScheme);
    const { violations } = await new AxeBuilder({ page }).include('section[aria-label="Settings"]').analyze();
    expect(violations.filter(({ impact }) => impact === "serious" || impact === "critical")).toEqual([]);
  }
}

async function shoot(page: Page, name: string) {
  if (!shots) return;
  mkdirSync(shots, { recursive: true });
  for (const colorScheme of ["light", "dark"] as const) {
    await paintedTheme(page, colorScheme);
    await page.screenshot({
      path: join(shots, `keybindings-${name}-${colorScheme}.png`),
      animations: "disabled",
      caret: "hide",
    });
  }
}

test.beforeAll(async ({ browser }) => {
  // The first load has Vite transform every module of the page; the tests then start on a warm server.
  const page = await browser.newPage();
  await open(page);
  await page.close();
});

test("a row is T3 Code's: its title over its condition, its key as caps, and its actions shown while it is pointed at", async ({
  page,
}) => {
  const settings = await open(page);
  const sidebar = row(settings, "ade::ToggleSidebar");
  await expect(sidebar).toHaveAccessibleName("Toggle sidebar");
  await expect(settings.getByRole("heading", { name: "Navigation", exact: true })).toBeVisible();
  // The key as caps, and named with the row's command to assistive tech.
  await expect(capture(sidebar).locator("kbd")).not.toHaveCount(0);
  await expect(capture(sidebar)).toHaveAccessibleName(/^Keybinding for Toggle sidebar: (⌘B|Ctrl\+B)$/);
  await expect(sidebar.getByRole("textbox", { name: "Edit when clause for Toggle sidebar" })).toHaveValue("");
  // A command with no key says how to give it one, as T3 Code's row does.
  const keyless = row(settings, "ade::JumpPalette");
  await expect(keyless).toContainText("No keyboard shortcut assigned. Click Unassigned to set one.");
  await expect(capture(keyless)).toHaveAccessibleName("Keybinding for Jump to session: Unassigned");
  await expect(keyless.getByRole("textbox")).toHaveCount(0);

  const actions = sidebar.getByRole("button", { name: "Actions for Toggle sidebar" });
  await page.mouse.move(0, 0);
  await expect.poll(() => actionsOpacity(actions)).toBe(0);
  await sidebar.hover();
  await expect.poll(() => actionsOpacity(actions)).toBe(1);
  await shoot(page, "rows");
  await expectAccessible(page);
});

test("a recorded key is drafted with T3 Code's conflict warning, saved in the file's words, and Reset to default takes it back", async ({
  page,
}) => {
  const settings = await open(page);
  const sidebar = row(settings, "ade::ToggleSidebar");
  const key = capture(sidebar);
  await key.click();
  await expect(key).toHaveText("Press shortcut");
  await page.keyboard.press("ControlOrMeta+KeyK");
  await expect(sidebar.getByRole("status")).toHaveText("Conflicts with Command palette.");
  await expect(key).toHaveAccessibleName(/: (⌘K|Ctrl\+K)$/);
  await shoot(page, "conflict");
  expect(await writes(page)).toBe(0);

  await key.click();
  await page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect(sidebar.getByRole("status")).toHaveCount(0);
  await sidebar.getByRole("button", { name: "Save", exact: true }).click();
  const mac = await page.evaluate(() => navigator.userAgent.includes("Mac"));
  await expect.poll(() => saved(page)).toEqual({ "ade::ToggleSidebar": mac ? "cmd-shift-u" : "ctrl-shift-u" });
  await expect(sidebar.getByText("Custom", { exact: true })).toBeVisible();
  await expect(sidebar.getByRole("button", { name: "Save", exact: true })).toHaveCount(0);

  await sidebar.hover();
  await sidebar.getByRole("button", { name: "Actions for Toggle sidebar" }).click();
  await page.getByRole("menuitem", { name: "Reset to default", exact: true }).click();
  await expect.poll(() => saved(page)).toEqual({});
  await expect(key).toHaveAccessibleName(/: (⌘B|Ctrl\+B)$/);
  await expect(sidebar.getByText("Custom", { exact: true })).toHaveCount(0);
});

test("Escape while recording puts the row's own key back, as T3 Code's Escape in its key field", async ({ page }) => {
  const settings = await open(page);
  const sidebar = row(settings, "ade::ToggleSidebar");
  const key = capture(sidebar);
  await key.click();
  await page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect(sidebar.getByRole("button", { name: "Save", exact: true })).toBeVisible();
  await key.click();
  await expect(key).toHaveText("Press shortcut");
  await page.keyboard.press("Escape");
  await expect(key).toHaveAccessibleName(/: (⌘B|Ctrl\+B)$/);
  await expect(sidebar.getByRole("button", { name: "Save", exact: true })).toHaveCount(0);
  expect(await writes(page)).toBe(0);
});

test("Escape in the search clears it, then leaves it, and an input method's Escape clears nothing", async ({
  page,
}) => {
  const settings = await open(page);
  const search = settings.getByRole("searchbox", { name: "Search keybindings" });
  // A text field, as T3 Code's: a search field clears itself on Escape even in an input method's composition.
  await expect(search).toHaveAttribute("type", "text");
  await search.fill("sidebar");
  await expect(row(settings, "ade::CommandPalette")).toHaveCount(0);
  // CDP cannot press a key mid-composition, so the page sends the keydown a Japanese or Chinese IME sends.
  await search.evaluate((field) =>
    field.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "Escape",
        code: "Escape",
        isComposing: true,
        keyCode: 229,
        bubbles: true,
        cancelable: true,
      }),
    ),
  );
  await expect(search).toHaveValue("sidebar");
  await page.keyboard.press("Escape");
  await expect(search).toHaveValue("");
  await expect(search).toBeFocused();
  await expect(row(settings, "ade::CommandPalette")).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(search).not.toBeFocused();
});

test("Add keybinding is T3 Code's: a command picker open to a search, no command until one is picked, then a rule for it", async ({
  page,
}) => {
  const settings = await open(page);
  await settings.getByRole("button", { name: "Add keybinding" }).click();
  const draft = settings.getByRole("group", { name: "New keybinding", exact: true });
  const picker = draft.getByRole("combobox", { name: "Command" });
  await expect(picker).toBeFocused();
  await expect(picker).toHaveAttribute("aria-expanded", "true");
  const save = draft.getByRole("button", { name: "Save", exact: true });
  await expect(save).toBeDisabled();
  await expect(capture(draft)).toHaveAccessibleName("Keybinding for new keybinding: Unassigned");
  // Found by T3 Code's name for the command, with the keys it has.
  await picker.fill("sidebar.toggle");
  const option = page.getByRole("option", { name: "Toggle sidebar" });
  await expect(option).toBeVisible();
  await expect(option.locator("kbd")).not.toHaveCount(0);
  await expect(page.getByRole("option", { name: "Command palette" })).toHaveCount(0);
  await shoot(page, "picker");
  // The picker open on its results, a popup in the row rather than a portal, passes axe as the rows do.
  await expectAccessible(page);
  await option.click();
  await expect(picker).toHaveValue("Toggle sidebar");
  // The draft's controls name the command once it is picked, as T3 Code's.
  await expect(capture(draft)).toHaveAccessibleName("Keybinding for Toggle sidebar: Unassigned");
  const when = draft.getByRole("textbox", { name: "Edit when clause for Toggle sidebar" });
  await capture(draft).click();
  await page.keyboard.press("ControlOrMeta+Shift+KeyY");
  await when.fill("!composerFocus");
  await expect(save).toBeEnabled();
  await save.click();
  const mac = await page.evaluate(() => navigator.userAgent.includes("Mac"));
  // The command's default key stays beside the new rule, as T3 Code's upsert keeps it.
  await expect
    .poll(() => saved(page))
    .toEqual({
      "ade::ToggleSidebar": [
        { key: "secondary-b" },
        { key: mac ? "cmd-shift-y" : "ctrl-shift-y", when: "!composerFocus" },
      ],
    });
  await expect(draft).toHaveCount(0);
  await expect(row(settings, "ade::ToggleSidebar")).toHaveCount(2);
  await expect(settings.getByText(/^Agent 0\.1\.138 and older read only a key or null for each command/)).toBeVisible();
});

test("a hand edit made meanwhile stays: Save works out the edit again on the file as it is now", async ({ page }) => {
  const settings = await open(page, '{"ade::CommandPalette": "secondary-shift-k"}');
  const sidebar = row(settings, "ade::ToggleSidebar");
  const mac = await page.evaluate(() => navigator.userAgent.includes("Mac"));
  const recorded = mac ? "cmd-shift-u" : "ctrl-shift-u";
  await capture(sidebar).click();
  await page.keyboard.press("ControlOrMeta+Shift+KeyU");
  // Changed behind the window's back, with no event, as an editor's save can be missed: Save reads the file first.
  await page.evaluate(() => {
    (window as unknown as AppWindow).keysApp.text = '{"ade::CommandPalette": "secondary-shift-j"}';
  });
  await sidebar.getByRole("button", { name: "Save", exact: true }).click();
  await expect
    .poll(() => saved(page))
    .toEqual({ "ade::CommandPalette": "secondary-shift-j", "ade::ToggleSidebar": recorded });
  expect(await writes(page)).toBe(1);

  // Changed between that read and the write: the app refuses the write, and the edit is worked out once more.
  const palette = row(settings, "ade::CommandPalette");
  await capture(palette).click();
  await page.keyboard.press("ControlOrMeta+Shift+KeyL");
  await page.evaluate(() => {
    (window as unknown as AppWindow).keysApp.race = '{"ade::ToggleSidebar": null}';
  });
  await palette.getByRole("button", { name: "Save", exact: true }).click();
  await expect
    .poll(() => saved(page))
    .toEqual({ "ade::ToggleSidebar": null, "ade::CommandPalette": mac ? "cmd-shift-l" : "ctrl-shift-l" });
  expect(await writes(page)).toBe(3);
});

test("a keybindings.json the window cannot use is shown, kept and opened, never edited", async ({ page }) => {
  const settings = await open(page, "{");
  await expect(settings.getByRole("alert").first()).toContainText("keybindings.json");
  await expect(settings.getByRole("button", { name: "Add keybinding" })).toBeDisabled();
  await expect(capture(row(settings, "ade::ToggleSidebar"))).toBeDisabled();
  const toast = page.getByText("Invalid keybindings configuration");
  await expect(toast).toBeVisible();
  expect(await writes(page)).toBe(0);
});
