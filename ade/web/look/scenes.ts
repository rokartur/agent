// The states both interfaces are shown in. `web` drives the web interface to it over CDP; `gpui` is lines for the kit's
// driver (docs/driver.md in rokartur/gpui-kit). Both start on the same home, at 1100×780 and 2x.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, mkdirSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import type { Page } from "@playwright/test";
import { newHome, seedIndex, seedSession } from "../e2e/app";
import { tools, usage } from "./reports-home";
import { REVIEW } from "./review-scenes";
import { botsHere } from "./films-bots";
import { FILES } from "./files";
import { seedPrefs } from "../e2e/sidebar-helpers";
import { composerScenes } from "./scenes-composer";
import { threadScenes } from "./scenes-thread";

export type Scene = {
  seed: (home: string) => void | Promise<void>;
  web?: (page: Page) => Promise<void>;
  gpui?: string[];
  size?: [width: number, height: number];
  /** The part of the window that is compared. */
  area?: readonly [x: number, y: number, width: number, height: number];
  /** More of the launch's environment, for the home it was seeded in. */
  env?: Record<string, string> | ((home: string) => Record<string, string>);
  /** What `localStorage` holds before the interface reads it. */
  storage?: Record<string, string>;
};

export const environment = ({ env = {} }: Scene, home: string) => (typeof env === "function" ? env(home) : env);

const NOW = 1_800_000_000_000;
export const session = (cwd: string, id: string, title: string, updated: number, more: object = {}) => ({
  id,
  title,
  cwd,
  updated: NOW - updated * 60_000,
  command: [],
  ...more,
});
export const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: NOW + 1_000 * seq, event }));
export const prompt = (text: string) => ({ type: "user", text, attachments: [] });
export const turn = (...events: unknown[]) => [
  { type: "turn_start" },
  ...events,
  { type: "turn_end", stop_reason: "end_turn", tokens: null },
];

export const RICH = `Here is the **fix**, with \`inline code\` and a [link](https://example.com/docs):

\`\`\`ts
const answer = 42;
function add(a: number, b: number) {
  return a + b; // the sum
}
\`\`\`

## A heading

1. First step
2. Second step
   - nested *item*

> A quote of two lines,
> as Markdown has it.

| step | result |
| - | -: |
| build | ok |
| test | 12 |
`;

/** The home of the scene `name`: the same in both interfaces, which show its path, and as long as any other, for the sockets in it. */
export const homeOf = (name: string) =>
  newHome("ade-t3-e2e-", createHash("sha256").update(`${process.env.LOOK_PORT} ${name}`).digest("hex").slice(0, 6));

/** Two projects under git, the first with a change on a branch, and threads with a rich reply. `added` lists them as projects too. */
export function work(home: string, added = false) {
  const [app, site] = [join(home, "work", "app"), join(home, "work", "site")];
  for (const dir of [app, site]) {
    mkdirSync(join(dir, "src"), { recursive: true });
    writeFileSync(join(dir, "README.md"), "# Read me\n\nA project.\n");
    writeFileSync(join(dir, "src", "main.ts"), "export const answer = 41;\n\nexport function main() {\n  return answer;\n}\n");
    const git = (...args: string[]) =>
      execFileSync("git", ["-C", dir, "-c", "user.name=T", "-c", "user.email=t@t.t", ...args], {
        stdio: "ignore",
        env: { ...process.env, GIT_AUTHOR_DATE: "2027-01-01T00:00:00Z", GIT_COMMITTER_DATE: "2027-01-01T00:00:00Z" },
      });
    git("init", "-b", "main");
    git("add", ".");
    git("commit", "-m", "Start");
  }
  writeFileSync(join(app, "src", "main.ts"), "export const answer = 42;\n\nexport function main() {\n  return answer + 1;\n}\n");
  seedIndex(home, [
    session(app, "t1", "Fix the answer", 1),
    session(app, "t2", "Add a second page to the settings, with a very long title that does not fit", 60),
    session(site, "t3", "Site colors", 60 * 26),
    session(site, "t4", "Deploy", 60 * 24 * 9),
    ...(added ? [app, site] : []).map((path) => ({ kind: "project", path })),
  ]);
  seedSession(home, "t1", records([prompt("The answer is wrong. Fix it."), ...turn({ type: "agent_text", text: RICH })]));
  for (const id of ["t2", "t3", "t4"])
    seedSession(home, id, records([prompt(`Work on ${id}`), ...turn({ type: "agent_text", text: "Done." })]));
}

/** The driver's names of keys, as Playwright has them. */
const KEYS: Record<string, string> = { down: "ArrowDown", up: "ArrowUp", left: "ArrowLeft", right: "ArrowRight", enter: "Enter", escape: "Escape", f2: "F2" };

/** The thread after these lines of the driver, done in the web interface with the same pointer and keys. */
const at = (...gpui: string[]): Scene => ({
  seed: work,
  gpui,
  web: async (page) => {
    for (const line of gpui) {
      const [what, x, y, ...more] = line.split(" ");
      if (what === "wait") await page.waitForTimeout(Number(x));
      if (what === "type") await page.keyboard.type(line.slice(5));
      if (what === "key") for (const key of [x, y, ...more].filter(Boolean)) await page.keyboard.press(KEYS[key]);
      if (what === "scroll") {
        await page.mouse.move(Number(x), Number(y));
        await page.mouse.wheel(-Number(more[0]), -Number(more[1]));
      }
      if (what !== "click") continue;
      const button = more.includes("right") ? ("right" as const) : ("left" as const);
      const mod = more.includes("mods=cmd") ? "Meta" : more.includes("mods=shift") ? "Shift" : undefined;
      if (mod) await page.keyboard.down(mod);
      await page.mouse.click(Number(x), Number(y), { button, clickCount: Number(more.find((part) => part.startsWith("count="))?.slice(6) ?? 1) });
      if (mod) await page.keyboard.up(mod);
      await page.waitForTimeout(300);
    }
  },
});

/** The command `id` on the same home, called with a key that keybindings.json gives it, then what `after` does. */
const command = (id: string, after: Pick<Scene, "web" | "gpui" | "size"> = {}): Scene => ({
  size: after.size,
  seed: (home) => {
    work(home);
    mkdirSync(join(home, ".agents", "app"), { recursive: true });
    writeFileSync(join(home, ".agents", "app", "keybindings.json"), JSON.stringify({ [id]: "ctrl-alt-p" }));
  },
  web: async (page) => {
    await page.keyboard.press("Control+Alt+KeyP");
    await page.waitForTimeout(1_000);
    await after.web?.(page);
  },
  gpui: ["key ctrl-alt-p", "wait 1000", ...(after.gpui ?? [])],
});

/** The scene with the interface's text at `size` px, which 16 is otherwise. */
const sized = (size: number, scene: Scene): Scene => ({
  ...scene,
  storage: { ...scene.storage, "agent.appearance.v1": JSON.stringify({ version: 1, settings: { fontSizeInterface: size }, themes: [] }) },
});

/** The scene with other settings of the appearance. */
const dressed = (settings: object, scene: Scene): Scene => ({
  ...scene,
  storage: { ...scene.storage, "agent.appearance.v1": JSON.stringify({ version: 1, settings, themes: [] }) },
});

const press = (role: "button" | "menuitem", name: string) => ({
  web: async (page: Page) => {
    await page.getByRole(role, { name, exact: true }).first().click();
    await page.waitForTimeout(800);
  },
  gpui: [`click "label:${name}"`, "wait 800"],
});

const PHONES = { env: { AGENT_FEATURE_FLAGS: "phones" } };

type Step = { web: (page: Page) => Promise<void>; gpui: string[] };

/** The pages under the fold of the dialog's list. */
const LOW = ["Environments", "Sharing & access", "Environment", "Devices", "Secrets", "Diagnostics", "Background activity", "Labs", "About"];

/** A page of the settings, tall enough to show most of it, and what is done on it. */
const settingsPage = (section: string, size: Scene["size"] = [1100, 1400], ...steps: Step[]): Scene => ({
  seed: work,
  size,
  web: async (page) => {
    await page.keyboard.press("Meta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: section, exact: true })
      .click();
    await page.waitForTimeout(800);
    for (const step of steps) {
      await step.web(page);
      await page.waitForTimeout(500);
    }
  },
  gpui: [
    "key cmd-,",
    "wait 800",
    ...(LOW.includes(section) ? ["scroll 141 700 0 -3000", "wait 500"] : []),
    `click role:button label:"${section}" nth=0`, "wait 800", ...steps.flatMap((step) => [...step.gpui, "wait 500"])],
});

/** Presses the button `name`. */
const presses = (name: string): Step => ({
  web: (page) => page.getByRole("button", { name, exact: true }).first().click(),
  gpui: [`click role:button label:"${name}" nth=0`],
});

/** Turns the wheel over the page. */
const scrolls = (by: number): Step => ({
  web: async (page) => {
    await page.mouse.move(700, 500);
    await page.mouse.wheel(0, by);
  },
  gpui: ["move 700 500", `scroll 700 500 0 ${-by}`],
});

/** The page of the usage at one of its views, `1` cost, `2` tokens and `3` limits, and what is done on it. */
const usagePage = (view: string, size: Scene["size"] = [1100, 1500], ...steps: Step[]): Scene => ({
  seed: usage(view !== ""),
  size,
  web: async (page) => {
    await page.keyboard.press("Meta+u");
    await page.waitForTimeout(1200);
    if (view) await page.keyboard.press(view);
    await page.waitForTimeout(800);
    for (const step of steps) {
      await step.web(page);
      await page.waitForTimeout(500);
    }
  },
  gpui: ["key cmd-u", "wait 1200", ...(view ? [`key ${view}`] : []), "wait 800", ...steps.flatMap((step) => [...step.gpui, "wait 500"])],
});

/** A place in the sidebar's footer without a button: the switches over it show only while it is pointed at. */
const FOOT = [24, 776] as const;

/** The sidebar over `seed` after these buttons are clicked by name, and `after` them the same pointer steps in both. */
const clicked = (seed: Scene["seed"], names: string[], ...after: string[]): Scene => ({
  seed,
  web: async (page) => {
    for (const name of names) {
      await page.mouse.move(...FOOT);
      await page.waitForTimeout(300);
      await page.getByRole("button", { name, exact: true }).first().click();
      await page.waitForTimeout(400);
    }
    await at(...after).web!(page);
  },
});

/** The menu of the group, with the list at its end on both sides. */
const grouped = (...after: string[]): Scene => ({
  seed: bar(),
  web: async (page) => {
    await clicked(bar(), ["Sort by attention"], "scroll 120 500 0 -3000", "wait 600").web!(page);
    await clicked(bar(), ["Group actions for Launch"], ...after).web!(page);
  },
});

/** The sidebar alone; what opens from it goes over the thread beside it. */
const BAR = [0, 0, 257, 780] as const;

/** Threads in every state a row has, in three projects and a group, and the device's `prefs`. */
const bar =
  (prefs: Record<string, unknown> = {}, more: object[] = []) =>
  (home: string) => {
    work(home);
    const [app, site, long] = [
      join(home, "work", "app"),
      join(home, "work", "site"),
      join(home, "work", "a-project-with-a-very-long-name-indeed"),
    ];
    mkdirSync(long, { recursive: true });
    const [hour, day] = [60, 60 * 24];
    // Their ages show, so they are counted from now.
    const thread = (cwd: string, id: string, title: string, minutes: number, more: object = {}) => ({
      ...session(cwd, id, title, 0, more),
      updated: Date.now() - minutes * 60_000,
    });
    seedIndex(home, [
      thread(app, "t1", "Fix the answer", 0.1),
      thread(app, "t2", "Add a second page to the settings, with a very long title that does not fit", hour),
      thread(app, "unread", "Read me first", 2 * hour, { unread: true, seen: 1 }),
      thread(app, "failed", "Run the migration", 3 * hour, { failed: true }),
      thread(app, "child", "Look for the callers", 4 * hour, { parent: "t2" }),
      thread(app, "drafted", "Plan the release", 5 * hour, { draft: "Then write the notes" }),
      thread(app, "draft", "", 6 * hour, { draft: "A prompt that was never sent, long enough to be cut at the edge" }),
      thread(site, "pinned", "Site colors", 26 * hour, { section: "pinned" }),
      thread(site, "g1", "Write the page", 27 * hour, { sidebar: { group: "g" } }),
      thread(site, "g2", "Check the page", 28 * hour, { sidebar: { group: "g" } }),
      thread(site, "slept", "Wait for the review", 2 * day, { sidebar: { snoozedUntil: "9999-12-31T23:59:59.000Z" } }),
      thread(site, "settled", "Deploy", 9 * day, { section: "settled", sidebar: { settledAt: new Date(Date.now() - 7 * day * 60_000 - 60_000).toISOString() } }),
      thread(long, "long", "Name things", 3 * day),
      ...more,
    ]);
    seedPrefs(home, {
      threadGroupsEnabled: true,
      threadGroups: [{ id: "g", name: "Launch", icon: "🚀", color: "blue", collapsed: false }],
      sidebarAutoSettleAfterDays: null,
      ...prefs,
    });
  };

/** The first run with `fakes` in place of the agents' programs, and nothing else of them on PATH. */
const firstRun = (fakes: Record<string, string>, ...gpui: string[]): Scene => ({
  ...at(...gpui),
  seed: (home) => {
    const bin = join(home, "fake-bin");
    mkdirSync(bin);
    for (const [name, body] of Object.entries(fakes)) {
      writeFileSync(join(bin, name), `#!/bin/sh\n${body}\n`);
      chmodSync(join(bin, name), 0o755);
    }
    const app = join(home, "code", "app");
    mkdirSync(app, { recursive: true });
    execFileSync("git", ["init", "-q", app]);
    execFileSync("git", ["-C", app, "remote", "add", "origin", "https://github.com/example/app.git"]);
    const notes = join(home, "notes");
    mkdirSync(notes);
    for (const cwd of [app, notes]) {
      const dir = join(home, ".claude", "projects", cwd.replace(/[^A-Za-z0-9]/g, "-"));
      mkdirSync(dir, { recursive: true });
      const [sessionId, timestamp] = ["0f1e2d3c-0000-4000-8000-000000000001", new Date(Date.now() - 90 * 60_000).toISOString()];
      const message = { role: "user", content: "A prompt" };
      writeFileSync(join(dir, `${sessionId}.jsonl`), JSON.stringify({ type: "user", sessionId, cwd, timestamp, message }) + "\n");
    }
  },
  env: (home) => ({
    ADE_ONBOARDING: "on",
    PATH: [join(home, "fake-bin"), "/usr/bin", "/bin", "/usr/sbin", "/sbin"].join(delimiter),
  }),
});

const CLAUDE = {
  claude: `case "$1 $2" in
"--version "*) echo "2.1.0 (Claude Code)" ;;
"auth status") echo '{"loggedIn": true, "authMethod": "claude.ai"}' ;;
*) exit 2 ;;
esac`,
  "claude-agent-acp": `echo "claude-agent-acp 0.5.0"`,
};

/** A command on a tailnet of the scene: `tailscale` is a script of its home, so no real computer is asked or shown. */
const tailnet = (id: string): Scene => {
  // The computers of the tailnet are asked one after another.
  const scene = command(id, { web: (page) => page.waitForTimeout(3_000), gpui: ["wait 3000"] });
  return {
    ...scene,
    seed: (home) => {
      void scene.seed(home);
      const node = (name: string, Online: boolean, at: number) => ({
        ID: `n${at}`,
        HostName: name,
        DNSName: `${name}.example.ts.net.`,
        OS: "macOS",
        UserID: 7,
        TailscaleIPs: ["127.0.0.1"],
        Online,
      });
      const status = {
        Version: "1.80.0",
        BackendState: "Running",
        Self: node("laptop", true, 0),
        MagicDNSSuffix: "example.ts.net",
        User: { 7: { ID: 7, LoginName: "me@example.com" } },
        Peer: { "nodekey:1": node("mini", false, 1), "nodekey:2": node("orchard", true, 2) },
      };
      const bin = join(home, "fake-bin");
      mkdirSync(bin);
      writeFileSync(join(home, "status.json"), JSON.stringify(status));
      writeFileSync(join(bin, "tailscale"), `#!/bin/sh\nexec cat '${join(home, "status.json")}'\n`);
      chmodSync(join(bin, "tailscale"), 0o755);
      // No computer listens on this port.
      writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify({ environments: ["mini"], tailnet_port: 9 }));
    },
    env: (home) => ({ PATH: [join(home, "fake-bin"), "/usr/bin", "/bin", "/usr/sbin", "/sbin"].join(delimiter) }),
  };
};

export const SCENES: Record<string, Scene> = {
  empty: { seed: () => {} },
  thread: { seed: work },
  child_form: {
    seed: work,
    web: async (page) => {
      await page.keyboard.press("Meta+t");
      await page.getByRole("menuitem", { name: "Subagents", exact: true }).click();
      await page.getByRole("button", { name: "New subagent" }).click();
      await page.getByRole("checkbox", { name: "Create a worktree" }).click();
      await page.waitForTimeout(800);
    },
    gpui: ["key cmd-t", "wait 500", "click 760 325", "wait 1500", "click 859 82", "wait 500", "click 650 224", "wait 800"],
  },
  // The window's own parts: what the areas draw in it is in their scenes.
  panel_menu: at("click 858 26"),
  tab_menu: at("click 716 26 right"),
  lane: at("click 1072 26", "click 558 26", "wait 500"),
  title: at("click 440 26 count=2"),
  narrow: { ...at(), size: [640, 700] },
  sheet: { ...at(), size: [900, 700] },
  ...threadScenes(),
  ...composerScenes(),
  // The first run: nothing installed, then one agent ready.
  welcome: firstRun({}),
  welcome_narrow: { ...firstRun({}), size: [560, 700] },
  welcome_ready: firstRun(CLAUDE),
  bar: { ...at(), seed: bar(), area: BAR },
  bar_attention: { ...clicked(bar(), ["Sort by attention"]), area: BAR },
  bar_scope: clicked(bar(), ["Project scope"]),
  bar_bell: clicked(bar(), ["Notifications, 1 waiting"]),
  bar_group: grouped(),
  bar_boring: { ...at(), seed: bar({ boringSidebarEnabled: true, boringSidebarMultilineRows: true, sidebarThreadGroupTint: true }), area: BAR },
  bar_spaces: {
    ...at(),
    area: BAR,
    seed: bar({
      projectSpaces: [{ name: "Work", projects: ["/a"] }],
      hiddenNavigationEntries: ["issues"],
      shelvesExpanded: { working: true, snoozed: true, settled: true },
    }),
  },
  // The second thread of the list is at 287 px, the one that was not read at 374.
  bar_menu: { ...at("click 120 287 right", "wait 400"), seed: bar() },
  bar_snooze: { ...at("click 120 287 right", "wait 400", "key down down right", "wait 400"), seed: bar() },
  bar_custom: { ...at("click 120 287 right", "wait 400", "key down down right", "wait 400", "click 390 511", "wait 600"), seed: bar() },
  bar_group_edit: grouped("key up up enter", "wait 600"),
  bar_organize: { ...at("click 120 287 right", "wait 400", "key down down down down down down right", "wait 400"), seed: bar() },
  bar_organized: { ...at("click 120 287 right", "wait 400", "key down down down down down down right", "wait 400", "key enter", "wait 600"), seed: bar() },
  bar_move: { ...at("click 558 26", "wait 400", "click 567 266", "wait 600"), seed: bar() },
  bar_delete: { ...at("click 120 287 right", "wait 400", "key up enter", "wait 600"), seed: bar() },
  bar_undo: { ...at("click 120 374 right", "wait 400", "key down down enter", "wait 600"), seed: bar(), area: BAR },
  bar_card: { ...at("click 120 374", "wait 600", "key up", "wait 300", "key down", "wait 1200"), seed: bar() },
  bar_rename: { ...at("click 120 374", "wait 600", "key f2", "wait 400"), seed: bar(), area: BAR },
  bar_picked: { ...at("click 120 287 mods=cmd", "click 120 407 mods=shift", "wait 400"), seed: bar(), area: BAR },
  bar_searching: { ...at("click 166 26", "wait 800"), seed: bar(), area: BAR },
  bar_search: { ...at("click 166 26", "wait 400", "type page", "wait 800"), seed: bar(), area: BAR },
  bar_nothing: { ...at("click 166 26", "wait 400", "type nothing like it", "wait 800"), seed: bar(), area: BAR },
  bar_filters: { ...clicked(bar(), ["Filters"]), area: BAR },
  // The two modules import each other.
  get bots() {
    return botsHere;
  },
  get bots_page(): Scene {
    const web = async (page: Page) => {
      await page.getByRole("button", { name: /^otto/ }).first().click();
      await page.waitForTimeout(1_500);
    };
    return { ...botsHere, web };
  },
  /** The keyboard on a face. */
  get bots_focus(): Scene {
    const web = async (page: Page) => {
      await page.keyboard.press("Tab");
      await page.locator(".bots-face-tile").nth(1).focus();
      await page.waitForTimeout(700);
    };
    return { ...botsHere, web, gpui: ["click 35 103", "wait 400", "key tab", "key right", "move 700 500", "wait 700"] };
  },
  bar_archived: { ...clicked(bar(), ["Show archived"]), area: BAR },
  bar_narrow: { ...at("click 104 26", "wait 500"), seed: bar(), size: [640, 700] },
  bar_cli: command("ade::OpenCliSession"),
  bar_import: clicked(bar(), ["Import Claude Code or Codex history"], "wait 1500"),
  ...FILES,
  settings_general: settingsPage("General"),
  settings_appearance: settingsPage("Appearance"),
  settings_appearance_more: settingsPage("Appearance", [1100, 1400], scrolls(1100)),
  settings_appearance_icons: dressed({ accent: "violet", appIcon: "cat-teal-medium-happy" }, settingsPage("Appearance", [1100, 1400], scrolls(1900))),
  settings_appearance_icons_more: dressed({ accent: "yellow", appIcon: "gem-pink-far-dizzy" }, settingsPage("Appearance", [1100, 1400], scrolls(1500))),
  settings_appearance_icons_end: dressed({ appIcon: "agent-white-close-calm" }, settingsPage("Appearance", [1100, 1400], scrolls(1650))),
  settings_appearance_accent: dressed({ accent: "green" }, settingsPage("Appearance")),
  home_accent: dressed({ accent: "yellow" }, { seed: () => {} }),
  thread_accent: dressed({ accent: "yellow" }, { seed: work }),
  settings_appearance_end: settingsPage("Appearance", [1100, 1400], scrolls(9000)),
  settings_appearance_import: settingsPage("Appearance", [1100, 900], scrolls(500), presses("Import theme…")),
  settings_appearance_narrow: settingsPage("Appearance", [640, 1400]),
  settings_chat: settingsPage("Chat"),
  settings_notifications: settingsPage("Notifications"),
  settings_keybindings: settingsPage("Keybindings"),
  settings_snapshots: settingsPage("SnapShots"),
  settings_mcp: settingsPage("MCP servers"),
  settings_archive: settingsPage("Archive"),
  settings_threads: settingsPage("Threads"),
  settings_wake: settingsPage("Wake"),
  settings_worktree: settingsPage("Worktree"),
  settings_environment: settingsPage("Environment"),
  settings_labs: settingsPage("Labs"),
  settings_background: settingsPage("Background activity"),
  settings_about: settingsPage("About"),
  settings_bots: settingsPage("Bots"),
  settings_schedules: settingsPage("Scheduled tasks"),
  settings_scripts: settingsPage("Scripts"),
  settings_source: settingsPage("Source control"),
  settings_environments: settingsPage("Environments"),
  settings_sharing: settingsPage("Sharing & access"),
  settings_sessions: settingsPage("Sessions"),
  browser: command("ade::OpenBrowser"),
  browser_menu: command("ade::OpenBrowser", press("button", "More browser actions")),
  terminal: command("terminal::ToggleTerminal"),
  terminal_find: command("terminal::ToggleTerminal", {
    web: async (page) => {
      await page.keyboard.press("Meta+KeyF");
      await page.waitForTimeout(500);
    },
    gpui: ["key cmd-f", "wait 500"],
  }),
  terminal_menu: command("terminal::ToggleTerminal", {
    web: async (page) => {
      await page.mouse.click(600, 700, { button: "right" });
      await page.waitForTimeout(500);
    },
    gpui: ["click 600 700 right", "wait 500"],
  }),
  settings_browser: settingsPage("Browser"),
  settings_devices: { ...settingsPage("Devices"), ...PHONES },
  ...REVIEW,
  settings_appearance_editor: settingsPage("Appearance", [1100, 1400], scrolls(500), presses("Customize…")),
  settings_projects: { ...settingsPage("Projects"), seed: (home) => work(home, true) },
  usage_access: usagePage(""),
  usage_cost: usagePage("1"),
  usage_tokens: usagePage("2"),
  usage_limits: usagePage("3"),
  usage_day: usagePage("1", [1100, 1500], presses("Day")),
  usage_session: usagePage("1", [1100, 1500], presses("Session")),
  usage_prices: usagePage("1", [1100, 900], presses("Set a price")),
  usage_narrow: usagePage("1", [420, 1500]),
  settings_diagnostics: settingsPage("Diagnostics"),
  settings_diagnostics_details: settingsPage("Diagnostics", [1100, 1650], presses("View diagnostics")),
  settings_diagnostics_more: settingsPage("Diagnostics", [1100, 1650], presses("View diagnostics"), scrolls(1500)),
  settings_diagnostics_end: settingsPage("Diagnostics", [1100, 1650], presses("View diagnostics"), scrolls(9000)),
  settings_providers: settingsPage("Providers"),
  settings_providers_more: settingsPage("Providers", [1100, 1650], scrolls(1300)),
  settings_providers_end: settingsPage("Providers", [1100, 1650], scrolls(9000)),
  settings_providers_narrow: settingsPage("Providers", [640, 1400]),
  settings_secrets: { ...settingsPage("Secrets"), env: { AGENT_FEATURE_FLAGS: "secret_providers" } },
  settings_tools: { ...settingsPage("Tools", [1100, 1650]), seed: tools },
  settings_tools_more: { ...settingsPage("Tools", [1100, 1650], scrolls(1500)), seed: tools },
  settings_tools_end: { ...settingsPage("Tools", [1100, 1650], scrolls(9000)), seed: tools },
  settings_tools_narrow: { ...settingsPage("Tools", [640, 1650]), seed: tools },
  settings_tools_server: { ...settingsPage("Tools", [1100, 900], scrolls(1500), presses("Add server")), seed: tools },
  projects: command("ade::ShowProjects"),
  projects_worktrees: command("ade::ShowProjects", {
    web: async (page) => {
      await scrolls(9000).web(page);
      await page.getByText("Worktrees and script approvals").click();
      await page.waitForTimeout(1_000);
    },
    gpui: [...scrolls(9000).gpui, 'click "label:Worktrees and script approvals"', "wait 1000"],
  }),
  add_project: command("ade::AddProject"),
  add_project_folder: command("ade::AddProject", {
    web: async (page) => {
      await page.keyboard.type("~/");
      await page.waitForTimeout(1_000);
    },
    gpui: ["type ~/", "wait 1000"],
  }),
  workflows_page: command("ade::OpenWorkflows"),
  workspace_picker: command("ade::ChooseWorkspace"),

  welcome_review: firstRun(CLAUDE, "wait 1500", "click 843 542", "wait 1500"),
  environment_picker: tailnet("ade::EnvironmentPicker"),
  handoff: tailnet("ade::Handoff"),
};

/** The scenes named, all by default. `name@20` is that scene with the interface's text at 20 px. */
export function chosen(names?: string): [string, Scene][] {
  if (!names) return Object.entries(SCENES);
  return names.split(",").map((full) => {
    const [name, size] = full.split("@");
    const scene = SCENES[name];
    if (!scene) throw new Error(`no scene ${name}`);
    return [full, size ? sized(Number(size), scene) : scene];
  });
}
