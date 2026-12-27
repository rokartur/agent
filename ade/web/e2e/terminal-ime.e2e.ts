import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { compose, expect, newHome, seedIndex, test } from "./app";

test("Vim receives the committed composition before the next insertion and Escape", async ({ launch }) => {
  test.skip(process.platform !== "darwin", "Uses the Vim shipped with macOS");
  const home = newHome();
  seedIndex(home, [
    { id: "ime", title: "IME", cwd: home, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 },
  ]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const { page } = app;
  await expect(page.locator("header.window-titlebar h2")).toHaveText("IME");
  await page.getByRole("button", { name: "New terminal" }).click();
  await page.locator("[data-terminal] .xterm-screen").click();
  await page.keyboard.type("/usr/bin/vim -Nu NONE -i NONE -n -c \"call writefile([], 'ready')\" draft.txt\n");
  await expect.poll(() => existsSync(join(home, "ready"))).toBe(true);
  await page.keyboard.type("iStart ");

  // Cancel one preedit, then commit two consecutive compositions before leaving insert mode.
  await compose(page, "discard");
  await compose(page, "");
  await compose(page, "ㅎ");
  await compose(page, "한", true);
  await compose(page, "e\u0301");
  await compose(page, "é", true);
  await page.keyboard.insertText(" żółć");
  await page.keyboard.press("Escape");

  await page.keyboard.type(":wq\n");
  const draft = join(home, "draft.txt");
  await expect.poll(() => existsSync(draft) && readFileSync(draft, "utf8")).toBe("Start 한é żółć\n");
  await app.quit();
});
