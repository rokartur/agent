// What moves in the whole app, on the homes of scenes.ts: `films.look.ts` films the page, `films-gpui.ts` the app.
import type { Page } from "@playwright/test";
import { SCENES, type Scene } from "./scenes";

type Act = (page: Page) => Promise<unknown>;
export type Film = { scene: Scene; ready?: Act; steps: Record<string, Act> };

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
const log = (page: Page) => page.getByRole("log", { name: "Thread" });

const on = (scene: string, steps: Film["steps"], ready?: Act): Film => ({ scene: { ...SCENES[scene]!, size: SCENES[scene]!.size ?? [1100, 780], web: undefined, gpui: undefined, area: undefined }, ready, steps });

export const FILMS: Record<string, Film> = {
  app_sidebar: on("thread", { close: key("Meta+b"), open: key("Meta+b") }),
  app_panel: on("thread", { menu: at(858, 26), close: key("Escape"), panel: button("Right panel"), shut: button("Right panel") }),
  app_palette: on("thread", { open: key("Meta+k"), typed: typed("set"), close: key("Escape") }),
  app_settings: on("thread", {
    open: key("Meta+Comma"),
    page: (page) => page.getByRole("navigation", { name: "Settings pages" }).getByRole("button", { name: "Appearance", exact: true }).click(),
    back: key("Escape"),
  }),
  app_usage: on("usage_cost", { open: key("Meta+u"), tokens: key("2") }),
  app_add: on("composer_idle", { open: button("Add files and more"), close: key("Escape") }),
  app_commands: on("composer_idle", { typed: typed("/"), more: typed("re"), gone: key("Escape") }, field),
  app_send: on("composer_idle", { typed: typed("Hello"), wraps: key("Shift+Enter") }, field),
  app_question: { ...on("composer_question", { digit: key("2"), next: key("Enter") }), ready: SCENES.composer_question!.web },
  app_rows: on("bar", { hover: over(120, 287), other: over(120, 407), menu: at(120, 287, { button: "right" }), close: key("Escape"), opens: at(120, 374), picks: key("ArrowDown") }),
  app_attention: on("bar", { sorts: button("Sort by attention"), scope: button("Project scope"), close: key("Escape") }, over(24, 776)),
  app_search: on("bar", { open: at(166, 26), typed: typed("page"), close: key("Escape") }),
  app_snooze: on("bar_undo", { menu: at(120, 374, { button: "right" }), leaves: (page) => page.keyboard.press("ArrowDown").then(() => page.keyboard.press("ArrowDown")).then(() => page.keyboard.press("Enter")) }),
  app_activity: on("thread_activity", { open: button(/^Notifications/), shown: button("Show activity") }),
  app_work: on("thread_work", {
    unfold: (page) => log(page).getByRole("button", { expanded: false }).first().click(),
    fold: (page) => log(page).getByRole("button", { expanded: true }).first().click(),
  }),
  app_find: on("thread_find", { open: key("Meta+f"), typed: typed("test"), close: key("Escape") }, (page) => log(page).click({ position: { x: 30, y: 8 } })),
};

/** The films named, all by default. */
export const chosenFilms = (names?: string) => Object.entries(FILMS).filter(([name]) => !names || names.split(",").includes(name));
