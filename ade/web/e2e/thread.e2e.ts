import { once } from "node:events";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, freeCliKeys, invoke, newHome, readIndex, readSession, seedIndex, seedSession, test } from "./app";
import { png, pngSize } from "./media-fixtures";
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
  const button = (await title.boundingBox())!;
  const menu = (await page.getByRole("menu").boundingBox())!;
  expect(Math.abs(menu.x - button.x)).toBeLessThan(8);
  expect(Math.abs(menu.y - button.y - button.height)).toBeLessThan(10);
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
  await expect(rename).toBeVisible();
  const bounds = (await header.boundingBox())!;
  const context = (await page.getByRole("menu").boundingBox())!;
  expect(Math.abs(context.x - bounds.x - 420)).toBeLessThan(8);
  expect(Math.abs(context.y - bounds.y - 25)).toBeLessThan(8);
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
    const times: number[] = [];
    Object.assign(window, { said, times });
    const note = () => {
      said.push(element.textContent ?? "");
      times.push(performance.now());
    };
    new MutationObserver(note).observe(element, {
      childList: true,
      characterData: true,
      subtree: true,
    });
  });
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("hello");
  await composer.press("Enter");
  const said = () => app.page.evaluate(() => (window as unknown as { said: string[] }).said);
  await expect.poll(said).toEqual(["Agent working", "Agent done"]);
  // Only the region speaks: a log is live by itself, so a reader would say each change of the thread too.
  await expect.soft(thread.getByRole("log", { name: "Thread" })).toHaveAttribute("aria-live", "off");

  // A busy window gets a whole turn at once and never draws it at work.
  await app.page.evaluate(() => {
    const send = window.fetch;
    window.fetch = ((...request: Parameters<typeof fetch>) => {
      const answer = send(...request);
      if (String(request[0]).includes("send_prompt")) for (const end = Date.now() + 1000; Date.now() < end;);
      return answer;
    }) as typeof fetch;
  });
  await composer.fill("hello again");
  await composer.press("Enter");
  await expect.poll(said).toEqual(["Agent working", "Agent done", "Agent working", "Agent done"]);
  // A reader that comes to the region late still finds the text it was called for.
  const held = await app.page.evaluate(() => {
    const { times } = window as unknown as { times: number[] };
    return Math.min(...times.slice(1).map((time, i) => time - times[i]!));
  });
  expect(held).toBeGreaterThan(400);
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
  await expect(app.page.locator('[data-session="t"]').getByRole("img", { name: "Working" })).toBeVisible();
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
  await expect(app.page.getByRole("menuitemradio", { name: "deep-2" })).toHaveAttribute("aria-checked", "true");
  await app.page.keyboard.press("ControlOrMeta+1");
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

test("CHAT-25: the composer's / and $ menus insert the agent's commands and skills, and @ its folder's files", async ({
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
  const chip = thread.getByRole("button", { name: "Open file notes.md" });
  await expect(chip).toBeVisible();
  unlinkSync(join(repo, "docs", "notes.md"));
  await chip.click();
  await expect(thread.getByText("File unavailable: docs/notes.md")).toBeVisible();
  await expect(composer).toHaveValue("see @docs/notes.md ");
  await app.quit();
});

test("a thread another agent began can only move to Agent; a moved session's next prompt carries the history", async ({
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
  await invoke(app.page, "switch_agent", { id: "t", command: ["opencode", "acp"] });
  await app.page.reload();
  await showWidePickers(app.page);
  await thread.getByRole("button", { name: "Agent: OpenCode" }).click();
  await expect(app.page.getByRole("menuitemradio")).toHaveText(["OpenCode", "Agent"]);
  await app.page.keyboard.press("Escape");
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
        text: string;
        constructor(text: string) {
          this.text = text;
        }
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

test("SESO-08 reopening a standalone Codex thread resumes its protocol and keeps history once", async ({ launch }) => {
  const home = newHome();
  const program = join(home, "adapter.cjs");
  const calls = join(home, "calls.jsonl");
  writeFileSync(
    program,
    String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  require("node:fs").appendFileSync(process.argv[2],line+"\n");
  const {id,method,params}=JSON.parse(line);
  if(id===undefined)return;
  const threadId="codex-history";
  if(method==="thread/resume")return send({id,result:{thread:{id:threadId},model:"fixture"}});
  if(method==="model/list")return send({id,result:{data:[],nextCursor:null}});
  if(method==="turn/start"){
    const turn={id:"t1",status:"completed"};
    send({id,result:{turn}});
    send({method:"item/agentMessage/delta",params:{threadId,turnId:turn.id,delta:"Reply after resuming."}});
    send({method:"turn/completed",params:{threadId,turn}});
    return;
  }
  send({id,result:{}});
});
`,
  );
  const command = [process.execPath, program, calls, "app-server"];
  seedIndex(home, [{ ...session(home, "t", 1), command, agent_session: "codex-history" }]);
  seedSession(home, "t", records(pairs(1)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("Continue the saved thread.");
  await composer.press("Enter");
  await expect(thread.getByText("Reply after resuming.")).toBeVisible();
  const messages = readFileSync(calls, "utf8")
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line));
  expect(messages.find((m) => m.method === "thread/resume")?.params).toMatchObject({
    threadId: "codex-history",
    excludeTurns: true,
  });
  expect(messages.some((m) => m.method === "thread/start")).toBe(false);
  expect(messages.find((m) => m.method === "turn/start")?.params.threadId).toBe("codex-history");
  await app.quit();
  const reopened = await launch(home);
  const restored = reopened.page.getByTestId("chat");
  await expect(restored.locator('[data-row="user"]')).toHaveText([/prompt 0/, /Continue the saved thread/]);
  await expect(restored.locator('[data-row="text"]')).toHaveText([/reply 0/, /Reply after resuming/]);
  expect(readIndex(home).findLast((record) => record.id === "t")).toMatchObject({
    command,
    agent_session: "codex-history",
  });
  await reopened.quit();
});

for (const reason of ["missing agent", "unconfirmed mode"] as const) {
  test("SES-15: cold launch preserves the draft on " + reason, async ({ launch }) => {
    const home = newHome();
    const settings =
      reason === "missing agent"
        ? { command: [join(home, "absent-agent")] }
        : { command: fakeAgent(), max_mode: "plan" };
    seedIndex(home, [{ ...session(home, "t", 1), ...settings }]);
    const app = await launch(home);
    const thread = app.page.getByTestId("chat");
    const composer = thread.getByRole("textbox", { name: "Message", exact: true });
    const text = "Keep this unsent draft";
    await composer.fill(text);
    await composer.press("Enter");
    await expect(thread.getByRole("alert").last()).toContainText(
      reason === "missing agent" ? /absent-agent|No such file/ : /plan permission limit/,
    );
    await expect(composer).toHaveValue(text);
    await expect(thread.locator('[data-row="user"]')).toHaveCount(0);
    await expect.poll(() => readIndex(home).findLast((record) => record.id === "t")?.draft).toBe(text);
    await app.quit();
  });
}

async function chatChoice(page: Page, name: string, option?: RegExp) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Chat", exact: true })
    .click();
  if (!option) {
    const toggle = settings.getByRole("switch", { name });
    await toggle.click();
    await expect(toggle).not.toBeChecked();
  } else {
    const field = settings.getByRole("combobox", { name });
    await field.click();
    await page.getByRole("option", { name: option }).click();
    await expect(field.getByText(option, { exact: true }).first()).toBeVisible();
  }
  await settings.getByRole("button", { name: "Done", exact: true }).click();
  await expect(settings).toHaveCount(0);
}

test("CHAT-03: Enter, Shift+Enter and the two modifier modes survive a restart and respect IME", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  let app = await launch(home);
  const field = () => app.page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  const sent = () => app.page.getByTestId("chat").locator('[data-row="user"]');
  await field().fill("first");
  await field().press("Shift+Enter");
  await expect(field()).toHaveValue("first\n");
  await field().press("Enter");
  await expect(sent()).toHaveText([/first/]);
  await chatChoice(app.page, "Send shortcut", /Enter for multiline prompts/);
  await field().fill("single");
  await field().press("Enter");
  await expect(sent()).toHaveText([/first/, /single/]);
  await field().fill("two\nlines");
  await field().press("Enter");
  await expect(field()).toHaveValue("two\nlines\n");
  await field().press("ControlOrMeta+Enter");
  await expect(sent()).toHaveCount(3);
  await chatChoice(app.page, "Send shortcut", /Enter always/);
  await app.quit();
  app = await launch(home);
  await field().fill("after restart");
  await field().press("Enter");
  await expect(field()).toHaveValue("after restart\n");
  await field().press("ControlOrMeta+Enter");
  await expect(sent()).toHaveCount(4);
  await chatChoice(app.page, "Send shortcut", /^Enter$/);
  await field().fill("compose");
  await field().dispatchEvent("keydown", { key: "Enter", code: "Enter", isComposing: true, keyCode: 229 });
  await frames(app.page);
  await expect(field()).toHaveValue("compose");
  await expect(sent()).toHaveCount(4);
  await app.quit();
});

test("CHAT-17 and CHAT-18: ACP queues, reorders, edits without losing the draft, removes and sends the oldest", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const field = thread.getByRole("textbox", { name: "Message" });
  const queue = thread.getByRole("list", { name: "Queued messages" });
  const items = queue.getByRole("listitem");
  const send = async (text: string) => {
    await field.fill(text);
    await field.press("Enter");
  };
  await send("hold");
  await expect(thread.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  await send("alpha");
  await expect(thread.getByText("This agent cannot be steered during a turn. The message was queued.")).toBeVisible();
  await send("beta");
  await send("gamma");
  await expect(items).toHaveCount(3);
  await items.nth(1).getByRole("button", { name: "Move queued message up" }).click();
  await expect(items).toHaveText([/beta/, /alpha/, /gamma/]);
  await items.last().getByRole("button", { name: "Remove from queue" }).click();
  await field.fill("unsent");
  await field.evaluate((el: HTMLTextAreaElement) => el.setSelectionRange(0, 0));
  await field.press("Alt+ArrowUp");
  await expect(field).toHaveValue("alpha");
  await field.fill("edited");
  await thread.getByRole("button", { name: "Update queued message" }).click();
  await expect(field).toHaveValue("unsent");
  await expect(items).toHaveText([/beta/, /edited/]);
  await items.first().getByRole("button", { name: "Edit queued message" }).click();
  await expect(field).toHaveValue("beta");
  await thread.getByRole("button", { name: "Cancel editing queued message" }).click();
  await expect(field).toHaveValue("unsent");
  await expect(items.first().getByRole("button", { name: "Send now" })).toBeEnabled();
  await field.press("ControlOrMeta+Shift+Enter");
  await expect(thread.locator('[data-row="user"]')).toHaveText([/hold/, /beta/, /edited/]);
  await expect(queue).toHaveCount(0);
  await expect(field).toHaveValue("unsent");
  await app.quit();
});

test("CHAT-16: send and next follows the sidebar without wrapping, send and new opens another thread", async ({
  launch,
}) => {
  const home = newHome();
  for (const id of ["t", "u"]) seedSession(home, id, records(pairs(1)));
  seedIndex(
    home,
    ["t", "u"].map((id, i) => ({ ...session(home, id, 2 - i), command: fakeAgent() })),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const field = thread.getByRole("textbox", { name: "Message" });
  const send = async (text: string, chord: string) => {
    await field.fill(text);
    await field.press(chord);
  };
  await expect(thread).toHaveAttribute("data-thread", "t");
  await send("move to next", "ControlOrMeta+Enter");
  await expect(thread).toHaveAttribute("data-thread", "u");
  await send("last row", "ControlOrMeta+Enter");
  await expect(thread).not.toHaveAttribute("data-thread", /^(t|u)$/);
  const created = await thread.getAttribute("data-thread");
  await app.page.locator('[data-session="t"]').click();
  await expect(thread).toHaveAttribute("data-thread", "t");
  await expect(thread.locator('[data-row="user"]').last()).toContainText("move to next");
  await send("new thread", "ControlOrMeta+Alt+Enter");
  await expect
    .poll(async () => [created, "t", "u", null].includes(await thread.getAttribute("data-thread")))
    .toBe(false);
  await expect.poll(() => JSON.stringify(readSession(home, "u"))).toContain("last row");
  await expect.poll(() => JSON.stringify(readSession(home, "t"))).toContain("new thread");
  await app.quit();
});

test("CHAT-01: disabling live formatting preserves Markdown in the editor and in the sent message", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const field = thread.getByRole("textbox", { name: "Message" });
  const raw = "# Title\n- list\n1. one\n- [ ] todo\n> quote\n---\n```js\nlet a = 1;\n```\nend";
  await field.fill(raw);
  const highlight = thread.locator(".composer-editor[data-rich] .composer-highlight");
  await expect(highlight).toBeVisible();
  await chatChoice(app.page, "Rich text composer");
  await expect(highlight).toHaveCount(0);
  await expect(field).toHaveValue(raw);
  await field.press("Enter");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  const events = readSession(home, "t").map((record) => record.event);
  expect(events).toContainEqual(expect.objectContaining({ type: "user", text: raw }));
  await app.quit();
});

test("CHAT-02: code language, indentation and both exits stay inside the draft", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const field = thread.getByRole("textbox", { name: "Message" });
  await field.fill("```");
  await field.press("Enter");
  await expect(field).toHaveValue("```\n\n```");
  await thread.getByRole("button", { name: /Code language:/ }).click();
  await app.page.getByRole("option", { name: "Rust", exact: true }).click();
  await expect(field).toHaveValue("```rust\n\n```");
  await field.press("Tab");
  await expect(field).toHaveValue("```rust\n  \n```");
  await field.press("Shift+Tab");
  await expect(field).toHaveValue("```rust\n\n```");
  await field.press("Enter");
  await field.press("Enter");
  await expect(field).toHaveValue("```rust\n```\n");
  await field.fill("```rust\nfn main() {}\n```");
  await field.press("Enter");
  await expect(field).toHaveValue("```rust\nfn main() {}\n```\n");
  await expect(thread.locator('[data-row="user"]')).toHaveCount(0);
  await app.quit();
});

test("CHAT-31: the stored image is proportional or byte-for-byte original with resizing off", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const buffer = png(2400, 600, [42, 84, 128]);
  const send = async (name: string) => {
    await thread.locator('input[type="file"]').setInputFiles({ name, mimeType: "image/png", buffer });
    await expect(thread.locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(1);
    const field = thread.getByRole("textbox", { name: "Message" });
    await field.fill(name);
    await field.press("Enter");
    await expect(thread.getByRole("img", { name })).toBeVisible();
    const event = readSession(home, "t")
      .map((record) => record.event as { text: string; attachments: string[] })
      .find((event) => event.text === name)!;
    return readFileSync(event.attachments[0]!);
  };
  expect(pngSize(await send("scaled.png"))).toEqual({ width: 2000, height: 500 });
  await chatChoice(app.page, "Resize image attachments");
  expect((await send("original.png")).equals(buffer)).toBe(true);
  await app.quit();
});

for (const shifted of [false, true]) {
  test(
    "CHAT-15: background send keeps the checkout and working source " +
      (shifted ? "with Shift" : "with default shortcut"),
    async ({ launch }) => {
      const home = newHome();
      const project = join(home, "project");
      const cwd = join(home, "other");
      execFileSync("git", ["init", "-q", "-b", "main", project]);
      execFileSync("git", [
        "-C",
        project,
        "-c",
        "user.name=A",
        "-c",
        "user.email=a@example.org",
        "commit",
        "-qm",
        "init",
        "--allow-empty",
      ]);
      execFileSync("git", ["-C", project, "worktree", "add", "-q", "-b", "pear", cwd]);
      seedIndex(home, [{ ...session(cwd, "t", 1), project, command: fakeAgent() }]);
      const app = await launch(home);
      const thread = app.page.getByTestId("chat");
      await expect(thread).toHaveAttribute("data-thread", "t");
      if (shifted) await chatChoice(app.page, "Send shortcut", /Enter always/);
      const field = thread.getByRole("textbox", { name: "Message" });
      await field.fill("hold");
      await field.press(shifted ? "ControlOrMeta+Shift+Enter" : "ControlOrMeta+Enter");
      await expect(thread).not.toHaveAttribute("data-thread", "t");
      await expect(field).toHaveValue("");
      const id = await thread.getAttribute("data-thread");
      await expect.poll(() => readIndex(home).findLast((record) => record.id === id)).toMatchObject({ cwd, project });
      expect(execFileSync("git", ["-C", cwd, "branch", "--show-current"], { encoding: "utf8" }).trim()).toBe("pear");
      const source = app.page.locator('[data-session="t"]');
      const working = app.page.getByRole("button", { name: /^Working\s*1$/, expanded: false });
      await expect(source.or(working).first()).toBeVisible();
      if (!(await source.isVisible())) await working.click();
      await source.click();
      await expect(thread.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
      await expect(thread.locator('[data-row="user"]')).toContainText("hold");
      await app.quit();
    },
  );
}

test("CHAT-06: scrolling up on a narrow thread leaves a single-line draft preview with the caret restored at the end", async ({
  launch,
}) => {
  const home = newHome();
  seedSession(home, "t", records(pairs(120)));
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home);
  const { page } = app;
  const thread = page.getByTestId("chat");
  const field = thread.getByRole("textbox", { name: "Message" });
  const text = "One short draft";
  await field.fill(text);
  await page.setViewportSize({ width: 580, height: 600 });
  const dock = page.getByRole("dialog", { name: "Workspace panel", exact: true });
  const drawer = page.getByRole("dialog", { name: "Threads", exact: true });
  const log = thread.getByRole("log");
  // The panels become sheets over the thread some frames after the window narrows.
  await expect(async () => {
    if (await dock.isVisible()) await page.keyboard.press("Escape");
    if (await drawer.isVisible()) await drawer.locator('[data-session="t"]').first().click({ timeout: 2_000 });
    await log.click({ position: { x: 260, y: 90 }, trial: true, timeout: 1_000 });
  }).toPass({ timeout: 20_000 });
  await log.click({ position: { x: 260, y: 90 } });
  // A single turn of the wheel is lost while the narrowed thread still settles at its end; a user turns on.
  await expect(async () => {
    await page.mouse.wheel(0, -3000);
    await expect(thread.getByRole("button", { name: "Scroll to bottom" })).toBeVisible({ timeout: 1_000 });
  }).toPass({ timeout: 10_000 });
  const preview = thread.getByRole("button", { name: "Expand composer" });
  await expect(preview).toContainText(text);
  await expect(preview).toHaveCSS("white-space", "nowrap");
  await preview.click();
  await expect(field).toBeFocused();
  await expect(field).toHaveValue(text);
  expect(await field.evaluate((el: HTMLTextAreaElement) => [el.selectionStart, el.selectionEnd])).toEqual([
    text.length,
    text.length,
  ]);
  await app.quit();
});

test("CHAT-06: a slow scroll up leaves the end of a thread that is drawn again meanwhile", async ({ launch }) => {
  const home = newHome();
  seedSession(home, "t", records(pairs(40)));
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home);
  const { page } = app;
  const log = page.getByTestId("chat").getByRole("log");
  const left = () => log.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
  await expect(log.getByText("reply 39", { exact: true })).toBeVisible();
  await expect.poll(left).toBeLessThan(2);
  const box = (await log.boundingBox())!;
  const cdp = await page.context().newCDPSession(page);
  // A streamed reply or a resized window draws the thread again. Here its width changes by a pixel in every frame.
  await log.evaluate((el) => {
    let wide = false;
    const frame = () => {
      wide = !wide;
      el.style.marginRight = wide ? "1px" : "";
      requestAnimationFrame(frame);
    };
    frame();
  });
  // Each step is a few pixels, so the first ones end closer to the end than the thread follows from.
  await cdp.send("Input.synthesizeScrollGesture", {
    x: box.x + box.width / 2,
    y: box.y + box.height / 2,
    yDistance: 240,
    speed: 200,
    gestureSourceType: "mouse",
  });
  await expect(page.getByRole("button", { name: "Scroll to bottom" })).toBeVisible();
  expect(await left()).toBeGreaterThan(150);
  await app.quit();
});

for (const git of [true, false]) {
  test("CHAT-07: context after first message " + (git ? "with Git" : "outside Git"), async ({ launch }) => {
    const home = newHome();
    const project = join(home, "project");
    mkdirSync(project);
    if (git) execFileSync("git", ["init", "-q", "-b", "pear", project]);
    seedIndex(home, [{ ...session(project, "t", 1), project, command: fakeAgent() }]);
    const app = await launch(home);
    const { page } = app;
    const thread = page.getByTestId("chat");
    const field = thread.getByRole("textbox", { name: "Message" });
    await field.fill("begin");
    await field.press("Enter");
    await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
    const workspace = thread.locator(".composer-meta").getByRole("button", { name: /^Choose workspace/ });
    if (git) await expect(workspace).toHaveAccessibleName("Choose workspace, pear");
    else await expect(workspace).toHaveCount(0);
    await page.keyboard.press("ControlOrMeta+Comma");
    const settings = page.getByRole("region", { name: "Settings" });
    await settings
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Appearance", exact: true })
      .click();
    await settings.getByRole("region", { name: "Layout and motion", exact: true }).locator("summary").click();
    await settings.getByRole("switch", { name: "Keep composer context visible in active threads" }).click();
    await settings.locator(".settings-close").click();
    await expect(workspace).toHaveCount(0);
    await expect(thread.getByRole("alert")).toHaveCount(0);
    await app.quit();
  });
}

test("CHAT-09: stashed files return with the draft and can be reattached or removed after restart", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  let app = await launch(home);
  const thread = () => app.page.getByTestId("chat");
  const field = () => thread().getByRole("textbox", { name: "Message" });
  const file = { name: "notes.md", mimeType: "text/markdown", buffer: Buffer.from("# Read") };
  const attached = () => thread().locator('[data-slot="attachment"][data-state="done"]');
  await thread().locator('input[type="file"]').setInputFiles(file);
  await expect(attached()).toHaveCount(1);
  await field().fill("read these notes");
  await field().press("ControlOrMeta+s");
  await expect(field()).toHaveValue("");
  await expect(attached()).toHaveCount(0);
  await field().press("ControlOrMeta+s");
  await expect(field()).toHaveValue("read these notes");
  await expect(attached()).toHaveCount(1);
  await field().press("ControlOrMeta+s");
  await expect(field()).toHaveValue("");
  const stored = () => app.page.evaluate(() => localStorage.getItem("ade:composer-stash:v1"));
  await expect.poll(stored).toContain("read these notes");
  // The test harness's native quit bypasses the renderer's pending draft writes.
  // Use the keyboard path so that the last attachment removal reaches the index.
  const exit = once(app.process, "exit");
  await app.page.keyboard.press("ControlOrMeta+q");
  await app.page.keyboard.press("ControlOrMeta+q").catch((error: unknown) => {
    if (!(error instanceof Error && error.message.includes("Target page, context or browser has been closed")))
      throw error;
  });
  expect(await exit).toEqual([0, null]);
  app = await launch(home);
  await expect(field()).toBeVisible();
  await expect.poll(stored).toContain("read these notes");
  await expect(thread().locator("[data-prompt-stash-badge]")).toBeVisible();
  await expect(attached()).toHaveCount(0);
  await field().click();
  await field().press("ControlOrMeta+s");
  await expect(field()).toHaveValue("read these notes");
  await expect(thread().getByRole("alert")).toContainText("notes.md");
  await expect(thread().getByRole("button", { name: "Remove unavailable attachments" })).toBeVisible();
  const choose = app.page.waitForEvent("filechooser");
  await thread().getByRole("button", { name: "Attach again" }).click();
  await (await choose).setFiles(file);
  await expect(attached()).toHaveCount(1);
  await expect(thread().getByRole("button", { name: "Attach again" })).toHaveCount(0);
  await app.quit();
});

test("CHAT-22: provider commands are only available at the start but /model starts another line", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home, { ADE_FAKE_COMMANDS: "review,model,skill:review-notes" });
  const field = app.page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  await field.pressSequentially("/rev");
  await expect(app.page.getByRole("option", { name: /^\/review\b/ })).toBeVisible();
  await expect(app.page.getByRole("option", { name: /skill:review-notes/ })).toBeVisible();
  await field.fill("intro\n");
  await field.pressSequentially("/rev");
  await expect(app.page.getByRole("option", { name: /skill:review-notes/ })).toBeVisible();
  await expect(app.page.getByRole("option", { name: /^\/review\b/ })).toHaveCount(0);
  await field.fill("intro\n");
  await field.pressSequentially("/mod");
  await app.page.getByRole("option", { name: /\/model/ }).click();
  await expect(field).toHaveValue("intro\n/model ");
  await app.quit();
});

test("CHAT-23 and CHAT-24: slash visibility, hidden skills and intact local skill expansion", async ({ launch }) => {
  const home = newHome();
  const dir = join(home, ".agents", "skills", "pear");
  mkdirSync(dir, { recursive: true });
  const skill = join(dir, "SKILL.md");
  writeFileSync(skill, "---\r\nname: pear\r\ndescription: Check fruit\r\n---\r\nCheck the pears.\r\n");
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ hidden_skills: ["peach"] }));
  const app = await launch(home, { ADE_FAKE_COMMANDS: "review,skill:pear,skill:peach" });
  const { page } = app;
  const field = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  const type = async (prefix: string) => {
    await field.fill("");
    await field.pressSequentially(prefix);
  };
  for (const prefix of ["/", "$", ":"]) {
    await type(prefix);
    await expect(page.getByRole("option", { name: /pear/ })).toBeVisible();
    await expect(page.getByRole("option", { name: /peach/ })).toHaveCount(0);
  }
  await field.press("Escape");
  await chatChoice(page, "Show skills in the slash menu");
  await type("/");
  await expect(page.getByRole("option", { name: /review/ })).toBeVisible();
  await expect(page.getByRole("option", { name: /pear/ })).toHaveCount(0);
  await type("$pe");
  await page.getByRole("option", { name: /pear/ }).click();
  await expect(field).toHaveValue("/skill:pear ");
  await type("Please :pea");
  await page.getByRole("option", { name: /pear/ }).click();
  await expect(field).toHaveValue("Please Check the pears.");
  writeFileSync(skill, "---\nname: pear\ndescription: Interrupted");
  await type("Keep this :pea");
  await page.getByRole("option", { name: /pear/ }).click();
  await expect(page.getByRole("alert")).toContainText("could not be read");
  await expect(field).toHaveValue("Keep this :pea");
  await app.quit();
});

test("CHAT-11: the compact menu keeps all three picker shortcuts and target sizes", async ({ launch }) => {
  const home = newHome();
  const agent = join(home, "pickers.cjs");
  writeFileSync(
    agent,
    String.raw`
const options = [
  ["model", "Model", "Small", "Large"],
  ["thought_level", "Effort", "Low", "High"],
  ["mode", "Mode", "Ask", "Plan"]
].map(([id,name,a,b])=>({id,name,category:id,type:"select",currentValue:a,options:[a,b].map(value=>({value,name:value}))}));
require("node:readline").createInterface({ input: process.stdin }).on("line", line=>{
  const {id,method,params}=JSON.parse(line);
  if(id==null)return;
  if(method==="session/set_config_option") options.find(o=>o.id===params.configId).currentValue=params.value;
  const result=method==="initialize"?{protocolVersion:1,agentCapabilities:{}}:{sessionId:"picker-test",configOptions:options};
  process.stdout.write(JSON.stringify({jsonrpc:"2.0",id,result})+"\n");
});
`,
  );
  seedIndex(home, [{ ...session(home, "t", 1), command: [process.execPath, agent] }]);
  const app = await launch(home);
  const { page } = app;
  await page.setViewportSize({ width: 840, height: 720 });
  const panel = page.getByRole("dialog", { name: "Workspace panel", exact: true });
  await expect(panel).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  const thread = page.getByTestId("chat");
  const field = thread.getByRole("textbox", { name: "Message" });
  const compact = thread.getByRole("button", { name: "More composer controls" });
  await expect(compact).toBeVisible();
  await compact.click();
  await expect(page.getByRole("menuitemradio", { name: "Small", exact: true })).toHaveAttribute("aria-checked", "true");
  await page.keyboard.press("Escape");
  await field.fill("keep me");
  await field.press("ControlOrMeta+Shift+m");
  await expect(page.getByRole("textbox", { name: "Search models" })).toBeFocused();
  await page.keyboard.press("ControlOrMeta+2");
  await expect(field).toBeFocused();
  await field.press("ControlOrMeta+Shift+e");
  const option = (name: string) => page.getByRole("menuitemradio", { name, exact: true });
  await expect(option("Large")).toHaveAttribute("aria-checked", "true");
  await expect(option("Low")).toBeFocused();
  await option("High").click();
  await expect(field).toBeFocused();
  await field.press("ControlOrMeta+Shift+a");
  await compact.click();
  await expect(option("High")).toHaveAttribute("aria-checked", "true");
  await expect(option("Plan")).toHaveAttribute("aria-checked", "true");
  await page.keyboard.press("Escape");
  await expect(field).toHaveValue("keep me");
  for (const [button, width, height] of [
    [compact, 28, 24],
    [thread.locator(".composer-primary").last(), 32, 32],
  ] as const) {
    await expect(button).toHaveCSS("width", width + "px");
    await expect(button).toHaveCSS("height", height + "px");
  }
  await app.quit();
});

test("CHAT-53: find temporarily reveals a hidden reply in zen", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ tool_calls: "zen" }));
  seedSession(
    home,
    "t",
    records([
      { type: "user", text: "Check the plan", attachments: [] },
      { type: "turn_start" },
      { type: "agent_text", text: "Intermediate finding" },
      { type: "thought", text: "Choose an approach" },
      { type: "agent_text", text: "Final result" },
      { type: "turn_end", stop_reason: "end_turn", tokens: null },
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const replies = thread.locator('[data-row="text"] [data-cite-source]');
  await expect(replies).toHaveText(["Final result"]);
  await thread.getByRole("log").click();
  await app.page.keyboard.press("ControlOrMeta+f");
  const find = thread.getByRole("textbox", { name: "Find in thread" });
  await find.fill("Intermediate");
  await expect(thread.getByRole("search")).toContainText("1 of 1");
  await expect(thread.getByText("Intermediate finding")).toBeInViewport();
  await find.press("Escape");
  await expect(replies).toHaveText(["Final result"]);
  await app.quit();
});

test("CHAT-29: sent skill and session chips distinguish missing sessions and ignore code", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 2), session(home, "u", 1)]);
  seedSession(
    home,
    "t",
    records([
      { type: "user", text: "/skill:review @thread:u agent://threads/deleted `@thread:example`", attachments: [] },
      { type: "agent_text", text: "Ready." },
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const row = thread.locator('[data-row="user"]');
  await expect(row.getByText("review", { exact: true })).toBeVisible();
  await expect(row.locator("[data-unavailable]")).toHaveText(["Session unavailable"]);
  await expect(row.getByRole("link")).toHaveCount(1);
  await row.getByRole("link", { name: "U", exact: true }).click();
  await expect(thread).toHaveAttribute("data-thread", "u");
  await app.quit();
});

test("CHAT-56: mixed history stays virtualized while scrolling past rich replies", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "long", 1)]);
  const image = png(40, 20, [160, 64, 32]).toString("base64");
  const history = pairs(1100, (n) => "## Result " + n + "\n\n**Complete**\n\n- One\n- Two");
  seedSession(
    home,
    "long",
    records([
      ...history,
      { type: "thought", text: "First line\nSecond line\nIntermediate reasoning" },
      { type: "agent_image", mime: "image/png", data: image },
      { type: "plan", entries: [{ content: "Review measurements", status: "completed" }] },
      { type: "agent_text", text: "Finished" },
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread.getByText("Finished", { exact: true })).toBeInViewport();
  await expect(thread.locator('[data-row="plan"]')).toContainText("Review measurements");
  await expect(thread.locator('[data-row="image"] img')).toBeVisible();
  const thought = thread.getByRole("button", { name: "Thinking" });
  await thought.click();
  await expect(thought).toHaveAttribute("aria-expanded", "true");
  await expect(thread.getByText("Intermediate reasoning")).toBeVisible();
  await thought.click();
  await expect(thought).toHaveAttribute("aria-expanded", "false");
  await expect(thread.getByText("First line Second line", { exact: true })).toBeVisible();
  await expect(thread.getByText("Intermediate reasoning")).toHaveCount(0);
  const log = thread.getByRole("log");
  const metrics = await log.evaluate(async (node) => {
    const frame = () => new Promise<number>((resolve) => requestAnimationFrame(resolve));
    const intervals: number[] = [];
    // Measuring a rich row replaces the 64px estimate and adjusts scrollTop.
    // Distance from the end stays stable across those corrections above the viewport.
    const fromEnd = () => node.scrollHeight - node.clientHeight - node.scrollTop;
    const start = fromEnd();
    let last = await frame();
    let maxRows = 0;
    for (let i = 0; i < 190; i++) {
      node.scrollTop -= 64;
      const next = await frame();
      if (i >= 10) intervals.push(next - last);
      last = next;
      maxRows = Math.max(maxRows, node.querySelectorAll("[data-row]").length);
    }
    intervals.sort((a, b) => a - b);
    return {
      maxRows,
      distance: fromEnd() - start,
      median: intervals[Math.floor(intervals.length / 2)]!,
      p95: intervals[Math.ceil(intervals.length * 0.95) - 1]!,
      worst: intervals.at(-1)!,
    };
  });
  console.log("CHAT-56", JSON.stringify(metrics));
  expect(metrics.distance).toBeGreaterThan(6000);
  expect(metrics.maxRows).toBeLessThan(60);
  await expect(thread.getByRole("heading", { name: /Result / }).first()).toBeAttached();
  await app.quit();
});

test("CHAT-32: a local folder is referenced without uploading its contents", async ({ launch }) => {
  const home = newHome();
  const picked = join(home, "picked folder");
  mkdirSync(picked);
  writeFileSync(join(picked, "note.txt"), "not an attachment");
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home, { ADE_FAKE_PICKED_FOLDER: picked });
  const thread = app.page.getByTestId("chat");
  const field = thread.getByRole("textbox", { name: "Message" });
  await field.fill("Read");
  await thread.getByRole("button", { name: "Add files and more" }).click();
  await app.page.getByRole("menuitem", { name: "Folder…", exact: true }).click();
  await expect(field).toHaveValue("Read @" + picked + " ");
  await expect(thread.locator('[data-slot="attachment"]')).toHaveCount(0);
  await app.quit();
});

test("CHAT-32: a dropped local folder stays a reference", async ({ launch }) => {
  const home = newHome();
  const folder = join(home, "dropped");
  mkdirSync(folder);
  writeFileSync(join(folder, "note.txt"), "not an attachment");
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const helper = process.platform === "darwin" && process.env.ADE_TEST_NATIVE_DROP;
  // Only CDP needs the folder chooser. A native drop must supply the path itself.
  const app = await launch(home, helper ? {} : { ADE_FAKE_PICKED_FOLDER: folder });
  const thread = app.page.getByTestId("chat");
  const field = thread.getByRole("textbox", { name: "Message" });
  await field.fill("Read");
  const box = (await field.boundingBox())!;
  if (helper) {
    execFileSync(helper, [String(app.process.pid), String(box.x + 8), String(box.y + 8), folder], { timeout: 10000 });
  } else {
    const cdp = await app.page.context().newCDPSession(app.page);
    for (const type of ["dragEnter", "dragOver", "drop"] as const) {
      await cdp.send("Input.dispatchDragEvent", {
        type,
        x: box.x + 8,
        y: box.y + 8,
        data: { items: [], files: [folder], dragOperationsMask: 1 },
      });
    }
  }
  await expect(field).toHaveValue("Read @" + folder + " ");
  await expect(thread.locator('[data-slot="attachment"]')).toHaveCount(0);
  await app.quit();
});

test("KEY-03 KEY-10..14: CLI line editing stays within the current line and does not send", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const mac = process.platform === "darwin";
  freeCliKeys(home, "terminal::ToggleTerminal", "ade::CommandPalette", "ade::CloseTab", "ade::ShowUsage");
  const { page, quit } = await launch(home);
  const field = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  const pos = () => field.evaluate((node: HTMLTextAreaElement) => node.selectionStart);
  const move = (n: number) =>
    field.evaluate((node: HTMLTextAreaElement, offset) => node.setSelectionRange(offset, offset), n);
  await field.fill("one");
  await field.press("Control+j");
  await field.press("Shift+Enter");
  await expect(field).toHaveValue("one\n\n");
  await field.press("Alt+Enter");
  await expect(field).toHaveValue("one\n\n\n");
  const sample = "one\nfoo-bar  🐝\nend";
  await field.fill(sample);
  for (const [left, right] of [
    ["Home", "End"],
    // Off macOS Ctrl+A selects everything, checked below.
    [mac ? "Control+a" : "Home", "Control+e"],
    ["Meta+ArrowLeft", "Meta+ArrowRight"],
  ]) {
    await move(9);
    await field.press(left);
    expect(await pos(), left).toBe(4);
    await field.press(right);
    expect(await pos(), right).toBe(15);
  }
  if (!mac) {
    await field.press("Control+a");
    expect(await field.evaluate((node: HTMLTextAreaElement) => [node.selectionStart, node.selectionEnd])).toEqual([
      0,
      sample.length,
    ]);
  }
  for (const [left, right] of [
    ["Alt+ArrowLeft", "Alt+ArrowRight"],
    ["Control+ArrowLeft", "Control+ArrowRight"],
    ["Alt+b", "Alt+f"],
  ]) {
    await move(15);
    await field.press(left);
    expect(await pos(), left).toBe(13);
    await field.press(left);
    expect(await pos(), left).toBe(4);
    await field.press(right);
    expect(await pos(), right).toBe(11);
  }
  for (const stroke of ["Control+w", "Control+h", "Control+Backspace", "Alt+Backspace"]) {
    await field.fill(sample);
    await move(13);
    await field.press(stroke);
    await expect(field).toHaveValue("one\n🐝\nend");
  }
  for (const stroke of ["Control+u", "Meta+Backspace"]) {
    await field.fill(sample);
    await move(8);
    await field.press(stroke);
    await expect(field).toHaveValue("one\nbar  🐝\nend");
    await field.press(stroke);
    await expect(field).toHaveValue("onebar  🐝\nend");
  }
  await field.fill(sample);
  await move(8);
  await field.press("Control+k");
  await expect(field).toHaveValue("one\nfoo-\nend");
  await field.press("Control+k");
  await expect(field).toHaveValue("one\nfoo-\nend");
  await expect(page.getByTestId("chat").locator('[data-row="user"]')).toHaveCount(0);
  await quit();
});

test("KEY-33 KEY-34 KEY-35 KEY-36 KEY-42: the CLI's history, stash, kill ring and undo keys work in the message field", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  seedSession(home, "t", records(pairs(2)));
  freeCliKeys(home, "ade::QuickOpen", "ade::NewSession", "ade::CommandPalette", "ade::CloseTab");
  const { page, quit } = await launch(home);
  const chat = page.getByTestId("chat");
  const field = chat.getByRole("textbox", { name: "Message" });
  const pos = () => field.evaluate((node: HTMLTextAreaElement) => node.selectionStart);
  const move = (n: number) =>
    field.evaluate((node: HTMLTextAreaElement, offset) => node.setSelectionRange(offset, offset), n);
  await expect(chat.locator('[data-row="text"]')).toHaveCount(2);

  await field.click();
  for (const text of ["prompt 1", "prompt 0"]) {
    await field.press("Control+p");
    await expect(field).toHaveValue(text);
  }
  await field.press("Control+n");
  await expect(field).toHaveValue("prompt 1");
  await field.press("Control+n");
  await expect(field).toHaveValue("");
  // In a draft they move between its lines and recall nothing.
  await field.fill("first\nsecond");
  await field.press("Control+p");
  expect(await pos()).toBe(5);
  await field.press("Control+n");
  expect(await pos()).toBeGreaterThan(5);
  await expect(field).toHaveValue("first\nsecond");

  await field.press("Control+s");
  await expect(field).toHaveValue("");
  await expect(chat.locator("[data-prompt-stash-badge]")).toBeVisible();
  await field.press("Control+s");
  await expect(field).toHaveValue("first\nsecond");
  await expect(chat.locator("[data-prompt-stash-badge]")).toHaveCount(0);

  for (const stroke of ["Alt+d", "Alt+Delete", "Control+Delete"]) {
    await field.fill("one two\nthree");
    await move(3);
    await field.press(stroke);
    await expect(field).toHaveValue("one\nthree");
    // The word stops at the end of its line.
    await field.press(stroke);
    await expect(field).toHaveValue("one\nthree");
  }
  await field.fill("alpha beta");
  await field.press("Control+w");
  await expect(field).toHaveValue("alpha ");
  await field.press("Control+y");
  await expect(field).toHaveValue("alpha beta");
  await field.press("Alt+y");
  await expect(field).toHaveValue("alpha  two");
  for (const [stroke, left] of [
    ["Control+Shift+Minus", "alpha beta"],
    ["Control+Shift+Minus", "alpha "],
    ["Control+Shift+Minus", "alpha beta"],
  ] as const) {
    await field.press(stroke);
    await expect(field).toHaveValue(left);
  }
  await expect(chat.locator('[data-row="user"]')).toHaveCount(2);
  await quit();
});

test("DYN-15: a long paste is one tag with a box of its first lines, and the message carries all of it", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  freeCliKeys(home, "ade::CloseTab");
  const { page, quit } = await launch(home);
  const chat = page.getByTestId("chat");
  const field = chat.getByRole("textbox", { name: "Message" });
  const box = chat.getByRole("note", { name: "Pasted text" });
  const paste = (text: string) =>
    field.evaluate((target, text) => {
      const data = new DataTransfer();
      data.setData("text/plain", text);
      target.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
    }, text);
  const log = Array.from({ length: 12 }, (_, i) => `log line ${i + 1}`).join("\n");
  const tag = "[Pasted text #1 +12 lines]";
  await field.click();
  await field.pressSequentially("Read ");
  await paste(log);
  await expect(field).toHaveValue(`Read ${tag}`);
  await expect(box.locator("pre")).toHaveText(log.split("\n").slice(0, 6).join("\n"));
  await expect(box).toContainText("… 6 more lines");
  // A low window has no room for the box, and the tag stays.
  const [width, height] = await page.evaluate(() => [innerWidth, innerHeight]);
  const cdp = await page.context().newCDPSession(page);
  const metrics = { width: width!, deviceScaleFactor: 2, mobile: false };
  await cdp.send("Emulation.setDeviceMetricsOverride", { ...metrics, height: 440 });
  await expect(box).toBeHidden();
  await expect(field).toHaveValue(`Read ${tag}`);
  await cdp.send("Emulation.setDeviceMetricsOverride", { ...metrics, height: height! });
  await expect(box).toBeVisible();
  await field.press("Home");
  await expect(box).toHaveCount(0);
  await field.press("End");
  // The same paste at its tag writes it out in one undo step, and so does a double-click.
  await paste(log);
  await expect(field).toHaveValue(`Read ${log}`);
  await field.press("ControlOrMeta+z");
  await expect(field).toHaveValue(`Read ${tag}`);
  await field.dblclick({ position: { x: 90, y: 14 } });
  await expect(field).toHaveValue(`Read ${log}`);
  await field.press("ControlOrMeta+z");
  await expect(field).toHaveValue(`Read ${tag}`);
  await field.press("End");
  await field.press("Backspace");
  await expect(field).toHaveValue("Read ");
  await field.press("ControlOrMeta+z");
  await expect(field).toHaveValue(`Read ${tag}`);
  // The keys that delete a word take the tag whole too.
  await field.press("End");
  for (const stroke of ["Alt+Backspace", "Control+w"]) {
    await field.press(stroke);
    await expect(field).toHaveValue("Read ");
    await field.press("Control+y");
    await expect(field).toHaveValue(`Read ${tag}`);
  }
  // Copy and Cut hand over the text, for a field that knows nothing of the tag.
  const taken = (type: "copy" | "cut") =>
    field.evaluate((target: HTMLTextAreaElement, type) => {
      target.select();
      const data = new DataTransfer();
      target.dispatchEvent(new ClipboardEvent(type, { clipboardData: data, bubbles: true, cancelable: true }));
      return data.getData("text/plain");
    }, type);
  expect(await taken("copy")).toBe(`Read ${log}`);
  await expect(field).toHaveValue(`Read ${tag}`);
  expect(await taken("cut")).toBe(`Read ${log}`);
  await expect(field).toHaveValue("");
  await field.press("ControlOrMeta+z");
  await expect(field).toHaveValue(`Read ${tag}`);
  // The stored draft and the message hold the text, never the tag.
  await expect.poll(() => readIndex(home).findLast((record) => record.id === "t")?.draft).toBe(`Read ${log}`);
  await field.press("Enter");
  await expect(field).toHaveValue("");
  await expect(chat.locator('[data-row="user"]')).toContainText("log line 12");
  await expect(chat.locator('[data-row="user"]')).not.toContainText("Pasted text");
  // The message is gone and, once its turn has ended, its tag with it: what was removed comes back as the text.
  await expect(chat.getByText("Message sent", { exact: true })).toBeAttached();
  await field.press("Control+y");
  await expect(field).toHaveValue(log);
  await quit();
});
