import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, readIndex, readSession, seedIndex, seedSession, test } from "./app";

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
  const source = page.getByTestId("file");
  await expect(source.locator(".cm-activeLine")).toHaveText("const selected = 2;");
  await expect(source.locator(".cm-content")).toBeFocused();
  const keyword = source.locator(".cm-activeLine span").filter({ hasText: /^const$/ });
  const number = source.locator(".cm-activeLine span").filter({ hasText: /^2$/ });
  await expect(keyword).toBeVisible();
  await expect(number).toBeVisible();
  expect(await keyword.evaluate((el) => getComputedStyle(el).color)).not.toBe(
    await number.evaluate((el) => getComputedStyle(el).color),
  );
  const readSource = () => readFileSync(join(cwd, "src", "index.ts"), "utf8");
  const original = readSource();
  await page.keyboard.type("edited");
  await expect(source.locator(".cm-activeLine")).toHaveText("const editedselected = 2;");
  await expect.poll(readSource).toBe(original.replace("selected", "editedselected"));
  await expect(source.locator(".cm-content")).toBeFocused();
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(readSource).toBe(original);
  // The inline thread title opens its actions menu. The reply remains beside the file.
  await expect(chat).toBeVisible();
  await chat.getByRole("link", { name: "HTML", exact: true }).click();
  await expect(page.locator('[data-testid="file"]:visible .cm-activeLine')).toHaveText("<p>Line two</p>");
  await chat.getByRole("link", { name: "Reference", exact: true }).click();
  const modal = page.getByRole("dialog", { name: /reference\.txt/ });
  await expect(modal).toContainText("Read-only");
  await expect(modal).not.toContainText(marker);
  const pick = async (path: string) => {
    const chooser = page.waitForEvent("filechooser");
    await modal.getByRole("button", { name: "Choose file" }).click();
    await (await chooser).setFiles(path);
  };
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
