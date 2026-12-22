import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chat, dialog, input, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

test("PKEY-01: Ctrl+C closes a command panel and the main session stays usable", async ({ shared }) => {
  const { page } = await openSource(shared);
  await submit(page, "/help ");
  const panel = dialog(page, "/help");
  await expect(panel).toBeVisible();
  await panel.locator("pre").focus();
  await page.keyboard.press("Control+c");
  await expect(panel).toHaveCount(0);
  shared.model.replies.push({ text: "The window stays open." });
  await submit(page, "Continue.");
  await expect(replies(page).last()).toContainText("The window stays open.");
});

test("PKEY-02: no early approval, immediate refusal, keyboard permits once and for the session", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const file = join(shared.cwd, "receipt.txt");
  const once = chat(page).getByRole("button", { name: "Allow once", exact: true });
  const request = async (label: string, allow = false) => {
    shared.model.replies.push({
      tool: { id: label, name: "Bash", input: { command: "echo approved >> receipt.txt" } },
    });
    if (allow) shared.model.replies.push({ text: "Finished " + label });
    await submit(page, "Request " + label);
    await expect(once).toBeVisible();
  };
  const settled = async (count: number) => {
    await expect.poll(() => server.observer.lines.filter((row) => row.turn === "end")).toHaveLength(count + 1);
    await expect(once).toHaveCount(0);
    expect(server.observer.lines.filter((row) => row.resolved)).toHaveLength(count);
  };
  // Capture the first layout synchronously. Waiting for the test driver to see
  // the button can consume the whole guard on a busy machine.
  await page.evaluate(() => {
    const observer = new MutationObserver(() => {
      const allow = Array.from(document.querySelectorAll("button")).find((el) => el.textContent === "Allow once");
      const group = allow?.closest('[role="group"]');
      if (!group) return;
      observer.disconnect();
      const keys = ["1", "2", "Enter"];
      const blocked = keys.every(
        (key) => !group.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true })),
      );
      group.setAttribute("data-guard", String(blocked));
    });
    observer.observe(document.body, { subtree: true, childList: true });
  });
  await request("decline");
  await expect(chat(page).locator('[data-guard="true"]')).toHaveCount(1);
  await page.keyboard.press("3");
  await expect(page.getByText(/^Denied /).first()).toBeVisible();
  await settled(1);
  expect(existsSync(file)).toBe(false);
  for (const [i, key] of ["Escape", "Control+c"].entries()) {
    await request("decline" + i);
    await page.keyboard.press(key);
    await settled(i + 2);
    expect(existsSync(file)).toBe(false);
  }
  for (const [i, key] of ["Enter", "1", "2"].entries()) {
    await request("permit" + i, true);
    await page.waitForTimeout(425);
    if (!i) {
      await page.keyboard.press("ArrowDown");
      await expect(chat(page).getByRole("button", { name: "Allow for this session" })).toBeFocused();
      await page.keyboard.press("ArrowUp");
      await expect(once).toBeFocused();
    }
    await page.keyboard.press(key);
    await settled(i + 4);
    expect(readFileSync(file, "utf8")).toBe("approved\n".repeat(i + 1));
  }
});

test("PKEY-06: scrolling, blank follow-up, insert, cancel while streaming and close", async ({ shared }) => {
  const { page } = await openSource(shared);
  const answer = "Answer line\n".repeat(90);
  shared.model.sideReplies.push({ text: answer }, { text: "Final private answer." });
  await submit(page, "/btw Details?");
  const panel = dialog(page, "/btw");
  const field = panel.getByRole("textbox", { name: "Ask a follow-up" });
  await field.fill("   ");
  await field.press("Enter");
  expect(shared.model.sideRequests).toHaveLength(1);
  const offset = () => panel.locator("pre").evaluate((el) => el.scrollTop);
  for (const key of ["ArrowDown", "PageDown"]) {
    const before = await offset();
    await field.press(key);
    await expect.poll(offset).toBeGreaterThan(before);
  }
  for (const key of ["ArrowUp", "PageUp"]) {
    const before = await offset();
    await field.press(key);
    await expect.poll(offset).toBeLessThan(before);
  }
  await field.fill("More?");
  await field.press("Enter");
  await expect(panel).toContainText("Final private answer.");
  await field.press("Tab");
  await expect(panel).toHaveCount(0);
  await expect(input(page)).toHaveValue("Final private answer.");
  let release!: () => void;
  const wait = new Promise<void>((done) => {
    release = done;
  });
  shared.model.sideReplies.push({ text: "Discard me.", wait });
  try {
    await submit(page, "/btw Wait?");
    await expect(panel.getByRole("status")).toContainText("Waiting for Agent");
    await page.keyboard.press("Control+c");
    await expect(panel.getByRole("alert")).toContainText("interrupted");
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
    await expect(input(page)).toHaveValue("");
  } finally {
    release();
  }
});
