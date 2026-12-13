import { expect, newHome, seedIndex, seedSession, test } from "./app";

const session = (id: string, updated: number) => ({
  id,
  title: id.toUpperCase(),
  cwd: process.cwd(),
  updated,
  command: [],
});
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * seq, event }));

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
  const events = Array.from({ length: 1_000 }, (_, n) => [
    { type: "user", text: `prompt ${n}`, attachments: [] },
    { type: "agent_text", text: `reply ${n}` },
  ]).flat();
  seedSession(home, "long", records(events));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread.getByText("reply 999", { exact: true })).toBeInViewport();
  expect(await thread.locator("[data-row]").count()).toBeLessThan(60);
  await app.quit();
});
