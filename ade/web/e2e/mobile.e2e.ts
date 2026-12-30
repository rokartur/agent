// The paired device end to end (MOB-01…MOB-08) against a fake computer: pairing and revocation, the shared session
// views over the network, offline reading and sending, private sessions, keyboard and touch, widgets, settings.
// Run with e2e/mobile.config.ts; the app's own suite (playwright.config.ts) uses its own CDP fixtures.
import type { Page } from "@playwright/test";
import { deviceData, expect, pair, test } from "./mobile-fixtures";

async function expandComposer(page: Page) {
  const expand = page.getByRole("button", { name: "Expand composer" });
  const field = page.locator('textarea[data-slot="prompt-input-textarea"]');
  // A restored attachment expands the composer by itself, which can take the button away before the click.
  await expect(async () => {
    if (await expand.isVisible()) await expand.click({ timeout: 1000 });
    await expect(field).toBeVisible({ timeout: 1000 });
  }).toPass({ timeout: 10_000 });
  return field;
}

test("pairs from the link, takes the code out of the address, and shows what the computer allowed", async ({
  page,
  host,
  problems,
}) => {
  const code = host.code();
  await page.goto(`${host.origin}/mobile.html#token=${code}`);
  await expect(page.getByRole("heading", { name: "Pair this device?" })).toBeVisible();
  expect(page.url()).not.toContain(code);
  expect(await page.evaluate(() => location.href)).not.toContain(code);
  await page.getByRole("button", { name: "Pair", exact: true }).click();
  await expect(page.getByRole("heading", { name: `Paired with ${host.name}` })).toBeVisible();
  await expect(page.getByRole("region", { name: "Allowed", exact: true })).toContainText("Operate tasks");
  // What the computer leaves out for every device is said before it is missed.
  await expect(page.getByRole("region", { name: "Not offered by this computer" })).toContainText("Terminals");
  expect(host.pairedClients()).toHaveLength(1);
  expect(host.pairedClients()[0]?.label).toMatch(/Android/);
  await page.getByRole("button", { name: "Continue" }).click();
  await expect(page.getByRole("button", { name: /Release notes/ }).first()).toBeVisible();
  // The code works once.
  const again = await page.request.post(`${host.origin}/client/v1/pair`, {
    headers: { "X-Agent-Client": "1", "Content-Type": "application/json" },
    data: { code, label: "Other" },
  });
  expect(again.status()).toBe(403);
  expect(await deviceData(page)).not.toContain(code);
  expect(problems).toEqual([]);
});

test("reads offline from what it kept, labelled stale, and sends the queued message once back", async ({
  page,
  host,
  context,
}) => {
  await pair(page, host);
  await page
    .getByRole("button", { name: /Fix the flaky test/ })
    .first()
    .click();
  await expect(page.getByText("Answer in Fix the flaky test.")).toBeVisible();
  await page.waitForTimeout(1000);
  await context.setOffline(true);
  await host.stop();
  await page.reload();
  await expect(page.getByText("Answer in Fix the flaky test.")).toBeVisible();
  await expect(page.getByTestId("stale").first()).toBeVisible();
  const composer = await expandComposer(page);
  await composer.fill("Retry with logs");
  expect(await dropFile(page, "retry.txt")).toEqual({ over: true, drop: true });
  await expect(page.getByText("retry.txt").first()).toBeVisible();
  await expect.poll(() => deviceData(page)).toContain("Retry with logs");
  await page.reload();
  await expect(await expandComposer(page)).toHaveValue("Retry with logs");
  await expect(page.getByText("retry.txt").first()).toBeVisible();
  await page.getByRole("button", { name: /^Send/ }).click();
  await expect(page.getByRole("region", { name: "Messages waiting to send" })).toContainText("Retry with logs");
  await page.reload();
  await expect(page.getByRole("region", { name: "Messages waiting to send" })).toContainText("Retry with logs");
  expect(host.uploads).toEqual([]);
  // Back online: the message goes once, with its key, and the outbox empties.
  await host.resume();
  await context.setOffline(false);
  await expect(page.getByText("Echo: Retry with logs")).toBeVisible({ timeout: 20_000 });
  await expect(page.getByRole("region", { name: "Messages waiting to send" })).toHaveCount(0);
  expect(host.callsOf("send_prompt").map((call) => call.args.text)).toEqual(["Retry with logs"]);
  expect(host.callsOf("send_prompt")[0]?.args.attachments).toEqual([expect.stringMatching(/\/retry\.txt$/)]);
  expect(host.uploads).toMatchObject([{ name: "retry.txt", session: "session-beta" }]);
});

test("reads the list again when the computer says it changed, not while an agent writes", async ({ page, host }) => {
  await pair(page, host);
  const row = page.getByRole("listitem").filter({ hasText: "Fix the flaky test" });
  const session = host.session("session-beta")!;
  session.working = true;
  host.record("session-beta", { type: "turn_start" });
  host.listChanged();
  await expect(row).toContainText("Working", { timeout: 1500 });
  const read = host.callsOf("sidebar").length;
  for (let word = 0; word < 50; word++) {
    host.record("session-beta", { type: "agent_text", text: "word " });
    await page.waitForTimeout(100);
  }
  expect(host.callsOf("sidebar")).toHaveLength(read);
  session.working = false;
  host.record("session-beta", { type: "turn_end", stop_reason: "end_turn", tokens: null });
  host.listChanged();
  await expect(row).toContainText("Idle", { timeout: 1500 });
  // A change right after that read waits its turn, and is not lost.
  session.working = true;
  host.listChanged();
  await expect(row).toContainText("Working");
});

test("waits for a list still on its way, then reads the change that list missed", async ({ page, host }) => {
  await pair(page, host);
  const row = page.getByRole("listitem").filter({ hasText: "Fix the flaky test" });
  const session = host.session("session-beta")!;
  await expect(row).toContainText("Idle");
  const read = host.callsOf("sidebar").length;
  host.listDelay = 4000;
  host.listChanged();
  await expect.poll(() => host.callsOf("sidebar").length).toBe(read + 1);
  session.working = true;
  host.listChanged();
  await page.waitForTimeout(3000);
  expect(host.callsOf("sidebar")).toHaveLength(read + 1);
  host.listDelay = 0;
  await expect(row).toContainText("Working");
  expect(host.callsOf("sidebar")).toHaveLength(read + 2);
});

test("keeps a row's open sheet when a new list changes or moves the row", async ({ page, host }) => {
  await pair(page, host);
  const session = host.session("session-beta")!;
  await page.getByRole("button", { name: "Actions for Fix the flaky test" }).click();
  const sheet = page.getByRole("dialog", { name: "Fix the flaky test" });
  const archive = sheet.getByRole("button", { name: "Archive", exact: true });
  await expect(archive).toBeVisible();
  const shown = await archive.elementHandle();
  session.working = true;
  host.listChanged();
  await expect(sheet).toContainText("Working");
  // Down the list, up again, then into another section: the same sheet stays on the screen.
  for (const order of ["down", "up"]) {
    host.sessions.reverse();
    const read = host.callsOf("sidebar").length;
    host.listChanged();
    await expect.poll(() => host.callsOf("sidebar").length, order).toBeGreaterThan(read);
    await page.waitForTimeout(300);
    await expect(archive).toBeVisible();
  }
  session.settled = true;
  host.listChanged();
  await expect(sheet.getByRole("button", { name: "Un-settle" })).toBeVisible();
  expect(await shown!.evaluate((button) => button.isConnected)).toBe(true);
  // Gone from the list, its sheet goes too, and does not open by itself when the row is back.
  session.archived = true;
  host.listChanged();
  await expect(sheet).toHaveCount(0);
  session.archived = false;
  host.listChanged();
  await expect(page.getByRole("region", { name: "Settled" })).toContainText("Fix the flaky test");
  await expect(sheet).toHaveCount(0);
});

test("reads the list again on the next connection when a turn ended while the stream was down", async ({
  page,
  host,
}) => {
  host.session("session-beta")!.working = true;
  await pair(page, host);
  const row = page.getByRole("listitem").filter({ hasText: "Fix the flaky test" });
  await expect(row).toContainText("Working");
  await host.stop();
  host.session("session-beta")!.working = false;
  await host.resume();
  await expect(row).toContainText("Idle", { timeout: 20_000 });
});

/**
 * A file dragged over from another app in split screen, as the browser hands it to the page: Playwright drags only
 * within the page, so the `dragover` and `drop` events carry the file themselves. Says which of them the page took;
 * a drop the page leaves alone, the browser handles by opening the file in place of the app.
 */
async function dropFile(page: Page, name: string) {
  return page.evaluate((fileName) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File(["fake dropped text"], fileName, { type: "text/plain" }));
    const target = document.querySelector("main") ?? document.body;
    const over = new DragEvent("dragover", { dataTransfer: transfer, bubbles: true, cancelable: true });
    target.dispatchEvent(over);
    const drop = new DragEvent("drop", { dataTransfer: transfer, bubbles: true, cancelable: true });
    target.dispatchEvent(drop);
    return { over: over.defaultPrevented, drop: drop.defaultPrevented };
  }, name);
}
