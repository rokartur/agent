import type { Locator } from "@playwright/test";
import { expect, newHome, seedIndex, seedSession, test, type Launch } from "./app";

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
  const wide = [
    "```ts",
    `const wide = "${"scrollable ".repeat(60)}";`,
    "```",
    "",
    `|${" column with a long name |".repeat(16)}`,
  ];
  const events = [
    { type: "user", text: "Show something wide", attachments: [] },
    { type: "turn_start" },
    { type: "agent_text", text: [...wide, `|${" - |".repeat(16)}`, `|${" value |".repeat(16)}`].join("\n") },
    { type: "turn_end", stop_reason: "end_turn", tokens: null },
  ];
  seedSession(
    home,
    "c",
    events.map((event, seq) => ({ seq, at: 1_000 * seq, event })),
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
  await wheel(chat, 190);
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

test("NAV-08: a wide table, code and a live terminal keep horizontal scrolling", async ({ launch }) => {
  const { page, chat } = await open(launch);
  // Code scrolls sideways once its lines do not wrap.
  await chat.getByRole("button", { name: "Wrap lines" }).click();
  for (const wide of [chat.getByRole("table"), chat.getByText("const wide", { exact: false }).first()]) {
    await wheel(wide, -190);
    await wheel(chat, -190);
    await wheel(chat, 0);
    await page.waitForTimeout(240);
    await expect(chat).toHaveAttribute("data-thread", "c");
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
  // Under the message: the native app sends the wheel to what is at the place, and at 300 that is the table.
  await wheel(chat, -180, 0, { clientY: 560 });
  await expect(chat).toHaveAttribute("data-thread", "b");
});
