import AxeBuilder from "@axe-core/playwright";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { workspaceViewport } from "./app";
import { capture, checkPrivatePanel, dialog, input, openSource, original, submit } from "./serve-command-fixture";
import { expect, test, transcriptOf, type Shared } from "./serve-fixture";

const older = "The oldest orchard notes. " + "Bartlett ".repeat(25) + "\n    Pyrus 9432.";
const excluded = "Omit the apricot sample 8912.";
const entry = (index: number) => "Count the pears from plot " + index + ".";

function seed({ cwd, home }: Shared) {
  const elsewhere = join(home, "other");
  const prompts = [
    { prompt: older, cwd: elsewhere },
    ...Array.from({ length: 120 }, (_, index) => ({ prompt: entry(index), cwd: index % 2 ? elsewhere : cwd })),
    ...["/btw", "/login", "/removedPlugin"].map((command) => ({ prompt: command + " " + excluded, cwd })),
  ];
  writeFileSync(
    join(home, ".agents", "history.jsonl"),
    prompts.map((row) => JSON.stringify({ ...row, session: "prior" }) + "\n").join(""),
  );
}

test("/history searches the full CLI history across projects and pages and restores the original multiline prompt", async ({
  shared,
}) => {
  seed(shared);
  const { page, server, id } = await openSource(shared);
  const before = server.history();
  await workspaceViewport(page, 720);
  await submit(page, "/history ");
  const panel = dialog(page, "/history");
  const filter = panel.getByRole("searchbox", { name: "Filter choices" });
  const summary = panel.locator("pre");
  const button = (name: string) => panel.getByRole("button", { name, exact: true });
  const results = panel.getByRole("list", { name: "Choices" });
  await expect(summary).toContainText("Global · 122 matching prompts.");
  await expect(button(original)).toBeVisible();
  await expect(filter).toBeFocused();
  await expect(panel).not.toContainText(excluded);
  await button("Next page").click();
  await expect(button(entry(70))).toBeVisible();
  await expect(button(original)).toHaveCount(0);
  await button("Next page").click();
  await expect(button(entry(20))).toBeVisible();
  await expect(button("Next page")).toHaveCount(0);
  await button("Previous page").click();
  await expect(button(entry(70))).toBeVisible();
  await capture(page, "history-second-page");
  const audit = await new AxeBuilder({ page }).include('[role="dialog"]').setLegacyMode().analyze();
  expect(audit.violations.map((item) => item.id)).toEqual([]);
  await button("Previous page").click();
  await expect(button(original)).toBeVisible();
  await expect(button("Previous page")).toHaveCount(0);
  await button("Project").click();
  await expect(summary).toContainText("Project · 61 matching prompts.");
  await expect(button(original)).toBeVisible();
  await expect(button(entry(118))).toBeVisible();
  await expect(button(entry(119))).toHaveCount(0);
  await expect(button("Previous page")).toHaveCount(0);
  await filter.fill("9432");
  await expect(summary).toContainText("Project · 0 matching prompts.");
  await expect(results.getByRole("button")).toHaveCount(0);
  await filter.press("Enter");
  await expect(panel).toBeVisible();
  await button("Global").click();
  await expect(summary).toContainText("Global · 1 matching prompts.");
  await expect(filter).toHaveValue("9432");
  await expect(results.getByRole("button")).toHaveText(/The oldest orchard notes/);
  await expect(results).not.toContainText("9432");
  await filter.focus();
  for (const extra of [{ isComposing: true }, { repeat: true }]) {
    await filter.dispatchEvent("keydown", { key: "Enter", code: "Enter", ...extra });
    await expect(panel).toBeVisible();
  }
  await checkPrivatePanel(
    shared,
    page,
    server.session,
    ["Pyrus 9432", excluded, entry(70)],
    (await transcriptOf(page, id)).records,
  );
  await filter.press("Enter");
  await expect(panel).toHaveCount(0);
  await expect(input(page)).toHaveValue(older);
  await expect(input(page)).toBeFocused();
  expect(server.history()).toEqual(before);
  expect(shared.model.requests).toHaveLength(1);
});

test("/history ignores delayed results and cannot activate a stale selection during a new search", async ({
  shared,
}) => {
  seed(shared);
  const { page, relay } = await openSource(shared, { relayWindow: true });
  await submit(page, "/history ");
  const panel = dialog(page, "/history");
  const filter = panel.getByRole("searchbox", { name: "Filter choices" });
  const choices = panel.getByRole("list", { name: "Choices" });
  await expect(choices).toContainText(original);
  await relay!.hold();
  try {
    await filter.fill("9432");
    await relay!.held();
    await filter.fill("plot 115.");
    await expect(choices.getByRole("button")).toHaveCount(0);
    await filter.press("Enter");
    await expect(panel).toBeVisible();
  } finally {
    await relay!.release();
  }
  await expect(choices.getByRole("button")).toHaveText(entry(115));
  await filter.press("Enter");
  await expect(input(page)).toHaveValue(entry(115));
  expect(shared.model.requests).toHaveLength(1);
});

test("Ctrl+R opens /history without replacing the unsent draft on Escape and arrows choose one prompt", async ({
  shared,
}) => {
  seed(shared);
  const { page, server } = await openSource(shared);
  const draft = "Keep this draft until I choose.";
  await input(page).fill(draft);
  const panel = dialog(page, "/history");
  const filter = panel.getByRole("searchbox", { name: "Filter choices" });
  await input(page).press("Control+r");
  await expect(filter).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(panel.locator("pre")).toContainText("Project ·");
  await page.keyboard.press("Shift+Tab");
  await expect(panel.locator("pre")).toContainText("Global ·");
  await filter.fill("Bartlett");
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  await expect(input(page)).toHaveValue(draft);
  await expect(input(page)).toBeFocused();
  await input(page).press("Control+r");
  await expect(filter).toHaveValue("");
  await capture(page, "history-shortcut");
  await filter.press("ArrowDown");
  await filter.press("ArrowDown");
  await filter.press("ArrowUp");
  await filter.press("Enter");
  await expect(panel).toHaveCount(0);
  await expect(input(page)).toHaveValue(entry(119));
  expect(shared.model.requests).toHaveLength(1);
  expect(server.history()).not.toContain(entry(119));
});

test("Composer recalls earlier sent prompts with mentions, skips command panels and lets an edited draft go", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const prior = "Read @orchard-notes.md when you have time.";
  writeFileSync(join(shared.cwd, "orchard-notes.md"), "A sample orchard.\n");
  shared.model.replies.push({ text: "Prior note received." }, { text: "Final note received." });
  server.terminal.prompt(prior);
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  const latest = "Now list the varieties.";
  await submit(page, latest);
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(3);
  await submit(page, "/help ");
  await dialog(page, "/help").getByRole("button", { name: "Done", exact: true }).click();
  const field = input(page);
  await field.press("ArrowUp");
  await expect(field).toHaveValue(latest);
  await field.press("ArrowUp");
  await expect(field).toHaveValue(prior);
  await field.press("ArrowUp");
  await expect(field).toHaveValue(original);
  await field.press("ArrowDown");
  await expect(field).toHaveValue(prior);
  await field.press("ArrowDown");
  await expect(field).toHaveValue(latest);
  await field.press("ArrowDown");
  await expect(field).toHaveValue("");
  await field.press("ArrowUp");
  await expect(field).toHaveValue(latest);
  await field.fill(latest + " Add golden pears.");
  await field.press("ArrowDown");
  await expect(field).toHaveValue(latest + " Add golden pears.");
  expect(shared.model.requests).toHaveLength(3);
  expect(shared.model.received("Add golden pears.")).toBe(false);
});

test("ArrowUp reads an older page of the live thread without importing unrelated CLI history", async ({ shared }) => {
  test.setTimeout(120_000);
  seed(shared);
  const { page, server } = await openSource(shared);
  const notes = Array.from({ length: 51 }, (_, ix) => `Note ${ix + 1} from this thread.`);
  const ended = () => server.observer.lines.filter((line) => line.turn === "end").length;
  for (const [index, note] of notes.entries()) {
    shared.model.replies.push({ text: `Recorded ${index + 1}.` });
    server.terminal.prompt(note);
    await expect.poll(ended, { intervals: [25, 50, 100] }).toBe(index + 2);
  }
  const field = input(page);
  const total = shared.model.requests.length;
  const before = server.history();
  await expect(page.getByTestId("chat").locator('[data-row="text"]').last()).toContainText("Recorded 51.");
  for (const prompt of [...notes].reverse().concat(original)) {
    await field.press("ArrowUp");
    await expect(field).toHaveValue(prompt);
  }
  await field.press("ArrowUp");
  await expect(field).toHaveValue(original);
  await field.press("ArrowDown");
  await expect(field).toHaveValue(notes[0]);
  expect(server.history()).toEqual(before);
  expect(shared.model.requests).toHaveLength(total);
});

test("KEY-05, KEY-09, KEY-15: multiline and Unicode edits stay in the draft and can be undone", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const field = input(page);
  const before = server.history();
  const draft = "abcd\nefgh\nijkl";
  await field.fill(draft);
  await field.evaluate((element: HTMLTextAreaElement) => element.setSelectionRange(7, 7));
  const caret = () => field.evaluate((element: HTMLTextAreaElement) => element.selectionStart);
  await field.press("ArrowUp");
  await expect.poll(caret).toBeLessThan(5);
  await field.press("ArrowDown");
  await expect.poll(caret).toBeGreaterThanOrEqual(5);
  expect(await caret()).toBeLessThan(10);
  await expect(field).toHaveValue(draft);

  await field.fill("ż🍐ab");
  await field.press("ArrowLeft");
  await field.press("ArrowLeft");
  expect(await caret()).toBe(3);
  await field.press("Backspace");
  await expect(field).toHaveValue("żab");
  await field.press("ControlOrMeta+z");
  await expect(field).toHaveValue("ż🍐ab");
  await field.evaluate((element: HTMLTextAreaElement) => element.setSelectionRange(1, 1));
  await field.press("Delete");
  await expect(field).toHaveValue("żab");
  await field.press("ArrowRight");
  await page.keyboard.insertText("ł");
  await expect(field).toHaveValue("żałb");
  expect(server.history()).toEqual(before);
  expect(shared.model.requests).toHaveLength(1);
});

test("PKEY-19: the terminal rewinds to the chosen prompt without sending another turn", async ({ shared }) => {
  // One suggested prompt after each of the three turns.
  shared.model.suggestionReplies.push(...Array.from({ length: 3 }, () => ({ text: "Compare the answers" })));
  const { server } = await openSource(shared);
  const terminal = server.terminal;
  shared.model.replies.push({ text: "Second answer." }, { text: "Third answer." });
  for (const [index, prompt] of ["Second question.", "Third question."].entries()) {
    terminal.prompt(prompt);
    await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(index + 2);
  }
  // The first Esc dismisses the suggested next prompt, shown in place of the hint. Windows draws another dot.
  await expect
    .poll(() =>
      terminal
        .screen()
        .split(/[⏺●] Third answer\./)
        .at(-1),
    )
    .toContain("❯ Compare the answers");
  terminal.key("Esc");
  await expect.poll(() => terminal.screen().split("❯ Compare the answers").at(-1)).toContain("❯ Ask, /command");
  terminal.key("Esc");
  await expect.poll(terminal.screen).toContain("Press Esc again to rewind");
  terminal.key("Esc");
  await expect.poll(terminal.screen).toContain("pick this prompt");
  const start = terminal.screen().length;
  terminal.key("Up");
  terminal.key("Up");
  terminal.key("Down");
  terminal.key("Enter");
  const output = () => terminal.screen().slice(start);
  await expect.poll(output).toContain("Restore code and conversation");
  terminal.key("Enter");
  await expect.poll(output).toContain("Rewound the conversation.");
  expect(output()).toContain("❯ Second question.");
  expect(shared.model.requests).toHaveLength(3);
});
