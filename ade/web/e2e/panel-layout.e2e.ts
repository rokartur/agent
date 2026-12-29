import type { Page } from "@playwright/test";
import { expect, newHome, seedIndex, test } from "./app";

/** Presses `label` and reads the window after each frame painted until the panels stand still. */
const slide = (page: Page, label: string) =>
  page.evaluate(async (label) => {
    const box = (selector: string) => document.querySelector(selector)?.getBoundingClientRect();
    const button = [...document.querySelectorAll<HTMLElement>(`[aria-label="${label}"]`)].find((node) =>
      node.checkVisibility({ visibilityProperty: true }),
    )!;
    const painted = () =>
      new Promise((resolve) =>
        requestAnimationFrame(() => {
          const channel = new MessageChannel();
          channel.port1.onmessage = resolve;
          channel.port2.postMessage(null);
        }),
      );
    const picture = document.querySelector<HTMLCanvasElement>(".chat-backdrop canvas")!;
    const cells = picture.width;
    const frames = [];
    button.click();
    for (const start = performance.now(); performance.now() - start < 700;) {
      await painted();
      const chat = box('[data-tab-content="chat"]')!;
      frames.push({
        chat: [chat.left, chat.right, chat.bottom].map(Math.round),
        // What the chat ends at on each side: a gap or an overlap there is a tab that trails its pane.
        ends: [
          box(".session-list")?.right ?? 0,
          box('[data-dock="right"]')?.left ?? innerWidth,
          box('[data-dock="bottom"]')?.top ?? innerHeight,
        ].map((at) => Math.round(Math.max(0, at))),
        redrawn: !picture.isConnected || picture.width !== cells,
      });
    }
    return frames;
  }, label);

test("the sidebar and both docks slide in and out with the chat at their edge, over a backdrop that is not redrawn", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ id: "first", title: "", command: [process.env.ADE_APP!, "--fake-agent"], cwd: home, updated: 1 }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const { page } = app;
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 1440,
    height: 900,
    deviceScaleFactor: 2,
    mobile: false,
  });
  const panel = page.getByRole("button", { name: "Right panel", exact: true });
  if ((await panel.getAttribute("aria-pressed")) === "true") await panel.click();
  await expect.poll(() => page.locator(".chat-backdrop canvas").evaluate((node) => node.clientWidth)).toBe(1440);
  const [sidebar, right, bottom] = ["Toggle main sidebar", "Right panel", "Bottom panel"];
  for (const label of [sidebar, sidebar, right, right, bottom, bottom]) {
    const frames = await slide(page, label);
    for (const { chat, ends, redrawn } of frames) {
      expect(redrawn, label).toBe(false);
      for (const [side, at] of chat.entries())
        expect(Math.abs(at - ends[side]!), `${label}: ${chat} in ${ends}`).toBeLessThanOrEqual(1);
    }
    expect(new Set(frames.map(({ chat }) => String(chat))).size, label).toBeGreaterThan(4);
  }
  await expect(page.locator("[data-dock]"), "a closed dock is gone").toHaveCount(0);

  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect(page.locator("html")).toHaveAttribute("data-reduced-motion", "true");
  for (const label of [sidebar, right, bottom, bottom]) {
    const frames = await slide(page, label);
    expect(new Set(frames.map(({ chat }) => String(chat))).size, `${label}: before and after`).toBeLessThanOrEqual(2);
  }
  await app.quit();
});

test("the right panel shares the header, clamps to the chat and changes to a sheet without losing its width", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [
    { id: "first", title: "First", command: [process.env.ADE_APP!, "--fake-agent"], cwd: home, updated: 1 },
  ]);
  const app = await launch(home);
  const { page } = app;
  const cdp = await page.context().newCDPSession(page);
  const size = (width: number, height: number) =>
    cdp.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
  const panel = page.locator('[data-dock="right"]');
  const content = page.locator('[data-tab-content="diff"]');
  const chat = page.getByTestId("chat");
  await size(1100, 780);
  await expect(chat).toBeVisible();
  const toggle = page.getByRole("button", { name: "Right panel", exact: true });
  if ((await toggle.getAttribute("aria-pressed")) === "false") await toggle.click();
  await expect(panel).toBeVisible();
  await page.getByRole("tab", { name: "Diff", exact: true }).click();
  for (const [width, height, x] of [
    [1100, 780, 617],
    [1440, 900, 900],
    [720, 620, 336],
    [1100, 780, 617],
    [1440, 900, 900],
  ] as const) {
    await size(width, height);
    await expect.poll(() => panel.boundingBox()).toEqual({ x, y: 0, width: width - x, height });
    await expect
      .poll(() => content.boundingBox())
      .toEqual({ x: x + 1, y: 52, width: width - x - 1, height: height - 52 });
    if (width > 980) {
      await expect.poll(() => chat.boundingBox()).toMatchObject({ y: 52, width: x - 257 });
      await expect(toggle).toBeVisible();
    } else await expect(page.getByRole("dialog", { name: /Workspace panel/ })).toBeVisible();
  }
  const divider = panel.getByRole("separator", { name: "Resize workspace panel" });
  await divider.focus();
  await page.keyboard.press("ArrowRight");
  await expect.poll(async () => (await panel.boundingBox())!.width).toBeLessThan(540);
  await divider.dblclick();
  await expect.poll(async () => (await panel.boundingBox())!.width).toBe(540);
  await app.quit();
});

test("WIN-42, WIN-43, WIN-47: panel shortcuts restore the composer and keep separate and shared widths", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(
    home,
    ["first", "second"].map((id, i) => ({
      id,
      title: id,
      command: [process.env.ADE_APP!, "--fake-agent"],
      cwd: home,
      updated: 2 - i,
    })),
  );
  const app = await launch(home);
  const { page } = app;
  const cdp = await page.context().newCDPSession(page);
  const size = (width: number) =>
    cdp.send("Emulation.setDeviceMetricsOverride", { width, height: 800, deviceScaleFactor: 2, mobile: false });
  await size(1440);
  const chat = page.getByTestId("chat");
  const editor = chat.getByRole("textbox", { name: "Message", exact: true });
  const panel = page.locator('[data-dock="right"]');
  const toggle = () => page.keyboard.press("ControlOrMeta+Alt+KeyB");
  const change = async (id: string, width: number) => {
    await page.locator('[data-session="' + id + '"]').click();
    await expect(chat).toHaveAttribute("data-thread", id);
    if (!(await panel.isVisible())) await toggle();
    await expect.poll(async () => (await panel.boundingBox())?.width).toBe(width);
  };
  const shared = async (sharedPanelWidth: boolean) => {
    await page.evaluate((sharedPanelWidth) => {
      localStorage.setItem(
        "agent.appearance.v1",
        JSON.stringify({ version: 1, settings: { sharedPanelWidth }, themes: [] }),
      );
    }, sharedPanelWidth);
    await page.reload();
    await expect(editor).toBeVisible();
  };
  await expect(editor).toBeVisible();
  await page.evaluate(() => {
    localStorage.setItem("agent:panel-width:first", "480");
    localStorage.setItem("agent:panel-width:second", "510");
    localStorage.setItem("agent:panel-width", "600");
  });
  await shared(false);
  await change("first", 480);
  await toggle();
  await expect(panel).toBeHidden();
  await toggle();
  await expect.poll(async () => (await panel.boundingBox())?.width).toBe(480);
  await change("second", 510);
  await shared(true);
  await change("first", 600);
  await change("second", 600);
  await shared(false);
  await change("second", 510);
  await change("first", 480);
  await editor.fill("preserve this draft");
  await size(720);
  await expect(page.getByRole("dialog", { name: /Workspace panel/ })).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Alt+KeyE");
  await expect(chat).toBeHidden();
  await page.keyboard.press("ControlOrMeta+Alt+KeyE");
  await expect(chat).toBeVisible();
  await toggle();
  await expect(panel).toBeHidden();
  await expect(editor).toHaveValue("preserve this draft");
  await editor.click();
  await expect(editor).toBeFocused();
  await app.quit();
});
