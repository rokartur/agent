import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, invoke, newHome, seedIndex, show, test, type Launch } from "./app";

const fakeAgent = () => [process.env.ADE_APP!, "--fake-agent"];

test("an MCP server added on its page lands in settings.json, and Triage prepares an unsent draft with log context", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.keyboard.press("ControlOrMeta+Comma");
  const page = app.page.getByRole("region", { name: "Settings" });
  await page.getByRole("tab", { name: "This device" }).click();
  await page.getByRole("button", { name: "MCP servers", exact: true }).click();
  await page.getByLabel("Name").fill("files");
  await page.getByLabel("Command and arguments, or an http URL").fill("npx server-files /tmp");
  await page.getByRole("button", { name: "Add server" }).click();
  await expect(page.getByRole("listitem", { name: "files" })).toContainText("npx server-files /tmp");
  const settings = () => JSON.parse(readFileSync(join(home, ".agents", "app", "settings.json"), "utf8"));
  expect(settings().mcp_servers).toEqual([{ name: "files", command: "npx", args: ["server-files", "/tmp"], env: [] }]);
  await page.getByRole("listitem", { name: "files" }).getByRole("button", { name: "Remove" }).click();
  await expect(page.getByRole("listitem", { name: "files" })).toHaveCount(0);

  await page.getByRole("button", { name: "Diagnostics", exact: true }).click();
  await page.getByRole("button", { name: "Triage" }).click();
  await expect(page).toHaveCount(0);
  await expect(app.page.locator("header.window-titlebar h2")).toHaveText("Triage Agent");
  const chat = app.page.getByTestId("chat");
  const composer = chat.getByRole("textbox", { name: "Message", exact: true });
  await expect(composer).toHaveValue(/^Read the file ".+triage-playbook\.md" and follow it\. $/);
  const playbook = (await composer.inputValue()).split('"')[1]!;
  expect(readFileSync(playbook, "utf8")).toContain("context.md");
  expect(readFileSync(join(dirname(playbook), "context.md"), "utf8")).toContain("ade.log");
  await expect(chat.locator('[data-row="user"]')).toHaveCount(0);
  await app.quit();
});

test("a key set at project scope is marked as overriding settings.json, which keeps its value", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const appRoot = join(home, ".agents", "app");
  mkdirSync(appRoot, { recursive: true });
  const settings = join(appRoot, "settings.json");
  writeFileSync(settings, JSON.stringify({ hibernate_minutes: 120 }));
  seedIndex(home, [{ id: "a", title: "A", cwd: repo, project: repo, updated: 1, command: [] }]);
  const app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.keyboard.press("ControlOrMeta+Comma");
  const page = app.page.getByRole("region", { name: "Settings" });
  const pages = page.getByRole("navigation", { name: "Settings pages" });
  for (const title of ["General", "Worktree", "Scripts", "Notifications"])
    await expect(pages.getByRole("button", { name: title, exact: true })).toBeVisible();
  // An enum key offers its variants as choices.
  const toolCalls = page.getByRole("combobox", { name: "Tool calls" });
  await toolCalls.click();
  await expect(app.page.getByRole("option")).toHaveText(["all", "failed", "none", "zen"]);
  await app.page.keyboard.press("Escape");
  // Wait for the select to return focus before Enter can reopen it over the settings tabs.
  await expect(app.page.getByRole("option")).toHaveCount(0);
  await expect(toolCalls).toBeFocused();
  await expect(page.getByRole("tab", { name: "repo" })).toHaveAttribute("aria-selected", "true");
  const field = page.getByLabel("Hibernate minutes");
  await expect(field).toHaveAccessibleDescription(/120, from settings\.json/);
  await field.fill("5");
  await expect(field).toBeFocused();
  await field.press("Enter");
  await expect(field).toHaveAccessibleDescription(/Overrides settings\.json/);
  expect(
    JSON.parse(readFileSync(settings, "utf8")).hibernate_minutes,
    "a project-scope write reached settings.json",
  ).toBe(120);

  await page.getByRole("tab", { name: "This device" }).click();
  await expect(field).toHaveAccessibleDescription(/Overrides default/);
  await page.getByRole("button", { name: "Done" }).click();
  await expect(page).toHaveCount(0);
  await app.quit();
});

test("CFG-05: device layers jump to another project and reset only the listed overrides", async ({ launch }) => {
  const home = newHome();
  const first = join(home, "pear");
  const second = join(home, "plum");
  for (const dir of [first, second]) mkdirSync(dir);
  const settingsFile = join(home, ".agents", "app", "settings.json");
  mkdirSync(dirname(settingsFile), { recursive: true });
  const projectSettingsOverrides = { [second]: { futureFeature: { enabled: true, options: [1, 2] } } };
  writeFileSync(settingsFile, JSON.stringify({ projectSettingsOverrides }));
  seedIndex(home, [{ id: "a", title: "A", cwd: first, project: first, updated: 1, command: [] }]);
  const { page, quit } = await launch(home);
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    const path = ["hibernate_minutes"];
    for (const [project, value] of [
      [null, 120],
      [first, 5],
      [second, 15],
    ] as const) {
      await invoke(page, "set_setting", { project, path, value });
    }
    await page.keyboard.press("ControlOrMeta+Comma");
    const settings = page.getByRole("region", { name: "Settings" });
    const device = settings.getByRole("tab", { name: "This device" });
    const tunnel = settings.locator("#setting-enablePreviewTunnel").getByRole("switch");
    await expect(tunnel).toBeDisabled();
    await expect(settings.locator("#setting-enablePreviewTunnel")).toContainText("Only editable in device settings.");
    await device.click();
    await expect(tunnel).toBeEnabled();
    const row = settings.locator("#setting-hibernate_minutes");
    const layers = row.getByRole("button", { name: /Show where this value comes from/ });
    const chain = page.locator(".settings-inheritance");
    await layers.click();
    await expect(chain.getByRole("button", { name: "pear" })).toBeVisible();
    await expect.poll(async () => (await chain.boundingBox())?.width).toBeCloseTo(320, 0);
    await expect(invoke(page, "reset_project_overrides", { path, projects: [second] })).rejects.toThrow(
      /list of project overrides changed/,
    );
    await chain.getByRole("button", { name: "plum" }).click();
    await expect(settings.getByRole("tab", { name: "plum" })).toHaveAttribute("aria-selected", "true");
    await expect(settings.getByLabel("Hibernate minutes")).toHaveValue("15");
    await device.click();
    await layers.click();
    await chain.getByRole("button", { name: "Reset all" }).click();
    await expect
      .poll(async () => {
        const view = (await invoke(page, "settings_view", { project: null })) as {
          project_overrides?: [string, string[], string][];
        };
        return view.project_overrides?.filter(([, keys]) => keys[0] === path[0]) ?? [];
      })
      .toEqual([]);
    await expect(chain.getByText("Overridden by")).toHaveCount(0);
    await settings.getByRole("tab", { name: "plum" }).click();
    const inherited = settings.getByLabel("Hibernate minutes");
    await expect(inherited).toHaveValue("");
    await expect(inherited).toHaveAttribute("placeholder", "120");
    await expect(inherited).toHaveAccessibleDescription(/120, from settings\.json/);
    expect(JSON.parse(readFileSync(settingsFile, "utf8")).projectSettingsOverrides).toEqual(projectSettingsOverrides);
  } finally {
    await quit();
  }
});

test("CFG-05: thread defaults follow project, device, t3.json and built-in layers", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "orchard");
  mkdirSync(repo);
  const source = join(repo, "t3.json");
  const config = JSON.stringify({
    defaultThreadEnvMode: "worktree",
    worktreeSubmodules: "top-level",
    scripts: [],
    hibernate_minutes: 999,
  });
  writeFileSync(source, config);
  seedIndex(home, [{ id: "a", title: "A", cwd: repo, project: repo, updated: 1, command: [] }]);
  const { page, quit } = await launch(home);
  try {
    const path = ["defaultThreadEnvMode"];
    const field = async (key: string) => {
      const view = (await invoke(page, "settings_view", { project: repo })) as {
        pages: { fields: { path: string[]; value: unknown; marker: string }[] }[];
      };
      return view.pages.flatMap((group) => group.fields).find((row) => row.path.join(".") === key);
    };
    expect(await field("worktree.submodules")).toMatchObject({ value: "init", marker: "init, from t3.json" });
    expect(await field("defaultProjectScripts")).toMatchObject({ value: "[]", marker: "From t3.json" });
    expect(await field("hibernate_minutes")).toMatchObject({ value: 30 });
    expect(await field("defaultThreadEnvMode")).toMatchObject({ value: "worktree", marker: "worktree, from t3.json" });
    await invoke(page, "set_setting", { project: null, path, value: "local" });
    expect(await field("defaultThreadEnvMode")).toMatchObject({ value: "local", marker: "local, from settings.json" });
    await invoke(page, "set_setting", { project: repo, path, value: "worktree" });
    expect(await field("defaultThreadEnvMode")).toMatchObject({ value: "worktree", marker: "Overrides settings.json" });
    await invoke(page, "reset_project_overrides", { projects: [repo], path });
    await invoke(page, "set_setting", { project: null, path, value: null });
    expect(readFileSync(source, "utf8")).toBe(config);
    await page.keyboard.press("ControlOrMeta+Comma");
    const row = page.locator("#setting-defaultThreadEnvMode");
    await row.getByRole("button", { name: /Show where this value comes from/ }).click();
    await expect(page.locator(".settings-inheritance-layers [data-effective]")).toContainText("t3.json");
    writeFileSync(source, "{}");
    expect(await field("defaultThreadEnvMode")).toMatchObject({ value: "local", marker: "local, from default" });
  } finally {
    await quit();
  }
});

async function settingsWorkspace(launch: Launch) {
  const home = newHome();
  seedIndex(home, [{ id: "prefs", title: "Keep open", cwd: home, updated: 1, command: fakeAgent() }]);
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "prefs");
  const input = chat.getByRole("textbox", { name: "Message", exact: true });
  const settings = page.getByRole("region", { name: "Settings", exact: true });
  const open = async () => {
    await page.keyboard.press("ControlOrMeta+Comma");
    await settings.getByRole("tab", { name: "This device" }).click();
  };
  return { app, page, home, chat, input, settings, open };
}

test("CFG-01 keyboard navigation covers every settings section, generated fields and the narrow rail", async ({
  launch,
}) => {
  const { app, page, settings, open } = await settingsWorkspace(launch);
  await open();
  const nav = settings.locator("nav.settings-nav");
  const entries = nav.locator("button[data-settings-section]");
  const schema = (await invoke(page, "settings_view", { project: null })) as {
    pages: { title: string; fields: { path: string[]; label: string }[] }[];
  };
  const field = schema.pages
    .flatMap((group) => group.fields)
    .find((field) => field.path.join(".") === "hibernate_minutes");
  expect(field?.label).toBe("Hibernate minutes");
  await expect(settings.getByLabel(field!.label, { exact: true })).toBeVisible();
  const total = await entries.count();
  expect(total).toBeGreaterThanOrEqual(24);
  await entries.first().focus();
  for (let i = 1; i < total; i++) {
    await page.keyboard.press("ArrowDown");
    await expect(entries.nth(i)).toBeFocused();
  }
  await expect(entries.last()).toHaveAccessibleName("About");
  await page.keyboard.press("Home");
  await expect(entries.first()).toBeFocused();
  await page.keyboard.press("End");
  await expect(entries.last()).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(entries.nth(total - 2)).toBeFocused();
  await page.keyboard.press("Home");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(settings.locator("#settings-breadcrumb-current")).toHaveText("Appearance");
  const search = nav.getByRole("combobox", { name: "Search settings" });
  await page.setViewportSize({ width: 700, height: 800 });
  await expect(search).toBeHidden();
  await expect(entries.nth(1)).toHaveAttribute("title", "Appearance");
  await expect(entries.nth(1).locator("[data-settings-icon]")).toBeVisible();
  await nav.getByRole("button", { name: "Search settings" }).click();
  await expect(search).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(search).toBeHidden();
  // The settings stand beside the threads, so the wide rail needs a wider window.
  await page.setViewportSize({ width: 1200, height: 800 });
  await expect(search).toBeVisible();
  await app.quit();
});

test("CFG-02 search reveals an advanced row, highlights it and clears before closing", async ({ launch }) => {
  const { app, page, settings, open } = await settingsWorkspace(launch);
  // The app starts without motion here; the page had it, and only then does the row light up.
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await open();
  await settings.locator('[data-settings-section="/settings/threads"]').click();
  const advanced = settings.getByRole("button", { name: "Advanced", exact: true });
  await expect(advanced).toHaveAttribute("aria-expanded", "false");
  await page.keyboard.press("/");
  const search = settings.getByRole("combobox", { name: "Search settings" });
  await expect(search).toBeFocused();
  await search.fill("buffered");
  await expect(search).toHaveAttribute("aria-activedescendant", "settings-search-result-threads-response-streaming");
  await search.press("Enter");
  await expect(advanced).toHaveAttribute("aria-expanded", "true");
  const target = settings.locator("#response-streaming");
  await expect(target).toBeFocused();
  await expect(target).toHaveClass(/settings-search-target-pulse/);
  await page.keyboard.press("ControlOrMeta+f");
  await expect(search).toBeFocused();
  await search.fill("time format");
  await search.press("Escape");
  await expect(search).toHaveValue("");
  await expect(settings).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);
  await app.quit();
});

test("CFG-02 CFG-08 language changes keep the session, draft and localized and English search results", async ({
  launch,
}) => {
  const { app, page, home, chat, input, settings, open } = await settingsWorkspace(launch);
  await input.fill("Unsent draft — żółć");
  await open();
  await settings.getByRole("combobox", { name: "Language", exact: true }).click();
  await expect(page.getByRole("option")).toHaveText([
    "System default",
    "English",
    "Deutsch",
    "Español",
    "Français",
    "日本語",
    "한국어",
    "Polski",
    "Português (Brasil)",
    "Русский",
    "Svenska",
    "中文（简体）",
  ]);
  await page.getByRole("option", { name: "Polski" }).click();
  const polish = page.getByRole("region", { name: "Ustawienia", exact: true });
  const search = polish.getByRole("combobox", { name: "Szukaj w ustawieniach" });
  await expect(polish).toBeVisible();
  await expect(page.getByRole("option", { name: "Polski" })).toHaveCount(0);
  for (const word of ["język", "language"]) {
    await search.fill(word);
    await expect(search).toHaveAttribute("aria-activedescendant", "settings-search-result-general-language");
    await expect(polish.locator("#settings-search-result-general-language")).toContainText("Język");
  }
  await search.press("Escape");
  await expect(search).toHaveValue("");
  await expect(search).toHaveAttribute("aria-expanded", "false");
  await page.keyboard.press("Escape");
  await expect(polish).toHaveCount(0);
  await expect(chat).toHaveAttribute("data-thread", "prefs");
  await expect(input).toHaveValue("Unsent draft — żółć");
  // The window's own: settings.json, which a linked computer may change, has no language (ADR 0010).
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem("agent.settings.device.v1")!).language)).toBe("pl");
  const file = join(home, ".agents", "app", "settings.json");
  expect(existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : {}).not.toHaveProperty("language");
  await page.evaluate(() => {
    const key = "agent.settings.device.v1";
    localStorage.setItem(key, JSON.stringify({ ...JSON.parse(localStorage.getItem(key)!), language: "xx-future" }));
  });
  await app.quit();
  const next = await launch(home);
  const again = next.page.getByTestId("chat");
  await expect(again).toHaveAttribute("data-thread", "prefs");
  await expect(again.getByRole("textbox", { name: "Message", exact: true })).toHaveValue("Unsent draft — żółć");
  await next.page.keyboard.press("ControlOrMeta+Comma");
  await expect(next.page.locator("nav.settings-nav")).toBeVisible();
  expect(
    await next.page.evaluate(() => JSON.parse(localStorage.getItem("agent.settings.device.v1")!).language),
  ).toBe("xx-future");
  await next.quit();
});

test("CFG-03 settings links resolve aliases and unknown paths, and licenses return to About without losing a draft", async ({
  launch,
}) => {
  const { app, page, input, settings } = await settingsWorkspace(launch);
  await input.fill("Keep during settings navigation.");
  const breadcrumb = settings.locator("#settings-breadcrumb-current");
  for (const [path, title] of [
    ["beta", "Labs"],
    ["integrations", "Browser"],
    ["storage", "Diagnostics"],
    ["unknown/old", "General"],
    ["open-source-licenses", "Open source licenses"],
  ] as const) {
    await show(page, "/settings/" + path);
    await expect(breadcrumb).toHaveText(title);
  }
  await expect(settings.getByText("T3 Code", { exact: true })).toBeVisible();
  await settings.getByRole("button", { name: "Back to About" }).click();
  await expect(breadcrumb).toHaveText("About");
  await settings.getByRole("button", { name: "View licenses" }).click();
  await expect(breadcrumb).toHaveText("Open source licenses");
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);
  await expect(input).toHaveValue("Keep during settings navigation.");
  await app.quit();
});

test("CFG-09 the clock follows its format and the native application menu follows the language", async ({
  launch,
}) => {
  const { app, page, settings, open } = await settingsWorkspace(launch);
  await open();
  const clock = settings.getByRole("combobox", { name: "Time format" });
  const sample = settings.locator("#time-format");
  await clock.click();
  await page.getByRole("option", { name: "24-hour" }).click();
  await expect(sample).toContainText("Example: 15:15");
  await clock.click();
  await page.getByRole("option", { name: "12-hour" }).click();
  await expect(sample).toContainText(/Example: 3:15\s?PM/i);
  await sample.getByRole("button", { name: "Reset time format to default" }).click();
  await expect(clock).toContainText("System default");
  const readMenu = async () => ((await invoke(page, "desktop_state")) as { menu: string[] }).menu;
  await expect.poll(readMenu).toContain("File");
  // The system's own language is read at the start, and the tests do not change it: the choice of one stands for it.
  await settings.getByRole("combobox", { name: "Language", exact: true }).click();
  await page.getByRole("option", { name: "Polski", exact: true }).click();
  const polish = page.getByRole("region", { name: "Ustawienia", exact: true });
  await expect(polish).toBeVisible();
  await expect.poll(readMenu).toContain("Plik");
  expect(await readMenu()).toContain(process.platform === "darwin" ? "Agent › Ustawienia..." : "Plik › Ustawienia...");
  await polish.getByRole("combobox", { name: "Język", exact: true }).click();
  await page.getByRole("option", { name: "English", exact: true }).click();
  await expect(settings).toBeVisible();
  await expect.poll(readMenu).toContain("File");
  await app.quit();
});

test("CFG-20 Labs keeps the requested row, Go back declines consent and acceptance survives restart", async ({
  launch,
}) => {
  const { app, page, settings, home } = await settingsWorkspace(launch);
  const warning = settings.getByRole("dialog", { name: "Labs features are not stable" });
  await show(page, "/settings/beta#broadcast-mode");
  await expect(warning).toBeVisible();
  await expect(settings.locator(".settings-labs-content")).toHaveAttribute("inert", "");
  await warning.getByRole("button", { name: "Go back" }).click();
  await expect(settings.locator("#settings-breadcrumb-current")).toHaveText("General");
  expect(
    await page.evaluate(() => JSON.parse(localStorage.getItem("agent.settings.device.v1") ?? "{}").labsWarningAccepted),
  ).not.toBe(true);
  await show(page, "/settings/labs#broadcast-mode");
  await warning.getByRole("button", { name: "I understand" }).click();
  await expect(settings.locator("#broadcast-mode")).toBeFocused();
  await app.quit();
  const next = await launch(home);
  await show(next.page, "/settings/labs#broadcast-mode");
  await expect(next.page.locator("#broadcast-mode")).toBeFocused();
  await expect(next.page.getByRole("dialog", { name: "Labs features are not stable" })).toHaveCount(0);
  await next.quit();
});

test("CFG-14 searching for Composer font enables separate fonts and persists typography", async ({ launch }) => {
  const { app, page, settings, home, open } = await settingsWorkspace(launch);
  await open();
  const search = settings.getByRole("combobox", { name: "Search settings" });
  await search.fill("Composer font");
  await expect(search).toHaveAttribute("aria-activedescendant", "settings-search-result-appearance-prompt-font");
  await search.press("Enter");
  await expect(settings.locator("#prompt-font")).toBeFocused();
  await expect(settings.getByRole("switch", { name: "Separate fonts" })).toBeChecked();
  for (const [label, family] of [
    ["Interface", "Georgia"],
    ["Code", "Monaco"],
    ["Composer", "Helvetica"],
    ["Terminal", "Menlo"],
  ] as const) {
    const field = settings.getByLabel(label + " font family", { exact: true }).first();
    await field.fill(family);
    await field.press("Enter");
  }
  await settings.getByRole("slider", { name: "Terminal size" }).press("End");
  if (process.platform === "darwin") {
    const smoothing = settings.getByRole("switch", { name: "Font smoothing" });
    if (await smoothing.isChecked()) await smoothing.click();
    await smoothing.click();
    await expect(smoothing).toBeChecked();
  }
  await app.quit();
  const next = await launch(home);
  await expect
    .poll(() => next.page.evaluate(() => JSON.parse(localStorage.getItem("agent.appearance.v1") ?? "{}").settings))
    .toMatchObject({
      separateFonts: true,
      fontSizeTerminal: 20,
      fontFamilySans: "Georgia",
      fontFamilyCode: "Monaco",
      fontFamilyComposer: "Helvetica",
      fontFamilyTerminal: "Menlo",
      ...(process.platform === "darwin" ? { fontSmoothing: true } : {}),
    });
  await next.quit();
});
