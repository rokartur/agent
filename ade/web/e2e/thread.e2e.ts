import { expect, newHome, readIndex, seedIndex, seedSession, test } from "./app";
import type { Page } from "@playwright/test";

const session = (id: string, updated: number) => ({
  id,
  title: id.toUpperCase(),
  cwd: process.cwd(),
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
  seedIndex(home, [session("t", 2), session("u", 1)]);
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
  await expect.poll(kinds).toEqual(["user", "footer", "thought", "tools", "text"]);
  await expect(thread.locator('[data-row="footer"]')).toContainText("Worked for 5 s");
  await expect(thread.locator('[data-row="footer"]')).toContainText("14k in, 300 out");
  await expect(thread.getByRole("heading", { name: "Fixed" })).toBeVisible();
  await expect(thread.getByRole("table")).toContainText("build");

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
  seedIndex(home, [session("long", 1)]);
  seedSession(home, "long", records(pairs(1_000)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread.getByText("reply 999", { exact: true })).toBeInViewport();
  expect(await thread.locator("[data-row]").count()).toBeLessThan(60);
  await app.quit();
});

test("mod+f finds in the thread, steps to each match off screen and paints the one shown", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("long", 1)]);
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
  seedIndex(home, [session("long", 1)]);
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

test("a thread marks where the events since the last visit start, and leaving it moves the mark", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session("t", 2), seen: 1 }, session("u", 1)]);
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
