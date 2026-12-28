import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
// What moves in the whole app, on the homes of scenes.ts: `films.look.ts` films the page, `films-gpui.ts` the app.
import type { Page } from "@playwright/test";
import { seedIndex, seedSession } from "../e2e/app";
import { botsHere } from "./films-bots";
import { prompt, records, SCENES, session, turn, type Scene } from "./scenes";

type Act = (page: Page) => Promise<unknown>;
/** `still`: only the rest after each step, for what does not move. */
export type Film = { scene: Scene; ready?: Act; steps: Record<string, Act>; still?: boolean };

const button =
  (name: string | RegExp, nth = 0): Act =>
  (page) =>
    page.getByRole("button", { name, exact: true }).nth(nth).click();
const key =
  (keys: string): Act =>
  (page) =>
    page.keyboard.press(keys);
const at =
  (x: number, y: number, how: { button?: "right" } = {}): Act =>
  (page) =>
    page.mouse.click(x, y, how);
const over =
  (x: number, y: number): Act =>
  (page) =>
    page.mouse.move(x, y);
const field: Act = (page) => page.getByRole("textbox", { name: "Message", exact: true }).click();

const typed =
  (text: string): Act =>
  (page) =>
    page.keyboard.type(text);
const settings =
  (name: string): Act =>
  (page) =>
    page.getByRole("navigation", { name: "Settings pages" }).getByRole("button", { name, exact: true }).click();
const log = (page: Page) => page.getByRole("log", { name: "Thread" });

const on = (scene: string, steps: Film["steps"], ready?: Act): Film => ({ scene: { ...SCENES[scene]!, size: SCENES[scene]!.size ?? [1100, 780], web: undefined, gpui: undefined, area: undefined }, ready, steps });

/** A film whose steps can run the commands of `ids`, one after another on ctrl-alt-a, ctrl-alt-b and so on. */
const run = (nth: number): Act => key(`Control+Alt+Key${"ABCDEFGH"[nth]}`);
const bound = (scene: string, ids: string[], steps: Film["steps"], ready?: Act): Film => {
  const film = on(scene, steps, ready);
  const { seed } = film.scene;
  film.scene.seed = async (home) => {
    await seed(home);
    mkdirSync(join(home, ".agents", "app"), { recursive: true });
    writeFileSync(join(home, ".agents", "app", "keybindings.json"), JSON.stringify(Object.fromEntries(ids.map((id, nth) => [id, `ctrl-alt-${"abcdefgh"[nth]}`]))));
  };
  return film;
};

/** What the web loads on its first show is shown once before the film. */
const warm =
  (acts: Act[], ready?: Act): Act =>
  async (page) => {
    if (ready) await ready(page);
    for (const act of acts) {
      await act(page);
      await page.waitForTimeout(1500);
    }
  };

/** The ring of the focus on `times` controls, one after another. */
const walk = (scene: string, times: number, ready?: Act): Film => ({
  ...on(scene, Object.fromEntries(Array.from({ length: times }, (_, nth) => [`t${nth}`, key("Tab")])), ready),
  still: true,
});

export const FILMS: Record<string, Film> = {
  walk_thread: walk("thread", 70),
  walk_bar: walk("bar", 60),
  walk_settings: walk("thread", 70, key("Meta+Comma")),
  walk_composer: walk("composer_idle", 30, field),
  walk_details: { ...bound("thread", ["ade::ThreadDetails"], walk("thread", 60).steps, run(0)), still: true },
  walk_usage: walk("usage_cost", 40, key("Meta+u")),
  walk_review: walk("thread", 60, button("Right panel")),
  app_jump: bound("bar", ["ade::JumpPalette"], { open: run(0), typed: typed("page"), none: typed("zz"), cleared: key("Escape"), down: key("ArrowDown"), close: key("Escape") }),
  app_quick: bound("thread", ["ade::QuickOpen"], { open: run(0), typed: typed("main"), close: key("Escape") }),
  app_lines: bound("thread", ["ade::SearchFiles"], { open: run(0), typed: typed("return"), close: key("Escape") }),
  app_terminal: bound("thread", ["terminal::ToggleTerminal", "terminal::Split"], { open: run(0), split: run(1), close: run(0) }),
  app_browser: bound("thread", ["ade::OpenBrowser", "ade::CloseTab"], { open: run(0), close: run(1) }, warm([run(0), run(1)])),
  app_projects: bound("thread", ["ade::ShowProjects"], { open: run(0), close: key("Escape") }, warm([run(0), key("Escape")])),
  app_project: bound("thread", ["ade::AddProject"], { open: run(0), typed: typed("~/"), close: key("Escape") }, warm([run(0), key("Escape")])),
  app_shortcuts: bound("thread", ["ade::ShowShortcuts"], { open: run(0), close: key("Escape") }),
  app_max: bound("thread", ["ade::MaximizePanel", "ade::SplitRight", "ade::SplitDown"], { max: run(0), back: run(0), right: run(1), down: run(2) }),
  app_tabs: bound("thread", ["ade::ShowFiles", "ade::ShowHistory", "ade::PreviousTab", "ade::CloseTab"], { files: run(0), history: run(1), previous: run(2), close: run(3) }),
  app_threads: bound("bar", ["ade::NextThread", "ade::PinThread", "ade::SettleThread", "ade::UndoThreadChange"], { next: run(0), pin: run(1), settle: run(2), undo: run(3) }, at(120, 374)),
  app_scroll: bound("thread", ["thread::ScrollToTop", "thread::ScrollToBottom", "ade::PreviousTurn"], { top: run(0), bottom: run(1), turn: run(2) }),
  app_pickers: bound("composer_idle", ["ade::PickModel", "ade::PickEffort", "ade::PickBranch"], { model: run(0), closes: key("Escape"), effort: run(1), shut: key("Escape"), branch: run(2), gone: key("Escape") }, warm([run(2), key("Escape")])),
  app_details: bound("thread", ["ade::ThreadDetails", "ade::SideChat"], { open: run(0), close: key("Escape"), chat: run(1) }),
  app_pages: bound("thread", ["ade::ScheduledTasks", "ade::ShowIssues", "ade::ShowPullRequests", "ade::OpenWorkflows"], { schedules: run(0), issues: run(1), pulls: run(2), workflows: run(3) }, warm([run(0), run(1), run(2), run(3), key("Escape")])),
  app_rename: on("bar", { opens: key("F2"), typed: typed("New name"), done: key("Enter") }, at(120, 374)),
  app_sidebar: on("thread", { close: key("Meta+b"), open: key("Meta+b") }),
  app_panel: on("thread", { menu: at(858, 26), close: key("Escape"), panel: button("Right panel"), shut: button("Right panel") }),
  app_palette: on("thread", { open: key("Meta+k"), typed: typed("set"), close: key("Escape") }),
  app_settings: on("thread", {
    open: key("Meta+Comma"),
    page: settings("Appearance"),
    back: key("Escape"),
  }, warm([key("Meta+Comma"), settings("Appearance"), settings("General"), key("Escape")])),
  app_usage: on("usage_cost", { open: key("Meta+u"), tokens: key("2") }, warm([key("Meta+u"), key("Escape")])),
  app_add: on("composer_idle", { open: button("Add files and more"), close: key("Escape") }),
  app_commands: on("composer_idle", { typed: typed("/"), more: typed("re"), gone: key("Escape") }, field),
  app_send: on("composer_idle", { typed: typed("Hello"), wraps: key("Shift+Enter") }, field),
  app_question: { ...on("composer_question", { digit: key("2"), next: key("Enter") }), scene: { ...SCENES.composer_question!, size: [1100, 780], web: undefined, gpui: undefined, area: undefined }, ready: SCENES.composer_question!.web },
  app_rows: on("bar", { hover: over(120, 287), other: over(120, 407), menu: at(120, 287, { button: "right" }), close: key("Escape"), opens: at(120, 374), picks: key("ArrowDown") }),
  app_attention: on("bar", { sorts: button("Sort by attention"), scope: button("Project scope"), close: key("Escape") }, over(24, 776)),
  app_search: on("bar", { open: at(166, 26), typed: typed("page"), close: key("Escape") }),
  app_snooze: on("bar_undo", { menu: at(120, 374, { button: "right" }), leaves: (page) => page.keyboard.press("ArrowDown").then(() => page.keyboard.press("ArrowDown")).then(() => page.keyboard.press("Enter")) }),
  app_activity: on("thread_activity", { open: button(/^Notifications/), shown: button("Show activity") }, warm([button(/^Notifications/), key("Escape")])),
  app_work: on("thread_work", {
    unfold: (page) => log(page).getByRole("button", { name: /^Worked for/ }).first().click(),
    calls: (page) => log(page).getByRole("button", { name: /tool calls/ }).first().click(),
    thought: (page) => log(page).getByRole("button", { name: /^Th(inking|ought)/ }).first().click(),
    fold: (page) => log(page).getByRole("button", { name: /^Worked for/ }).first().click(),
  }),
  app_find: on("thread_find", { open: key("Meta+f"), typed: typed("test"), close: key("Escape") }, (page) => log(page).click({ position: { x: 30, y: 8 } })),
  // A prompt of this agent that says "hold" goes on until it is stopped.
  app_sent: {
    scene: {
      size: [1100, 780],
      seed: (home) => {
        const command = [process.env.ADE_FAKE ?? process.env.ADE_APP!, "--fake-agent"];
        seedIndex(home, [session(home, "t", "Pears", 1, { command })]);
        seedSession(home, "t", records([prompt("Sort"), ...turn({ type: "agent_text", text: "Sorted." })]));
      },
      env: { ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" },
    },
    ready: async (page) => {
      await field(page);
      await page.keyboard.type("Hello");
    },
    steps: { sends: key("Enter"), typed: typed("hold"), holds: key("Enter"), queued: typed("then this"), queues: key("Enter"), stops: button("Stop") },
  },
  app_files: on("composer_files", { hover: (page) => page.getByRole("button", { name: /^Remove/ }).first().hover(), removes: (page) => page.getByRole("button", { name: /^Remove/ }).first().click(), last: (page) => page.getByRole("button", { name: /^Remove/ }).last().click() }),
  app_voice: { ...on("composer_idle", { starts: button("Start voice input"), ends: key("Escape") }), scene: { ...SCENES.composer_voice!, web: undefined, gpui: undefined } },
  app_welcome: on("welcome_ready", { next: at(843, 542) }),
  app_theme: on("thread", { dark: (page) => page.getByRole("radio", { name: "Dark" }).first().click(), light: (page) => page.getByRole("radio", { name: "Light" }).first().click() }, async (page) => {
    await page.keyboard.press("Meta+Comma");
    await page.waitForTimeout(800);
    await page.getByRole("navigation", { name: "Settings pages" }).getByRole("button", { name: "Appearance", exact: true }).click();
  }),
  app_tree: bound("thread", ["ade::ShowFiles"], { unfolds: (page) => page.getByRole("treeitem", { name: "src" }).first().click(), opens: (page) => page.getByRole("treeitem", { name: "main.ts" }).first().click(), folds: (page) => page.getByRole("treeitem", { name: "src" }).first().click() }, run(0)),
  app_review: bound("thread", ["ade::ReviewChanges"], { split: (page) => page.getByRole("button", { name: "Split" }).first().click(), fold: (page) => page.getByRole("button", { name: /^Collapse/ }).first().click(), accepts: button("Accept") }, run(0)),
  app_narrow: on("narrow", { opens: key("Meta+b"), shuts: key("Escape") }),
  app_card: on("bar", { shows: over(120, 407), rests: (page) => page.waitForTimeout(800), other: over(120, 287) }),
  app_filters: on("bar", { opens: button("Filters"), chooses: key("ArrowDown"), shuts: key("Escape"), folds: (page) => page.getByRole("button", { name: /^Launch/ }).first().click(), archived: button("Show archived") }, over(24, 776)),
  app_bots: { scene: botsHere, steps: { hover: (page) => page.getByRole("button", { name: /^otto/ }).first().hover(), opens: (page) => page.getByRole("button", { name: /^otto/ }).first().click(), folds: (page) => page.getByRole("button", { name: /^Discovery/ }).first().click(), adds: button("Add a bot or a conversation"), shuts: key("Escape") } },
};

/** The films named, all by default. */
export const chosenFilms = (names?: string) => Object.entries(FILMS).filter(([name]) => !names || names.split(",").includes(name));
