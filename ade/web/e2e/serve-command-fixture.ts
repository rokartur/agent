import type { Page } from "@playwright/test";
import { mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { readIndex } from "./app";
import { expect, openExisting, type Shared } from "./serve-fixture";
import { paintedTheme } from "./theme";

export async function capture(page: Page, name: string) {
  const shots = process.env.ADE_SERVE_SHOTS;
  if (!shots) return;
  mkdirSync(shots, { recursive: true });
  const [width, height] = await page.evaluate(() => [innerWidth, innerHeight]);
  await page.mouse.move(width - 1, height - 1);
  for (const scheme of ["light", "dark"] as const) {
    await paintedTheme(page, scheme);
    const path = join(shots, `${name}-${width}-${scheme}.png`);
    const png = await page.screenshot({ path, scale: "css", animations: "disabled", caret: "hide" });
    expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([width, height]);
  }
}

export const original = "Keep the original conversation.";
export const chat = (page: Page) => page.getByTestId("chat");
export const input = (page: Page) => chat(page).getByRole("textbox", { name: "Message", exact: true });
export const prompts = (page: Page) => chat(page).locator('[data-row="user"]');
export const replies = (page: Page) => chat(page).locator('[data-row="text"]');
export const dialog = (page: Page, name: string) => page.getByRole("dialog", { name, exact: true });

export async function submit(page: Page, text: string) {
  await input(page).fill(text);
  await input(page).press("Enter");
}

export async function checkPrivatePanel(
  shared: Shared,
  page: Page,
  session: string,
  markers: string[],
  records: unknown[],
) {
  const index = readIndex(shared.home);
  const disk = readFileSync(join(shared.home, ".agents", "sessions", session + ".jsonl"), "utf8");
  for (const marker of markers) {
    expect(disk.includes(marker), "The CLI session file excludes private panel content").toBe(false);
    expect(JSON.stringify(index).includes(marker), "The workspace index excludes private panel content").toBe(false);
    expect(
      records.some((record) => JSON.stringify(record).includes(marker)),
      "No private rows in shared events",
    ).toBe(false);
    expect(shared.model.received(marker), "The provider never received the private panel's data").toBe(false);
  }
  const persisted = await page.evaluate((needles) => {
    const stored = JSON.stringify([{ ...localStorage }, { ...sessionStorage }]);
    return needles.some((needle) => stored.includes(needle));
  }, markers);
  expect(persisted, "The private panel leaves no data in browser storage").toBe(false);
}

/** Holds the page's animation frames back, as a busy computer does. The returned function lets them run. */
export async function holdFrames(page: Page) {
  await page.evaluate(() => {
    const now = window.requestAnimationFrame;
    const cancel = window.cancelAnimationFrame;
    const held = new Map<number, FrameRequestCallback>();
    let id = 0;
    window.requestAnimationFrame = (run) => {
      held.set(--id, run);
      return id;
    };
    window.cancelAnimationFrame = (id) => (id < 0 ? void held.delete(id) : cancel.call(window, id));
    Object.assign(window, {
      releaseFrames: () => {
        window.requestAnimationFrame = now;
        return new Promise<void>((done) =>
          now.call(window, (time) => {
            for (const run of held.values()) run(time);
            held.clear();
            done();
          }),
        );
      },
    });
  });
  return () => page.evaluate(() => (window as unknown as { releaseFrames(): Promise<void> }).releaseFrames());
}

export async function openSource(
  shared: Shared,
  { trustProject = false, relayWindow = false, noSession = false, legacyAnswers = false } = {},
) {
  shared.model.replies.push({ text: "Original answer." });
  shared.startCLI({ trustProject, noSession });
  const server = await shared.attach();
  server.terminal.prompt(original);
  await expect
    .poll(() => server.observer.lines.some((line) => line.turn === "end"), { message: "first turn", timeout: 15_000 })
    .toBe(true);
  const relay = relayWindow || legacyAnswers ? await server.relayWindow(legacyAnswers) : undefined;
  const app = await shared.open();
  const { page } = app;
  await openExisting(page, server.session, "Running");
  await expect(prompts(page)).toHaveText([/Keep the original conversation\./]);
  await expect(replies(page)).toHaveText([/Original answer\./]);
  const id = (await chat(page).getAttribute("data-thread"))!;
  if (!noSession) {
    await expect
      .poll(() => readIndex(shared.home).findLast((record) => record.id === id)?.agent_session)
      .toBe(server.session);
  }
  return { app, page, id, server, relay };
}
