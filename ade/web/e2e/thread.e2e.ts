import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, readIndex, readSession, seedIndex, seedSession, test } from "./app";
import type { Page } from "@playwright/test";

const session = (cwd: string, id: string, updated: number) => ({
  id,
  title: id.toUpperCase(),
  cwd,
  updated,
  command: [],
});
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * seq, event }));
const pairs = (count: number, reply = (n: number) => `reply ${n}`) =>
  Array.from({ length: count }, (_, n) => [
    { type: "user", text: `prompt ${n}`, attachments: [] },
    { type: "agent_text", text: reply(n) },
  ]).flat();
/** Resolves once two frames have painted: the thread pins its end in the frame after a render. */
const frames = (page: Page) =>
  page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));

const reply = [
  "## Fixed",
  "",
  "The build passes. See ade://session/u for the other half.",
  "",
  "| step | result |",
  "| - | - |",
  "| build | ok |",
  "",
  "[the other session](ade://session/u)",
].join("\n");

test("a stored session's thread shows its rows, a call's detail, and a session link opens that session", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 2), session(home, "u", 1)]);
  seedSession(
    home,
    "t",
    records([
      { type: "user", text: "Fix the build", attachments: [] },
      { type: "turn_start" },
      { type: "thought", text: "The linker fails." },
      {
        type: "tool_call",
        id: "c1",
        title: "cargo build",
        kind: "execute",
        status: "pending",
        input: { command: "cargo build" },
        content: [],
        locations: [],
      },
      {
        type: "tool_update",
        id: "c1",
        status: "completed",
        title: null,
        content: [{ type: "content", content: { type: "text", text: "Finished dev profile" } }],
        output: { exit_code: 0 },
        input: null,
      },
      { type: "agent_text", text: reply },
      { type: "turn_end", stop_reason: "end_turn", tokens: { input: 14_200, output: 300, cached: 0, total: 14_500 } },
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread).toHaveAttribute("data-thread", "t");
  const kinds = () =>
    thread.locator("[data-row]").evaluateAll((rows) => rows.map((row) => row.getAttribute("data-row")));
  // As in T3 Code, the finished turn opens folded under its head, its last reply shown.
  await expect.poll(kinds).toEqual(["user", "footer", "text"]);
  await expect(thread.locator('[data-row="footer"]')).toContainText("Worked for 5s");
  await expect(thread.locator('[data-row="footer"]')).toContainText("14k in, 300 out");
  await expect(thread.getByRole("heading", { name: "Fixed" })).toBeVisible();
  await expect(thread.getByRole("table")).toContainText("build");

  await thread.locator('[data-row="footer"]').getByRole("button", { name: "Worked for 5s" }).click();
  await expect.poll(kinds).toEqual(["user", "footer", "thought", "tools", "text"]);
  await thread.getByRole("button", { name: "1 tool call: cargo build" }).click();
  await thread.getByRole("button", { name: "cargo build", exact: true }).click();
  await expect(thread.locator('[data-row="tools"]')).toContainText("$ cargo build");
  await expect(thread.locator('[data-row="tools"]')).toContainText("Finished dev profile");
  await expect(thread.locator('[data-row="tools"]')).toContainText("exit code 0");

  await thread.getByRole("link", { name: "the other session" }).click();
  await expect(thread).toHaveAttribute("data-thread", "u");
  await app.quit();
});

test("a thread of 2,000 rows draws only the rows on screen and opens at its end", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "long", 1)]);
  seedSession(home, "long", records(pairs(1_000)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread.getByText("reply 999", { exact: true })).toBeInViewport();
  expect(await thread.locator("[data-row]").count()).toBeLessThan(60);
  await app.quit();
});

test("mod+f finds in the thread, steps to each match off screen and paints the one shown", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "long", 1)]);
  seedSession(home, "long", records(pairs(1_000, (n) => (n === 0 || n === 500 ? `the Needle ${n}` : `reply ${n}`))));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread.getByText("reply 999", { exact: true })).toBeInViewport();
  await thread.getByRole("log").click();
  await app.page.keyboard.press("ControlOrMeta+f");
  const find = thread.getByRole("textbox", { name: "Find in thread" });
  await expect(find).toBeFocused();
  await find.fill("needle");
  const bar = thread.getByRole("search");
  await expect(bar).toContainText("1 of 2");
  await expect(thread.getByText("the Needle 0")).toBeInViewport();
  const painted = () =>
    app.page.evaluate(() => [CSS.highlights.get("find-current")?.size, CSS.highlights.get("find")?.size]);
  await expect.poll(painted).toEqual([1, 0]);
  await find.press("Enter");
  await expect(bar).toContainText("2 of 2");
  await expect(thread.getByText("the Needle 500")).toBeInViewport();
  await find.press("Shift+Enter");
  await expect(bar).toContainText("1 of 2");
  await find.fill("no such text");
  await expect(bar).toContainText("No matches");
  await find.press("Escape");
  await expect(bar).toHaveCount(0);
  await expect.poll(painted).toEqual([undefined, undefined]);
  await app.quit();
});

test("opening a row at the end keeps its trigger at the same y, and the pill scrolls back to the end", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "long", 1)]);
  const last = { type: "tool_call", id: "c", title: "cargo build", kind: "execute", status: "completed" };
  seedSession(
    home,
    "long",
    records([...pairs(1_000), { ...last, input: { command: "cargo build" }, content: [], locations: [] }]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const trigger = thread.getByRole("button", { name: "1 tool call: cargo build" });
  await expect(trigger).toBeInViewport();
  await frames(app.page);
  const before = (await trigger.boundingBox())!.y;
  await trigger.click();
  await expect(thread.getByRole("button", { name: "cargo build", exact: true })).toBeVisible();
  await frames(app.page);
  expect((await trigger.boundingBox())!.y).toBe(before);
  await trigger.click();
  await expect(thread.getByRole("button", { name: "cargo build", exact: true })).toBeHidden();
  await frames(app.page);
  expect((await trigger.boundingBox())!.y).toBe(before);
  await trigger.click();
  await expect(thread.getByRole("button", { name: "cargo build", exact: true })).toBeVisible();

  const pill = thread.getByRole("button", { name: "Scroll to bottom" });
  await expect(pill).toHaveCount(0);
  await thread.getByRole("log").hover();
  await app.page.mouse.wheel(0, -3_000);
  await expect(pill).toBeVisible();
  await pill.click();
  await expect(thread.getByRole("button", { name: "cargo build", exact: true })).toBeInViewport();
  await expect(pill).toHaveCount(0);
  await app.quit();
});

test("rewind to here retires that prompt and all after it and drafts it; copy takes the reply", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(home, "t", records(pairs(3)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const kinds = () =>
    thread.locator("[data-row]").evaluateAll((rows) => rows.map((row) => row.getAttribute("data-row")));
  await expect.poll(kinds).toEqual(["user", "text", "user", "text", "user", "text"]);

  await app.browser.contexts()[0]!.grantPermissions(["clipboard-read", "clipboard-write"]);
  const reply = thread.locator('[data-index="1"]');
  await reply.hover();
  await reply.getByRole("button", { name: "Copy" }).click();
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe("reply 0");

  const prompt = thread.locator('[data-index="2"]');
  await prompt.hover();
  await prompt.getByRole("button", { name: "Edit as a new prompt" }).click();
  const editor = thread.getByRole("textbox", { name: "Message" });
  await expect(editor).toHaveValue("prompt 1");
  await expect(editor).toBeFocused();
  await expect.poll(kinds).toHaveLength(6);
  await editor.fill("another draft");
  await prompt.hover();
  await prompt.getByRole("button", { name: "Rewind to here" }).click();
  await expect.poll(kinds).toEqual(["user", "text", "divider"]);
  await expect(thread.getByRole("separator")).toHaveText("Rewound the conversation");
  const stored = readIndex(home).findLast((record) => record.id === "t")!;
  expect([stored.draft, stored.handoff]).toEqual(["prompt 1", true]);
  await expect(thread.getByRole("textbox", { name: "Message" })).toHaveValue("prompt 1");
  await app.quit();
});

test("the minimap shows a turn on a click and scrolls through the rows on a drag", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "long", 1)]);
  // Ten lines a reply, so 100 ticks lie apart on the rail.
  seedSession(home, "long", records(pairs(100, (n) => Array.from({ length: 10 }, () => `reply ${n}`).join("\n\n"))));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const minimap = thread.getByRole("navigation", { name: "Turns" });
  await expect(minimap.getByRole("button")).toHaveCount(100);
  await minimap.getByRole("button", { name: "prompt 0", exact: true }).click();
  await expect(thread.getByText("prompt 0", { exact: true })).toBeInViewport();

  const rail = (await minimap.boundingBox())!;
  await app.page.mouse.move(rail.x + rail.width / 2 + 3, rail.y + rail.height / 2);
  await app.page.mouse.down();
  await app.page.mouse.move(rail.x + rail.width / 2 + 3, rail.y + rail.height * 0.75, { steps: 4 });
  await app.page.mouse.up();
  // Three quarters down the rail is row 150 of 200, the prompt of turn 75.
  await expect(thread.locator('[data-index="150"]')).toBeInViewport();
  await expect(thread.getByText("prompt 0", { exact: true })).not.toBeInViewport();
  await app.quit();
});

test("thread title opens its actions and renames by menu or double-click, Escape keeps the saved name", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(home, "t", records(pairs(1)));
  const app = await launch(home);
  const page = app.page;
  const header = page.locator("header.window-titlebar");
  const title = header.getByRole("button", { name: "Thread actions for T", exact: true });
  const field = header.getByRole("textbox", { name: "Thread title" });
  await expect(title).toHaveAttribute("aria-haspopup", "menu");
  await title.click();
  const rename = page.getByRole("menuitem", { name: "Rename thread", exact: true });
  await expect(rename).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Find in thread" })).toBeVisible();
  await rename.click();
  await expect(field).toBeFocused();
  expect(await field.evaluate((input: HTMLInputElement) => [input.selectionStart, input.selectionEnd])).toEqual([0, 1]);
  await field.fill("Discarded");
  await field.press("Escape");
  await expect(title).toBeFocused();
  await expect(rename).toHaveCount(0);

  await title.getByRole("heading").dblclick();
  await expect(field).toBeFocused();
  await field.fill("  Renamed  ");
  await field.press("Enter");
  await expect(header.getByRole("button", { name: "Thread actions for Renamed" })).toBeFocused();
  await expect(page.locator('[data-session="t"]')).toContainText("Renamed");
  const titles = readIndex(home).flatMap((record) => (record.id === "t" ? [record.title] : []));
  expect(titles.at(-1)).toBe("Renamed");
  expect(titles).not.toContain("Discarded");
  await app.quit();
});

test("thread title menu is accessible with the sidebar closed, composition and a click on a button don't commit", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(home, "t", records(pairs(1)));
  const { page, quit } = await launch(home);
  const header = page.locator("header.window-titlebar");
  await page.getByRole("button", { name: "Toggle main sidebar", exact: true }).click();
  const title = header.getByRole("button", { name: "Thread actions for T", exact: true });
  const field = header.getByRole("textbox", { name: "Thread title" });
  await title.focus();
  await title.press("Enter");
  const rename = page.getByRole("menuitem", { name: "Rename thread", exact: true });
  await expect(rename).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(rename).toHaveCount(0);
  await expect(title).toBeFocused();

  await header.click({ button: "right", position: { x: 420, y: 25 } });
  await rename.click();
  await field.fill("候補");
  await field.dispatchEvent("keydown", { key: "Enter", code: "Enter", isComposing: true });
  await expect(field).toHaveValue("候補");
  await header.getByRole("button", { name: "Toggle main sidebar" }).click();
  await expect(title).toBeVisible();
  await title.getByRole("heading").dblclick();
  await field.fill("   ");
  await field.press("Enter");
  await expect(page.getByText("Thread title cannot be empty", { exact: true })).toBeVisible();
  await expect(title).toBeFocused();
  expect(
    readIndex(home)
      .filter((record) => record.id === "t")
      .map((record) => record.title),
  ).not.toContain("候補");
  await quit();
});

test("a thread marks where the events since the last visit start, and leaving it moves the mark", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 2), seen: 1 }, session(home, "u", 1)]);
  seedSession(home, "t", records(pairs(2)));
  seedSession(home, "u", records(pairs(1)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread).toHaveAttribute("data-thread", "t");
  const kinds = () =>
    thread.locator("[data-row]").evaluateAll((rows) => rows.map((row) => row.getAttribute("data-row")));
  await expect.poll(kinds).toEqual(["user", "text", "divider", "user", "text"]);
  await expect(thread.getByRole("separator")).toHaveText("New since your last visit");

  await app.page.locator('[data-session="u"]').click();
  await expect(thread).toHaveAttribute("data-thread", "u");
  await expect.poll(() => readIndex(home).findLast((record) => record.id === "t")?.seen).toBe(3);
  await app.page.locator('[data-session="t"]').click();
  await expect.poll(kinds).toEqual(["user", "text", "user", "text"]);
  await app.quit();
});

test("a prompt from the composer resumes the agent, streams its reply into the thread, and stays after a restart", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent(), agent_session: "fake-old" }]);
  seedSession(home, "t", records(pairs(1)));
  let app = await launch(home);
  let thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("hello");
  await composer.press("Enter");
  await expect(composer).toHaveValue("");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(thread.locator('[data-row="user"]').last()).toHaveText(/hello/);
  // session/resume keeps the id it was given, so the stored one was resumed rather than replaced. The turn ended while
  // shown, so it is not unread.
  await expect
    .poll(() => {
      const stored = readIndex(home).findLast((record) => record.id === "t")!;
      return [stored.agent_session, stored.working, stored.unread ?? false];
    })
    .toEqual(["fake-old", false, false]);
  await app.quit();

  app = await launch(home);
  thread = app.page.getByTestId("chat");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(thread.locator('[data-row="user"]')).toHaveText([/prompt 0/, /hello/]);
  await app.quit();
});

test("a turn's start and end are announced through the chat's live region", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const region = thread.getByRole("status").first();
  await expect(region).toHaveText("");
  // Every text the region takes, since a fast turn passes "working" before a poll would see it.
  await region.evaluate((element) => {
    const said: string[] = [];
    (window as unknown as { said: string[] }).said = said;
    new MutationObserver(() => said.push(element.textContent ?? "")).observe(element, {
      childList: true,
      characterData: true,
      subtree: true,
    });
  });
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("hello");
  await composer.press("Enter");
  await expect
    .poll(() => app.page.evaluate(() => (window as unknown as { said: string[] }).said))
    .toEqual(["Agent working", "Agent done"]);
  await app.quit();
});

test("CHAT-19: Stop during cold launch holds the next prompt until Resume", async ({ launch }) => {
  const home = newHome();
  const ready = join(home, "start-agent");
  // Hold the fake agent before its handshake so Stop always happens during a cold launch.
  const gate = `
    const [ready, exe, ...args] = process.argv.slice(1);
    const timer = setInterval(() => {
      if (!require("node:fs").existsSync(ready)) return;
      clearInterval(timer);
      process.exit(require("node:child_process").spawnSync(exe, args, { stdio: "inherit" }).status ?? 1);
    }, 20);
  `;
  seedIndex(home, [{ ...session(home, "t", 1), command: [process.execPath, "-e", gate, ready, ...fakeAgent()] }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  // The fake agent holds a prompt of "hold" until it is cancelled.
  await composer.fill("hold");
  await composer.press("Enter");
  await expect(thread.getByRole("button", { name: "Stop" })).toBeVisible();
  await expect(app.page.locator('[data-session="t"]')).toContainText("Working");
  await composer.fill("next");
  await composer.press("Enter");
  await expect(thread.getByRole("list", { name: "Queued messages" })).toHaveText(/next/);
  await thread.getByRole("button", { name: "Stop" }).click();
  writeFileSync(ready, "");
  const resume = thread.getByRole("button", { name: "Resume thread", exact: true });
  await expect(resume).toBeVisible();
  await expect(thread.getByRole("list", { name: "Queued messages" })).toHaveText(/next/);
  await expect(thread.locator('[data-row="user"]')).toHaveText([/hold/]);
  await resume.click();
  await expect(thread.locator('[data-row="user"]')).toHaveText([/hold/, /next/]);
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(thread.getByRole("button", { name: "Send message" })).toBeVisible();
  await app.quit();
});

// A narrow composer folds the agent and model buttons into More composer controls.
async function showWidePickers(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 1640,
    height: 920,
    deviceScaleFactor: 1,
    mobile: false,
    dontSetVisibleSize: true,
  });
}

test("a new session's agent starts before its first prompt, and its model picker sets the model and keeps it", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const models = { ADE_FAKE_MODELS: "fast-1,deep-2" };
  let app = await launch(home, models);
  await showWidePickers(app.page);
  let thread = app.page.getByTestId("chat");
  await thread.getByRole("button", { name: "Model: fast-1" }).click();
  await app.page.getByRole("menuitemradio", { name: "deep-2" }).click();
  await expect(thread.getByRole("button", { name: "Model: deep-2" })).toBeVisible();
  await expect(thread.getByRole("separator")).toHaveText("Model: deep-2");
  await app.page.keyboard.press("ControlOrMeta+Shift+M");
  await expect(thread.getByRole("button", { name: "Model: fast-1" })).toBeVisible();
  await app.quit();

  app = await launch(home, models);
  await showWidePickers(app.page);
  thread = app.page.getByTestId("chat");
  await expect(thread.getByRole("button", { name: "Model: fast-1" })).toBeVisible();
  await app.quit();
});

test("CHAT-10: two independent drafts survive switching sessions and restarting", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 2), session(home, "u", 1)]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await thread.getByRole("textbox", { name: "Message" }).fill("half a thought");
  await app.page.locator('[data-session="u"]').click();
  await expect(thread).toHaveAttribute("data-thread", "u");
  await expect.poll(() => readIndex(home).findLast((record) => record.id === "t")?.draft).toBe("half a thought");
  const field = thread.getByRole("textbox", { name: "Message" });
  await expect(field).toHaveValue("");
  await field.fill("another thought");
  await app.page.locator('[data-session="t"]').click();
  await expect(field).toHaveValue("half a thought");
  expect(await app.quit()).toBe(0);
  const reopened = await launch(home);
  const draft = reopened.page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  for (const [id, value] of [
    ["t", "half a thought"],
    ["u", "another thought"],
  ] as const) {
    await reopened.page.locator(`[data-session="${id}"]`).click();
    await expect(draft).toHaveValue(value);
  }
  expect(await reopened.quit()).toBe(0);
});

test("SESO-07: a missing agent leaves the rejected message and its attachment in the composer", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: [join(home, "missing-agent")] }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const field = thread.getByRole("textbox", { name: "Message" });
  const attachment = thread.locator('[data-slot="attachment"][data-state="done"]');
  await thread
    .locator('input[type="file"]')
    .setInputFiles({ name: "notes.md", mimeType: "text/markdown", buffer: Buffer.from("# notes") });
  await expect(attachment).toHaveCount(1);
  await field.fill("keep me");
  // Opening the session already reports the failed handshake. Wait for the submission's own error.
  const failure = app.page.getByText(/Cannot start .*missing-agent/);
  await expect(failure).toHaveCount(1);
  await field.press("Enter");
  await expect(failure).toHaveCount(2);
  await expect(field).toHaveValue("keep me");
  await expect(attachment).toHaveCount(1);
  await expect(attachment).toContainText("notes.md");
  expect(await app.quit()).toBe(0);
});

test("a file added to the composer goes with the prompt, kept in the store", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await thread
    .locator('input[type="file"]')
    .setInputFiles({ name: "../notes.md", mimeType: "text/markdown", buffer: Buffer.from("# notes") });
  await expect(thread.locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(1);
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("read this");
  await composer.press("Enter");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  const prompt = readSession(home, "t")
    .map((record) => record.event as { type: string; attachments?: string[] })
    .find((event) => event.type === "user")!;
  expect(prompt.attachments).toHaveLength(1);
  const [path] = prompt.attachments!;
  expect(path).toContain(join(home, ".agents", "app", "blobs"));
  expect(readFileSync(path, "utf8")).toBe("# notes");

  // An image in the prompt shows as its thumbnail in the prompt's row.
  await thread.locator('input[type="file"]').setInputFiles({ name: "dot.png", mimeType: "image/png", buffer: PNG });
  await expect(thread.locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(1);
  await composer.fill("and this");
  await composer.press("Enter");
  await expect(thread.getByRole("img", { name: "dot.png" })).toHaveAttribute("src", /^data:image\/png;base64,/);
  await app.quit();
});

test("the composer's / and $ menus insert the agent's commands and skills, and @ its folder's files", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(join(repo, "docs"), { recursive: true });
  writeFileSync(join(repo, "docs", "notes.md"), "# notes");
  execFileSync("git", ["init", "-q"], { cwd: repo });
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent(), cwd: repo }]);
  const app = await launch(home, { ADE_FAKE_COMMANDS: "review,skill:ponytail" });
  const thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  // The warm start sends the commands before any prompt.
  await composer.click();
  await composer.pressSequentially("/rev");
  await app.page.getByRole("option", { name: /\/review/ }).click();
  await expect(composer).toHaveValue("/review ");
  await composer.fill("");
  await composer.pressSequentially("$pony");
  const suggestions = app.page.getByRole("listbox", { name: "Skills" }).getByRole("option");
  await expect(suggestions).toHaveCount(1);
  await expect(suggestions).toContainText("$ponytail");
  await app.page.keyboard.press("Enter");
  await expect(composer).toHaveValue("/skill:ponytail ");
  await composer.fill("");
  await composer.pressSequentially("see @note");
  await app.page.getByRole("option", { name: "docs/notes.md" }).click();
  await expect(composer).toHaveValue("see @docs/notes.md ");
  await app.quit();
});

test("the agent picker moves a prompted session to another agent, whose next prompt carries the history", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the fake OpenCode is a sh script");
  const home = newHome();
  // OpenCode on PATH is the fake agent under its name.
  const bin = join(home, "bin");
  mkdirSync(bin);
  writeFileSync(join(bin, "opencode"), `#!/bin/sh\nexec "${process.env.ADE_APP}" --fake-agent\n`, { mode: 0o755 });
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent(), agent_session: "fake-old" }]);
  seedSession(home, "t", records(pairs(1)));
  const app = await launch(home, { PATH: `${bin}:${process.env.PATH}` });
  await showWidePickers(app.page);
  const thread = app.page.getByTestId("chat");
  await thread.getByRole("button", { name: /^Agent: / }).click();
  await app.page.getByRole("menuitemradio", { name: "OpenCode" }).click();
  await expect(thread.getByRole("button", { name: "Agent: OpenCode" })).toBeVisible();
  await expect(thread.getByText(/^Handed off from /)).toBeVisible();
  await expect
    .poll(() => readIndex(home).findLast((record) => record.id === "t"))
    .toMatchObject({ command: ["opencode", "acp"], handoff: true });
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("go on");
  await composer.press("Enter");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect.poll(() => readIndex(home).findLast((record) => record.id === "t")?.handoff ?? false).toBe(false);
  await app.quit();
});

/** A 1 by 1 transparent PNG. */
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=",
  "base64",
);

/** The built app as a fake ACP agent: 3 chunks per prompt, and a prompt of "hold" held until cancelled. */
const fakeAgent = () => [process.env.ADE_APP!, "--fake-agent"];

test("reading a reply aloud can be stopped without changing the thread", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(home, "t", records(pairs(1)));
  const app = await launch(home);
  await app.page.evaluate(() => {
    Object.defineProperty(window, "SpeechSynthesisUtterance", {
      configurable: true,
      value: class {
        constructor(public text: string) {}
      },
    });
    Object.defineProperty(window, "speechSynthesis", {
      configurable: true,
      value: {
        speak(item: { text: string }) {
          document.body.dataset.spoken = item.text;
        },
        cancel() {
          delete document.body.dataset.spoken;
        },
      },
    });
  });
  const reply = app.page.locator('[data-row="text"]');
  await reply.hover();
  await reply.getByRole("button", { name: "Read aloud" }).click();
  await expect(app.page.locator("body")).toHaveAttribute("data-spoken", "reply 0");
  await reply.getByRole("button", { name: "Stop reading", exact: true }).click();
  await expect(app.page.locator("body")).not.toHaveAttribute("data-spoken");
  await app.quit();
});
