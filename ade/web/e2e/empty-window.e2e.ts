import { expect, newHome, seedSession, test } from "./app";
import { composer, desktopHome, FAST, front } from "./desktop-fixtures";

test("WIN-24: history can leave no active thread without losing the saved draft", async ({ launch }) => {
  const app = await launch(newHome(), FAST);
  const { page } = app;
  await page.getByRole("button", { name: "Start without a project" }).click();
  await composer(page).fill("Saved before leaving");
  await page.getByRole("button", { name: "Go back", exact: true }).click();
  await expect(page.locator("header.window-titlebar")).toContainText("No active thread");
  await expect(page.getByText("Pick a thread to continue", { exact: true })).toBeVisible();
  await expect(page.getByText("Select an existing thread or create a new one to get started.")).toBeVisible();
  await page.getByRole("button", { name: "Go forward", exact: true }).click();
  await expect(composer(page)).toHaveValue("Saved before leaving");
  await app.quit();
});

test("WIN-24: reopening a populated thread never paints the empty conversation or home view", async ({ launch }) => {
  const home = desktopHome();
  seedSession(home, "a", [{ seq: 1, at: 1, event: { type: "user", text: "Existing conversation", attachments: [] } }]);
  const app = await launch(home, FAST);
  const { page } = app;
  await front(page, "a");
  await app.quit();

  // Started anew, no frame until the thread stands may show an empty view.
  const again = await launch(home, FAST);
  const user = again.page.getByTestId("chat").locator('[data-row="user"]');
  const seen = () =>
    again.page.evaluate(() => ({
      empty: !!document.querySelector('.home-empty, [aria-label="No active thread"], .chat-body[data-empty="true"]'),
      thread: document.querySelector('[data-testid="chat"] [data-row="user"]') !== null,
    }));
  for (let frame = await seen(); !frame.thread; frame = await seen()) expect(frame.empty).toBe(false);
  await front(again.page, "a");
  await expect(user).toContainText("Existing conversation");
  await again.quit();
});
