import { expect, newHome, readIndex, seedIndex, seedSession, test } from "./app";

const session = (id: string, updated: number, more: Record<string, unknown> = {}) => ({
  id,
  title: id.toUpperCase(),
  cwd: process.cwd(),
  updated,
  command: [],
  ...more,
});
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * (seq + 1), event }));
const unread = (home: string, id: string) =>
  readIndex(home)
    .filter((record) => record.id === id)
    .at(-1)?.unread ?? false;

// Ports the gpui ADE's the_bell_lists_a_turn_finished_elsewhere_and_mark_all_read_clears_it_from_the_bell_and_the_activity_page.
test("the bell lists a turn finished elsewhere, and mark all read clears it from the bell and the activity page", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session("first", 1, { unread: true }), session("second", 2)]);
  seedSession(
    home,
    "first",
    records([
      { type: "user", text: "go", attachments: [] },
      { type: "turn_start" },
      { type: "agent_text", text: "All done." },
      { type: "turn_end", stop_reason: "end_turn", tokens: null },
    ]),
  );
  const app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "second");
  await app.page.getByRole("button", { name: "Notifications, 1 waiting" }).click();
  await expect(app.page.getByRole("list", { name: "Waiting sessions" })).toContainText("FIRST");
  await app.page.getByRole("button", { name: "Show activity" }).click();

  const page = app.page.getByRole("region", { name: "Activity" });
  await expect(page.getByRole("button", { name: "FIRST, Finished, unread" })).toBeVisible();
  await expect(page.getByRole("article", { name: "FIRST" })).toContainText("All done.");
  await page.getByRole("button", { name: "Mark all read" }).click();
  await expect(page.getByRole("button", { name: "FIRST, Finished", exact: true })).toBeVisible();
  await expect(app.page.getByRole("button", { name: "Notifications", exact: true })).toBeVisible();
  expect(unread(home, "first")).toBe(false);
  await app.quit();
});

test("a session opened from the bell stops waiting", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("first", 1, { unread: true }), session("second", 2)]);
  const app = await launch(home);
  await app.page.getByRole("button", { name: "Notifications, 1 waiting" }).click();
  await app.page.getByRole("list", { name: "Waiting sessions" }).getByRole("button", { name: /FIRST/ }).click();
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  await expect(app.page.getByRole("button", { name: "Notifications", exact: true })).toBeVisible();
  await expect.poll(() => unread(home, "first")).toBe(false);
  await app.quit();
});

test("selected activity entries can be marked read or archived together", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("first", 1, { unread: true }), session("second", 2, { unread: true }), session("chat", 3)]);
  for (const id of ["first", "second"]) {
    seedSession(home, id, records([{ type: "turn_start" }, { type: "turn_end", stop_reason: "end_turn" }]));
  }
  const app = await launch(home);
  await app.page.getByRole("button", { name: "Notifications, 2 waiting" }).click();
  await app.page.getByRole("button", { name: "Show activity" }).click();
  const page = app.page.getByRole("region", { name: "Activity" });
  const first = page.getByRole("button", { name: /^FIRST,/ });
  const second = page.getByRole("button", { name: /^SECOND,/ });
  await first.click();
  await second.click({ modifiers: ["Shift"] });
  await expect(page.getByText("2 selected")).toBeVisible();
  await page.getByRole("button", { name: "Mark read" }).click();
  await expect.poll(() => [unread(home, "first"), unread(home, "second")]).toEqual([false, false]);
  await first.click();
  await second.click({ modifiers: ["ControlOrMeta"] });
  await page.getByRole("button", { name: "Archive" }).click();
  await expect(page.getByText("No activity yet")).toBeVisible();
  await app.quit();
});
