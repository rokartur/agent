import type { Locator } from "@playwright/test";
import { expect, newHome, seedIndex, test, type Launch } from "./app";

test.skip(process.platform !== "darwin", "Two-finger history navigation is macOS only");

async function open(launch: Launch) {
  const home = newHome();
  seedIndex(
    home,
    ["a", "b", "c"].map((id, index) => ({
      id,
      title: "Session " + id,
      cwd: home,
      updated: 3 - index,
      command: [process.env.ADE_APP!, "--fake-agent"],
    })),
  );
  const { page } = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "a");
  for (const id of ["b", "c"]) {
    await page.locator(`[data-session="${id}"]`).click();
    await expect(chat).toHaveAttribute("data-thread", id);
  }
  return { page, chat };
}

const wheel = (target: Locator, deltaX: number, deltaY = 0, options: WheelEventInit = {}) =>
  target.dispatchEvent("wheel", { deltaX, deltaY, clientY: 300, composed: true, bubbles: true, ...options });

test("NAV-08: a swipe releases once and leaves the forward history intact", async ({ launch }) => {
  const { page, chat } = await open(launch);
  const indicator = page.locator('[data-history-swipe="back"]');
  await wheel(chat, -2, 2);
  await wheel(chat, -117);
  await expect(indicator).toHaveAttribute("data-armed", "false");
  await wheel(chat, -1);
  await expect(indicator).toHaveAttribute("data-armed", "true");
  await expect(chat).toHaveAttribute("data-thread", "c");
  await wheel(chat, 0);
  await expect(chat).toHaveAttribute("data-thread", "b");
  await wheel(chat, -168);
  await wheel(chat, 0);
  await page.waitForTimeout(260);
  await expect(chat).toHaveAttribute("data-thread", "b");
  // Away from the sidebar, whose card about the thread under the pointer may lie over the middle of the chat.
  const box = (await chat.boundingBox())!;
  await chat.hover({ position: { x: box.width - 40, y: box.height / 2 } });
  await page.mouse.wheel(190, 0);
  await expect(chat).toHaveAttribute("data-thread", "c");
});

test("NAV-08: vertical, reversed, short and modified wheel streams stay in the thread", async ({ launch }) => {
  const { page, chat } = await open(launch);
  for (const [x, y, options] of [
    [-119, 0, {}],
    [-220, 112, {}],
    [-160, 0, { ctrlKey: true }],
    [-160, 0, { shiftKey: true }],
    [-160, 0, { deltaMode: 1 }],
    [180, 0, {}],
  ] as const) {
    await wheel(chat, x, y, options);
    await wheel(chat, 0);
    await page.waitForTimeout(240);
    await expect(chat).toHaveAttribute("data-thread", "c");
  }
  await wheel(chat, -145);
  await wheel(chat, 36);
  await wheel(chat, 0);
  await page.waitForTimeout(240);
  await expect(chat).toHaveAttribute("data-thread", "c");
  await wheel(chat, -170);
  await expect(chat).toHaveAttribute("data-thread", "b");
});

test("NAV-08: nested scroll containers, shadow roots and a live terminal keep horizontal scrolling", async ({
  launch,
}) => {
  const { page, chat } = await open(launch);
  for (const tag of ["table", "pre"] as const) {
    await page.evaluate((tag) => {
      const host = document.createElement("section");
      host.id = "swipe-test-host";
      document.body.append(host);
      const parent = tag === "pre" ? host.attachShadow({ mode: "open" }) : host;
      const frame = document.createElement("div");
      frame.style.cssText = "position:fixed;top:200px;left:300px;width:160px;overflow-x:auto;z-index:9999";
      frame.innerHTML =
        tag === "table"
          ? "<table style='width:640px'><tbody><tr><td>Scrollable</td></tr></tbody></table>"
          : "<pre style='width:640px'>Scrollable</pre>";
      parent.append(frame);
    }, tag);
    const child = page.locator("#swipe-test-host " + tag);
    await wheel(child, -190);
    await wheel(chat, -190);
    await wheel(chat, 0);
    await page.waitForTimeout(240);
    await expect(chat).toHaveAttribute("data-thread", "c");
    await page.locator("#swipe-test-host").evaluate((el) => el.remove());
  }
  await page.keyboard.press("ControlOrMeta+j");
  const shell = page.locator("[data-terminal]:visible .xterm-screen");
  await expect(shell).toBeVisible();
  await wheel(shell, -190);
  await wheel(shell, 0);
  await page.waitForTimeout(240);
  await expect(chat).toHaveAttribute("data-thread", "c");
  await page.keyboard.press("ControlOrMeta+j");
  await expect(shell).toBeHidden();
  await wheel(chat, -180);
  await expect(chat).toHaveAttribute("data-thread", "b");
});
