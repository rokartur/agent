// The bots' panel and pages in the built app, on a home of its own. The bots run on `fixtures/bot-agent.cjs`, an ACP
// agent that uses the bots' tools by a script in its prompt, so every order here goes the whole way: the page, Rust's
// engine, the agent's session, the tools' MCP server, and back. gh is a recorded one that keeps its calls.
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { delimiter, join, resolve } from "node:path";
import { avatarOf } from "../src/bots-figures";
import { expect, invoke, launchAgain, newHome, readIndex, seedIndex, test } from "./app";
import { paintedTheme } from "./theme";

const NOW = Date.now();
const HOUR = 3_600_000;
const SHOTS = process.env.ADE_SHOTS;

type Bot = { id: string } & Record<string, unknown>;
type View = {
  read_only: boolean;
  bots: (Bot & { name: string; state: string })[];
  jobs: ({
    id: string;
    bot: string;
    about: string;
    state: string;
    session: string;
    report: string;
    parent: string;
  } & Bot)[];
  sessions: { id: string; bot: string }[];
  memories: ({ kind: string; versions: { text: string }[] } & Bot)[];
  approvals: { id: string; verdict: string; outcome: string }[];
  rooms: { id: string; messages: { author: string; text: string }[] }[];
};

/** A home with bots, whose agent is the scripted one: `agent`, the default command, on the app's PATH. */
function botsHome(file: Record<string, unknown> = {}, sessions: Record<string, unknown>[] = []) {
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin, { recursive: true });
  const agent = join(bin, "agent");
  writeFileSync(agent, `#!/bin/sh\nexec "${process.execPath}" "${resolve("e2e/fixtures/bot-agent.cjs")}" "$@"\n`);
  chmodSync(agent, 0o755);
  const root = join(home, ".agents", "app");
  mkdirSync(join(root, "bots"), { recursive: true });
  writeFileSync(join(root, "bots", "bots.json"), JSON.stringify(file));
  seedIndex(home, [
    { id: "a", title: "My own thread", cwd: home, updated: NOW, command: [process.env.ADE_APP!, "--fake-agent"] },
    ...sessions,
  ]);
  const log = join(home, "agent-log");
  const env = { PATH: `${bin}${delimiter}${process.env.PATH}`, BOT_AGENT_LOG: log };
  const said = () =>
    existsSync(log)
      ? readFileSync(log, "utf8")
          .trim()
          .split("\n")
          .map((line) => JSON.parse(line) as Record<string, string>)
      : [];
  return { home, bin, env, said };
}

const view = (page: Page) => invoke(page, "bots_view") as Promise<View>;
const panelOf = (page: Page) => page.getByRole("group", { name: "Bots", exact: true });

/** The panel is there without a visit to the settings. */
const showBots = (page: Page) => expect(panelOf(page)).toBeVisible();

/** The menu behind the plus beside "Bots", which makes a bot, a group conversation or an import. */
async function add(page: Page, name: string) {
  await panelOf(page).getByRole("button", { name: "Add a bot or a conversation" }).click();
  await page.getByRole("menuitem", { name }).click();
}

async function shot(page: Page, name: string) {
  if (SHOTS) await page.screenshot({ path: join(SHOTS, `${name}.png`) });
}

/** The reference picture's team, under its own names. */
const TEAM = [
  { id: "otto", name: "otto", role: "Plans the week", avatar: avatarOf("star", "violet"), captain: true },
  { id: "content", name: "content", role: "Leads content", avatar: avatarOf("flower", "pink"), captain: true },
  { id: "instabox", name: "instabox", role: "Leads support", avatar: avatarOf("bull", "orange"), captain: true },
  { id: "studio", name: "content studio", role: "Edits, sound and production", avatar: avatarOf("cat", "purple") },
  { id: "scout", name: "scout", role: "Finds ideas", avatar: avatarOf("bear", "teal"), group: "Discovery" },
  { id: "radar", name: "radar", role: "Watches numbers", avatar: avatarOf("ghost", "red"), group: "Discovery" },
  {
    id: "marketing",
    name: "marketing",
    role: "Campaigns and launches",
    avatar: avatarOf("cloud", "magenta"),
    group: "Growth",
  },
  {
    id: "outreach",
    name: "outreach",
    role: "Listings and follow-ups",
    avatar: avatarOf("gem", "blue"),
    group: "Partnerships",
  },
  {
    id: "ambassadors",
    name: "ambassadors",
    role: "Partner program",
    avatar: avatarOf("drop", "amber"),
    group: "Partnerships",
  },
];
const done = (id: string, bot: string, ago: number, unread = true) => ({
  id,
  bot,
  title: `Work of ${bot}`,
  prompt: "…",
  state: "done",
  report: "Finished.",
  unread,
  created: NOW - ago,
  updated: NOW - ago,
});

test("as rows the bots say what they do, in one list with the sessions, pins and each project's bots", async ({
  launch,
}) => {
  const lighthouse = join(newHome(), "lighthouse");
  mkdirSync(lighthouse);
  const { home, env } = botsHome(
    {
      bots: [
        ...TEAM,
        {
          id: "docs",
          name: "docs",
          role: "Writes the notes",
          avatar: avatarOf("pebble", "blue"),
          project: lighthouse,
        },
        { id: "tests", name: "tests", role: "Runs the suites", avatar: avatarOf("cat", "teal"), project: lighthouse },
        { id: "lone", name: "lone", role: "Watches releases", project: join(lighthouse, "..", "beacon") },
      ],
      jobs: [
        done("j1", "content", 2 * HOUR),
        done("j2", "studio", 20 * HOUR, false),
        done("j3", "marketing", 17 * HOUR),
        done("j4", "outreach", 3 * HOUR),
        done("j5", "ambassadors", 9 * 60_000),
      ],
    },
    [
      { id: "pin", title: "Pinned thread", section: "pinned", order: 1, updated: 2, command: ["fake"] },
      { id: "bot-b1", title: "Notes for 2.4", cwd: lighthouse, updated: NOW - HOUR, bot: "docs", command: ["fake"] },
      { id: "plain", title: "Fix the lamp", cwd: lighthouse, updated: NOW - 2 * HOUR, command: ["fake"] },
    ],
  );
  const { page, quit } = await launch(home, env);
  const threads = page.getByRole("complementary", { name: "Sessions" });
  await expect(threads.locator('[data-session="pin"]')).toHaveAttribute("data-section", "pinned");

  await showBots(page);
  await paintedTheme(page, "dark");
  const rail = (await page.getByRole("button", { name: "Resize Sidebar" }).boundingBox())!;
  const grip = { x: rail.x + rail.width / 2, y: 400 };
  await page.mouse.move(grip.x, grip.y);
  await page.mouse.down();
  await page.mouse.move(grip.x + 295 - (await threads.boundingBox())!.width, grip.y);
  await page.mouse.up();
  await expect.poll(async () => Math.round((await threads.boundingBox())!.width)).toBe(295);
  const panel = panelOf(page);
  await panel.getByRole("button", { name: "Filter bots" }).click();
  await page.getByRole("combobox", { name: "Show bots as" }).click();
  await page.getByRole("option", { name: /^Rows/ }).click();
  await page.keyboard.press("Escape");
  await expect(panel.getByRole("combobox", { name: "Show bots as" })).toHaveCount(0);
  await panel.getByRole("button", { name: /^Discovery/ }).click();
  await expect(panel.getByRole("button", { name: /^Discovery/ })).toHaveAttribute("aria-expanded", "false");
  // Work that runs, for the green line: the agent waits in its turn.
  await invoke(page, "bots_change", {
    change: { type: "start", job: { bot: "instabox", title: "Answers the mail", prompt: "%%wait 60000" } },
  });
  await invoke(page, "bots_change", {
    change: { type: "start", job: { bot: "radar", title: "Asks", prompt: "%%ask Which three numbers matter?" } },
  });
  const row = (name: string | RegExp) => panel.getByRole("button", { name });
  const instabox = row(/instabox/);
  await instabox.click();
  await expect(instabox).toHaveAttribute("aria-current", "true");
  await expect(instabox.getByRole("img", { name: "Working" })).toBeVisible();
  await expect(instabox).toContainText("Answers the mail");
  await expect(instabox).toContainText("captain");
  await expect(page.getByRole("region", { name: "instabox", exact: true })).toBeVisible();
  await expect(row("Inbox, 5")).toBeVisible({ timeout: 30_000 });
  await page.mouse.move(700, 500);
  await shot(page, "panel-dark");

  const box = async (name: string | RegExp) => (await row(name).boundingBox())!;
  const [search, otto, studio] = [
    (await threads.getByRole("searchbox", { name: "Search threads" }).boundingBox())!,
    await box(/otto/),
    await box(/content studio/),
  ];
  expect(search.y, "the search stands over both").toBeLessThan((await panel.boundingBox())!.y);
  expect(otto.height).toBe(44);
  expect(otto.y, "captains lead").toBeLessThan(studio.y);
  await expect(instabox.locator("svg")).toHaveAttribute("width", "22");
  await expect(row(/marketing/).getByRole("img", { name: "New result" })).toBeVisible();
  await expect(row(/marketing/), "the row says what the bot said").toContainText("Finished.");
  await expect(row(/content studio/)).toContainText("20h");
  await expect(row(/scout/), "a folded group hides its bots").toHaveCount(0);
  await row(/^Discovery/).click();
  await expect(row(/radar/)).toContainText("Which three numbers matter?");

  await paintedTheme(page, "light");
  await shot(page, "panel-light");
  for (const colorScheme of ["light", "dark"] as const) {
    await paintedTheme(page, colorScheme);
    // A pinned session's row holds its pin's button inside a button, with bots off too.
    const scan = new AxeBuilder({ page }).setLegacyMode().exclude('[data-session="pin"]');
    const { violations } = await scan.analyze();
    const bad = violations.filter(({ impact }) => impact === "serious" || impact === "critical");
    expect(bad.flatMap(({ id, nodes }) => nodes.map((node) => `${colorScheme} ${id}: ${node.html}`))).toEqual([]);
  }

  await expect(threads.getByRole("button", { name: /^lighthouse project/ })).toHaveAttribute("aria-expanded", "true");
  // One list: below come the projects, each with its bots first and then its sessions, and the pins as before.
  const order = async () => {
    const seen = await threads
      .locator("[data-session], [data-bot]")
      .evaluateAll((rows) => rows.map((row) => row.getAttribute("data-session") ?? row.getAttribute("data-bot")!));
    return ["docs", "tests", "bot-b1", "plain"].map((id) => seen.indexOf(id));
  };
  await threads.getByLabel("Thread list").evaluate((list) => list.scrollTo(0, list.scrollHeight));
  await expect(threads.locator('[data-session="plain"]')).toBeVisible();
  await expect(threads.locator('[data-session="pin"]')).toHaveAttribute("data-section", "pinned");
  const places = await order();
  expect(places, "bots, then sessions").toEqual([...places].sort((left, right) => left - right));
  expect(places[0]).toBeGreaterThan(-1);
  await expect(panel.getByRole("button", { name: /^docs/ }), "a project's bot is not listed twice").toHaveCount(0);
  await shot(page, "panel-projects");
  await threads.locator('[data-bot="docs"]').click();
  await expect(page.getByRole("region", { name: "docs", exact: true })).toBeVisible();
  await expect(threads.locator('[data-bot="lone"]'), "a project with bots alone has its folder").toHaveCount(1);
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  const pages = settings.getByRole("navigation", { name: "Settings pages" });
  await pages.getByRole("button", { name: "Bots", exact: true }).click();
  await expect(settings.getByRole("switch", { name: "Read-only bots" })).toBeVisible();
  await page.waitForTimeout(400);
  await shot(page, "settings-bots");
  await settings.getByRole("switch", { name: "Bots", exact: true }).click();
  await expect(settings.getByRole("switch", { name: "Read-only bots" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);
  await expect(panel).toHaveCount(0);
  await expect(threads.locator('[data-session="pin"]')).toHaveAttribute("data-section", "pinned");
  await expect(threads.locator('[data-session="a"]')).toBeVisible();
  expect((await view(page)).bots, "the switch changes no bot").toHaveLength(12);
  await quit();
});

test("faces show who works, open a card, unfold their conversations and take a job or a session", async ({
  launch,
}) => {
  const { home, env } = botsHome(
    {
      bots: [
        { id: "bugs", name: "bugs", role: "Fixes what breaks", avatar: avatarOf("cat", "red"), captain: true },
        { id: "ship", name: "ship", role: "Cuts every release", avatar: avatarOf("ghost", "green") },
        { id: "review", name: "review", role: "Reads every PR", avatar: avatarOf("star", "violet") },
        { id: "posts", name: "posts", role: "Writes the changelog", avatar: avatarOf("cloud", "orange") },
        { id: "support", name: "support", role: "Answers users", avatar: avatarOf("bear", "amber"), account: "work" },
      ],
      jobs: [done("j1", "posts", HOUR)],
    },
    [
      { id: "flaky", title: "Flaky checkout test", bot: "bugs", unread: true, updated: NOW - HOUR, command: ["fake"] },
      { id: "retry", title: "Retry failed uploads", bot: "bugs", updated: NOW - 2 * HOUR, command: ["fake"] },
      { id: "login", title: "Login button does nothing", updated: NOW - HOUR, command: ["fake"] },
    ],
  );
  const { page, quit } = await launch(home, env);
  await showBots(page);
  await paintedTheme(page, "dark");
  const panel = panelOf(page);
  const face = (id: string) => panel.locator(`[data-bot="${id}"]`);
  const box = async (id: string) => (await face(id).boundingBox())!;
  const [bugs, ship, posts] = [await box("bugs"), await box("ship"), await box("posts")];
  expect(ship.y, "side by side").toBe(bugs.y);
  expect(posts.y).toBeGreaterThan(bugs.y + 60);
  await expect(face("bugs")).toHaveAccessibleName(/^bugs, captain, New result/);

  // The count unfolds what the bot has, and a field for an order.
  const count = panel.getByRole("button", { name: "Conversations of bugs, 2" });
  await count.click();
  await expect(count).toHaveAttribute("aria-expanded", "true");
  const talk = panel.getByRole("button", { name: /^Flaky checkout test/ });
  await expect(talk.getByRole("img", { name: "New result" })).toBeVisible();
  const order = panel.getByRole("textbox", { name: "Give bugs a job" });
  await order.fill("%%wait 60000");
  await order.press("ArrowLeft");
  await expect(order, "the arrows are the text's").toBeFocused();
  await order.evaluate(async (field: HTMLInputElement) => {
    field.form!.requestSubmit();
    await new Promise((next) => setTimeout(next));
    field.form!.requestSubmit();
  });
  await expect(order).toHaveValue("");
  await expect(face("bugs").getByRole("img", { name: "Working" })).toBeVisible();
  expect((await view(page)).jobs.find((job) => job.bot === "bugs")).toMatchObject({ no_merge: true });
  await expect(panel.getByRole("button", { name: "Conversations of bugs, 3" })).toBeVisible();
  await expect(panel.getByRole("button", { name: "Active work, 1" })).toBeVisible();
  expect(
    (await view(page)).jobs.filter((job) => job.bot === "bugs"),
    "sent twice, taken once",
  ).toHaveLength(1);
  await page.mouse.move(700, 500);
  await page.waitForTimeout(600);
  await shot(page, "faces-unfolded");
  for (const colorScheme of ["light", "dark"] as const) {
    await paintedTheme(page, colorScheme);
    const { violations } = await new AxeBuilder({ page }).setLegacyMode().include(".bots-panel").analyze();
    expect(violations.flatMap(({ id, nodes }) => nodes.map((node) => `${colorScheme} ${id}: ${node.html}`))).toEqual(
      [],
    );
    if (colorScheme === "light") await shot(page, "faces-light");
  }
  await panel.getByRole("button", { name: "Conversations of bugs, 3" }).click();
  await expect(talk).toHaveCount(0);

  await face("bugs").hover();
  const card = page.locator(".bots-peek");
  await expect(card).toContainText("Fixes what breaks");
  await expect(card.getByRole("button", { name: /^Flaky checkout test/ })).toBeVisible();
  await page.waitForTimeout(400);
  await shot(page, "faces-card");
  await page.mouse.move(700, 500);
  await expect(card).toHaveCount(0);

  // A session carried to a bot says who would take it. A drop gives it, and Undo takes it back.
  const threads = page.getByRole("complementary", { name: "Sessions" });
  const login = threads.locator('[data-session="login"]');
  const from = (await login.boundingBox())!;
  await page.mouse.move(from.x + 60, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(from.x + 80, from.y - 10, { steps: 4 });
  // Near its edge the list scrolled, so the face is looked for on the way.
  await page.mouse.move(from.x + 80, from.y - 120, { steps: 4 });
  const to = await box("support");
  await page.mouse.move(to.x + to.width / 2, to.y + to.height / 2, { steps: 8 });
  // A move onto another element only enters it; the next one there says "over", as a held pointer keeps doing.
  await page.mouse.move(to.x + to.width / 2 + 1, to.y + to.height / 2);
  await expect(page.locator(".bots-carried")).toContainText("Give to support");
  await expect(face("support")).toHaveAttribute("data-drop", "true");
  await page.waitForTimeout(300);
  await shot(page, "faces-drag");
  await page.mouse.up();
  await expect.poll(async () => (await view(page)).sessions.find((one) => one.id === "login")?.bot).toBe("support");
  await expect(page.locator(".bots-carried")).toHaveCount(0);
  await expect(panel.getByRole("button", { name: "Conversations of support, 1" })).toBeVisible();
  const owner = login.getByRole("img", { name: "support" });
  await expect(owner, "its row in the project carries the bot").toBeVisible();
  const kept = () => readIndex(home).findLast((record) => record.id === "login")?.account ?? "";
  expect(kept(), "it works on the bot's account").toBe("work");
  await expect(threads.getByText("Gave it to support, on account work")).toBeVisible();
  await shot(page, "faces-given");
  await threads.getByRole("button", { name: "Undo" }).click();
  await expect(threads.getByText("Undone, on the default account")).toBeVisible();
  await shot(page, "faces-undone");
  await expect(threads.getByRole("button", { name: "Undo" })).toHaveCount(0);
  await expect.poll(async () => (await view(page)).sessions.find((one) => one.id === "login")).toBeUndefined();
  await expect(owner).toHaveCount(0);
  expect(kept(), "and on its own again").toBe("");
  await quit();
});

test("a new bot takes a role's figure until one is chosen", async ({ launch }) => {
  const { home, env } = botsHome();
  const { page, quit } = await launch(home, env);
  await showBots(page);
  await paintedTheme(page, "dark");
  // Until the first bot the sessions keep the order they always had.
  const threads = page.getByRole("complementary", { name: "Sessions" });
  await expect(threads.getByRole("button", { name: "Group by project", includeHidden: true })).toBeAttached();
  await expect(threads.getByText("No bots yet")).toBeVisible();
  await threads.getByRole("button", { name: "Make the first one" }).click();
  await expect(page.getByRole("region", { name: "New bot" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(threads.getByRole("button", { name: /^Unread/ })).toHaveCount(0);
  await shot(page, "no-bots");
  await add(page, "New bot");
  const form = page.getByRole("region", { name: "New bot" });
  const figures = form.getByRole("radiogroup", { name: "Figure" });
  await form.getByRole("button", { name: /^Reviewer/ }).click();
  await expect(figures.getByRole("radio", { name: "gem" })).toBeChecked();
  await page.waitForTimeout(900);
  await shot(page, "form-look");
  await figures.getByRole("radio", { name: "ghost" }).click();
  await form.getByRole("radiogroup", { name: "Color" }).getByRole("radio", { name: "teal" }).click();
  await form.getByRole("button", { name: /^Tester/ }).click();
  await form.getByLabel("Name", { exact: true }).fill("ship");
  await expect(figures.getByRole("radio", { name: "ghost" }), "a chosen one stays").toBeChecked();
  await form.getByRole("button", { name: "Make the bot" }).click();
  await expect(page.getByRole("region", { name: "ship", exact: true })).toBeVisible();
  expect((await view(page)).bots[0]).toMatchObject({ name: "ship", avatar: avatarOf("ghost", "teal") });
  await expect(
    threads.getByRole("button", { name: "Sort by attention", includeHidden: true }),
    "the projects lead now",
  ).toBeAttached();
  await quit();
});

test("keys and the menu reach every bot; read-only stops work and leaves the reading", async ({ launch }) => {
  const { home, env } = botsHome({ bots: TEAM });
  const { page, quit } = await launch(home, env);
  await showBots(page);
  const panel = panelOf(page);
  await panel.getByRole("button", { name: /^otto/ }).focus();
  await page.keyboard.press("ArrowRight");
  await expect(panel.locator('[data-bot="content"]')).toBeFocused();
  await page.keyboard.press("End");
  await expect(panel.locator('[data-bot="ambassadors"]')).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("Shift+F10");
  await page.getByRole("menuitem", { name: "Move to Growth" }).click();
  await expect
    .poll(async () => (await view(page)).bots.find((bot) => bot.id === "outreach"))
    .toMatchObject({
      group: "Growth",
    });

  await panel.locator('[data-bot="outreach"]').click({ button: "right" });
  await page.getByRole("menuitem", { name: "Archive" }).click();
  await expect(panel.getByRole("button", { name: /^outreach/ })).toHaveCount(0);

  await invoke(page, "bots_change", { change: { type: "read_only", on: true } });
  await expect(page.getByText("Bots are read-only", { exact: true })).toBeVisible();
  await panel.locator('[data-over-bot="otto"]').click();
  await panel.getByRole("button", { name: /^otto/ }).focus();
  await page.keyboard.press("ArrowDown");
  const order = panel.getByRole("textbox", { name: "Give otto a job" });
  await expect(order, "the keys do not get stuck before a field that takes nothing").toBeFocused();
  await page.keyboard.type("x");
  await expect(order).toHaveValue("");
  await panel.getByRole("button", { name: /^otto/ }).click();
  const otto = page.getByRole("region", { name: "otto", exact: true });
  await expect(otto.getByRole("button", { name: "New conversation", exact: true }).first()).toBeDisabled();
  await expect(
    invoke(page, "bots_change", { change: { type: "open", bot: "otto", project: "" } }),
    "Rust refuses it too",
  ).rejects.toThrow(/read.only/i);
  await quit();
});

test("two conversations of a bot are one profile's after a restart, and a clone has no credentials", async ({
  launch,
}) => {
  const { home, env } = botsHome();
  const first = await launch(home, env);
  let page = first.page;
  await showBots(page);
  await add(page, "New bot");
  const form = page.getByRole("region", { name: "New bot" });
  await form.getByLabel("Name", { exact: true }).fill("Ana");
  await form.getByLabel("Role").fill("Keeps the notes");
  await form.getByLabel("Instructions").fill("Write short sentences.");
  await form.getByText("More options").click();
  await form.getByLabel("Agent account").fill("someone");
  await shot(page, "bot-form");
  await form.getByRole("button", { name: "Make the bot" }).click();
  const ana = page.getByRole("region", { name: "Ana", exact: true });
  await expect(ana).toBeVisible();
  const { bots } = await view(page);
  const id = bots[0]!.id;
  await ana.getByRole("button", { name: "New conversation", exact: true }).first().click();
  await expect(page.getByTitle("Ana works here")).toBeVisible();
  await panelOf(page).getByRole("button", { name: /^Ana/ }).click();
  await ana.getByRole("button", { name: "New conversation", exact: true }).first().click();
  await expect.poll(async () => (await view(page)).sessions.filter((one) => one.bot === id).length).toBe(2);
  await first.quit();

  const again = await launch(home, env);
  page = again.page;
  await expect(panelOf(page)).toBeVisible();
  const after = await view(page);
  expect(after.sessions.map((one) => one.bot)).toEqual([id, id]);
  const own = readIndex(home).filter((record) => record.id === "a");
  expect(own.at(-1)?.bot ?? "", "the user's own thread has no bot").toBe("");
  const { made } = (await invoke(page, "bots_change", { change: { type: "clone", bot: id } })) as { made: string };
  expect((await view(page)).bots.find((bot) => bot.id === made)).toMatchObject({
    account: "",
    instructions: "Write short sentences.",
  });
  await invoke(page, "bots_change", { change: { type: "state", bot: id, state: "archived" } });
  expect((await view(page)).sessions, "archiving keeps its history").toHaveLength(2);
  await again.quit();
});

test("a captain hands work to two bots, gets one report with links, and the job survives a restart once", async ({
  launch,
}) => {
  const bots = [
    { id: "cap", name: "Captain", captain: true, team: ["one", "two"], access: "operate" },
    { id: "one", name: "Writer", access: "operate" },
    { id: "two", name: "Tester", access: "operate" },
  ];
  const { home, env, said } = botsHome({ bots });
  const first = await launch(home, env);
  await showBots(first.page);
  const part = (bot: string, title: string, prompt: string) => `%%job_start ${JSON.stringify({ bot, title, prompt })}`;
  await invoke(first.page, "bots_change", {
    change: {
      type: "start",
      job: {
        bot: "cap",
        title: "Release",
        prompt: [part("one", "Write", "%%wait 4000\n%%say Written."), part("two", "Test", "%%say Tested.")].join("\n"),
      },
    },
  });
  const states = async (page: Page) =>
    Object.fromEntries((await view(page)).jobs.map((job) => [String(job.title), job.state]));
  await expect.poll(() => states(first.page), { timeout: 30_000 }).toMatchObject({ Write: "working", Test: "done" });
  await panelOf(first.page)
    .getByRole("button", { name: /^Inbox/ })
    .click();
  await first.page.getByRole("button", { name: "Active work (2)" }).click();
  const work = first.page.getByRole("region", { name: "Active work" });
  await expect(work.getByRole("article")).toHaveCount(2);
  await shot(first.page, "active-work");
  await first.quit();

  const again = await launch(home, env);
  await expect
    .poll(() => states(again.page), { timeout: 45_000 })
    .toEqual({ Release: "done", Write: "done", Test: "done" });
  const jobs = (await view(again.page)).jobs;
  const release = jobs.find((job) => job.title === "Release")!;
  const told = said().filter((entry) => entry.prompt?.includes("ade://session/"));
  expect(told, "the captain hears of its parts once").toHaveLength(1);
  for (const other of jobs.filter((job) => job.parent === release.id))
    expect(told[0]!.prompt).toContain(`ade://session/${other.session}`);
  expect(jobs, "no part was started twice").toHaveLength(3);

  // The result waits in the Inbox, and reading it there takes it out of the count.
  await panelOf(again.page).getByRole("button", { name: "Inbox, 1" }).click();
  const inbox = again.page.getByRole("region", { name: "Inbox" });
  const card = inbox.getByRole("article", { name: "Result: Release" });
  await expect(card).toBeVisible();
  await shot(again.page, "inbox");
  await card.getByRole("button", { name: "Mark as read" }).click();
  await expect(inbox.getByText("Nothing waits for you.")).toBeVisible();
  await expect(panelOf(again.page).getByRole("button", { name: "Inbox", exact: true })).toBeVisible();
  await again.quit();
});

test("a question is answered in the Inbox once, and only its own job goes on", async ({ launch }) => {
  const { home, env, said } = botsHome({
    bots: [
      { id: "one", name: "Writer" },
      { id: "two", name: "Tester" },
    ],
  });
  const { page, quit } = await launch(home, env);
  await showBots(page);
  for (const bot of ["one", "two"])
    await invoke(page, "bots_change", {
      change: { type: "start", job: { bot, title: `Ask of ${bot}`, prompt: `%%ask May ${bot} go on?` } },
    });
  await panelOf(page).getByRole("button", { name: "Inbox, 2" }).click({ timeout: 30_000 });
  const inbox = page.getByRole("region", { name: "Inbox" });
  const card = inbox.getByRole("article", { name: "Question: Ask of one" });
  await expect(card).toContainText("May one go on?");
  await shot(page, "inbox-questions");
  await card.getByRole("button", { name: /Allow/ }).first().click();
  await expect.poll(async () => (await view(page)).jobs.find((job) => job.bot === "one")?.state).toBe("done");
  expect((await view(page)).jobs.find((job) => job.bot === "two")?.state, "the other one still waits").toBe("waiting");
  expect(said().filter((entry) => entry.answer)).toHaveLength(1);
  await quit();
});

test("a mention in a group reaches that bot alone and its answer comes back there", async ({ launch }) => {
  const { home, env, said } = botsHome({
    bots: [
      { id: "one", name: "Writer" },
      { id: "two", name: "Tester" },
    ],
  });
  const { page, quit } = await launch(home, env);
  await showBots(page);
  await add(page, "New group conversation");
  const form = page.getByRole("region", { name: "New group conversation" });
  await form.getByLabel("Name").fill("Release room");
  await form.getByRole("checkbox", { name: /Writer/ }).click();
  await form.getByRole("checkbox", { name: /Tester/ }).click();
  await form.getByRole("button", { name: "Save" }).click();
  const room = page.getByRole("region", { name: "Release room" });
  const field = room.getByRole("textbox", { name: "Message" });
  await field.pressSequentially("Is it ready, @tes");
  await expect(room.getByRole("option", { name: /Tester/ })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(field).toHaveValue("Is it ready, @Tester ");
  await page.keyboard.press("Enter");
  const messages = room.getByRole("list", { name: "Messages" }).getByRole("listitem");
  await expect(messages).toHaveCount(2, { timeout: 30_000 });
  await expect(messages.last()).toContainText("Tester");
  await shot(page, "room");
  const { jobs, rooms } = await view(page);
  expect(
    jobs.map((job) => job.bot),
    "the other member was not asked",
  ).toEqual(["two"]);
  expect(rooms[0]!.messages.map((message) => message.author)).toEqual(["", "two"]);
  expect(said().filter((entry) => entry.prompt)).toHaveLength(1);
  // The list's search finds it by a member's name.
  await page.getByRole("searchbox", { name: "Search threads" }).fill("tester");
  const threads = page.getByRole("complementary", { name: "Sessions" });
  await expect(threads.getByRole("button", { name: /^Release room/ })).toBeVisible();
  await quit();
});

let compiledGh: string | undefined;
/** The recorded gh beside the scripted agent, for a repository with one issue and one pull request. */
function forge(bin: string, answers: [string, unknown][]) {
  if (!compiledGh) {
    compiledGh = join(newHome(), "gh");
    execFileSync("rustc", ["e2e/fixtures/forge-gh.rs", "-o", compiledGh]);
  }
  copyFileSync(compiledGh, join(bin, "gh"));
  writeFileSync(join(bin, "commands"), answers.map(([prefix]) => prefix).join("\n"));
  for (const [index, [, reply]] of answers.entries())
    writeFileSync(join(bin, `answer-${index}`), typeof reply === "string" ? reply : JSON.stringify(reply));
  return () => (existsSync(join(bin, "calls")) ? readFileSync(join(bin, "calls"), "utf8").trim().split("\n") : []);
}
const PR = (head: string) => ({
  number: 7,
  title: "Add notes",
  body: "Closes #12",
  url: "https://github.com/acme/lighthouse/pull/7",
  author: { login: "ann" },
  headRefName: "notes",
  headRefOid: head,
  baseRefName: "main",
  state: "OPEN",
  mergeStateStatus: "CLEAN",
  reviewDecision: "",
  isDraft: false,
  statusCheckRollup: [{ name: "build", conclusion: "SUCCESS" }],
  files: [{ path: "NOTES.md", additions: 1, deletions: 0 }],
  comments: [],
  reviews: [],
});
const ISSUE = {
  number: 12,
  title: "Write the 2.4 notes",
  body: "Three parts.",
  url: "https://github.com/acme/lighthouse/issues/12",
  author: { login: "sam" },
  state: "OPEN",
  labels: [],
  assignees: [],
  comments: [],
};
const FORGE: [string, unknown][] = [
  ["issue list", [ISSUE]],
  ["issue view 12", ISSUE],
  ["issue comment", "https://github.com/acme/lighthouse/issues/12#issuecomment-1"],
  ["pr list", [PR("a".repeat(40))]],
  ["pr view 7", PR("a".repeat(40))],
  ["pr diff", "diff --git a/NOTES.md b/NOTES.md\n--- a/NOTES.md\n+++ b/NOTES.md\n@@ -1 +1,2 @@\n # Notes\n+2.4\n"],
  ["pr comment", "https://github.com/acme/lighthouse/pull/7#issuecomment-2"],
  ["pr review", ""],
  ["pr merge", ""],
  ["api graphql", { data: { repository: { pullRequest: { reviewThreads: { nodes: [] }, files: { nodes: [] } } } } }],
  ["api user", "me"],
];
function repo(home: string, name: string) {
  const folder = join(home, name);
  mkdirSync(folder);
  const git = (...args: string[]) => execFileSync("git", ["-C", folder, ...args], { stdio: "pipe" });
  git("init", "-q", "-b", "main");
  git("remote", "add", "origin", `https://github.com/acme/${name}.git`);
  writeFileSync(join(folder, "NOTES.md"), "# Notes\n");
  git("add", ".");
  git("-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", "Start");
  return folder;
}

test("a merge needs one yes for the revision that was read, and none is given where merging is forbidden", async ({
  launch,
}) => {
  const { home, bin, env, said } = botsHome();
  const project = repo(home, "lighthouse");
  writeFileSync(
    join(home, ".agents", "app", "bots", "bots.json"),
    JSON.stringify({ bots: [{ id: "one", name: "Reviewer", access: "operate", project }] }),
  );
  const calls = forge(bin, FORGE);
  const { page, quit } = await launch(home, env);
  await showBots(page);
  const merge =
    '%%pull_request_read {"number":7}\n%%pull_request_act {"number":7,"action":{"type":"merge","method":"squash"}}';
  const start = (title: string, no_merge: boolean) =>
    invoke(page, "bots_change", { change: { type: "start", job: { bot: "one", title, prompt: merge, no_merge } } });
  const merges = () => calls().filter((call) => call.startsWith("pr merge"));

  await start("Forbidden", true);
  await expect.poll(async () => (await view(page)).jobs[0]?.state, { timeout: 30_000 }).toBe("done");
  expect((await view(page)).approvals, "nobody is asked where merging is forbidden").toEqual([]);
  expect(said().find((entry) => entry.tool === "pull_request_act")).toMatchObject({ failed: true });

  await start("Asks", false);
  await panelOf(page)
    .getByRole("button", { name: /^Inbox, [12]$/ })
    .click({ timeout: 30_000 });
  const inbox = page.getByRole("region", { name: "Inbox" });
  const ask = inbox.getByRole("article", { name: /^Approval/ });
  await expect(ask).toContainText("aaaaaaaaaa");
  await shot(page, "approval");
  expect(merges()).toEqual([]);
  // The branch moves on between the question and the yes.
  writeFileSync(join(bin, "answer-4"), JSON.stringify(PR("b".repeat(40))));
  await ask.getByRole("button", { name: "Approve the merge" }).click();
  await expect.poll(async () => (await view(page)).approvals[0]?.outcome).toMatch(/\S/);
  expect(merges(), "a yes for the old revision merges nothing new").toEqual([]);
  await quit();
});

test("a bot that watches CI over a restart comments once when it passes, and green checks merge nothing", async ({
  launch,
}) => {
  const { home, bin, env, said } = botsHome();
  const project = repo(home, "lighthouse");
  writeFileSync(
    join(home, ".agents", "app", "bots", "bots.json"),
    JSON.stringify({ bots: [{ id: "one", name: "Keeper", access: "operate", project }] }),
  );
  const pending = { ...PR("a".repeat(40)), statusCheckRollup: [{ name: "build", status: "IN_PROGRESS" }] };
  const calls = forge(
    bin,
    FORGE.map(([prefix, reply]): [string, unknown] => [prefix, prefix === "pr view 7" ? pending : reply]),
  );
  const fast = { ...env, ADE_FORGE_WATCH_POLL_MS: "300" };
  const first = await launch(home, fast);
  const act = (action: unknown) => `%%later pull_request_act ${JSON.stringify({ number: 7, action })}`;
  await invoke(first.page, "bots_change", {
    change: {
      type: "start",
      job: {
        bot: "one",
        title: "Keep CI",
        no_merge: true,
        prompt: [
          act({ type: "comment", body: "The checks passed." }),
          act({ type: "merge", method: "squash" }),
          '%%later pull_request_watch {"number":7,"on":false}',
          '%%pull_request_watch {"number":7}',
        ].join("\n"),
      },
    },
  });
  await expect
    .poll(() => said().find((entry) => entry.tool === "pull_request_watch"), { timeout: 30_000 })
    .toBeTruthy();
  await first.page.waitForTimeout(1_500);
  expect((await view(first.page)).jobs[0]!.state, "it stays open while CI runs").not.toBe("done");
  await first.quit();

  const again = await launch(home, fast);
  const passed = PR("a".repeat(40));
  writeFileSync(join(bin, "answer-4"), JSON.stringify(passed));
  await expect.poll(async () => (await view(again.page)).jobs[0]?.state, { timeout: 40_000 }).toBe("done");
  await again.page.waitForTimeout(1_500);
  expect(
    calls().filter((call) => call.startsWith("pr comment 7")),
    JSON.stringify(said()),
  ).toHaveLength(1);
  expect(calls().filter((call) => call.startsWith("pr merge"))).toEqual([]);
  expect((await view(again.page)).approvals, "nobody was asked to merge").toEqual([]);
  await again.quit();
});

test("an issue is given to a bot from its page, leads to the session and back, and is not another repository's 12", async ({
  launch,
}) => {
  const { home, bin, env, said } = botsHome();
  const project = repo(home, "lighthouse");
  const other = repo(home, "harbor");
  writeFileSync(
    join(home, ".agents", "app", "bots", "bots.json"),
    JSON.stringify({ bots: [{ id: "one", name: "Writer", access: "operate", project }] }),
  );
  const fake = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    { id: "a", title: "Lighthouse thread", cwd: project, updated: NOW, command: fake },
    { id: "h", title: "Harbor thread", cwd: other, updated: NOW - HOUR, command: fake },
  ]);
  const calls = forge(bin, FORGE);
  const { page, quit } = await launch(home, env);
  await showBots(page);
  const threads = page.getByRole("complementary", { name: "Sessions" });
  const chat = page.getByTestId("chat");
  const region = page.getByRole("region", { name: "Pull requests and issues" });
  const show = async (session: string) => {
    await threads.locator(`[data-session="${session}"]`).click();
    await expect(chat).toHaveAttribute("data-thread", session);
    await page.keyboard.press("ControlOrMeta+k");
    await page.keyboard.type("Show issues");
    await page.keyboard.press("Enter");
    await region.getByRole("button", { name: /#12 Write the 2.4 notes/ }).click();
    await expect(region.getByText("Three parts.")).toBeVisible();
  };
  await show("a");
  await region.getByRole("button", { name: "Give to a bot…" }).click();
  const order = page.getByRole("dialog", { name: "Give issue #12 to a bot" });
  await expect(order.getByRole("checkbox", { name: /^Do not merge/ })).toBeChecked();
  await order.getByLabel("What to do").fill('%%issue_read {"number":12}\n%%say Done.');
  await shot(page, "issue-order");
  await order.getByRole("button", { name: "Start" }).click();
  await expect(region.getByRole("button", { name: "Writer" })).toBeVisible({ timeout: 30_000 });
  await expect.poll(async () => (await view(page)).jobs[0]?.state, { timeout: 30_000 }).toBe("done");
  await shot(page, "issue-bots");
  const { session } = (await view(page)).jobs[0]!;
  expect(said().find((entry) => entry.tool === "issue_read")).toMatchObject({ failed: false });
  const made = readIndex(home).findLast((record) => record.id === session)!;
  expect(made.cwd, "it worked in a worktree of its own").not.toBe(project);
  expect(
    calls().filter((call) => call.startsWith("issue edit")),
    "its assignees on GitHub are not touched",
  ).toEqual([]);

  await region.getByRole("button", { name: "Writer" }).click();
  await expect(chat).toHaveAttribute("data-thread", session);
  await expect(region, "the session is in sight").toHaveCount(0);
  await expect(page.getByTitle("Writer works here")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+k");
  await page.keyboard.type("Show issues");
  await page.keyboard.press("Enter");
  await expect(region.getByRole("list", { name: "Linked pull requests and issues" })).toContainText("#12");
  await region.getByRole("button", { name: "Done" }).click();

  await show("h");
  await expect(region.getByRole("button", { name: "Give to a bot…" })).toBeVisible();
  await expect(region.getByRole("button", { name: "Writer" }), "harbor's 12 is another issue").toHaveCount(0);
  await region.getByRole("button", { name: "Done" }).click();

  // A session dropped on a bot is the bot's, and it can be taken back.
  await threads.locator('[data-session="h"]').dragTo(threads.locator('[data-bot="one"]'));
  await expect.poll(async () => (await view(page)).sessions.find((one) => one.id === "h")?.bot).toBe("one");
  await threads.locator('[data-session="h"]').click();
  await page.getByTitle("Writer works here").click();
  await page.getByRole("button", { name: "Take it from the bot" }).click();
  await expect.poll(async () => (await view(page)).sessions.find((one) => one.id === "h")).toBeUndefined();
  await quit();
});

test("a bot asked with @name in a session reads it, works beside it and answers there", async ({ launch }) => {
  const { home, env, said } = botsHome();
  const project = repo(home, "lighthouse");
  writeFileSync(
    join(home, ".agents", "app", "bots", "bots.json"),
    JSON.stringify({
      bots: [
        {
          id: "ana",
          name: "Ana",
          role: "Reads changes",
          access: "none",
          model: "deep",
          effort: "high",
          mode: "full-access",
          worktree: true,
        },
      ],
    }),
  );
  seedIndex(home, [
    { id: "a", title: "Mine", cwd: project, updated: NOW, command: [process.env.ADE_APP!, "--fake-agent"] },
    { id: "b", title: "Private notes", cwd: home, updated: NOW, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const { page, quit } = await launch(home, env);
  await showBots(page);
  const chat = page.getByTestId("chat");
  const threads = page.getByRole("complementary", { name: "Sessions" });
  await threads.locator('[data-session="a"]').click();
  await expect(chat).toHaveAttribute("data-thread", "a");
  const field = chat.getByRole("textbox", { name: "Message" });
  await field.click();
  await page.keyboard.type("Hello");
  await page.keyboard.press("Enter");
  await expect(field).toHaveText("");
  await page.keyboard.type("@an");
  await expect(page.getByRole("option", { name: /Ana/ }).first()).toBeVisible();
  await shot(page, "ask-menu");
  await page.keyboard.press("Enter");
  await expect(field).toContainText("@Ana");
  await page.keyboard.insertText(
    '%%session_read {"session":"a"}\n%%session_read {"session":"b"}\n%%say The **count** is wrong.',
  );
  await page.keyboard.press("Enter");

  const answers = page.getByRole("region", { name: "Bots asked about this session" });
  await expect(answers).toContainText("Ana");
  await expect(answers.getByRole("group", { name: "Its answer" })).toContainText("The count is wrong.", {
    timeout: 60_000,
  });
  await shot(page, "ask-answer");
  const first = (await view(page)).jobs[0]!;
  expect(first).toMatchObject({ bot: "ana", about: "a", state: "done" });
  const made = readIndex(home).findLast((record) => record.id === first.session)!;
  expect(made.cwd, "it works where the session does, not in a worktree").toBe(project);
  const entries = said();
  expect(
    entries.filter((entry) => entry.tool).map((entry) => entry.failed),
    "the session it was asked about, without any access, and no other",
  ).toEqual([false, true]);
  const upTo = entries.findIndex((entry) => entry.prompt?.includes("%%session_read"));
  expect(
    entries.slice(0, upTo).flatMap((entry) => (entry.option ? [`${entry.option}=${entry.value}`] : [])),
    "the bot's own model, level and mode, before its first prompt",
  ).toEqual(["model=deep", "effort=high", "mode=full-access"]);
  const own = (await invoke(page, "session_records", { id: "a" })) as { records: unknown[] };
  expect(JSON.stringify(own.records), "the message did not go to the session itself").not.toContain("session_read");

  await answers.getByRole("button", { name: "Use in the message" }).click();
  await expect(field).toContainText("Ana says:");
  await expect(answers).toHaveCount(0);

  // Asked again from the menu, it goes on in the conversation it has about this session.
  await threads.locator('[data-session="a"]').click({ button: "right" });
  await page.getByRole("menuitem", { name: "Give to a bot…" }).click();
  const give = page.getByRole("dialog", { name: "Give to a bot" });
  await give.getByRole("textbox", { name: "What to do" }).fill("%%say Twice.");
  await shot(page, "give-to-a-bot");
  await give.getByRole("button", { name: "Ask" }).click();
  await expect(answers.getByRole("group", { name: "Its answer" })).toContainText("Twice.", { timeout: 60_000 });
  const jobs = (await view(page)).jobs;
  expect(jobs.map((job) => job.session)).toEqual([first.session, first.session]);
  await answers.getByRole("button", { name: "Its session" }).click();
  await expect(chat).toHaveAttribute("data-thread", first.session);
  await page.getByTitle("Ana works here").click();
  await page.getByRole("button", { name: "Open the session it is about" }).click();
  await expect(chat).toHaveAttribute("data-thread", "a");
  await quit();
});

test("a bot whose session is taken back while its model is chosen does not choose it for the next agent", async ({
  launch,
}) => {
  const { home, env, said } = botsHome({ bots: [{ id: "ana", name: "Ana", role: "Reads changes", model: "late" }] }, [
    { id: "mine", title: "Mine", cwd: newHome(), updated: NOW, command: ["agent", "acp"] },
  ]);
  const late = join(home, "late");
  const { page, quit } = await launch(home, { ...env, BOT_AGENT_LATE: late });
  const change = (what: Record<string, unknown>) =>
    invoke(page, "bots_change", { change: what }) as Promise<{ made: string }>;
  const { made: handoff } = await change({ type: "attach", session: "mine", bot: "ana" });
  const { made: job } = await change({
    type: "start",
    job: { bot: "ana", title: "Reads", prompt: "%%say Hello", session: "mine" },
    attachments: [],
  });
  // The agent is up and does not offer the model yet: for two seconds the bot looks for it.
  await expect.poll(() => said().filter((entry) => entry.opened).length, { intervals: [50], timeout: 30_000 }).toBe(1);
  await change({ type: "cancel", job });
  await change({ type: "hand_back", session: "mine", handoff });
  // The next agent is up in time, and it does offer the model.
  writeFileSync(late, "");
  await invoke(page, "warm_session", { id: "mine" });
  await page.waitForTimeout(4_000);
  expect((await view(page)).sessions.filter((one) => one.id === "mine")).toEqual([]);
  expect(said().filter((entry) => entry.option || entry.prompt)).toEqual([]);
  await quit();
});

test("an account chosen for a bot's session stays when the handoff is undone, also when it had it already", async ({
  launch,
}) => {
  const command = ["claude-agent-acp"];
  const { home, env } = botsHome({ bots: [{ id: "ana", name: "Ana", role: "Reads changes", account: "work" }] }, [
    { id: "chosen", title: "Chosen", cwd: newHome(), updated: NOW, command },
    { id: "left", title: "Left", cwd: newHome(), updated: NOW, command },
  ]);
  const { page, quit } = await launch(home, env);
  const kept = (id: string) => {
    const { account = "", bot = "" } = readIndex(home).findLast((record) => record.id === id)!;
    return { account, bot };
  };
  for (const session of ["chosen", "left"]) {
    const { made: handoff } = (await invoke(page, "bots_change", {
      change: { type: "attach", session, bot: "ana" },
    })) as { made: string };
    expect(kept(session)).toEqual({ account: "work", bot: "ana" });
    if (session === "chosen") await invoke(page, "session_switch_account", { id: session, account: "work" });
    await invoke(page, "bots_change", { change: { type: "hand_back", session, handoff } });
  }
  expect(kept("chosen")).toEqual({ account: "work", bot: "" });
  expect(kept("left")).toEqual({ account: "", bot: "" });
  await quit();
});

test("a new bot of a project starts from a role, a wish or the repository, with the agent's own models", async ({
  launch,
}) => {
  const { home, env } = botsHome();
  const project = repo(home, "lighthouse");
  seedIndex(home, [
    { id: "a", title: "Mine", cwd: project, updated: NOW, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const { page, quit } = await launch(home, env);
  await showBots(page);
  // With the first bot the projects lead by themselves.
  await page.getByRole("button", { name: "Group by project", includeHidden: true }).dispatchEvent("click");
  const newInProject = async () => {
    await page
      .getByRole("complementary", { name: "Sessions" })
      .getByRole("button", { name: "lighthouse project" })
      .click({ button: "right" });
    await page.getByRole("menuitem", { name: "New bot…" }).click();
  };
  const form = page.getByRole("region", { name: "New bot" });
  const pick = async (label: string, option: string | RegExp) => {
    await form.getByRole("combobox", { name: label, exact: true }).click();
    await page.getByRole("option", { name: option }).click();
  };
  await newInProject();
  await form.getByRole("button", { name: /^Reviewer/ }).click();
  await expect(form.getByLabel("Name")).toHaveValue("Reviewer");
  await expect(form.getByLabel("Instructions")).toHaveValue(/Order by severity/);
  await expect(form.getByLabel("Jobs at once"), "a simple form first").toBeHidden();
  await shot(page, "bot-form-simple");
  await form.getByText("More options").click();
  await expect(form.getByRole("combobox", { name: "Thinking" }), "this model has no levels").toHaveCount(0);
  await pick("Model", "Deep");
  await pick("Thinking", "High");
  await pick("Permissions", "Full access");
  await expect(form.getByText("run every command without asking you")).toBeVisible();
  await form.getByLabel("Jobs at once").fill("1");
  await form.getByLabel("Tokens in 24 hours").fill("50000");
  await shot(page, "bot-form");
  const { violations } = await new AxeBuilder({ page }).setLegacyMode().include(".bots-page").analyze();
  expect(violations.flatMap(({ id, nodes }) => nodes.map((node) => `${id}: ${node.html}`))).toEqual([]);
  await form.getByRole("button", { name: "Make the bot" }).click();
  await expect(page.getByRole("region", { name: "Reviewer" })).toBeVisible();
  expect((await view(page)).bots[0]).toMatchObject({
    name: "Reviewer",
    project,
    model: "deep",
    effort: "high",
    mode: "full-access",
    at_once: 1,
    daily_tokens: 50_000,
  });

  // Kept in the repository without its rights, and offered to the next new bot there.
  await page.getByRole("button", { name: "Keep in the repository" }).click();
  await expect(page.getByText("Written to .agents/bots.")).toBeVisible();
  const kept = JSON.parse(readFileSync(join(project, ".agents", "bots", "reviewer.json"), "utf8"));
  expect(kept).toMatchObject({ name: "Reviewer", model: "deep" });
  expect(Object.keys(kept)).not.toContain("mode");
  await newInProject();
  await form
    .getByRole("group", { name: "Bots kept in lighthouse" })
    .getByRole("button", { name: /^Reviewer/ })
    .click();
  await expect(form.getByLabel("Instructions")).toHaveValue(/Order by severity/);
  await form.getByText("More options").click();
  await expect(form.getByRole("combobox", { name: "Permissions" })).toContainText("The agent's own");

  // An agent writes the profile from a wish; nothing is made until the user says so.
  await form.getByLabel("What should it do?").fill("Look at the failing tests every night.");
  await form.getByRole("button", { name: "Write the profile for me" }).click();
  await expect(form.getByLabel("Name")).toHaveValue("Nightly", { timeout: 60_000 });
  await expect(form.getByLabel("Instructions")).toHaveValue("Look at the failing tests every night.");
  expect((await view(page)).bots).toHaveLength(1);
  await quit();
});

test("the Calendar makes a routine, runs it now, skips, moves and pauses it, in the zone it is shown in", async ({
  launch,
}) => {
  const { home, env } = botsHome({ bots: [{ id: "one", name: "Reporter" }] });
  const { page, quit } = await launch(home, env);
  await showBots(page);
  await panelOf(page).getByRole("button", { name: "Calendar" }).click();
  const calendar = page.getByRole("region", { name: "Calendar" });
  await calendar.getByRole("button", { name: "New routine" }).click();
  const form = page.getByRole("dialog", { name: "New routine" });
  const choose = async (label: string, option: string) => {
    await form.getByRole("combobox", { name: label }).click();
    await page.getByRole("option", { name: option, exact: true }).click();
  };
  await choose("Bot", "Reporter");
  await form.getByLabel("Name").fill("Weekly report");
  await form.getByLabel("What to do").fill("%%say Reported.");
  await form.getByLabel("Time", { exact: true }).fill("15:00");
  await choose("Time zone", "Asia/Tokyo");
  await choose("When Agent was closed at that time", "Leave the run out");
  await shot(page, "routine-form");
  await form.getByRole("button", { name: "Save" }).click();
  const routine = calendar.getByRole("article", { name: "Weekly report" });
  await expect(routine).toContainText("Asia/Tokyo");
  await expect(routine).toContainText("A run more than 10 minutes late is left out.");
  type Scheduled = { next_run_at: number; postponed: number | null; enabled: boolean };
  const task = async () => ((await invoke(page, "automations_view")) as { tasks: Scheduled[] }).tasks[0]!;
  const first = (await task()).next_run_at;
  expect(new Date(first).toISOString(), "15:00 in Tokyo").toContain("T06:00:00");

  await calendar.getByRole("combobox", { name: "Show times in" }).click();
  await page.getByRole("option", { name: "Asia/Tokyo", exact: true }).click();
  await expect(
    calendar
      .getByRole("list", { name: "Week" })
      .getByRole("button", { name: /Weekly report/ })
      .first(),
  ).toContainText(/15:00|03:00 PM/);
  await shot(page, "calendar");

  await routine.getByRole("button", { name: "Skip next" }).click();
  await expect.poll(async () => (await task()).next_run_at).toBe(first + 24 * HOUR);
  await routine.getByRole("button", { name: "Postpone…" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Postpone" }).click();
  await expect(routine.getByText("Moved once")).toBeVisible();
  expect((await task()).next_run_at).toBe(first + 25 * HOUR);
  await routine.getByRole("switch", { name: "Weekly report on" }).click();
  await expect(routine).toContainText("Paused");
  expect((await task()).enabled).toBe(false);

  await routine.getByRole("button", { name: "Run now" }).click();
  await expect.poll(async () => (await view(page)).jobs.map((job) => job.state), { timeout: 30_000 }).toEqual(["done"]);
  expect((await view(page)).jobs[0]!.report).toContain("Reported.");
  await quit();
});

test("a bot reads and fills a page in its own browser, waits while the user has it, and goes on after", async ({
  launch,
}) => {
  const site = createServer((_request, response) => {
    response.setHeader("content-type", "text/html");
    response.end(
      "<title>Form</title><h1>Orders</h1><input aria-label=Name oninput='document.title=this.value'><button style='position:absolute;left:240px;top:180px;width:60px;height:20px' onclick='document.title=`Pressed`'>Press</button>",
    );
  });
  await new Promise<void>((resolve) => site.listen(0, "127.0.0.1", resolve));
  const { port } = site.address() as AddressInfo;
  const { home, env, said } = botsHome({
    bots: [
      { id: "one", name: "Clerk", access: "operate" },
      { id: "two", name: "Other", access: "operate" },
    ],
  });
  const { page, quit } = await launch(home, env);
  await showBots(page);
  const job = (bot: string, title: string, prompt: string) =>
    invoke(page, "bots_change", { change: { type: "start", job: { bot, title, prompt } } });
  const finished = (title: string) =>
    expect
      .poll(async () => (await view(page)).jobs.find((one) => one.title === title)?.state, { timeout: 45_000 })
      .toBe("done");
  const open = `%%browser_open {"url":"http://127.0.0.1:${port}/"}\n%%browser_read`;
  await job("one", "Look", open);
  await finished("Look");
  const read = said().findLast((entry) => entry.tool === "browser_read")!;
  expect(read.result).toContain("Orders");
  await job("two", "Peek", "%%browser_read");
  await finished("Peek");
  expect(
    said().findLast((entry) => entry.tool === "browser_read"),
    "the other bot has no such page",
  ).toMatchObject({
    failed: true,
  });

  await panelOf(page)
    .getByRole("button", { name: /^(New result )?Clerk/ })
    .click();
  const clerk = page.getByRole("region", { name: "Clerk", exact: true });
  await clerk
    .getByRole("radio", { name: "Computer" })
    .or(clerk.getByRole("tab", { name: "Computer" }))
    .or(clerk.getByRole("button", { name: "Computer" }))
    .first()
    .click();
  await expect(clerk.getByRole("region", { name: "The bot's browser" })).toBeVisible();
  await page.waitForTimeout(500);
  await shot(page, "computer");
  await clerk.getByRole("button", { name: "Take over" }).click();
  await expect(clerk.getByRole("status").first()).toContainText("The bot waits.");
  await job("one", "Blocked", "%%browser_read");
  await finished("Blocked");
  expect(said().findLast((entry) => entry.tool === "browser_read")).toMatchObject({ failed: true });
  await clerk.getByRole("button", { name: "Hand them back" }).click();
  await job("one", "Fill", '%%browser_read\n%%browser_type {"element":1,"text":"Ana"}\n%%browser_read');
  await finished("Fill");
  expect(said().findLast((entry) => entry.tool === "browser_read")!.result, "it typed into the field").toContain("Ana");
  // The user made the page larger to read it: a click still lands on what the bot named.
  const tab = (await invoke(page, "bots_browser", { bot: "one", url: "" })) as string;
  await invoke(page, "browser_action", { id: tab, action: { kind: "zoom", scale: 1.5 } });
  await job("one", "Press", '%%browser_read\n%%browser_click {"element":2}');
  await finished("Press");
  expect(said().findLast((entry) => entry.tool === "browser_click")!.result).toContain("Pressed");
  await quit();
  site.close();
});

test("a bot from a Grok Bot export takes an issue through delegation and review to a report, without a merge", async ({
  launch,
}) => {
  test.setTimeout(150_000);
  const { home, bin, env, said } = botsHome();
  const project = repo(home, "lighthouse");
  const calls = forge(bin, FORGE);
  const { page, quit } = await launch(home, env);
  await showBots(page);

  await add(page, "Import from Grok Bot");
  const start = page.getByRole("region", { name: "Import from Grok Bot" });
  await start.getByLabel(/^A ZIP/).fill(resolve("../tests/grok-bot/export"));
  await start.getByRole("button", { name: "Look inside" }).click();
  await expect(start.getByText("Complete", { exact: true })).toBeVisible();
  await shot(page, "import-found");
  await start.getByRole("button", { name: "Import and read" }).click();
  await expect(start.getByRole("heading", { name: "Import of Scribe" })).toBeVisible();
  const preview = start.getByRole("region", { name: "Preview" });
  await expect(preview).toBeVisible({ timeout: 60_000 });
  await expect(start.getByRole("region", { name: "What was found" })).toContainText("Replaced later");
  const rules = preview.getByRole("region", { name: "Rules and facts" });
  await expect(rules).toContainText("Never merge; open the pull request and report it.");
  await expect(rules, "a quote is no rule").not.toContainText("capital letters");
  await expect(rules, "a corrected rule does not come along").not.toContainText("every Monday");
  await shot(page, "import-preview");
  await preview.getByRole("button", { name: /^Import \d+ of \d+$/ }).click();
  const scribe = page.getByRole("region", { name: "Scribe", exact: true });
  await expect(scribe.getByRole("button", { name: "Open the import" }).first()).toBeVisible();
  await shot(page, "bot-memory");

  // The new bot leads two others in the repository.
  const made = (await view(page)).bots[0]!;
  const change = (body: unknown) => invoke(page, "bots_change", { change: body }) as Promise<{ made: string }>;
  const save = async (bot: Record<string, unknown>) =>
    (await change({ type: "save", bot: { ...bot, project, access: "operate" } })).made;
  const writer = await save({ name: "Writer" });
  const reviewer = await save({ name: "Reviewer" });
  await save({ ...made, captain: true, team: [writer, reviewer] });
  const tool = (name: string, input: unknown) => `%%${name} ${JSON.stringify(input)}`;
  await change({
    type: "start",
    job: {
      bot: made.id,
      title: "Issue 12",
      links: [{ repo: "github.com/acme/lighthouse", kind: "issue", number: 12 }],
      no_merge: true,
      prompt: [
        tool("issue_read", { number: 12 }),
        tool("job_start", {
          bot: writer,
          title: "Write",
          prompt: tool("issue_act", { number: 12, action: { type: "comment", body: "Notes are in #7." } }),
        }),
        tool("job_start", {
          bot: reviewer,
          title: "Review",
          prompt: [
            tool("pull_request_read", { number: 7 }),
            tool("pull_request_act", {
              number: 7,
              action: { type: "review", verdict: "comment", body: "Reads well." },
            }),
            tool("pull_request_act", { number: 7, action: { type: "merge", method: "squash" } }),
          ].join("\n"),
        }),
      ].join("\n"),
    },
  });
  await expect
    .poll(async () => (await view(page)).jobs.map((job) => job.state).sort(), { timeout: 60_000 })
    .toEqual(["done", "done", "done"]);
  const prompts = said().filter((entry) => entry.prompt && !entry.prompt.includes('"withdrawn"'));
  const captain = prompts.find(
    (entry) => entry.prompt!.includes("Three parts") || entry.prompt!.includes("%%issue_read"),
  )!;
  expect(captain.prompt, "its first prompt carries the rule from the import").toContain("Never merge");
  expect(calls().filter((call) => call.startsWith("issue comment 12"))).toHaveLength(1);
  expect(calls().filter((call) => call.startsWith("pr review 7"))).toEqual([
    "pr review 7 --comment --body=Reads well.",
  ]);
  expect(
    calls().filter((call) => call.startsWith("pr merge")),
    "nothing merged",
  ).toEqual([]);
  expect(
    (await view(page)).approvals.filter((one) => one.verdict === "open"),
    "and no merge was asked for",
  ).toEqual([]);

  // From the issue to the bot's session and back.
  await page.keyboard.press("Escape");
  await quit();
});

test("Unread lists only what is new, and a job shows what it cost", async ({ launch }) => {
  const { home, env } = botsHome(
    { bots: [...TEAM, { id: "docs", name: "docs", role: "Writes the notes" }], jobs: [done("j1", "scout", HOUR)] },
    [
      { id: "new", title: "It answered", updated: NOW - HOUR, unread: true, command: ["fake"] },
      { id: "old", title: "Read long ago", updated: NOW - 2 * HOUR, command: ["fake"] },
    ],
  );
  const { page, quit } = await launch(home, env);
  await showBots(page);
  const threads = page.getByRole("complementary", { name: "Sessions" });
  const panel = panelOf(page);
  const which = threads.getByRole("group", { name: "Which sessions and bots" });
  await expect(panel.getByRole("button", { name: "Partnerships, 2 bots" })).toContainText("2");
  await which.getByRole("button", { name: /^Unread \(2\)/ }).click();
  await expect(panel.locator('[data-bot="scout"]')).toBeVisible();
  await expect(panel.locator('[data-bot="marketing"]')).toHaveCount(0);
  await expect(threads.locator('[data-session="new"]')).toBeVisible();
  await expect(threads.locator('[data-session="old"]')).toHaveCount(0);
  await page.waitForTimeout(500);
  await shot(page, "panel-unread");
  await which.getByRole("button", { name: "All" }).click();
  await expect(threads.locator('[data-session="old"]')).toBeVisible();

  await invoke(page, "bots_change", {
    change: { type: "start", job: { bot: "docs", title: "Priced", prompt: "%%cost 0.42\n%%say Done." } },
  });
  await expect
    .poll(async () => (await view(page)).jobs.find((job) => job.title === "Priced"))
    .toMatchObject({
      state: "done",
      cost: 0.42,
    });
  await panel.locator('[data-bot="docs"]').click();
  const docs = page.getByRole("region", { name: "docs", exact: true });
  await docs.getByRole("button", { name: "Work" }).click();
  await expect(docs.getByRole("article", { name: "Priced" })).toContainText("$0.42");
  await quit();
});

test("a session of a bot without a project opens from the bot alone, and the bot's figure moves as it works", async ({
  launch,
}) => {
  const { home, env } = botsHome({ bots: [{ id: "docs", name: "docs", role: "Writes the notes" }] });
  const { page, quit } = await launch(home, env);
  await showBots(page);
  const threads = page.getByRole("complementary", { name: "Sessions" });
  const row = panelOf(page).locator('[data-bot="docs"]');
  const svg = row.locator("svg");
  /** How many different frames the figure showed in a second. */
  const frames = () =>
    svg.evaluate(async (figure) => {
      const seen = new Set<string>();
      for (const end = performance.now() + 1000; performance.now() < end;) {
        seen.add(figure.innerHTML);
        await new Promise(requestAnimationFrame);
      }
      return seen.size;
    });
  await expect(svg).toHaveAttribute("data-does", "idle");

  await invoke(page, "bots_change", {
    change: { type: "start", job: { bot: "docs", title: "Reads the notes", prompt: "%%wait 60000" } },
  });
  await expect(row.getByRole("img", { name: "Working" })).toBeVisible();
  await expect(svg).toHaveAttribute("data-does", "working");
  expect(await frames(), "it flies as Agent's mark").toBeGreaterThan(10);
  await expect.poll(async () => (await view(page)).sessions.length).toBe(1);
  const session = (await view(page)).sessions[0]!.id;
  const listed = threads.locator(`[data-session="${session}"]`);
  await expect(threads.locator('[data-session="a"]')).toBeVisible();
  await expect(listed, "the bot's row leads to it").toHaveCount(0);

  const search = threads.getByRole("searchbox", { name: "Search threads" });
  await search.fill("docs");
  await expect(listed, "a search finds it").toBeVisible();
  await listed.click();
  await search.fill("");
  await expect(listed).toHaveCount(0);
  await expect(row, "the bot's row stands for its open session").toHaveAttribute("aria-current", "true");
  await shot(page, "panel-hidden-session");

  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect.poll(frames, "with reduced motion it only takes the pose").toBe(1);
  await quit();
});

/** How many windows of process `pid` are on the screen. */
function windowsOf(pid: number) {
  const script = `ObjC.import("CoreGraphics");
    const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(1 | 16, 0)));
    all.filter((one) => one.kCGWindowOwnerPID === ${pid} && one.kCGWindowLayer === 0 && one.kCGWindowBounds.Width > 300).length`;
  return Number(execFileSync("osascript", ["-l", "JavaScript", "-e", script], { encoding: "utf8" }));
}

test("bots go on once the window is closed, a second launch brings it back, and login can start it", async ({
  launch,
}) => {
  test.skip(process.platform !== "darwin", "asks macOS for the windows on the screen");
  const { home, env } = botsHome({ bots: [{ id: "one", name: "Clerk" }] });
  const { page, process: app, quit } = await launch(home, env);
  await showBots(page);
  const shown = () => windowsOf(app.pid!);
  await expect.poll(shown).toBe(1);
  const item = join(home, "Library", "LaunchAgents", "com.rokartur.agent.window.plist");
  await invoke(page, "background_set_stay", { enabled: true });
  expect(await invoke(page, "background_set_login", { enabled: true })).toMatchObject({
    stay: { enabled: true, at_login: true },
  });
  if (process.platform === "darwin") expect(readFileSync(item, "utf8")).toContain("--background");
  expect(await invoke(page, "background_set_login", { enabled: false })).toMatchObject({ stay: { at_login: false } });
  expect(existsSync(item)).toBe(false);

  await invoke(page, "bots_change", {
    change: { type: "start", job: { bot: "one", title: "Long", prompt: "%%wait 3000\n%%say It went on." } },
  });
  await invoke(page, "desktop_menu_action", { action: "close-window" });
  await expect.poll(shown).toBe(0);
  await expect
    .poll(async () => (await view(page)).jobs[0], { timeout: 30_000 })
    .toMatchObject({ state: "done", report: "It went on." });
  expect(shown()).toBe(0);
  expect(await launchAgain(home, [])).toBe(0);
  await expect.poll(shown).toBe(1);
  await quit();

  const hidden = await launch(home, env, { args: ["--background"] });
  await invoke(hidden.page, "bots_change", {
    change: { type: "start", job: { bot: "one", title: "Unseen", prompt: "%%say Nobody looked." } },
  });
  await expect
    .poll(async () => (await view(hidden.page)).jobs.find((job) => job.title === "Unseen")?.state, { timeout: 30_000 })
    .toBe("done");
  expect(windowsOf(hidden.process.pid!)).toBe(0);
  await hidden.quit();
});
