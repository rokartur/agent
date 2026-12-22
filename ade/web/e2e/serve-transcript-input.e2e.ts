import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fakeTools, removeFakeTools } from "./media-fixtures";
import { chat, dialog, input, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";

async function longReply(shared: Shared) {
  const file = join(shared.home, ".agents", "settings.json");
  writeFileSync(
    file,
    JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), copy_on_select: true, scroll_lines: 6 }),
  );
  const { page } = await openSource(shared);
  shared.model.replies.push({
    text:
      Array.from({ length: 95 }, (_, i) => "Apricot harvest number " + i + ".").join("\n\n") + "\n\nEnd of orchard.",
  });
  await submit(page, "Long answer");
  await expect(replies(page).last()).toContainText("End of orchard.");
  const log = chat(page).getByRole("log", { name: "Thread", exact: true });
  const offset = () => log.evaluate((e) => e.scrollTop);
  const remaining = () => log.evaluate((e) => e.scrollHeight - e.clientHeight - e.scrollTop);
  const field = input(page);
  await field.press("Alt+ArrowDown");
  await expect.poll(remaining).toBeLessThan(2);
  return { page, log, offset, remaining, field };
}

test("MOUSE-01: wheel lines, jump, word, paragraph, edge drag and copy on release", async ({ shared }) => {
  const { page, log, offset, remaining, field } = await longReply(shared);
  const lineCount = await log.evaluate((e) => {
    const start = e.scrollTop;
    e.dispatchEvent(new WheelEvent("wheel", { deltaY: -1, deltaMode: 1, bubbles: true, cancelable: true }));
    return (start - e.scrollTop) / parseFloat(getComputedStyle(e).lineHeight);
  });
  expect(Math.abs(lineCount - 6)).toBeLessThan(0.1);
  await page.getByRole("button", { name: "Scroll to bottom" }).click();
  await expect.poll(remaining).toBeLessThan(2);
  await log.press("Home");
  await expect.poll(offset).toBe(0);
  await page.evaluate(() => {
    Object.defineProperty(navigator.clipboard, "writeText", {
      configurable: true,
      value: async (text: string) => {
        document.documentElement.dataset.lastCopied = text;
      },
    });
  });
  const copied = () => page.evaluate(() => document.documentElement.dataset.lastCopied?.trim() ?? "");
  const selected = () => page.evaluate(() => document.getSelection()?.toString().trim() ?? "");
  const first = log.getByText("Apricot harvest number 0.", { exact: true });
  await first.dblclick({ position: { x: 4, y: 7 } });
  await expect.poll(selected).toBe("Apricot");
  await expect.poll(copied).toBe("Apricot");
  await field.click();
  await expect.poll(selected).toBe("");
  await first.click({ clickCount: 3, position: { x: 4, y: 7 } });
  await expect.poll(selected).toBe("Apricot harvest number 0.");
  await expect.poll(copied).toBe("Apricot harvest number 0.");
  await field.click();
  const box = (await first.boundingBox())!,
    bounds = (await log.boundingBox())!;
  await page.mouse.move(box.x + 1, box.y + 7);
  await page.mouse.down();
  try {
    await page.mouse.move(box.x + 45, bounds.y + bounds.height + 15, { steps: 15 });
    await expect.poll(offset).toBeGreaterThan(50);
    await page.mouse.move(box.x + 45, bounds.y + bounds.height - 15);
    await expect.poll(selected).toContain("Apricot harvest number 1.");
    expect(await copied()).toBe("Apricot harvest number 0.");
  } finally {
    await page.mouse.up();
  }
  await expect.poll(copied).toContain("Apricot harvest number 1.");
  await field.click();
  await expect.poll(selected).toBe("");
});

test("MOUSE-01: transcript and private panel hand web links to the desktop opener", async ({ shared }) => {
  const tools = fakeTools();
  try {
    shared.env.ADE_MEDIA_TOOLS = tools.dir;
    const { page } = await openSource(shared);
    const publicUrl = "https://example.test/pear";
    const privateUrl = "https://example.test/fruit_(pod)";
    shared.model.replies.push({ text: "[Read more](" + publicUrl + ")" });
    await submit(page, "Show details");
    await expect(replies(page).last()).toContainText("Read more");
    await replies(page)
      .last()
      .locator('a[href="' + publicUrl + '"]')
      .click();
    await expect.poll(tools.opened).toEqual([publicUrl]);
    shared.model.sideReplies.push({ text: "See (" + privateUrl + ")." });
    await submit(page, "/btw More information? ");
    const panel = dialog(page, "/btw");
    await panel.getByRole("link", { name: privateUrl, exact: true }).click();
    await expect.poll(tools.opened).toEqual([publicUrl, privateUrl]);
    expect(shared.model.requests).toHaveLength(2);
  } finally {
    removeFakeTools();
  }
});

test("NAV-03: thread keys scroll only the focused transcript, preserving the editor's caret", async ({ shared }) => {
  const { log, offset, remaining, field } = await longReply(shared);
  await log.press("Home");
  await expect.poll(offset).toBe(0);
  await log.press("ArrowDown");
  await expect.poll(offset).toBeGreaterThan(0);
  await log.press("ArrowUp");
  await expect.poll(offset).toBe(0);
  await log.press("End");
  await expect.poll(remaining).toBeLessThan(2);
  await field.fill("one\ntwo\nthree");
  const caret = () => field.evaluate((node: HTMLTextAreaElement) => node.selectionStart);
  await field.press("Home");
  await expect.poll(caret).toBe(8);
  await field.press("ArrowUp");
  await expect.poll(caret).toBe(4);
  await field.press("ArrowDown");
  await expect.poll(caret).toBe(8);
  await field.press("End");
  await expect.poll(caret).toBe(13);
  await expect.poll(remaining).toBeLessThan(2);
  await expect(field).toHaveValue("one\ntwo\nthree");
});

test("NAV-03: custom thread::ScrollToTop respects Thread focus", async ({ shared }) => {
  const dir = join(shared.home, ".agents", "app");
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "keybindings.json"), JSON.stringify({ "thread::ScrollToTop": "ctrl-alt-shift-u" }));
  const { log, offset, remaining, field } = await longReply(shared);
  await field.press("Control+Alt+Shift+u");
  await expect.poll(remaining).toBeLessThan(2);
  await log.press("Control+Alt+Shift+u");
  await expect.poll(offset).toBe(0);
});

test("MOUSE-01: an attached CLI delegates a clicked link only to its own terminal", async ({ shared }) => {
  const address = "https://example.test/pear";
  shared.model.replies.push({ text: ("Orchard " + address + "  \n").repeat(90) + "Latest pear" });
  shared.startCLI();
  const { terminal, observer } = await shared.attach();
  terminal.prompt("Show the local link");
  await expect.poll(() => observer.lines.some((line) => line.turn === "end")).toBe(true);
  await expect.poll(terminal.screen).toContain(address);
  // The center rows are all hard line breaks with the same link. The host never launches an actual browser.
  const mouse = (kind: string, row: number, column: number) =>
    terminal.send({ input: { type: "mouse", kind, row, column, button: "left", mods: 0 } });
  const openings = (lines: typeof terminal.lines) => lines.flatMap((line) => ("open" in line ? [line.open] : []));
  mouse("down", 18, 22);
  mouse("up", 18, 22);
  await expect.poll(() => openings(terminal.lines)).toEqual([address]);
  expect(openings(observer.lines)).toEqual([]);
  mouse("scroll_up", 18, 22);
  await expect.poll(terminal.screen).toContain("Jump to latest message");
  mouse("down", 36, 60);
  await expect.poll(() => terminal.screen().split("Jump to latest message").at(-1)).toContain("Latest pear");
});
