// The states both interfaces are shown in. `web` drives the web interface to it over CDP; `gpui` is lines for the kit's
// driver (docs/driver.md in rokartur/gpui-kit). Both start on the same home, at 1100×780 and 2x.
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { seedIndex, seedSession } from "../e2e/app";
import { tools, usage } from "./reports-home";

export type Scene = {
  seed: (home: string) => void;
  web?: (page: Page) => Promise<void>;
  gpui?: string[];
  size?: [width: number, height: number];
  /** What `localStorage` holds before the interface reads it. */
  storage?: Record<string, string>;
};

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

/** Two projects under git, the first with a change on a branch, and threads with a rich reply. */
export function work(home: string) {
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
  ]);
  seedSession(home, "t1", records([prompt("The answer is wrong. Fix it."), ...turn({ type: "agent_text", text: RICH })]));
  for (const id of ["t2", "t3", "t4"])
    seedSession(home, id, records([prompt(`Work on ${id}`), ...turn({ type: "agent_text", text: "Done." })]));
}

/** The thread after these lines of the driver, done in the web interface with the same pointer. */
const at = (...gpui: string[]): Scene => ({
  seed: work,
  gpui,
  web: async (page) => {
    for (const line of gpui) {
      const [what, x, y, ...more] = line.split(" ");
      if (what === "wait") await page.waitForTimeout(Number(x));
      if (what !== "click") continue;
      const button = more.includes("right") ? ("right" as const) : ("left" as const);
      await page.mouse.click(Number(x), Number(y), { button, clickCount: Number(more.find((part) => part.startsWith("count="))?.slice(6) ?? 1) });
      await page.waitForTimeout(300);
    }
  },
});

type Step = { web: (page: Page) => Promise<void>; gpui: string[] };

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
  gpui: ["key cmd-,", "wait 800", `click role:button label:"${section}" nth=0`, "wait 800", ...steps.flatMap((step) => [...step.gpui, "wait 500"])],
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

export const SCENES: Record<string, Scene> = {
  usage_access: usagePage(""),
  usage_cost: usagePage("1"),
  usage_tokens: usagePage("2"),
  usage_limits: usagePage("3"),
  usage_day: usagePage("1", [1100, 1500], presses("Day")),
  usage_session: usagePage("1", [1100, 1500], presses("Session")),
  usage_prices: usagePage("1", [1100, 900], presses("Set a price")),
  usage_narrow: usagePage("1", [420, 1500]),
  settings_diagnostics: settingsPage("Diagnostics"),
  settings_diagnostics_details: settingsPage("Diagnostics", [1100, 2400], presses("View diagnostics")),
  settings_providers: settingsPage("Providers"),
  settings_providers_narrow: settingsPage("Providers", [640, 1400]),
  settings_secrets: settingsPage("Secrets"),
  settings_tools: { ...settingsPage("Tools", [1100, 2600]), seed: tools },
  settings_tools_narrow: { ...settingsPage("Tools", [640, 2600]), seed: tools },
  settings_tools_server: { ...settingsPage("Tools", [1100, 900], presses("Add server")), seed: tools },
  settings_general: settingsPage("General"),
  settings_appearance: settingsPage("Appearance"),
  settings_appearance_more: settingsPage("Appearance", [1100, 1400], scrolls(1100)),
  settings_appearance_end: settingsPage("Appearance", [1100, 1400], scrolls(9000)),
  settings_appearance_import: settingsPage("Appearance", [1100, 900], presses("Import theme…")),
  settings_appearance_editor: settingsPage("Appearance", [1100, 1400], presses("Customize…")),
  settings_appearance_narrow: settingsPage("Appearance", [640, 1400]),
  settings_chat: settingsPage("Chat"),
  settings_notifications: settingsPage("Notifications"),
  settings_keybindings: settingsPage("Keybindings"),
  settings_snapshots: settingsPage("SnapShots"),
  settings_mcp: settingsPage("MCP servers"),
  settings_archive: settingsPage("Archive"),
  settings_threads: settingsPage("Threads"),
  settings_projects: settingsPage("Projects"),
  settings_wake: settingsPage("Wake"),
  settings_worktree: settingsPage("Worktree"),
  settings_environment: settingsPage("Environment"),
  settings_labs: settingsPage("Labs"),
  settings_background: settingsPage("Background activity"),
  settings_about: settingsPage("About"),
  empty: { seed: () => {} },
  thread: { seed: work },
  // The window's own parts: what the areas draw in it is in their scenes.
  panel_menu: at("click 858 26"),
  tab_menu: at("click 716 26 right"),
  lane: at("click 1072 26", "click 558 26", "wait 500"),
  title: at("click 440 26 count=2"),
  narrow: { ...at(), size: [640, 700] },
  sheet: { ...at(), size: [900, 700] },
};
