// CMD-06, CHAT-66 and CHAT-69 to CHAT-72 on the packaged app, through the window itself: what is typed, selected,
// clicked and closed. `side-chat.e2e.ts` holds the same rules at the commands the page calls, and what each must do,
// and at which edges, is in `plans/ade-t3-evidence/side-chat.md`.
// - Every session's agent is the witness, the scripted ACP agent of `side-chat.e2e.ts`. It writes down the folder it
//   was started in, each prompt it was sent, the user's own words apart from what the window handed over with them,
//   and each picker it was set to. So a test reads what a fork or a side chat really started from. A spec cannot
//   import another spec: it is here too, word for word.
// - The window is 1440 px wide, where the panel stands beside the thread as on a desktop. Under 981 px it is a
//   sheet over the thread, and there is nothing beside it to look at.
import type { Locator, Page } from "@playwright/test";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Relations } from "../src/side-chat-bindings";
import { expect, invoke, newHome, readIndex, seedIndex, seedSession, test } from "./app";
import type { Launch } from "./app";

/** The folder under a test's home with the witness's script and what it was sent. It is not the app's. */
const WITNESS = "witness-agent";
const SUMMARY = "The witness's summary.";

// Plain CommonJS, run by the Node that runs Playwright, speaking ACP on stdio as far as `ade-core` asks. A prompt of
// `hold` is held until it is cancelled. A file `fail` beside the script makes every other prompt fail. A file
// `models`, a comma list read once as the process starts, gives it a model picker on the first of them.
const AGENT = String.raw`
const fs = require("node:fs");
const path = require("node:path");
const dir = process.argv[2];
const file = (name) => path.join(dir, name);
const note = (entry) => fs.appendFileSync(file("sent.jsonl"), JSON.stringify({ pid: process.pid, ...entry }) + "\n");
const send = (message) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
const offered = fs.existsSync(file("models")) ? fs.readFileSync(file("models"), "utf8").split(",").filter(Boolean) : [];
let model = offered[0] || "";
const pickers = () => {
  if (offered.length === 0) return [];
  const options = offered.map((value) => ({ value, name: value }));
  return [{ id: "model", name: "Model", category: "model", type: "select", currentValue: model, options }];
};
let held;

function prompt(id, { sessionId, prompt }) {
  const text = (handed) =>
    prompt
      .filter((block) => block.type === "text" && Boolean(block._meta && block._meta.adeContext) === handed)
      .map((block) => block.text)
      .join("\n");
  const own = text(false);
  note({ method: "session/prompt", session: sessionId, own, context: text(true) });
  if (own === "hold") {
    held = id;
    return;
  }
  if (fs.existsSync(file("fail"))) {
    return send({ id, error: { code: -32000, message: "The witness was told to fail." } });
  }
  const reply = own.startsWith("Summarize this conversation") ? ${JSON.stringify(SUMMARY)} : "Answer to: " + own;
  const update = { sessionUpdate: "agent_message_chunk", content: { type: "text", text: reply } };
  send({ method: "session/update", params: { sessionId, update } });
  send({ id, result: { stopReason: "end_turn" } });
}

function handle(message) {
  if (message.method === "session/cancel") {
    if (held !== undefined) send({ id: held, result: { stopReason: "cancelled" } });
    held = undefined;
    return;
  }
  // An answer, or another notification: nothing to say back.
  if (message.method === undefined || message.id === undefined) return;
  if (message.method === "initialize") {
    const agentInfo = { name: "witness", version: "1" };
    return send({ id: message.id, result: { protocolVersion: 1, agentCapabilities: {}, agentInfo } });
  }
  if (message.method === "session/new") {
    const sessionId = "witness-" + process.pid;
    note({ method: "session/new", session: sessionId, cwd: message.params.cwd });
    return send({ id: message.id, result: { sessionId, configOptions: pickers() } });
  }
  if (message.method === "session/set_config_option") {
    const { sessionId, configId, value } = message.params;
    if (configId === "model") model = value;
    note({ method: "session/set_config_option", session: sessionId, option: configId, value });
    return send({ id: message.id, result: { configOptions: pickers() } });
  }
  if (message.method === "session/prompt") return prompt(message.id, message.params);
  send({ id: message.id, result: {} });
}

let buffer = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  buffer += chunk;
  for (let end = buffer.indexOf("\n"); end >= 0; end = buffer.indexOf("\n")) {
    const line = buffer.slice(0, end).trim();
    buffer = buffer.slice(end + 1);
    if (line) handle(JSON.parse(line));
  }
});
process.stdin.on("end", () => process.exit(0));
`;

/** The witness as a session's command under `home`, offering `models` in its picker when there are any. */
function witness(home: string, models = "") {
  const dir = join(home, WITNESS);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "agent.cjs"), AGENT);
  if (models) writeFileSync(join(dir, "models"), models);
  return [process.execPath, join(dir, "agent.cjs"), dir];
}

const turn = (prompt: string, reply: string) => [
  { type: "user", text: prompt, attachments: [] },
  { type: "turn_start" },
  { type: "agent_text", text: reply },
  { type: "turn_end", stop_reason: "end_turn" },
];
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_700_000_000_000 + seq, event }));
const TWO_TURNS = records([...turn("first question", "first answer"), ...turn("second question", "second answer")]);

/** Session `s`, "Source", with two whole turns, in `cwd` on the witness; `more` sessions beside it. */
function seed(home: string, more: Record<string, unknown>[] = [], cwd = home) {
  const command = witness(home);
  seedIndex(home, [
    ...more.map((session) => ({ cwd, updated: 1, command, ...session })),
    { id: "s", title: "Source", cwd, updated: 2, command },
  ]);
  seedSession(home, "s", TWO_TURNS);
}

const latest = (home: string, id: string) =>
  readIndex(home)
    .filter((entry) => entry.id === id && entry.kind === undefined)
    .at(-1);
/** What the store holds of session `id`: its index records and whether it has a log. */
const traces = (home: string, id: string) => ({
  index: readIndex(home).filter((entry) => entry.id === id).length,
  log: existsSync(join(home, ".agents", "app", "sessions", `${id}.log`)),
});
const NONE = { index: 0, log: false };
/** The side chats the store holds of session `source`, or its forks. */
const branches = (home: string, side = true, source = "s") => [
  ...new Set(
    readIndex(home)
      .filter((entry) => entry.kind === undefined && entry.forked_from === source && (entry.side === true) === side)
      .map((entry) => String(entry.id)),
  ),
];
/** The side chat an action made of `source`: the one that was not there `before`. With `side` false, the fork. */
async function madeAfter(home: string, before: string[] = [], side = true, source = "s") {
  const made = () => branches(home, side, source).filter((id) => !before.includes(id));
  await expect.poll(made, { message: `one ${side ? "side chat" : "fork"} was made` }).toHaveLength(1);
  return made()[0]!;
}
const relations = (page: Page, id: string) => invoke(page, "branch_relations", { id }) as Promise<Relations>;

/** The head of a side chat's thread. A `header` inside a section is no landmark, so it is found by its label. */
const HEAD = 'header[aria-label="Side chat"]';
const row = (page: Page, id: string) => page.locator(`[data-session="${id}"]`);
const field = (thread: Locator) => thread.getByRole("textbox", { name: "Message" });
const lastPrompt = (thread: Locator) => thread.locator('[data-row="user"]').last();
const lastReply = (thread: Locator) => thread.locator('[data-row="text"]').last();

/** Types `text` into the thread's composer and sends it with Enter. */
async function send(thread: Locator, text: string) {
  await field(thread).fill(text);
  await field(thread).press("Enter");
}

/** The app on `home` in a desktop window, with session `s` open in the main view. */
async function open(launch: Launch, home: string) {
  const app = await launch(home);
  const { page } = app;
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 1440,
    height: 900,
    deviceScaleFactor: 2,
    mobile: false,
  });
  await expect.poll(() => page.evaluate(() => innerWidth)).toBe(1440);
  await expect(page.locator("main.workspace")).toHaveAttribute("data-compact", "false");
  const main = page.getByTestId("chat");
  await expect(main).toHaveAttribute("data-thread", "s");
  await expect(lastReply(main)).toContainText("second answer");
  return { app, page, main, lane: (id: string) => page.getByTestId(`lane-${id}`) };
}

/** The open thread's details, where its side chats and forks are listed. They fold away when the thread narrows. */
async function details(page: Page) {
  const region = page.getByRole("region", { name: "Thread details", exact: true });
  const toggle = page.getByRole("button", { name: "Toggle thread details panel", exact: true });
  await expect(async () => {
    if ((await toggle.getAttribute("aria-pressed")) !== "true") await toggle.click();
    await expect(region).toBeVisible({ timeout: 1_000 });
  }).toPass();
  return region;
}

/** The right panel, open. */
async function panel(page: Page) {
  const toggle = page.getByRole("button", { name: "Right panel", exact: true });
  if ((await toggle.getAttribute("aria-pressed")) !== "true") await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  return toggle;
}

/** `+ → Side chat` in the panel's tab bar. */
async function sideChatFromMenu(page: Page) {
  await panel(page);
  await page.getByRole("button", { name: "Add panel surface", exact: true }).click();
  await page.getByRole("menuitem", { name: "Side chat", exact: true }).click();
}

test("the + menu opens an empty side chat; the panel and its tab close and open again around one somebody wrote in", async ({
  launch,
}) => {
  const home = newHome();
  seed(home);
  const { app, page, main, lane } = await open(launch, home);
  const tab = (id: string) => page.locator(`[data-tab="lane:${id}"]`);
  const fromMenu = () => sideChatFromMenu(page);
  const closeTab = async (id: string) => {
    await tab(id).click({ button: "right" });
    await page.getByRole("menuitem", { name: "Close", exact: true }).click();
    await expect(tab(id)).toHaveCount(0);
  };

  // `+ → Side chat`: a side chat with nothing in its draft, a tab of the panel.
  await fromMenu();
  const empty = await madeAfter(home);
  await expect(lane(empty).locator(HEAD)).toBeVisible();
  await expect(tab(empty)).toHaveAttribute("aria-selected", "true");
  await expect(field(lane(empty))).toHaveValue("");
  expect(latest(home, empty)).toMatchObject({ forked_from: "s", side: true });
  // Its tab closed with nothing written: deleted.
  await closeTab(empty);
  await expect.poll(() => traces(home, empty)).toEqual(NONE);
  expect((await relations(page, "s")).side_chats).toEqual([]);

  // One with a draft of the user's own.
  await fromMenu();
  const id = await madeAfter(home);
  const side = lane(id);
  await field(side).fill("An unsent thought");
  // The panel closes and opens again around it: the side chat is as it was.
  const toggle = await panel(page);
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
  await expect(side).toBeHidden();
  await expect(main).toHaveAttribute("data-thread", "s");
  await panel(page);
  await expect(side).toBeVisible();
  await expect(field(side)).toHaveValue("An unsent thought");
  await expect(tab(id)).toHaveAttribute("aria-selected", "true");

  // Its tab closed: kept, as somebody wrote in it. The closed tab comes back, and so does its row in the details.
  await closeTab(id);
  await expect.poll(() => latest(home, id)?.draft).toBe("An unsent thought");
  await page.keyboard.press("ControlOrMeta+Shift+t");
  await expect(side).toBeVisible();
  await expect(field(side)).toHaveValue("An unsent thought");
  await send(side, "A side question");
  await expect(lastReply(side)).toContainText("Answer to: A side question");
  await closeTab(id);
  await (await details(page)).locator(`[data-branch="${id}"]`).click();
  await expect(lastReply(side)).toContainText("Answer to: A side question");
  await app.quit();

  // The window opened again: the side chat is still its source's, with its conversation.
  const again = await open(launch, home);
  await expect(row(again.page, id)).toHaveCount(0);
  expect((await relations(again.page, "s")).side_chats).toMatchObject([{ id, used: true, prompted: true }]);
  await (await details(again.page)).locator(`[data-branch="${id}"]`).click();
  await expect(lastPrompt(again.lane(id))).toContainText("A side question");
  await expect(lastReply(again.lane(id))).toContainText("Answer to: A side question");
  await again.app.quit();
});
