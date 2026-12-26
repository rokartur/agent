import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { expect, invoke, newHome, test, type Launch } from "./app";
import { homeWithLimits, LIMIT_DIR, release, sentTo, SESSION } from "./providers-agent";

async function open(launch: Launch, seconds: number, automatic = false, acts = false) {
  const home = homeWithLimits(newHome(), acts ? "acts" : "looks", "spare");
  writeFileSync(join(home, LIMIT_DIR, "retry"), String(seconds));
  writeFileSync(
    join(home, ".agents", "app", "settings.json"),
    JSON.stringify({ providers: { autoResumeLimitedThreads: automatic, snoozeLimitedThreads: automatic } }),
  );
  release(home);
  const app = await launch(home);
  const { page } = app;
  try {
    await invoke(page, "send_prompt", { id: SESSION, text: "Inspect only", attachments: [] });
    const banner = page.getByRole("alert", { name: "Usage limit reached", exact: true });
    await expect(banner).toBeVisible();
    const button = (name: string) => banner.getByRole("button", { name, exact: true });
    return { app, home, page, banner, button };
  } catch (error) {
    await app.quit();
    throw error;
  }
}

test("AGT-31: snooze through reset, cancel a scheduled retry and resume once on request", async ({ launch }) => {
  const { app, home, page, button } = await open(launch, 6);
  try {
    await button("Resume at reset").click();
    await button("Cancel auto-resume").click();
    await expect(button("Resume at reset")).toBeVisible();
    await button("Snooze until reset").click();
    await expect
      .poll(() => invoke(page, "sidebar_views_state"))
      .toMatchObject({
        sessions: [
          expect.objectContaining({
            id: SESSION,
            sidebar: expect.objectContaining({ snoozedUntil: expect.any(String) }),
          }),
        ],
      });
    await delay(6300);
    expect(sentTo(home, "looks")).toEqual(["Inspect only"]);
    await button("Resume").click();
    await expect.poll(() => sentTo(home, "looks")).toEqual(["Inspect only", "Inspect only"]);
    await expect(page.getByText("Recovered.").first()).toBeVisible();
  } finally {
    await app.quit();
  }
});
test("AGT-31: stop also cancels a pending retry and a message with effects is protected", async ({ launch }) => {
  const { app, home, page, button } = await open(launch, 5);
  try {
    await button("Resume at reset").click();
    await expect(button("Cancel auto-resume")).toBeVisible();
    await invoke(page, "cancel_turn", { id: SESSION });
    await delay(5300);
    expect(sentTo(home, "looks")).toEqual(["Inspect only"]);
  } finally {
    await app.quit();
  }
  const protectedTurn = await open(launch, 30, true, true);
  try {
    await expect(protectedTurn.banner).toContainText("Review the draft");
    await expect(protectedTurn.button("Resume")).toHaveCount(0);
    await expect(protectedTurn.button("Cancel auto-resume")).toHaveCount(0);
  } finally {
    await protectedTurn.app.quit();
  }
});
test("AGT-32: opt-in snooze and auto-resume after a known reset", async ({ launch }) => {
  const { app, home, page, button } = await open(launch, 9, true);
  try {
    await expect(button("Cancel auto-resume")).toBeVisible();
    await expect
      .poll(() => invoke(page, "sidebar_views_state"), { intervals: [50] })
      .toMatchObject({
        sessions: [
          expect.objectContaining({
            id: SESSION,
            sidebar: expect.objectContaining({ snoozedUntil: expect.any(String) }),
          }),
        ],
      });
    await expect.poll(() => sentTo(home, "looks"), { timeout: 15000 }).toEqual(["Inspect only", "Inspect only"]);
    await expect(page.getByText("Recovered.").first()).toBeVisible();
  } finally {
    await app.quit();
  }
});
test("AGT-32: a retry that waits outlives a restart and goes once, after the reset; a cancelled one does not", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const first = await open(launch, 20, true);
  const { home } = first;
  const { seq } = (await invoke(first.page, "session_limits", { id: SESSION })) as { seq: number };
  await expect(first.button("Cancel auto-resume")).toBeVisible();
  const status = { id: SESSION, seq, action: "status" };
  const { due } = (await invoke(first.page, "session_limit_recovery", status)) as { due: number };
  await first.app.quit();
  expect(sentTo(home, "looks")).toEqual(["Inspect only"]);
  const second = await launch(home);
  await expect.poll(() => sentTo(home, "looks"), { timeout: 40_000 }).toEqual(["Inspect only", "Inspect only"]);
  expect(Date.now()).toBeGreaterThanOrEqual(due);
  await expect(second.page.getByText("Recovered.").first()).toBeVisible();
  await second.quit();
  const third = await launch(home);
  await expect(third.page.getByText("Recovered.").first()).toBeVisible();
  await delay(1500);
  expect(sentTo(home, "looks")).toHaveLength(2);
  await third.quit();

  const stopped = await open(launch, 8, true);
  await stopped.button("Cancel auto-resume").click();
  await expect(stopped.button("Resume at reset")).toBeVisible();
  await stopped.app.quit();
  const after = await launch(stopped.home);
  await expect(after.page.getByRole("alert", { name: "Usage limit reached", exact: true })).toBeVisible();
  await delay(8300);
  expect(sentTo(stopped.home, "looks")).toEqual(["Inspect only"]);
  await after.quit();
});
test("AGT-32: no reset starts at two minutes, disabling the preference cancels it", async ({ launch }) => {
  const { app, page, banner, button } = await open(launch, 0, true);
  try {
    await expect(banner).toContainText("Retry 1 of 3");
    await expect(button("Snooze until reset")).toHaveCount(0);
    const { seq } = (await invoke(page, "session_limits", { id: SESSION })) as { seq: number };
    const status = () =>
      invoke(page, "session_limit_recovery", { id: SESSION, seq, action: "status" }) as Promise<{ due: number }>;
    const left = (await status()).due - Date.now();
    expect(left).toBeGreaterThan(100000);
    expect(left).toBeLessThanOrEqual(120000);
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Threads", exact: true })
      .click();
    const toggle = page.getByRole("switch", { name: "Resume after usage limits" });
    await expect(toggle).toBeChecked();
    await toggle.click();
    await expect(toggle).not.toBeChecked();
    expect((await status()).due).toBe(0);
  } finally {
    await app.quit();
  }
});
