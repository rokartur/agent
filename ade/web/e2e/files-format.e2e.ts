import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readShared, seedIndex, test } from "./app";

test("FILE-04: Mod+S runs the project's approved format command and loads its result, never blocking the save", async ({
  launch,
}) => {
  const home = newHome();
  const folder = join(home, "work");
  mkdirSync(folder);
  const format = 'sleep 1.5; tr a-z A-Z < "$1" > "$1.tmp" && mv "$1.tmp"';
  const setFormat = (format: string) => writeFileSync(join(folder, "agent.json"), JSON.stringify({ format }));
  const saved = () => readShared(join(folder, "a.txt")).toString();
  setFormat(format);
  writeFileSync(join(folder, "a.txt"), "hello");
  execFileSync("git", ["init", "-q"], { cwd: folder });
  seedIndex(home, [{ id: "t", title: "T", cwd: folder, updated: 1, command: [] }]);
  const app = await launch(home);
  await app.page.locator('[data-tab="files"]').click();
  const files = app.page.getByTestId("files");
  await files.getByRole("treeitem", { name: /a\.txt/ }).click();
  const editor = files.locator(".cm-content");
  await expect(editor).toHaveText("hello");
  await editor.click();
  await app.page.keyboard.press("ControlOrMeta+End");
  await app.page.keyboard.type(" there");
  await app.page.keyboard.press("ControlOrMeta+s");
  await expect(files.getByRole("alert")).toContainText("approve");
  expect(saved()).toBe("hello there");

  await invoke(app.page, "worktree_approve", { project: folder, script: format });
  for (let i = 0; i < " there".length; i++) await app.page.keyboard.press("ArrowLeft");
  await app.page.keyboard.press("ControlOrMeta+s");
  await expect(editor).toHaveText("HELLO THERE");
  await expect(files.getByRole("alert")).toHaveCount(0);
  await app.page.keyboard.type("!");
  await expect.poll(saved).toBe("HELLO! THERE");

  // Keys typed while the formatter runs stay, and the pause after them does not format.
  await app.page.keyboard.type("a");
  await app.page.keyboard.press("ControlOrMeta+s");
  await expect.poll(saved).toBe("HELLO!a THERE");
  await app.page.keyboard.type("bc");
  await expect.poll(saved).toBe("HELLO!abc THERE");
  await expect(editor).toHaveText("HELLO!abc THERE");
  await expect(files.getByRole("alert")).toHaveCount(0);

  // Mod+S while the formatter runs formats them once it is done.
  await app.page.keyboard.press("ControlOrMeta+s");
  await expect(editor).toHaveText("HELLO!ABC THERE");
  await app.page.keyboard.type("d");
  await app.page.keyboard.press("ControlOrMeta+s");
  await expect.poll(saved).toBe("HELLO!ABCd THERE");
  await app.page.waitForTimeout(500);
  await app.page.keyboard.type("e");
  await app.page.keyboard.press("ControlOrMeta+s");
  await expect(editor).toHaveText("HELLO!ABCDE THERE", { timeout: 10_000 });

  const broken = "sh -c 'echo broken >&2; exit 3'";
  setFormat(broken);
  await invoke(app.page, "worktree_approve", { project: folder, script: broken });
  await app.page.keyboard.type("f");
  await app.page.keyboard.press("ControlOrMeta+s");
  await expect(files.getByRole("alert")).toContainText("failed: broken");
  expect(saved()).toBe("HELLO!ABCDEf THERE");
  await app.quit();
});
