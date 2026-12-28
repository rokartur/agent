import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, readIndex, readSession, seedIndex, seedSession, test } from "./app";
import { EDITOR, onLine } from "./editor";

test("a reply opens the referenced source line and asks before reading an outside file", async ({ launch }) => {
  const home = newHome();
  const cwd = join(home, "repo");
  mkdirSync(join(cwd, "src"), { recursive: true });
  writeFileSync(join(cwd, "src", "index.ts"), "const first = 1;\nconst selected = 2;\n");
  writeFileSync(join(cwd, "page.html"), "<h1>Title</h1>\n<p>Line two</p>\n");
  const outside = join(home, "reference.txt");
  const marker = "Synthetic outside line";
  const contents = Array.from({ length: 2000 }, (_, i) => (i === 1199 ? marker : "Other line")).join("\n");
  writeFileSync(outside, contents);
  const mismatch = join(home, "different.txt");
  writeFileSync(mismatch, "Not selected");
  seedIndex(home, [{ id: "thread", title: "Test links", cwd, project: cwd, updated: 1, command: [] }]);
  const text = "[Source](src/index.ts#L2C7) and [HTML](page.html#L2) and [Reference](../reference.txt#L1200)";
  seedSession(
    home,
    "thread",
    [
      { type: "user", text: "Look at these files", attachments: [] },
      { type: "turn_start" },
      { type: "agent_text", text },
      { type: "turn_end", stop_reason: "end_turn", tokens: null },
    ].map((event, seq) => ({ seq, at: seq * 1000, event })),
  );
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await chat.getByRole("link", { name: "Source", exact: true }).click();
  // The file lies in a dialog over the chat, and the side panel stays as it was.
  const dialog = page.getByRole("dialog", { name: "src/index.ts" });
  await expect(dialog).toBeVisible();
  const source = dialog.locator(EDITOR);
  await onLine(page, "const selected = 2;");
  await source.focus();
  await expect(source).toBeFocused();
  const readSource = () => readFileSync(join(cwd, "src", "index.ts"), "utf8");
  const original = readSource();
  await page.keyboard.type("edited");
  await onLine(page, "const editedselected = 2;");
  await expect.poll(readSource).toBe(original.replace("selected", "editedselected"));
  await expect(source).toBeFocused();
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(readSource).toBe(original);
  await dialog.getByRole("button", { name: "Close", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await expect(chat).toBeVisible();
  await chat.getByRole("link", { name: "HTML", exact: true }).click();
  await onLine(page, "<p>Line two</p>");
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("file-dialog")).toHaveCount(0);
  await chat.getByRole("link", { name: "Reference", exact: true }).click();
  const modal = page.getByRole("dialog", { name: /reference\.txt/ });
  await expect(modal).toContainText("Read-only");
  await expect(modal).not.toContainText(marker);
  const pick = (path: string) => modal.getByRole("button", { name: "Choose file" }).setInputFiles(path);
  await pick(mismatch);
  await expect(modal.getByRole("alert")).toContainText("different name");
  await expect(modal).not.toContainText("Not selected");
  await pick(outside);
  await expect(modal.getByRole("document")).toContainText(marker);
  await expect(modal.locator('[contenteditable="true"]')).toHaveCount(0);
  await expect(modal.locator("a")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(modal).toHaveCount(0);
  const browser = await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]));
  expect(browser).not.toContain(marker);
  expect(browser).not.toContain(outside);
  expect(readFileSync(outside, "utf8")).toBe(contents);
  expect(await app.quit()).toBe(0);
  const state = JSON.stringify([readSession(home, "thread"), readIndex(home)]);
  expect(state).not.toContain(marker);
  expect(state).not.toContain(outside);
});

test("a file link opens in a dialog, goes on to the side panel, and opens there at once when the user says so", async ({
  launch,
}) => {
  const home = newHome();
  const cwd = join(home, "repo");
  mkdirSync(join(cwd, "docs"), { recursive: true });
  writeFileSync(join(cwd, "docs", "guide.md"), "# Guide\n\nSee [the notes](notes.txt).\n");
  writeFileSync(join(cwd, "docs", "notes.txt"), "first\nsecond\n");
  seedIndex(home, [{ id: "thread", title: "Test links", cwd, project: cwd, updated: 1, command: [] }]);
  seedSession(
    home,
    "thread",
    [
      { type: "user", text: "Where is it?", attachments: [] },
      { type: "turn_start" },
      { type: "agent_text", text: "[Guide](docs/guide.md), [Notes](docs/notes.txt#L2) and [Folder](docs/)" },
      { type: "turn_end", stop_reason: "end_turn", tokens: null },
    ].map((event, seq) => ({ seq, at: seq * 1000, event })),
  );
  const { page, quit } = await launch(home);
  const chat = page.getByTestId("chat");
  const dialog = page.getByTestId("file-dialog");
  const panel = page.getByTestId("file");
  // Markdown is shown as it reads, whatever the panel does with it.
  await chat.getByRole("link", { name: "Guide", exact: true }).click();
  await expect(dialog.getByRole("heading", { name: "Guide" })).toBeVisible();
  // A link in the file opens in its place, and a press beside the dialog closes it.
  await dialog.getByRole("link", { name: "the notes" }).click();
  await expect(page.getByRole("dialog", { name: "docs/notes.txt" })).toBeVisible();
  await expect(page.getByTestId("file-dialog")).toHaveCount(1);
  await page.mouse.click(4, 300);
  await expect(dialog).toHaveCount(0);
  await expect(panel).toHaveCount(0);

  await chat.getByRole("link", { name: "Notes", exact: true }).click();
  await dialog.getByRole("button", { name: "Open in panel" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(panel).toBeVisible();
  await onLine(page, "second");

  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings.getByRole("button", { name: "Chat", exact: true }).click();
  await settings.getByRole("combobox", { name: "Open file links in" }).click();
  await page.getByRole("option", { name: "Side panel", exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);
  await chat.getByRole("link", { name: "Guide", exact: true }).click();
  await expect(page.getByRole("tab", { name: /guide\.md/ })).toBeVisible();
  await expect(dialog).toHaveCount(0);
  await quit();
});
