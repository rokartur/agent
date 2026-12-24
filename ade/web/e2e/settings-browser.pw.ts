// Settings in a browser (e2e/settings-browser.config.ts): what the unit tests cannot see. The page is the one the
// workspace mounts (e2e/settings-harness.ts); the app behind it is `installApp`, a model in the page that answers the
// commands Settings sends, so no test reaches a real app, a real home or a real account. Every name, address and
// value in here is made up.
import { existsSync } from "node:fs";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { access } from "../src/client-access-fixtures";
import { linked } from "../src/linked-hosts-fixtures";
import type { SettingsHarness, SettingsHarnessState } from "./settings-harness";

const PROJECT = "/home/me/repo";
const DEVICE_PREFERENCES = "agent.settings.device.v1";

interface AppSeed {
  /** The keys this device's settings.json sets, by dotted path. */
  device: Record<string, unknown>;
  /** The keys the project sets for itself. */
  project: Record<string, unknown>;
  /** The environment of this device's settings.json. Its values never reach the page. */
  deviceEnv: Record<string, string>;
  servers: { name: string; target: string }[];
  /** keybindings.json as the app holds it; null while there is no file. */
  keybindings: string | null;
  /** The sidebar's device preferences, by the key the app stores them under. */
  sidebar: Record<string, unknown>;
  access: unknown;
  /** The linked environments as the app sends them. */
  linked: unknown;
}

interface AppCall {
  cmd: string;
  args: Record<string, unknown>;
}

interface AppModel extends AppSeed {
  calls: AppCall[];
}

type AppWindow = Window & { settingsApp: AppModel; settingsHarness: SettingsHarness };

const seed = (over: Partial<AppSeed> = {}): AppSeed => ({
  device: { hibernate_minutes: 120 },
  project: {},
  deviceEnv: { TOKEN: "made-up-value" },
  servers: [],
  keybindings: null,
  sidebar: {},
  access: access(),
  // With a computer linked the scope is a menu over several computers (settings-scope.e2e.ts).
  linked: linked({ links: [] }),
  ...over,
});

/** Runs in the page before its modules: the app's commands, answered from a model the test can read. */
function installApp(seeded: AppSeed) {
  const app: AppModel = { ...seeded, calls: [] };
  const DEFAULTS: Record<string, unknown> = {
    resume_on_start: false,
    keep_awake: false,
    enter_sends: true,
    tool_calls: "all",
    hibernate_minutes: 30,
    language: "english",
    hidden_projects: [],
    handoff_tokens: 8000,
    "worktree.branchPrefix": "ade/",
  };
  const has = (values: Record<string, unknown>, key: string) => Object.prototype.hasOwnProperty.call(values, key);
  const text = (value: unknown) => (Array.isArray(value) ? (value.length ? value.join(", ") : "Empty") : String(value));

  function field(
    project: string | null,
    path: string[],
    label: string,
    kind: string,
    choices: string[] = [],
    locked = false,
  ) {
    const key = path.join(".");
    const own = project ? app.project : app.device;
    const here = has(own, key);
    const below =
      project && has(app.device, key)
        ? { value: app.device[key], name: "settings.json" }
        : { value: DEFAULTS[key], name: "default" };
    const value = here ? own[key] : below.value;
    const marker = locked
      ? "Locked by /etc/agent/policy.json"
      : here
        ? `Overrides ${below.name}`
        : `${text(value)}, from ${below.name}`;
    return { path, label, kind, choices, value, own: here ? text(value) : "", set_here: here, marker, locked };
  }

  function environment(project: string | null) {
    const names = project ? [] : Object.keys(app.deviceEnv).sort();
    return {
      path: ["env"],
      label: "Env",
      kind: "text",
      choices: [],
      // The app masks every value before the page gets it.
      value: Object.fromEntries(names.map((name) => [name, "[secret]"])),
      own: names.map((name) => `${name}=[secret]`).join(", "),
      set_here: names.length > 0,
      marker: names.length > 0 ? "From settings.json" : "Empty, from default",
      locked: false,
    };
  }

  const view = (project: string | null) => ({
    pages: [
      {
        title: "General",
        note: null,
        fields: [
          // Background activity draws the first two; General leaves their generated rows out.
          field(project, ["resume_on_start"], "Resume on start", "switch"),
          field(project, ["keep_awake"], "Keep awake", "switch"),
          field(project, ["enter_sends"], "Enter sends", "switch"),
          field(project, ["tool_calls"], "Tool calls", "choice", ["all", "failed", "none", "zen"]),
          field(project, ["hibernate_minutes"], "Hibernate minutes", "whole"),
          field(project, ["language"], "Language", "choice", ["english", "polish"]),
          field(project, ["hidden_projects"], "Hidden projects", "text"),
          field(project, ["handoff_tokens"], "Handoff tokens", "whole", [], true),
        ],
      },
      {
        title: "Worktree",
        note: null,
        fields: [field(project, ["worktree", "branchPrefix"], "Branch prefix", "text")],
      },
      { title: "Scripts", note: null, fields: [] },
      { title: "Notifications", note: null, fields: [] },
      { title: "Wake", note: null, fields: [] },
      { title: "Environment", note: "Variables every agent gets.", fields: [environment(project)] },
    ],
    mcp_servers: app.servers,
    diagnostics: {
      version: "9.9.9 on macos aarch64",
      policy: "No mode limit",
      log: "/home/.agents/app/ade.log",
      tail: "",
    },
    notice: project
      ? "Saved for repo only. These win over settings.json and the repo's agent.json."
      : "Saved in settings.json on this device. A project's own settings win over these.",
  });

  // Background activity reads and writes its two keys of this device's settings.json through commands of its own.
  const INTERVALS = {
    git_fetch_seconds: 300,
    health_check_seconds: 600,
    power_check_seconds: 60,
    pause_when_locked: true,
    pause_on_low_power: true,
    pause_on_battery: false,
  };
  const background = () => ({
    activity: {
      profile: "balanced",
      values: INTERVALS,
      custom: INTERVALS,
      has_custom: false,
      locked: false,
      presets: [],
    },
    awake: { enabled: app.device.keep_awake === true, held: false, running: 0, locked: false },
    resume: {
      enabled: app.device.resume_on_start === true,
      locked: false,
      limit: 3,
      report: { resumed: [], skipped: [] },
    },
    stay: { enabled: app.device.run_in_background === true, locked: false, at_login: app.device.at_login === true },
  });

  const scopeOf = (project: unknown) => (project ? app.project : app.device);
  const handlers: Record<string, (args: Record<string, unknown>) => unknown> = {
    settings_view: ({ project }) => view((project as string | null) ?? null),
    set_setting: ({ project, path, value }) => {
      const key = (path as string[]).join(".");
      if (value === null || value === undefined) delete scopeOf(project)[key];
      else scopeOf(project)[key] = value;
      return null;
    },
    set_setting_text: ({ project, path, typed }) => {
      const key = (path as string[]).join(".");
      const words = String(typed)
        .split(",")
        .map((word) => word.trim())
        .filter(Boolean);
      if (key !== "env") {
        if (words.length === 0) delete scopeOf(project)[key];
        else scopeOf(project)[key] = Array.isArray(DEFAULTS[key]) ? words : String(typed);
        return null;
      }
      const next: Record<string, string> = {};
      for (const word of words) {
        const at = word.indexOf("=");
        if (at <= 0) throw new Error(`"${word}" is not KEY=value.`);
        const name = word.slice(0, at);
        const value = word.slice(at + 1);
        // A value left as the mask keeps what is saved.
        next[name] = value === "[secret]" ? (app.deviceEnv[name] ?? "") : value;
      }
      app.deviceEnv = next;
      return null;
    },
    add_mcp_server: ({ name, target }) => {
      app.servers = [...app.servers, { name: String(name), target: String(target) }];
      return null;
    },
    remove_mcp_server: ({ at }) => {
      app.servers = app.servers.filter((_, index) => index !== at);
      return null;
    },
    sidebar_views_state: () => ({ prefs: app.sidebar, sessions: [], scratch: "" }),
    sidebar_views_set_pref: ({ key, value }) => {
      app.sidebar = { ...app.sidebar, [String(key)]: value };
      return null;
    },
    desktop_cli_state: () => ({
      supported: true,
      reason: null,
      installed_path: null,
      on_path: false,
      existing: null,
      shadowed_by: null,
      path_setup: null,
      launcher_path: "/Applications/Agent.app/Contents/Resources/bin/agent",
      bundled: true,
    }),
    client_access_view: () => app.access,
    linked_hosts_view: () => app.linked,
    diagnostics_about: () => ({
      version: "9.9.9",
      os: "macos aarch64 (macOS 26.1)",
      state_dir: "/home/.agents/app",
      log_path: "/home/.agents/app/ade.log",
      trace_path: "/home/.agents/app/traces/ade.trace.ndjson",
      triage_command: "Agent triage",
      trace_summary_command: "Agent trace summary",
      feedback_list_command: "Agent feedback list",
    }),
    diagnostics_logs: () => ({
      path: "/home/.agents/app/ade.log",
      folder: "/home/.agents/app",
      lines: [{ at: "2026-12-20 17:05:09", level: "info", text: "ade: started" }],
      size_bytes: 64,
      truncated: false,
      rotated: false,
      error: null,
    }),
    feedback_settings: () => ({
      mode: "on-request",
      effective_mode: "on-request",
      locked: false,
      telemetry: { enabled: true, reason: "default", variable: null },
      off_because: null,
      reports_path: "/home/.agents/app/feedback/reports.json",
    }),
    triage_prepare: () => ({
      id: "triage-1",
      prompt: 'Read the file "/home/.agents/app/triage/1/triage-playbook.md" and follow it. ',
      playbook: "/home/.agents/app/triage/1/triage-playbook.md",
      context: "/home/.agents/app/triage/1/context.md",
    }),
    doctor_inspect: () => ({
      root: "/home/.agents/app",
      exists: true,
      store_bytes: 2048,
      reclaimable_bytes: 0,
      sessions: 2,
      projects: 1,
      transcripts: 2,
      copies_bytes: 0,
      findings: [],
      repairs: [],
      command: "'Agent' doctor",
      providers: [],
    }),
    keybinding_file: () => ({ path: "/home/.agents/app/keybindings.json", text: app.keybindings }),
    write_keybinding_file: ({ text }) => {
      app.keybindings = String(text);
      return { path: "/home/.agents/app/keybindings.json", text: app.keybindings };
    },
    background_state: background,
    background_set_keep_awake: ({ enabled }) => {
      app.device.keep_awake = enabled;
      return background();
    },
    background_set_resume: ({ enabled }) => {
      app.device.resume_on_start = enabled;
      return background();
    },
    background_set_stay: ({ enabled }) => {
      app.device.run_in_background = enabled;
      return background();
    },
    background_set_login: ({ enabled }) => {
      app.device.at_login = enabled;
      return background();
    },
    background_schedule: () => ({
      git_fetch_seconds: 300,
      health_check_seconds: 600,
      // Good for as long as the page shows: nothing asks again.
      power_check_seconds: 0,
      power: { locked: false, low_power: false, on_battery: false },
      paused: "no",
    }),
    "plugin:event|listen": () => 1,
    "plugin:event|unlisten": () => null,
  };

  let callbacks = 0;
  Object.assign(window, {
    settingsApp: app,
    __TAURI_INTERNALS__: {
      metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
      transformCallback: () => ++callbacks,
      unregisterCallback: () => undefined,
      convertFileSrc: (path: string) => path,
      invoke: (cmd: string, args: Record<string, unknown> = {}) => {
        app.calls.push({ cmd, args: JSON.parse(JSON.stringify(args)) as Record<string, unknown> });
        const handler = handlers[cmd];
        // A command no test stubs fails as a missing command does: the section that asked says so.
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

interface OpenOptions {
  /** Whether the chat has a project, so the page opens at its scope. */
  project?: boolean;
  /** Where Settings opens, as the workspace passes it. */
  target?: string;
  /** Whether the window hands the page a section of its own. */
  extra?: boolean;
  seed?: Partial<AppSeed>;
  /** How long the page may take to show, for the load that warms the server. */
  timeout?: number;
}

/** Loads the harness over a fresh app and returns the settings page. */
async function open(page: Page, options: OpenOptions = {}): Promise<Locator> {
  // What the page itself reports as broken, for the message of a load that draws nothing.
  const problems: string[] = [];
  page.on("pageerror", (error) => problems.push(String(error)));
  page.on("console", (message) => {
    // The dev server's own socket is of no use to a test and is refused on a loopback address.
    if (message.type() === "error" && !/websocket/i.test(message.text())) problems.push(message.text());
  });
  await page.addInitScript(installApp, seed(options.seed));
  // The harness is the app's own index.html with another entry: Vite serves and transforms both.
  await page.route("**/settings-harness.html*", async (route) => {
    const response = await route.fetch({ url: new URL("/index.html", route.request().url()).href });
    const html = (await response.text()).replace("/src/main.tsx", "/e2e/settings-harness.ts");
    await route.fulfill({ response, body: html });
  });
  const query = new URLSearchParams();
  if (options.project) query.set("project", PROJECT);
  if (options.target) query.set("page", options.target);
  if (options.extra) query.set("extra", "1");
  await page.goto(`/settings-harness.html?${query}`);
  const settings = page.getByRole("region", { name: "Settings", exact: true });
  try {
    await expect(settings).toBeVisible({ timeout: options.timeout });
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

const harness = (page: Page): Promise<SettingsHarnessState> =>
  page.evaluate(() => (window as unknown as AppWindow).settingsHarness.state());

/** Opens Settings again as the workspace does, at `target`. */
const reopen = (page: Page, target?: string) =>
  page.evaluate((to) => (window as unknown as AppWindow).settingsHarness.open(to), target);

/** The arguments of every call of `cmd` so far. */
const calls = (page: Page, cmd: string) =>
  page.evaluate(
    (name) =>
      (window as unknown as AppWindow).settingsApp.calls.filter((call) => call.cmd === name).map((call) => call.args),
    cmd,
  );

/** What this device keeps of Settings, as the page wrote it. */
const stored = (page: Page) =>
  page.evaluate((key) => JSON.parse(localStorage.getItem(key) ?? "{}") as Record<string, unknown>, DEVICE_PREFERENCES);

const breadcrumb = (settings: Locator) => settings.locator("#settings-breadcrumb-current");
const navigation = (settings: Locator) => settings.locator("nav.settings-nav");
const entry = (settings: Locator, name: string) => navigation(settings).getByRole("button", { name, exact: true });
const search = (settings: Locator) => settings.getByRole("combobox", { name: "Search settings" });
const result = (settings: Locator, section: string, id: string) =>
  settings.locator(`[id="settings-search-result-${section}-${id}"]`);

test.beforeAll(async ({ browser }) => {
  // The first load has Vite transform every module of the page; the tests then start on a warm server. A
  // dependency Vite had not bundled before is bundled during that load, and the page that asked for it is left with
  // imports the server no longer answers (504) until it reloads, which the server asks for over a socket this
  // browser does not open. So the load is made again, on a page of its own.
  test.setTimeout(300_000);
  let failure: unknown;
  for (let attempt = 0; attempt < 3; attempt++) {
    const page = await browser.newPage();
    const outdated = new Promise<never>((_, reject) => {
      page.on("response", (response) => {
        if (response.status() === 504) reject(new Error(`Vite bundled its dependencies anew: ${response.url()}`));
      });
    });
    const shown = open(page, { timeout: 90_000 });
    // Whichever of the two loses is left to settle on its own.
    outdated.catch(() => undefined);
    shown.catch(() => undefined);
    try {
      await Promise.race([shown, outdated]);
      await page.close();
      return;
    } catch (error) {
      failure = error;
      await page.close();
    }
  }
  throw failure;
});

test.describe("the settings page in a browser", () => {
  test("takes the focus when it opens; the arrows, Home and End walk the sections and Enter opens one", async ({
    page,
  }) => {
    const settings = await open(page);
    await expect(settings).toBeFocused();
    await entry(settings, "General").focus();
    await page.keyboard.press("ArrowDown");
    await expect(entry(settings, "Appearance")).toBeFocused();
    await page.keyboard.press("End");
    await expect(entry(settings, "About")).toBeFocused();
    // The ends do not wrap.
    await page.keyboard.press("ArrowDown");
    await expect(entry(settings, "About")).toBeFocused();
    await page.keyboard.press("ArrowUp");
    await expect(entry(settings, "Labs")).toBeFocused();
    await page.keyboard.press("Home");
    await expect(entry(settings, "General")).toBeFocused();
    await page.keyboard.press("ArrowUp");
    await expect(entry(settings, "General")).toBeFocused();

    await entry(settings, "Threads").focus();
    await page.keyboard.press("Enter");
    await expect(breadcrumb(settings)).toHaveText("Threads");
    await expect(entry(settings, "Threads")).toHaveAttribute("aria-current", "page");
    await expect(entry(settings, "General")).not.toHaveAttribute("aria-current", "page");
  });

  test("/ and the find shortcut focus the search; a result opens its section and lands on its row", async ({
    page,
  }) => {
    const settings = await open(page);
    await page.keyboard.press("/");
    await expect(search(settings)).toBeFocused();
    await page.keyboard.type("time format");
    const first = settings.getByRole("listbox", { name: "Settings search results" }).getByRole("option").first();
    await expect(first).toHaveAttribute("id", "settings-search-result-general-time-format");
    await expect(first).toHaveAttribute("aria-selected", "true");
    await expect(search(settings)).toHaveAttribute(
      "aria-activedescendant",
      "settings-search-result-general-time-format",
    );
    await page.keyboard.press("Enter");
    const row = settings.locator("#time-format");
    await expect(row).toBeFocused();
    await expect(row).toHaveClass(/settings-search-target-pulse/);
    await expect(search(settings)).toHaveValue("");

    // From a row the find shortcut reaches the search too; `/` typed into a field stays a character.
    await page.keyboard.press("ControlOrMeta+f");
    await expect(search(settings)).toBeFocused();
    await page.keyboard.type("a/b");
    await expect(search(settings)).toHaveValue("a/b");
    await expect(settings.getByRole("status").filter({ hasText: "No settings found" })).toBeVisible();

    // Escape clears what is typed first, and closes the page only after that.
    await page.keyboard.press("Escape");
    await expect(search(settings)).toHaveValue("");
    await expect(settings).toBeVisible();
    expect((await harness(page)).closes).toBe(0);
    await page.keyboard.press("Escape");
    await expect(settings).toHaveCount(0);
    expect((await harness(page)).closes).toBe(1);
  });

  test("the search walks its results with the arrows, opens a key folded under Advanced, and finds another page's row", async ({
    page,
  }) => {
    const settings = await open(page);
    await search(settings).fill("confirmation");
    const options = settings.getByRole("listbox", { name: "Settings search results" }).getByRole("option");
    // The sidebar draws three of them in one element; each is still a result of its own.
    await expect(options).toHaveCount(4);
    await expect(result(settings, "general", "unpin-confirmation")).toHaveAttribute("aria-selected", "true");
    await search(settings).press("ArrowDown");
    await expect(result(settings, "general", "archive-confirmation")).toHaveAttribute("aria-selected", "true");
    await search(settings).press("ArrowUp");
    await search(settings).press("ArrowUp");
    await expect(result(settings, "general", "terminal-close-confirmation")).toHaveAttribute("aria-selected", "true");
    await search(settings).press("Enter");
    await expect(settings.locator("#terminal-close-confirmation")).toBeFocused();

    await search(settings).fill("archive confirmation");
    await search(settings).press("Enter");
    await expect(settings.locator("#confirmations")).toBeFocused();

    // A list key is folded away until a search asks for it.
    const advanced = settings.getByRole("button", { name: "Advanced" });
    await expect(advanced).toHaveAttribute("aria-expanded", "false");
    await search(settings).fill("hidden projects");
    await search(settings).press("Enter");
    await expect(advanced).toHaveAttribute("aria-expanded", "true");
    await expect(settings.locator("#setting-hidden_projects")).toBeFocused();

    await search(settings).fill("broadcast");
    await result(settings, "labs", "broadcast-mode").click();
    await expect(breadcrumb(settings)).toHaveText("Labs");
    await expect(entry(settings, "Labs")).toHaveAttribute("aria-current", "page");
  });

  test("a key set at the project's scope overrides this device's, and each scope says where its value comes from", async ({
    page,
  }) => {
    const settings = await open(page, { project: true });
    await expect(settings.getByText("Applying settings for")).toBeVisible();
    const scope = settings.getByRole("tablist", { name: "Scope" });
    await expect(scope.getByRole("tab", { name: "repo" })).toHaveAttribute("aria-selected", "true");
    await expect(settings.getByText("Saved for repo only.")).toBeVisible();

    // What only this device keeps shows its value at a project's scope, takes no input there and says why.
    const language = settings.getByRole("group", { name: "Language" });
    await expect(language).toHaveAttribute("aria-disabled", "true");
    await expect(language).toHaveAccessibleDescription("Saved on this device. Select This device to change it.");
    // A key the policy locks is drawn disabled and names what locked it.
    const locked = settings.getByLabel("Handoff tokens");
    await expect(locked).toBeDisabled();
    await expect(locked).toHaveAccessibleDescription(/Locked by \/etc\/agent\/policy\.json/);

    // An enum key offers its variants; Escape closes the list and nothing else, and the focus is the trigger's again.
    const toolCalls = settings.getByRole("combobox", { name: "Tool calls" });
    await toolCalls.click();
    await expect(page.getByRole("option")).toHaveText(["all", "failed", "none", "zen"]);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("option")).toHaveCount(0);
    await expect(settings).toBeVisible();
    await expect(toolCalls).toBeFocused();
    expect((await harness(page)).closes).toBe(0);

    const minutes = settings.getByLabel("Hibernate minutes");
    await expect(minutes).toHaveAccessibleDescription(/120, from settings\.json/);
    await minutes.fill("5");
    await minutes.press("Enter");
    await expect(minutes).toHaveAccessibleDescription(/Overrides settings\.json/);
    expect(await calls(page, "set_setting")).toEqual([{ project: PROJECT, path: ["hibernate_minutes"], value: 5 }]);

    await scope.getByRole("tab", { name: "This device" }).click();
    await expect(minutes).toHaveValue("120");
    await expect(minutes).toHaveAccessibleDescription(/Overrides default/);
    await expect(settings.getByText("Saved in settings.json on this device.")).toBeVisible();

    // This device's row names the project that overrides it. Escape closes that list and not the page.
    const row = settings.locator("#setting-hibernate_minutes");
    const layers = row.getByRole("button", { name: /Show where this value comes from/ });
    const chain = page.locator(".settings-inheritance");
    await layers.click();
    await expect(chain.getByText("Overridden by")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(chain).toHaveCount(0);
    await expect(settings).toBeVisible();
    await expect(layers).toBeFocused();

    // The project's name in the list shows the row at the project's scope.
    await layers.click();
    await chain.getByRole("button", { name: "repo" }).click();
    await expect(scope.getByRole("tab", { name: "repo" })).toHaveAttribute("aria-selected", "true");
    await expect(row).toBeFocused();
    await expect(minutes).toHaveValue("5");

    // And the list can drop the project's value, so this device's applies there again.
    await scope.getByRole("tab", { name: "This device" }).click();
    await layers.click();
    await chain.getByRole("button", { name: "Reset it" }).click();
    await expect
      .poll(() => calls(page, "set_setting"))
      .toContainEqual({ project: PROJECT, path: ["hibernate_minutes"], value: null });
    await expect(chain.getByText("Overridden by")).toHaveCount(0);
    await scope.getByRole("tab", { name: "repo" }).click();
    await expect(minutes).toHaveAccessibleDescription(/120, from settings\.json/);
    expect((await harness(page)).closes).toBe(0);
  });

  test("the environment is typed blind: the field hides what is typed until it is saved, and Escape takes it back", async ({
    page,
  }) => {
    const settings = await open(page, { target: "Environment" });
    await expect(breadcrumb(settings)).toHaveText("Environment");
    const env = settings.getByLabel("Env", { exact: true });
    await expect(env).toHaveValue("TOKEN=[secret]");
    await expect(env).toHaveAttribute("type", "text");
    await env.fill("TOKEN=[secret], NEXT=another-made-up");
    await expect(env).toHaveAttribute("type", "password");
    await env.press("Escape");
    await expect(env).toHaveValue("TOKEN=[secret]");
    await expect(env).toHaveAttribute("type", "text");
    await expect(settings).toBeVisible();

    await env.fill("TOKEN=[secret], NEXT=another-made-up");
    await env.press("Enter");
    await expect(env).toHaveValue("NEXT=[secret], TOKEN=[secret]");
    await expect(env).toHaveAttribute("type", "text");
    expect(await calls(page, "set_setting_text")).toEqual([
      { project: null, path: ["env"], typed: "TOKEN=[secret], NEXT=another-made-up" },
    ]);
    // Neither value is anywhere on the page.
    await expect(settings).not.toContainText("made-up");
  });

  test("the language changes the page at once and stays out of settings.json; the clock's example follows the format", async ({
    page,
  }) => {
    const settings = await open(page);
    const time = settings.locator("#time-format");
    await settings.getByRole("combobox", { name: "Time format" }).click();
    await page.getByRole("option", { name: "24-hour" }).click();
    await expect(time).toContainText("Example: 15:15");
    await settings.getByRole("combobox", { name: "Time format" }).click();
    await page.getByRole("option", { name: "12-hour" }).click();
    await expect(time).toContainText(/Example: 3:15\s?PM/i);
    expect(await stored(page)).toMatchObject({ timestampFormat: "12-hour" });
    await time.getByRole("button", { name: "Reset time format to default" }).click();
    await expect(time.getByRole("button", { name: "Reset time format to default" })).toHaveCount(0);
    expect(await stored(page)).toMatchObject({ timestampFormat: "locale" });

    // The system's language and T3 Code's eleven, each under its own name.
    await settings.getByRole("combobox", { name: "Language" }).click();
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
    await expect(polish).toBeVisible();
    await expect(entry(polish, "Ogólne")).toHaveAttribute("aria-current", "page");
    await expect(polish.locator("#time-format")).toContainText("Przykład:");
    expect(await calls(page, "set_setting")).toEqual([]);
    expect(await stored(page)).toMatchObject({ language: "pl" });

    // The search answers to the language on screen, and to English still.
    const field = polish.getByRole("combobox", { name: "Szukaj w ustawieniach" });
    await field.fill("język");
    await expect(result(polish, "general", "language")).toContainText("Język");
    await field.fill("language");
    await expect(result(polish, "general", "language")).toHaveAttribute("aria-selected", "true");
    await field.press("Escape");

    // The choice is this device's: the page opens in it again.
    await page.reload();
    await expect(page.getByRole("region", { name: "Ustawienia", exact: true })).toBeVisible();
  });

  test("Labs waits behind its warning once per device; Broadcast mode hides addresses outside the page too", async ({
    page,
  }) => {
    const settings = await open(page, { target: "/settings/beta#broadcast-mode" });
    await expect(breadcrumb(settings)).toHaveText("Labs");
    const warning = settings.getByRole("dialog", { name: "Labs features are not stable" });
    await expect(warning).toBeVisible();
    await expect(warning.getByRole("button", { name: "I understand" })).toBeFocused();
    // Nothing under the warning takes input.
    await expect(settings.locator(".settings-labs-content")).toHaveAttribute("inert", "");
    const mode = settings.getByRole("switch", { name: "Broadcast mode" });

    // Going back leaves Labs unaccepted.
    await warning.getByRole("button", { name: "Go back" }).click();
    await expect(breadcrumb(settings)).toHaveText("General");
    expect(await stored(page)).not.toMatchObject({ labsWarningAccepted: true });
    await reopen(page, "/settings/labs#broadcast-mode");
    await expect(warning).toBeVisible();

    // Accepting shows the row the link asked for.
    await warning.getByRole("button", { name: "I understand" }).click();
    await expect(warning).toHaveCount(0);
    await expect(settings.locator("#broadcast-mode")).toBeFocused();
    expect(await stored(page)).toMatchObject({ labsWarningAccepted: true });

    // What the mode paints over: the ranges of its highlight, each inside one text node.
    const hidden = () =>
      page.evaluate(() => {
        const ranges = (CSS as unknown as { highlights: Map<string, Iterable<AbstractRange>> }).highlights.get(
          "broadcast",
        );
        return {
          on: document.documentElement.hasAttribute("data-broadcast-mode"),
          words: [...(ranges ?? [])].map((range) =>
            (range.startContainer.nodeValue ?? "").slice(range.startOffset, range.endOffset),
          ),
        };
      });
    expect(await hidden()).toEqual({ on: false, words: [] });
    await mode.click();
    await expect(mode).toBeChecked();
    await expect.poll(async () => (await hidden()).on).toBe(true);
    await expect
      .poll(async () => (await hidden()).words)
      .toEqual(expect.arrayContaining(["ada@example.com", "203.0.113.7"]));
    // What is hidden is painted over, not removed: the text itself stays as it was.
    await expect(page.getByTestId("sensitive")).toHaveText("Reach ada@example.com at 203.0.113.7");
    await expect(page.getByTestId("sensitive")).toHaveAttribute("data-broadcast-highlight", "");
    await mode.click();
    await expect.poll(hidden).toEqual({ on: false, words: [] });

    // The device has accepted: Labs opens without the warning from now on.
    await page.reload();
    await expect(page.getByRole("region", { name: "Settings", exact: true })).toBeVisible();
    await expect(page.getByRole("dialog", { name: "Labs features are not stable" })).toHaveCount(0);
    await expect(page.getByRole("switch", { name: "Broadcast mode" })).toBeVisible();
  });

  test("closing gives the focus back to what opened the page; Done and Escape both close", async ({ page }) => {
    const settings = await open(page);
    await settings.getByRole("button", { name: "Done", exact: true }).click();
    await expect(settings).toHaveCount(0);
    const opener = page.getByRole("button", { name: "Open settings" });
    await opener.click();
    await expect(settings).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(settings).toHaveCount(0);
    await expect(opener).toBeFocused();
    expect((await harness(page)).closes).toBe(2);
  });

  test("a list that was opened once holds no Escape once it is closed: the key closes its list, then the page", async ({
    page,
  }) => {
    const settings = await open(page);
    const opener = page.getByRole("button", { name: "Open settings" });
    const format = settings.getByRole("combobox", { name: "Time format" });
    // The control keeps the list it opened in the page afterwards, hidden: it is gone from the roles, not the document.
    const open24 = async () => {
      await format.click();
      await page.getByRole("option", { name: "24-hour" }).click();
      await expect(page.getByRole("listbox")).toHaveCount(0);
    };

    // After a choice the focus is back on the control: Escape closes Settings.
    await open24();
    await expect(format).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(settings).toHaveCount(0);
    expect((await harness(page)).closes).toBe(1);

    // While the list is open the key is the list's, and the page stays; the next one closes the page.
    await opener.click();
    await format.click();
    await expect(page.getByRole("option", { name: "12-hour" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("listbox")).toHaveCount(0);
    await expect(settings).toBeVisible();
    expect((await harness(page)).closes).toBe(1);
    await page.keyboard.press("Escape");
    await expect(settings).toHaveCount(0);
    expect((await harness(page)).closes).toBe(2);

    // With the focus nowhere, as after a press on the page's background, it closes the page all the same.
    await opener.click();
    await open24();
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await expect(page.locator("body")).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(settings).toHaveCount(0);
    expect((await harness(page)).closes).toBe(3);
  });

  test("asking before a terminal closes is this device's choice, and a second window hears it change", async ({
    page,
    context,
  }) => {
    const settings = await open(page);
    const row = settings.locator("#terminal-close-confirmation");
    const toggle = row.getByRole("switch", { name: "Confirm terminal closing" });
    await expect(toggle).toBeChecked();
    await expect(row.getByRole("button", { name: "Reset terminal close confirmation to default" })).toHaveCount(0);
    // It sits with the other confirmations, after the sidebar's three.
    await expect(settings.locator("#confirmations #terminal-close-confirmation")).toHaveCount(1);

    const second = await context.newPage();
    const other = await open(second);
    const otherToggle = other.getByRole("switch", { name: "Confirm terminal closing" });
    await expect(otherToggle).toBeChecked();

    await toggle.click();
    await expect(toggle).not.toBeChecked();
    expect(await stored(page)).toMatchObject({ confirmTerminalClose: false });
    // Another window of the app, a popped-out terminal's among them, reads the choice without a reload.
    await expect(otherToggle).not.toBeChecked();

    await row.getByRole("button", { name: "Reset terminal close confirmation to default" }).click();
    await expect(toggle).toBeChecked();
    await expect(row).toBeFocused();
    await expect(otherToggle).toBeChecked();
    expect(await stored(page)).toMatchObject({ confirmTerminalClose: true });
    await second.close();
  });

  test("Restore device defaults names what this device changed and puts it back", async ({ page }) => {
    const settings = await open(page);
    const restore = settings.getByRole("button", { name: "Restore device defaults" });
    const toggle = settings.getByRole("switch", { name: "Confirm terminal closing" });
    await expect(restore).toBeDisabled();
    await toggle.click();
    await settings.getByRole("combobox", { name: "Time format" }).click();
    await page.getByRole("option", { name: "24-hour" }).click();
    await restore.click();
    await expect(page.getByText("This will reset: Time format, Terminal close confirmation.")).toBeVisible();
    await page.getByRole("button", { name: "Restore defaults", exact: true }).click();
    await expect(toggle).toBeChecked();
    await expect(restore).toBeDisabled();
    expect(await stored(page)).toMatchObject({ timestampFormat: "locale", confirmTerminalClose: true });
    await expect(settings).toBeVisible();
  });

  test("a section the window hands in joins its group, is found by the search and opens other sections", async ({
    page,
  }) => {
    const settings = await open(page, { project: true, extra: true });
    // After Sharing & access, where the section asked to be.
    const connections = navigation(settings).getByRole("group", { name: "Connections" }).getByRole("button");
    await expect(connections).toHaveText(["Environments", "Sharing & access", "Web client", "Environment"]);
    await search(settings).fill("harness listen");
    await expect(result(settings, "web-client", "web-client-port")).toContainText("Web client port");
    await search(settings).press("Enter");
    await expect(breadcrumb(settings)).toHaveText("Web client");
    await expect(entry(settings, "Web client")).toHaveAttribute("aria-current", "page");
    const row = settings.locator("#web-client-port");
    await expect(row).toBeFocused();
    // A section of this device alone is told the chat's project and no project to edit, and shows no scope to pick.
    await expect(row).toContainText("Edits this device; the chat is in /home/me/repo.");
    await expect(settings.getByRole("tablist")).toHaveCount(0);
    // Its content opens any other section by path.
    await row.getByRole("button", { name: "Open the clock" }).click();
    await expect(breadcrumb(settings)).toHaveText("General");
    await expect(settings.locator("#time-format")).toBeFocused();
    // And an older name of its own leads to it.
    await reopen(page, "/settings/browser-client");
    await expect(breadcrumb(settings)).toHaveText("Web client");
  });

  test("Chat keeps where subagents and side chats open: this device's choice, found by the search, restored with the rest", async ({
    page,
  }) => {
    const settings = await open(page, { project: true, target: "/settings/chat#side-thread-open-target" });
    await expect(breadcrumb(settings)).toHaveText("Chat");
    // T3 Code's place for the section: after Appearance.
    const preferences = navigation(settings).getByRole("group", { name: "Preferences" }).getByRole("button");
    await expect(preferences).toHaveText(["General", "Appearance", "Chat", "Notifications", "Keybindings", "Voice"]);
    await expect(entry(settings, "Chat")).toHaveAttribute("aria-current", "page");
    const row = settings.locator("#side-thread-open-target");
    await expect(row).toBeFocused();
    await expect(settings.getByRole("heading", { name: "Subagents and side chats" })).toBeVisible();
    // The chat has a project, and the choice is still this device's alone.
    await expect(settings.getByRole("tablist")).toHaveCount(0);

    const sideChat = () =>
      page.evaluate(
        () => JSON.parse(localStorage.getItem("agent.settings.side-chat.v1") ?? "{}") as Record<string, unknown>,
      );
    const reset = row.getByRole("button", { name: "Reset where subagents and side chats open to default" });
    await expect(row).toContainText("middle-click opens it in the main view instead.");
    await expect(reset).toHaveCount(0);
    await settings.getByRole("combobox", { name: "Open subagents and side chats in" }).click();
    await expect(page.getByRole("option")).toHaveText(["Side panel", "Main view"]);
    await page.getByRole("option", { name: "Main view" }).click();
    await expect(row).toContainText("middle-click opens it in the side panel instead.");
    await expect(reset).toBeVisible();
    expect(await sideChat()).toMatchObject({ sideThreadOpenTarget: "main" });

    // The search finds the row by T3 Code's words from any page.
    await entry(settings, "General").click();
    await search(settings).fill("middle click");
    await expect(result(settings, "chat", "side-thread-open-target")).toHaveAttribute("aria-selected", "true");
    await search(settings).press("Escape");

    // The header's restore covers the choice, under the name T3 Code lists it by.
    await settings.getByRole("button", { name: "Restore device defaults" }).click();
    await expect(page.getByText("This will reset: Open subagents and side chats in.")).toBeVisible();
    await page.getByRole("button", { name: "Restore defaults", exact: true }).click();
    await expect.poll(sideChat).toMatchObject({ sideThreadOpenTarget: "panel" });
    await search(settings).fill("side chats");
    await search(settings).press("Enter");
    await expect(breadcrumb(settings)).toHaveText("Chat");
    await expect(row).toBeFocused();
    await expect(row).toContainText("middle-click opens it in the main view instead.");
    await expect(reset).toHaveCount(0);
  });

  test("how a thread reads is this device's: opening on Chat, streaming under Threads' Advanced, math and wrapping on Appearance", async ({
    page,
    context,
  }) => {
    // Chat: T3 Code's section and row.
    const settings = await open(page, { project: true, target: "/settings/chat#open-threads-at-last-user-message" });
    await expect(breadcrumb(settings)).toHaveText("Chat");
    const opening = settings.locator("#open-threads-at-last-user-message");
    await expect(opening).toBeFocused();
    await expect(settings.getByRole("heading", { name: "Opening threads" })).toBeVisible();
    const last = opening.getByRole("switch", { name: "Open threads at your last message" });
    await expect(last).not.toBeChecked();
    await last.click();
    await expect(last).toBeChecked();
    expect(await stored(page)).toMatchObject({ openAtLastPrompt: true });
    await expect(settings.getByRole("tablist")).toHaveCount(0);

    // Threads: the row is folded under Advanced until the search asks for it, by T3 Code's words.
    await entry(settings, "Threads").click();
    await expect(breadcrumb(settings)).toHaveText("Threads");
    const streaming = settings.locator("#response-streaming");
    const advanced = settings.getByRole("button", { name: "Advanced" });
    await expect(advanced).toHaveAttribute("aria-expanded", "false");
    await expect(streaming).toHaveCount(0);
    await search(settings).fill("buffered");
    await expect(result(settings, "threads", "response-streaming")).toContainText("Response streaming");
    await search(settings).press("Enter");
    await expect(advanced).toHaveAttribute("aria-expanded", "true");
    await expect(streaming).toBeFocused();
    await expect(streaming).toContainText("Text appears as the agent writes it.");
    await settings.getByRole("combobox", { name: "Response streaming" }).click();
    // The opened list alone: the sidebar's rows on this page have menus of their own.
    await expect(page.getByRole("listbox").getByRole("option")).toHaveText([
      "Wait for the full response",
      "Show finished paragraphs",
      "Show text as it arrives",
    ]);
    await page.getByRole("option", { name: "Show finished paragraphs" }).click();
    await expect(streaming).toContainText("Each paragraph or code block appears as soon as it is complete.");
    await expect(streaming.getByRole("button", { name: "Reset response streaming to default" })).toBeVisible();
    expect(await stored(page)).toMatchObject({ responseStreamingMode: "paragraph" });

    // Appearance: the two rows sit under the appearance page, and a result lands on its row though that page takes
    // the focus for its own heading when it arrives.
    await search(settings).fill("latex");
    await expect(result(settings, "appearance", "math-rendering")).toHaveAttribute("aria-selected", "true");
    await search(settings).press("Enter");
    await expect(breadcrumb(settings)).toHaveText("Appearance");
    const math = settings.locator("#math-rendering");
    await expect(settings.getByRole("heading", { name: "Typography" })).toBeVisible();
    await expect(math).toBeFocused();
    const typeset = math.getByRole("switch", { name: "Render math" });
    await expect(typeset).not.toBeChecked();
    await typeset.click();
    await expect(typeset).toBeChecked();
    const wrap = settings.locator("#word-wrap");
    const wrapping = wrap.getByRole("switch", { name: "Wrap code blocks by default" });
    await expect(wrapping).toBeChecked();
    await wrapping.click();
    await expect(wrapping).not.toBeChecked();
    expect(await stored(page)).toMatchObject({ math: true, wordWrap: false });

    // A thread in another window reads the same choices without a reload.
    const second = await context.newPage();
    const other = await open(second, { target: "/settings/appearance#word-wrap" });
    const otherWrapping = other.locator("#word-wrap").getByRole("switch");
    await expect(otherWrapping).not.toBeChecked();
    await wrap.getByRole("button", { name: "Reset word wrapping to default" }).click();
    await expect(wrapping).toBeChecked();
    await expect(wrap).toBeFocused();
    await expect(otherWrapping).toBeChecked();
    await second.close();

    // The header's restore covers the rest, under the names T3 Code restores them by.
    await entry(settings, "General").click();
    await settings.getByRole("button", { name: "Restore device defaults" }).click();
    await expect(
      page.getByText("This will reset: Render math, Open threads at your last message, Response streaming."),
    ).toBeVisible();
    await page.getByRole("button", { name: "Restore defaults", exact: true }).click();
    await expect
      .poll(() => stored(page))
      .toMatchObject({ responseStreamingMode: "live", wordWrap: true, math: false, openAtLastPrompt: false });
  });

  test("Keybindings is T3 Code's page before Voice: found by shortcuts, and a command's result lands on its row", async ({
    page,
  }) => {
    const settings = await open(page, { project: true });
    const preferences = navigation(settings).getByRole("group", { name: "Preferences" }).getByRole("button");
    await expect(preferences).toHaveText(["General", "Appearance", "Chat", "Notifications", "Keybindings", "Voice"]);

    await search(settings).fill("shortcuts");
    await expect(result(settings, "keybindings", "keybindings")).toHaveAttribute("aria-selected", "true");
    await search(settings).press("Enter");
    await expect(breadcrumb(settings)).toHaveText("Keybindings");
    await expect(entry(settings, "Keybindings")).toHaveAttribute("aria-current", "page");
    await expect(settings.locator("#keybindings")).toBeFocused();
    // keybindings.json is this computer's file: the chat's project gives no scope to pick.
    await expect(settings.getByRole("tablist")).toHaveCount(0);
    await expect(settings.getByText("/home/.agents/app/keybindings.json")).toBeVisible();

    // Every command is a result of its own, after the rows of the pages, and lands on the command's row.
    await entry(settings, "General").click();
    await search(settings).fill("toggle sidebar");
    await result(settings, "keybindings", "keybinding-ade::ToggleSidebar").click();
    await expect(breadcrumb(settings)).toHaveText("Keybindings");
    const row = settings.locator('[data-keybinding-row="ade::ToggleSidebar"]').first();
    await expect(row).toBeFocused();
    await expect(row).toHaveClass(/settings-search-target-pulse/);
    await expect(row).toHaveAccessibleName("Toggle sidebar");

    // A link names the row the same way, as the window may open it.
    await reopen(page, "/settings/keybindings#keybinding-ade::CommandPalette");
    await expect(settings.locator('[data-keybinding-row="ade::CommandPalette"]').first()).toBeFocused();
  });

  test("a keybinding's own control keeps its keys: the search shortcuts stay away, and Escape only ends a recording", async ({
    page,
  }) => {
    const settings = await open(page, { target: "/settings/keybindings" });
    const row = settings.locator('[data-keybinding-row="ade::ToggleSidebar"]').first();
    const capture = row.getByRole("button", { name: "Keybinding for Toggle sidebar" });
    await capture.focus();
    // As in T3 Code, neither `/` nor the find shortcut leaves the control for the settings search.
    await page.keyboard.press("/");
    await expect(capture).toBeFocused();
    await page.keyboard.press("ControlOrMeta+f");
    await expect(capture).toBeFocused();
    await expect(search(settings)).toHaveValue("");

    // While it records, Escape ends the recording and the page stays; pressed again, it closes the page.
    await capture.click();
    await expect(capture).toHaveText("Press shortcut");
    await page.keyboard.press("Escape");
    await expect(capture).not.toHaveText("Press shortcut");
    await expect(settings).toBeVisible();
    expect((await harness(page)).closes).toBe(0);
    // And `/` pressed while it records is the key recorded, not a search.
    await capture.click();
    await expect(capture).toHaveText("Press shortcut");
    await page.keyboard.press("/");
    await expect(capture).not.toHaveText("Press shortcut");
    await expect(search(settings)).not.toBeFocused();
    await expect(settings).toBeVisible();

    await page.keyboard.press("Escape");
    await expect(settings).toHaveCount(0);
    expect((await harness(page)).closes).toBe(1);
    // Nothing was saved along the way: a recorded key waits for its Save.
    expect(await calls(page, "write_keybinding_file")).toEqual([]);
  });

  test("MCP servers are added and removed on their page, and the sidebar's links are picked on General", async ({
    page,
  }) => {
    const settings = await open(page);
    const links = settings.locator("#navigation-entries").getByRole("button", { name: /^Navigation entries:/ });
    await expect(links).toHaveAccessibleName("Navigation entries: 3 of 3 on");
    await links.click();
    await page.getByRole("menuitemcheckbox", { name: "Issues" }).click();
    await page.keyboard.press("Escape");
    await expect(links).toHaveAccessibleName("Navigation entries: 2 of 3 on");
    await expect(settings).toBeVisible();
    expect(await calls(page, "sidebar_views_set_pref")).toHaveLength(1);

    await entry(settings, "MCP servers").click();
    await settings.getByLabel("Name").fill("files");
    await settings.getByLabel("Command and arguments, or an http URL").fill("npx server-files /tmp");
    await settings.getByRole("button", { name: "Add server" }).click();
    const server = settings.getByRole("listitem", { name: "files" });
    await expect(server).toContainText("npx server-files /tmp");
    expect(await calls(page, "add_mcp_server")).toEqual([
      { project: null, name: "files", target: "npx server-files /tmp" },
    ]);
    await server.getByRole("button", { name: "Remove" }).click();
    await expect(server).toHaveCount(0);
  });

  test("Diagnostics is the app's own section with Doctor's report under it; its details open and lead back", async ({
    page,
  }) => {
    const settings = await open(page, { target: "/settings/storage" });
    await expect(breadcrumb(settings)).toHaveText("Diagnostics");
    await expect(entry(settings, "Diagnostics")).toHaveAttribute("aria-current", "page");
    await expect(settings.getByRole("tablist")).toHaveCount(0);
    await expect(settings.getByLabel("Last lines of the log")).toContainText("ade: started");
    for (const name of ["Database", "Repairs", "Accounts"])
      await expect(settings.getByRole("region", { name, exact: true }), name).toBeVisible();

    // The search finds a section of the report by the id of its element.
    await search(settings).fill("doctor accounts");
    await search(settings).press("Enter");
    await expect(settings.locator("#doctor-accounts")).toBeFocused();

    const details = settings.locator("#view-diagnostics").getByRole("button", { name: "View diagnostics" });
    await details.click();
    await expect(breadcrumb(settings)).toHaveText("Processes and traces");
    await expect(entry(settings, "Diagnostics")).toHaveAttribute("aria-current", "page");
    // The detail page has the whole column, to scroll its own lists.
    await expect(settings.locator("#settings-page-diagnostics-details")).toHaveClass(/settings-fill-body/);
    await expect(settings.getByRole("region", { name: "Database", exact: true })).toHaveCount(0);
    // The way back lands on the row that led here.
    await settings.getByRole("button", { name: "Back to Diagnostics" }).click();
    await expect(breadcrumb(settings)).toHaveText("Diagnostics");
    await expect(settings.locator("#view-diagnostics")).toBeFocused();

    // Triage makes its session on the chat's agent and the window shows it; Settings steps aside.
    await settings.getByRole("button", { name: "Triage", exact: true }).click();
    await expect(settings).toHaveCount(0);
    expect(await calls(page, "triage_prepare")).toEqual([{ command: ["agent"] }]);
    expect(await calls(page, "start_triage")).toEqual([]);
    expect(await harness(page)).toMatchObject({ open: false, closes: 1, sessions: ["triage-1"] });
  });

  test("Background activity follows Diagnostics and keeps the two keys General no longer lists", async ({ page }) => {
    const settings = await open(page, { project: true });
    const more = navigation(settings).getByRole("group", { name: "More" }).getByRole("button");
    await expect(more).toHaveText(["Diagnostics", "Background activity", "Labs", "About"]);
    // General draws the other switches of settings.json, and neither of the two the section has rows for.
    await expect(settings.getByRole("switch", { name: "Enter sends" })).toBeVisible();
    await expect(settings.getByRole("switch", { name: "Resume on start" })).toHaveCount(0);
    await expect(settings.getByRole("switch", { name: "Keep awake", exact: true })).toHaveCount(0);

    // The search has one result for the key, and it is the section's row.
    await search(settings).fill("keep awake");
    const options = settings.getByRole("listbox", { name: "Settings search results" }).getByRole("option");
    await expect(options).toHaveCount(1);
    await expect(result(settings, "background", "keep-awake-while-agents-work")).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await search(settings).press("Enter");
    await expect(breadcrumb(settings)).toHaveText("Background activity");
    await expect(entry(settings, "Background activity")).toHaveAttribute("aria-current", "page");
    await expect(settings.locator("#keep-awake-while-agents-work")).toBeFocused();
    // The chat has a project; these are the computer's own, with no scope to pick.
    await expect(settings.getByRole("tablist")).toHaveCount(0);

    const awake = settings.getByRole("switch", { name: "Keep awake while agents work" });
    const resume = settings.getByRole("switch", { name: "Continue threads after restarts" });
    await expect(awake).not.toBeChecked();
    await awake.click();
    await expect(awake).toBeChecked();
    await resume.click();
    await expect(resume).toBeChecked();
    expect(await calls(page, "background_set_keep_awake")).toEqual([{ enabled: true }]);
    expect(await calls(page, "background_set_resume")).toEqual([{ enabled: true }]);
    // The section's own commands save them: nothing went out as a generated key.
    expect(await calls(page, "set_setting")).toEqual([]);

    // A link to the interval, which shows under Custom alone, lands on the profile's row.
    await reopen(page, "/settings/background#git-fetch-interval");
    await expect(settings.locator("#background-activity")).toBeFocused();
    await expect(settings.getByRole("combobox", { name: "Background activity profile" })).toBeVisible();
  });

  test("About is App and Legal; a link to the CLI command lands on its row, and the licenses lead back to theirs", async ({
    page,
  }) => {
    const settings = await open(page, { target: "/settings/about#cli-command" });
    await expect(breadcrumb(settings)).toHaveText("About");
    await expect(settings.getByRole("heading", { name: "App", exact: true })).toBeVisible();
    await expect(settings.getByRole("heading", { name: "Legal", exact: true })).toBeVisible();
    await expect(settings.locator("#cli-command")).toBeFocused();
    await expect(settings.getByRole("button", { name: "Open: Welcome page" })).toBeVisible();

    await settings.getByRole("button", { name: "View licenses" }).click();
    await expect(breadcrumb(settings)).toHaveText("Open source licenses");
    await expect(entry(settings, "About")).toHaveAttribute("aria-current", "page");
    await expect(settings.getByText("T3 Code", { exact: true })).toBeVisible();
    await settings.getByRole("button", { name: "Back to About" }).click();
    await expect(breadcrumb(settings)).toHaveText("About");
    await expect(settings.locator("#open-source-licenses")).toBeFocused();
  });

  test("Sharing & access is the client access page, saved on this device, and the search finds it by T3 Code's words", async ({
    page,
  }) => {
    const settings = await open(page, { project: true });
    await search(settings).fill("qr code");
    await expect(result(settings, "access", "authorized-clients")).toHaveAttribute("aria-selected", "true");
    await search(settings).press("Enter");
    await expect(breadcrumb(settings)).toHaveText("Sharing & access");
    await expect(entry(settings, "Sharing & access")).toHaveAttribute("aria-current", "page");
    await expect(settings.getByRole("region", { name: "Client access", exact: true })).toBeVisible();
    await expect(settings.locator("#settings-page-access")).toBeFocused();
    // The chat has a project, and still there is no scope to pick here.
    await expect(settings.getByRole("tablist")).toHaveCount(0);
  });

  test("Environments holds the linked environments under the remote ones, and the search lands on them by T3 Code's words", async ({
    page,
  }) => {
    const settings = await open(page, {
      target: "/settings/connections#linked-environments",
      seed: { linked: linked() },
    });
    await expect(breadcrumb(settings)).toHaveText("Environments");
    await expect(entry(settings, "Environments")).toHaveAttribute("aria-current", "page");
    // The section is the linked hosts' own, drawn from what the app sends: T3 Code's anchor is its id.
    const section = settings.locator("#linked-environments");
    await expect(section).toBeFocused();
    await expect(section).toContainText("Studio");
    expect(await calls(page, "linked_hosts_view")).not.toHaveLength(0);
    // After the remote environments, in the page's one column, as T3 Code orders its Connections page.
    const parts = settings.locator("#settings-page-connections .settings-embed > *");
    await expect(parts.last()).toHaveAttribute("id", "linked-environments");
    expect(await parts.count()).toBeGreaterThan(1);
    // Saved on this device: no scope to pick.
    await expect(settings.getByRole("tablist")).toHaveCount(0);

    // From any page, by T3 Code's words for it.
    await entry(settings, "General").click();
    await search(settings).fill("vps");
    await expect(result(settings, "connections", "linked-environments")).toContainText("Linked environments");
    await expect(result(settings, "connections", "linked-environments")).toHaveAttribute("aria-selected", "true");
    await search(settings).press("Enter");
    await expect(breadcrumb(settings)).toHaveText("Environments");
    await expect(section).toBeFocused();
  });

  test("old and unknown links land where T3 Code sends them", async ({ page }) => {
    const settings = await open(page, { target: "/settings/nowhere" });
    await expect(breadcrumb(settings)).toHaveText("General");
    for (const [target, title] of [
      ["/settings/storage", "Diagnostics"],
      ["/settings/maintenance", "Diagnostics"],
      ["/settings/general#broadcast-mode", "Labs"],
      ["/settings/connections#authorized-clients", "Sharing & access"],
      ["/settings/integrations", "General"],
      ["/settings/open-source-licenses", "Open source licenses"],
      ["Scheduled tasks", "Scheduled tasks"],
    ] as const) {
      await reopen(page, target);
      await expect(breadcrumb(settings), target).toHaveText(title);
    }
  });

  test("under 48rem the navigation is a rail of icons whose search opens over the page; Escape folds it step by step", async ({
    page,
  }) => {
    await page.setViewportSize({ width: 700, height: 800 });
    const settings = await open(page);
    const nav = navigation(settings);
    // Each entry keeps its name as a tooltip while only its icon shows.
    await expect(entry(settings, "Appearance")).toHaveAttribute("title", "Appearance");
    const palette = entry(settings, "Appearance").locator('[data-settings-icon="palette"]');
    await expect(palette).toBeVisible();
    // Return only the family name. Never include a licensed SVG in assertion output.
    const family = await palette.evaluate(async (element) => {
      const mask = getComputedStyle(element).maskImage;
      if (!mask.startsWith('url("data:image/svg+xml,')) return "missing";
      const image = new Image();
      image.src = mask.slice(5, -2);
      await image.decode();
      return decodeURIComponent(image.src).includes("lucide") ? "lucide" : "iconly";
    });
    expect(family).toBe(existsSync("../assets/iconly/Light") ? "iconly" : "lucide");
    await expect(search(settings)).toBeHidden();
    await expect(nav).not.toHaveAttribute("data-compact-open", "");

    await nav.getByRole("button", { name: "Search settings" }).click();
    await expect(nav).toHaveAttribute("data-compact-open", "");
    await expect(search(settings)).toBeFocused();
    await page.keyboard.type("language");
    await expect(result(settings, "general", "language")).toBeVisible();

    await page.keyboard.press("Escape");
    await expect(search(settings)).toHaveValue("");
    await expect(nav).toHaveAttribute("data-compact-open", "");
    await page.keyboard.press("Escape");
    await expect(nav).not.toHaveAttribute("data-compact-open", "");
    await expect(settings).toBeVisible();
    expect((await harness(page)).closes).toBe(0);
    await page.keyboard.press("Escape");
    await expect(settings).toHaveCount(0);

    // A wide window has the whole navigation and no tooltips of its own.
    await page.setViewportSize({ width: 1200, height: 800 });
    await reopen(page);
    await expect(search(settings)).toBeVisible();
    await expect(entry(settings, "Appearance")).not.toHaveAttribute("title", "Appearance");
  });
});
