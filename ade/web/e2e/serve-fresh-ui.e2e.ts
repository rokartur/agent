import type { CDPSession, Page } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { capture, chat, input, openSource, prompts, replies, submit } from "./serve-command-fixture";
import { expect, test, openExisting } from "./serve-fixture";

// The same synthetic transcript and tool activity as the isolated Nightly 6517 profile.
const initial = "Summarize the pear harvest.";
const next = "Start with a blank slate.";
const answer = [
  "### Turn 1: notes on the palette module",
  "",
  "1. The workspace is a small TypeScript package with one entry point, a palette module and a test file.",
  "2. Every function is pure, so the tests need no fixtures and run in a few milliseconds.",
  "3. The only side effect is the CLI wrapper, which prints the palette as JSON.",
  "",
  "The function below is representative. It sorts by hue and keeps the first `count` entries:",
  "",
  "```ts",
  "export function pick(palette: Colour[], count: number): Colour[] {",
  "  return [...palette].sort((a, b) => a.hue - b.hue).slice(0, count);",
  "}",
  "```",
  "",
  "- **Complexity:** `O(n log n)` for the sort.",
  "- **Edge case:** `count` larger than the palette returns every colour.",
  "- **Reference:** synthetic turn 1, no real model involved.",
].join("\n");

async function dimensions(page: Page, cdp: CDPSession, width: number, height: number) {
  await cdp.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
  await expect.poll(() => page.evaluate(() => [innerWidth, innerHeight, devicePixelRatio])).toEqual([width, height, 2]);
  await expect(input(page)).toBeVisible();
}

async function measure(page: Page, phase: string) {
  await capture(page, phase);
  if (!process.env.ADE_SERVE_SHOTS) return;
  const bounds = await page.evaluate(() => {
    const controls = [
      ...document.querySelectorAll(
        'textarea[name="message"], [role=option][aria-selected=true], [aria-label="Keep the current session"], [aria-label^="Show details: Your next message"], [data-row=divider]',
      ),
    ];
    return {
      width: innerWidth,
      height: innerHeight,
      dpr: devicePixelRatio,
      geometry: controls.map((el) => {
        const { x, y, width, height } = el.getBoundingClientRect();
        const style = getComputedStyle(el);
        return {
          id: el.getAttribute("name") ?? el.getAttribute("aria-label") ?? el.textContent?.slice(0, 120),
          bounds: [x, y, width, height],
          font: style.fontFamily,
          size: style.fontSize,
        };
      }),
    };
  });
  writeFileSync(
    join(process.env.ADE_SERVE_SHOTS, phase + "-" + bounds.width + ".json"),
    JSON.stringify(bounds, null, 2),
  );
  // CSS-pixel bounds from T3 Code Nightly 6517 in this same workspace and conversation state.
  const { width, height, geometry } = bounds;
  const left = width === 720 ? 48 : width === 1100 ? 310.5 : 380;
  const lane = width === 720 ? 624 : 736;
  const compare = (name: string, goal: number[]) => {
    const actual = geometry.find(({ id }) => id?.startsWith(name))?.bounds;
    const delta = actual ? Math.max(...goal.map((value, ix) => Math.abs(actual[ix] - value))) : Infinity;
    expect.soft(delta, phase + " " + name + " displacement at " + width).toBeLessThan(0.5);
  };
  compare("message", [left + 13, height - 119, lane - 26, 54]);
  if (phase === "clear") compare("/clear", [left + 30, height - 168, lane - 60, 28]);
  if (phase === "armed") {
    compare("Keep the current session", [left + lane - 50, height - 161, 24, 24]);
    if (width === 720) compare("Show details:", [570, 459, 24, 24]);
    else expect.soft(geometry.some(({ id }) => id?.startsWith("Show details:"))).toBe(false);
  }
}

test("/clear and /compact have a reachable menu at all three reference sizes, with an explicit fresh-session banner", async ({
  shared,
}) => {
  test.setTimeout(120_000);
  const { model, cwd } = shared;
  mkdirSync(join(cwd, "src"));
  writeFileSync(join(cwd, "src", "palette.ts"), "export const palette = [];\n");
  for (const id of ["before-clear", "after-clear"]) {
    model.replies.push({ tool: { id, name: "Read", input: { file_path: "src/palette.ts" } } }, { text: answer });
  }
  shared.startCLI({ title: initial });
  const server = await shared.attach();
  const { page } = await shared.open();
  const cdp = await page.context().newCDPSession(page);
  await openExisting(page, server.session, "Running");
  await submit(page, initial);
  await expect(replies(page).last()).toContainText("synthetic turn 1, no real model involved.");
  const current = (await chat(page).getAttribute("data-thread"))!;
  const sizes = [
    [720, 620],
    [1100, 780],
    [1440, 900],
  ] as const;
  const box = input(page);
  const menu = page.getByRole("listbox", { name: "Commands" });
  const selected = menu.getByRole("option", { selected: true });
  for (const [width, height] of sizes) {
    await dimensions(page, cdp, width, height);
    await box.press("ArrowUp");
    // Keep measuring the menu and session boundary even if recall regresses.
    await expect.soft(box).toHaveValue(initial);
    await measure(page, "recalled");
    await box.press("ArrowDown");
    await expect(box).toHaveValue("");
    await box.fill("/");
    await expect(menu).toBeVisible();
    await measure(page, "menu");
    for (const command of ["compact", "clear"] as const) {
      await box.fill("/" + command);
      await expect(selected).toContainText("/" + command);
      await expect(selected).toBeInViewport({ ratio: 0.99 });
      await measure(page, command);
    }
    await box.press("Tab");
    await expect(box).toHaveValue("/clear ");
    await box.press("Enter");
    const keep = chat(page).getByRole("button", { name: "Keep the current session" });
    await expect(keep).toBeVisible();
    await expect(chat(page)).toHaveAttribute("data-thread", current);
    await measure(page, "armed");
    if (width !== 1440) await keep.click();
  }
  await submit(page, next);
  await expect(chat(page)).not.toHaveAttribute("data-thread", current);
  await expect(replies(page).last()).toContainText("synthetic turn 1, no real model involved.");
  const boundary = chat(page).locator('[data-row="divider"]').filter({ hasText: "New session" });
  await expect(boundary).toHaveCount(1);
  await expect(prompts(page)).toHaveText([/Summarize the pear harvest/, /Start with a blank slate/]);
  for (const [width, height] of sizes) {
    await dimensions(page, cdp, width, height);
    await boundary.scrollIntoViewIfNeeded();
    await measure(page, "boundary");
  }
  expect(model.requests).toHaveLength(4);
  expect(JSON.stringify(model.requests.at(-1)?.messages)).not.toContain(initial);
});

test("/clear offers the full explanation when it is truncated and keeps the draft on Escape", async ({ shared }) => {
  const { page } = await openSource(shared);
  const cdp = await page.context().newCDPSession(page);
  await dimensions(page, cdp, 720, 620);
  await submit(page, "/clear ");
  const details = chat(page).getByRole("button", { name: "Show details: Your next message starts a fresh session" });
  const keep = chat(page).getByRole("button", { name: "Keep the current session" });
  await expect(keep).toBeVisible();
  await input(page).fill(next);
  await details.click();
  const popup = page.getByRole("dialog", { name: "Notice details" });
  await expect(popup).toHaveText("The agent won't see earlier messages in this thread.");
  await page.keyboard.press("Escape");
  await expect(popup).toHaveCount(0);
  await expect(details).toBeFocused();
  await expect(input(page)).toHaveValue(next);
  await dimensions(page, cdp, 1100, 780);
  await expect(details).toHaveCount(0);
  await keep.click();
  await expect(input(page)).toHaveValue(next);
  expect(shared.model.requests).toHaveLength(1);
});
