import type { Page } from "@playwright/test";
import { readIndex } from "./app";
import { chat, dialog, input, openSource, submit } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";

const draft = "Start a fresh inventory from the attached list.";
const filename = "fresh-inventory.md";
const body = "Green Anjou, 27.";
const banner = (page: Page) => chat(page).getByText("Your next message starts a fresh session", { exact: true });
const attachment = (page: Page) => chat(page).locator('[data-slot="attachment"]').filter({ hasText: filename });
const keep = (page: Page) => chat(page).getByRole("button", { name: "Keep the current session", exact: true });
const saved = (shared: Shared, id: string) => readIndex(shared.home).findLast((record) => record.id === id);

async function arm(page: Page) {
  await submit(page, "/clear ");
  await expect(banner(page)).toBeVisible();
  await expect(dialog(page, "/clear")).toHaveCount(0);
  await expect(input(page)).toBeFocused();
}

async function prepare(shared: Shared, relayWindow = false) {
  const source = await openSource(shared, { relayWindow });
  const { page, id } = source;
  await arm(page);
  await input(page).fill(draft);
  await chat(page)
    .locator('input[type="file"]')
    .setInputFiles({ name: filename, mimeType: "text/markdown", buffer: Buffer.from(body) });
  await expect(attachment(page)).toHaveAttribute("data-state", "done");
  await expect
    .poll(() => saved(shared, id))
    .toMatchObject({ draft, draft_fresh: true, draft_attachments: [expect.any(String)] });
  return source;
}

async function unchanged(page: Page, id: string, shared: Shared) {
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(banner(page)).toBeVisible();
  await expect(input(page)).toHaveValue(draft);
  await expect(chat(page).getByRole("list", { name: "Queued messages" })).toHaveCount(0);
  await expect(attachment(page)).toHaveAttribute("data-state", "done");
  expect(shared.model.requests).toHaveLength(1);
  expect(shared.model.received(body)).toBe(false);
  expect(shared.model.received(draft)).toBe(false);
}

test("/clear interrupted by a thread switch or restart never sends the saved text to the source", async ({
  shared,
}) => {
  const { page, app, id, server, relay } = await prepare(shared, true);
  const before = server.history();
  await relay!.hold();
  try {
    await input(page).press("Enter");
    await relay!.held();
    await page.keyboard.press("ControlOrMeta+n");
    await expect(chat(page)).not.toHaveAttribute("data-thread", id);
    await expect(input(page)).toHaveValue("");
    await expect(banner(page)).toHaveCount(0);
  } finally {
    await relay!.release();
  }
  await page
    .locator('[data-session="' + id + '"]')
    .first()
    .click();
  await unchanged(page, id, shared);
  expect(server.history()).toEqual(before);
  await app.quit();
  await shared.stopServer();
  const again = await shared.open();
  await unchanged(again.page, id, shared);
  await input(again.page).press("Enter");
  await expect(chat(again.page).getByRole("alert")).toContainText("Send again to confirm");
  await unchanged(again.page, id, shared);
  await keep(again.page).click();
  await expect(banner(again.page)).toHaveCount(0);
});
