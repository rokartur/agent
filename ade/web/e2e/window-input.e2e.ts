import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import { chat, composer, desktopHome, FAST, front, sent } from "./desktop-fixtures";
import type { Page } from "@playwright/test";

/** Without the line on its right. */
const width = async (page: Page) =>
  `${(await page.getByRole("complementary", { name: "Sessions" }).boundingBox())!.width - 1}px`;

test("WIN-103: dragging outside the window, resetting, restarting and switching profiles leave independent widths", async ({
  launch,
}) => {
  const home = desktopHome();
  const app = await launch(home, FAST);
  const { page } = app;
  await front(page, "a");
  const rail = page.getByRole("button", { name: "Resize Sidebar", exact: true });
  const drag = async (delta: number, outside = false) => {
    const box = (await rail.boundingBox())!;
    const x = box.x + box.width / 2;
    await page.mouse.move(x, 200);
    await page.mouse.down();
    await page.mouse.move(x + delta, outside ? -100 : 200, { steps: 6 });
    await page.mouse.up();
    await page.mouse.move(x + delta + 60, 200);
  };
  await expect(rail).toBeVisible();
  expect(await width(page)).toBe("256px");
  await drag(87, true);
  await expect.poll(() => width(page)).toBe("343px");
  await rail.dblclick();
  await expect.poll(() => width(page)).toBe("256px");
  await drag(58);
  await expect.poll(() => width(page)).toBe("314px");
  await app.quit();
  const again = await launch(home, FAST);
  await front(again.page, "a");
  expect(await width(again.page)).toBe("314px");
  await again.quit();
  const other = await launch(desktopHome(), FAST);
  await front(other.page, "a");
  expect(await width(other.page)).toBe("256px");
  await other.quit();
});

test("the sidebar and the bottom dock keep T3 Code's least and most", async ({ launch }) => {
  const app = await launch(desktopHome(), FAST);
  const { page } = app;
  await front(page, "a");
  const rail = page.getByRole("button", { name: "Resize Sidebar", exact: true });
  const drag = async (delta: number) => {
    const box = (await rail.boundingBox())!;
    const x = box.x + box.width / 2;
    await page.mouse.move(x, 200);
    await page.mouse.down();
    await page.mouse.move(x + delta, 200, { steps: 6 });
    await page.mouse.up();
  };
  await page.setViewportSize({ width: 1100, height: 780 });
  // The buttons of its head stay whole beside the window's lights, which only macOS has there.
  await drag(-100);
  await expect.poll(() => width(page)).toBe(process.platform === "darwin" ? "222px" : "208px");
  // The chat keeps 640 px.
  await drag(500);
  await expect.poll(() => width(page)).toBe("460px");
  // A window too narrow for it does not change what it was given.
  await page.setViewportSize({ width: 940, height: 780 });
  await expect.poll(() => width(page)).toBe("300px");
  await page.setViewportSize({ width: 1100, height: 780 });
  await expect.poll(() => width(page)).toBe("460px");
  await rail.dblclick();
  await expect.poll(() => width(page)).toBe("256px");
  await app.quit();
});

test("WIN-108: pasting /usr/bin/test submits the exact path as a prompt", async ({ launch }) => {
  const app = await launch(desktopHome(), FAST);
  const { page } = app;
  await front(page, "a");
  const field = composer(page);
  await field.focus();
  await page.keyboard.insertText("/usr/bin/test");
  await expect(field).toHaveValue("/usr/bin/test");
  await field.press("Enter");
  await expect
    .poll(async () => (await sent(page, "a")).map((entry) => entry.event))
    .toEqual([expect.objectContaining({ type: "user", text: "/usr/bin/test" })]);
  await app.quit();
});

test("WIN-102: sidebar visibility can be toggled in either direction by button or shortcut", async ({ launch }) => {
  const app = await launch(desktopHome(), FAST);
  const { page } = app;
  await front(page, "a");
  const sidebar = page.getByRole("complementary", { name: "Sessions" });
  const button = page.getByRole("button", { name: "Toggle main sidebar", exact: true });
  await expect(sidebar).toBeVisible();
  await button.click();
  await expect(sidebar).toBeHidden();
  await page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar).toBeVisible();
  await page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar).toBeHidden();
  await button.click();
  await expect(sidebar).toBeVisible();
  await expect(sidebar.getByRole("button", { name: "Search", exact: true })).toBeVisible();
  await app.quit();
});

test("WIN-105: choose an available agent after a failed send without losing the draft, then move the composer below history", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the fixture provides a POSIX OpenCode launcher");
  const home = newHome();
  const cwd = join(home, "Studio-project");
  const bin = join(home, "bin");
  mkdirSync(cwd);
  mkdirSync(bin);
  writeFileSync(join(bin, "opencode"), `#!/bin/sh\nexec "${process.env.ADE_APP}" --fake-agent\n`, { mode: 0o755 });
  seedIndex(home, [{ id: "a", cwd, title: "Test conversation", updated: 1, command: [join(home, "missing-agent")] }]);
  const app = await launch(home, { ...FAST, PATH: `${bin}:/usr/bin:/bin` });
  const { page } = app;
  await front(page, "a");
  const field = composer(page);
  const thread = chat(page);
  const body = thread.locator(".chat-body");
  await expect(body).toHaveAttribute("data-empty", "true");
  await expect(thread.locator(".welcome")).toContainText("Studio-project");
  await expect(page.getByRole("button", { name: "Thread actions for Test conversation" })).toBeVisible();
  const position = async () => {
    const area = (await thread.boundingBox())!;
    const box = (await field.boundingBox())!;
    return (box.y + box.height / 2 - area.y) / area.height;
  };
  await expect(field).toBeVisible();
  expect(await position()).toBeGreaterThan(0.25);
  expect(await position()).toBeLessThan(0.75);
  await field.fill("Please keep this text");
  await field.press("Enter");
  await expect(thread.getByRole("alert").last()).toContainText(/missing-agent|No such file/);
  await expect(field).toHaveValue("Please keep this text");
  await expect
    .poll(async () => ((await invoke(page, "session_records", { id: "a" })) as { draft: string }).draft)
    .toBe("Please keep this text");
  await invoke(page, "switch_agent", { id: "a", command: ["opencode", "acp"] });
  await page.reload();
  await expect(field).toHaveValue("Please keep this text");
  await field.press("Enter");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(body).toHaveAttribute("data-empty", "false");
  await expect(thread.locator(".welcome")).toHaveCount(0);
  await expect.poll(position).toBeGreaterThan(0.75);
  await expect.poll(async () => (await sent(page, "a")).length).toBe(1);
  await app.quit();
});
