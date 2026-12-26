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
    await expect(input(page)).toBeFocused();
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

test("PKEY-02: Enter held on an approval does not run the command that waits in the message", async ({ shared }) => {
  const { page } = await openSource(shared);
  const once = chat(page).getByRole("button", { name: "Allow once", exact: true });
  shared.model.replies.push({
    tool: { id: "held", name: "Bash", input: { command: "echo approved >> receipt.txt" } },
  });
  const finish = shared.model.pause({ text: "Written." });
  await submit(page, "Write a receipt.");
  await expect(once).toBeVisible();
  await input(page).fill("/help ");
  await once.focus();
  await page.waitForTimeout(425);
  await page.keyboard.down("Enter");
  await expect(input(page)).toBeFocused();
  // The same key pressed again without a release is its repeat.
  await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  finish();
  await expect(replies(page).last()).toContainText("Written.");
  await expect(input(page)).toHaveValue("/help ");
  await expect(dialog(page, "/help")).toHaveCount(0);
});

test("PKEY-31: letters answer a permission, and Tab or 4 gives the agent a note with the answer", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const file = join(shared.cwd, "receipt.txt");
  const card = chat(page).getByRole("group").filter({ hasText: "receipt.txt" });
  const option = (name: string) => card.getByRole("button", { name, exact: true });
  const ends = () => server.observer.lines.filter((row) => row.turn === "end").length;
  const last = () => JSON.stringify(shared.model.requests.at(-1)?.messages);
  const key = (value: string) => page.keyboard.press(value);
  const request = async (id: string, text?: string) => {
    shared.model.replies.push({ tool: { id, name: "Bash", input: { command: "echo approved >> receipt.txt" } } });
    if (text) shared.model.replies.push({ text });
    await submit(page, "Request " + id);
    await expect(option("Reject")).toBeVisible();
    await page.waitForTimeout(425);
  };
  await request("instead", "I will use another file.");
  await key("4");
  const instead = card.getByRole("textbox", { name: "What should the agent do instead?" });
  await expect(instead).toBeFocused();
  // Letters and digits are the note's now.
  await page.keyboard.type("Use ledger 12, not any");
  await key("Shift+Enter");
  await page.keyboard.type("receipt.");
  await key("Escape");
  await expect(option("Reject with a note")).toBeFocused();
  expect(ends()).toBe(1);
  await key("Enter");
  await expect(instead).toHaveValue("Use ledger 12, not any\nreceipt.");
  await key("Enter");
  await expect(replies(page).last()).toContainText("I will use another file.");
  expect(last()).toContain("said what to do instead: Use ledger 12, not any\\nreceipt.");
  expect(existsSync(file)).toBe(false);

  await request("noted", "The log stays.");
  await key("Tab");
  await expect(card.getByRole("textbox", { name: "Allow once: note for the agent" })).toBeFocused();
  await page.keyboard.type("Keep the log.");
  await card.getByRole("button", { name: "Send" }).click();
  await expect(replies(page).last()).toContainText("The log stays.");
  expect(last()).toContain("Note on the tool call I approved: Keep the log.");
  expect(readFileSync(file, "utf8")).toBe("approved\n");

  await request("no");
  await key("n");
  await expect.poll(ends).toBe(4);
  expect(readFileSync(file, "utf8")).toBe("approved\n");
  await request("yes", "Once more.");
  await key("y");
  await expect(replies(page).last()).toContainText("Once more.");
  expect(readFileSync(file, "utf8")).toBe("approved\n".repeat(2));
  await request("always", "For the session.");
  await key("a");
  await expect(replies(page).last()).toContainText("For the session.");
  shared.model.replies.push(
    { tool: { id: "again", name: "Bash", input: { command: "echo approved >> receipt.txt" } } },
    { text: "Without asking." },
  );
  await submit(page, "Request again");
  await expect(replies(page).last()).toContainText("Without asking.");
  expect(readFileSync(file, "utf8")).toBe("approved\n".repeat(4));
});

test("PKEY-36: a command taller than the card scrolls and its answers stay on screen", async ({ shared }) => {
  const { page } = await openSource(shared);
  const command = Array.from({ length: 80 }, (_, n) => "echo step-" + n + ".").join("\n");
  shared.model.replies.push({ tool: { id: "tall", name: "Bash", input: { command } } });
  await submit(page, "Run the long one.");
  const text = chat(page).locator("[data-permission-text]");
  const answers = ["Allow once", "Allow for this session", "Reject", "Reject with a note"].map((name) =>
    chat(page).getByRole("button", { name, exact: true }),
  );
  // A button's edge may lie between two pixels, which takes a sliver off the share.
  const onScreen = async () => {
    for (const answer of answers) await expect(answer).toBeInViewport({ ratio: 0.98 });
  };
  const at = () => text.evaluate((node) => node.scrollTop);
  await expect(text).toContainText("echo step-79.");
  await onScreen();
  expect(await at()).toBe(0);
  await page.keyboard.press("PageDown");
  await expect.poll(at).toBeGreaterThan(50);
  await onScreen();
  await page.keyboard.press("PageUp");
  await expect.poll(at).toBe(0);
  await text.hover();
  await page.mouse.wheel(0, 20_000);
  await expect
    .poll(() => text.evaluate((node) => node.scrollHeight - node.clientHeight - node.scrollTop))
    .toBeLessThan(2);
  await onScreen();
  await page.keyboard.press("3");
  await expect(text).toHaveCount(0);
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
