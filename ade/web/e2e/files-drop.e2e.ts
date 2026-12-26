import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Locator } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import { systemDrop } from "./system-drop";

const middle = async (target: Locator) => {
  const box = (await target.boundingBox())!;
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
};

const drag = (target: Locator, type: "dragover" | "dragleave" | "drop") =>
  target.evaluate((element, type) => {
    const dataTransfer = new DataTransfer();
    dataTransfer.items.add(new File(["x"], "x.txt"));
    element.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer }));
  }, type);

test("FILE-01: files dropped from the system land in the folder under the pointer and replace nothing", async ({
  launch,
}) => {
  const home = newHome();
  const project = join(home, "project");
  const outside = join(home, "outside");
  mkdirSync(join(project, "docs", "inner"), { recursive: true });
  writeFileSync(join(project, "docs", "taken.txt"), "mine");
  writeFileSync(join(project, "readme.txt"), "readme");
  mkdirSync(join(outside, "pack", "deep"), { recursive: true });
  writeFileSync(join(outside, "pack", "deep", "leaf.txt"), "leaf");
  writeFileSync(join(outside, "taken.txt"), "theirs");
  writeFileSync(join(outside, "fresh.txt"), "fresh");
  seedIndex(home, [{ id: "t", title: "T", cwd: project, updated: 1, command: [] }]);
  const app = await launch(home);
  await app.page.locator('[data-tab="files"]').click();
  const files = app.page.getByTestId("files");
  const pane = files.locator("[data-file-explorer]");
  const row = (name: string) => files.getByRole("treeitem", { name });
  const docs = row("docs");
  await expect(docs).toHaveAttribute("aria-expanded", "false");

  await drag(docs, "dragover");
  await expect(docs.locator("[data-drop-target]")).toHaveCount(1);
  await expect(docs).toHaveAttribute("aria-expanded", "true");
  // A file's row stands for the folder it is in.
  await drag(row("taken.txt"), "dragover");
  await expect(docs.locator("[data-drop-target]")).toHaveCount(1);
  await drag(row("readme.txt"), "dragover");
  await expect(pane).toHaveAttribute("data-drop-target", "true");
  await drag(pane, "dragleave");
  await expect(files.locator("[data-drop-target]")).toHaveCount(0);
  await expect(pane).not.toHaveAttribute("data-drop-target");
  await docs.click();
  await expect(docs).toHaveAttribute("aria-expanded", "false");

  await systemDrop(app, await middle(docs), [
    join(outside, "pack"),
    join(outside, "taken.txt"),
    join(outside, "fresh.txt"),
  ]);
  await expect(row("fresh.txt")).toBeVisible();
  await expect(pane.getByRole("alert")).toContainText("Not copied, already there or a link: taken.txt");
  expect(readFileSync(join(project, "docs", "taken.txt"), "utf8")).toBe("mine");
  expect(readFileSync(join(project, "docs", "fresh.txt"), "utf8")).toBe("fresh");
  expect(readFileSync(join(project, "docs", "pack", "deep", "leaf.txt"), "utf8")).toBe("leaf");

  const box = (await pane.boundingBox())!;
  await systemDrop(app, { x: box.x + box.width / 2, y: box.y + box.height - 80 }, [join(outside, "taken.txt")]);
  await expect(row("taken.txt")).toHaveCount(2);
  expect(readFileSync(join(project, "taken.txt"), "utf8")).toBe("theirs");
  await expect(pane.getByRole("alert")).toHaveCount(0);

  await expect(
    invoke(app.page, "import_files", { id: "t", folder: "../outside", sources: [join(project, "readme.txt")] }),
  ).rejects.toThrow("inside the session's folder");
  expect(existsSync(join(outside, "readme.txt"))).toBe(false);
  await app.quit();
});
