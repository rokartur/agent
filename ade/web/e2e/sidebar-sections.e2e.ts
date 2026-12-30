import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex } from "./app";
import { attentionTest as test, lastRecord, rowMenu, seedPrefs, session, viewOption } from "./sidebar-helpers";
import { systemDrop } from "./system-drop";

const row = (page: Page, id: string) => page.locator(`[data-session="${id}"]`);

test("BAR-64 dropping files opens the target draft and skips archived rows", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [
    session(home, "a", 3),
    session(home, "b", 2, { draft: "existing text" }),
    session(home, "c", 1, { archived: true }),
  ]);
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "a");
  const dropped = ["first.txt", "second.md"].map((name) => join(home, name));
  for (const path of dropped) writeFileSync(path, basename(path));
  const drop = async (id: string) => {
    const box = (await row(page, id).boundingBox())!;
    await systemDrop(app, { x: box.x + box.width / 2, y: box.y + box.height / 2 }, dropped);
  };
  await viewOption(page, "Show archived");
  await expect(row(page, "c")).toBeVisible();
  await drop("c");
  await drop("b");
  await expect(chat).toHaveAttribute("data-thread", "b");
  await expect(chat.getByRole("textbox", { name: "Message", exact: true })).toHaveValue("existing text");
  await expect(chat.locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(2);
  const files = lastRecord(home, "b")?.draft_attachments as string[];
  expect(files.map((path) => readFileSync(path, "utf8"))).toEqual(["first.txt", "second.md"]);
  await expect(invoke(page, "sidebar_views_attach", { id: "c", paths: files })).rejects.toThrow(
    /archived and read-only/,
  );
  expect(lastRecord(home, "c")?.draft_attachments ?? []).toEqual([]);
  await app.quit();
});

test("BAR-53 Move to project keeps history and links, leaves files and starts the next turn in the new folder", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "The agent launcher records its cwd with pwd.");
  const home = newHome();
  const from = join(home, "source");
  const to = join(home, "destination");
  mkdirSync(from);
  mkdirSync(to);
  writeFileSync(join(from, "notes"), "local");
  const launcher = join(home, "record-cwd");
  writeFileSync(
    launcher,
    `#!/bin/sh
pwd -P >> "$HOME/agent-folders"
exec "${process.env.ADE_APP}" --fake-agent
`,
    { mode: 0o755 },
  );
  const links = [["issue", 17]];
  seedPrefs(home, { threadGroupsEnabled: true });
  seedIndex(home, [session(from, "a", 3, { command: [launcher], links }), session(to, "b", 1)]);
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  const send = async (prompt: string, count: number) => {
    const field = chat.getByRole("textbox", { name: "Message" });
    await field.fill(prompt);
    await field.press("Enter");
    await expect(chat.getByText("chunk 0 chunk 1 chunk 2")).toHaveCount(count);
    await expect.poll(() => lastRecord(home, "a")?.working).toBe(false);
  };
  await send("Before move", 1);
  await rowMenu(page, "a", "Organize", "Move to project…");
  const dialog = page.getByRole("dialog", { name: "Move to project" });
  await dialog.getByRole("radio", { name: /destination/ }).click();
  await dialog.getByRole("button", { name: "Move", exact: true }).click();
  await expect.poll(() => lastRecord(home, "a")).toMatchObject({ cwd: to, links });
  await send("After move", 2);
  await expect(chat.locator('[data-row="user"]').first()).toContainText("Before move");
  expect(
    readFileSync(join(home, "agent-folders"), "utf8")
      .trim()
      .split("\n")
      .map((folder) => folder.split("/").at(-1)),
  ).toEqual(["source", "destination"]);
  expect(readFileSync(join(from, "notes"), "utf8")).toBe("local");
  expect(existsSync(join(to, "notes"))).toBe(false);
  await app.quit();
});
