import { expect, FAKE_CHUNKS, show, test } from "./app";

test("the home page names the app's version and its Chromium", async ({ app }) => {
  await show(app, "/");
  await expect(app.getByRole("heading", { level: 1 })).toHaveText(/^ADE \d+\.\d+\.\d+$/);
  await expect(app.getByText(/^Chromium \d+\.\d+\.\d+\.\d+$/)).toBeVisible();
});

test("8 fake agent sessions stream every chunk through the IPC contract", async ({ app }) => {
  await show(app, "/streams");
  await expect(app.getByRole("status")).toHaveText(/^done in \d+ ms$/, { timeout: 30_000 });
  const sessions = app.getByRole("region", { name: /^session \d+$/ });
  await expect(sessions).toHaveCount(8);
  for (const session of await sessions.all()) {
    await expect(session.getByRole("heading")).toHaveText(new RegExp(`: ${FAKE_CHUNKS} chunks$`));
  }
});
