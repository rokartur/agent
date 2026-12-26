import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import { systemDrop } from "./system-drop";
test("BAR-13 drop a directory on the sidebar", async ({ launch }) => {
  const home = newHome(),
    folder = join(home, "A folder"),
    file = join(home, "note.txt");
  mkdirSync(folder);
  writeFileSync(file, "test");
  seedIndex(home, [{ id: "owner", title: "Owner", command: [], cwd: home, updated: 1 }]);
  const app = await launch(home);
  const page = app.page;
  try {
    const sidebar = page.getByRole("complementary", { name: "Sessions" });
    await expect(sidebar).toBeVisible();
    const position = await sidebar.evaluate((el) => {
      const bounds = el.getBoundingClientRect();
      const x = bounds.left + bounds.width / 2,
        y = bounds.bottom - 80;
      if (!el.contains(document.elementFromPoint(x, y)) || document.elementFromPoint(x, y)?.closest("[data-session]"))
        throw new Error("Missing drop target");
      return { x, y };
    });
    await systemDrop(app, position, [folder, folder, file]);
    await expect
      .poll(() => invoke(page, "projects"))
      .toEqual(expect.arrayContaining([expect.objectContaining({ path: folder })]));
    await expect(sidebar.getByRole("alert")).toContainText("note.txt");
  } finally {
    await app.quit();
  }
});
