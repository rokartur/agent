// The files tab's previews, explorer and "Open in" (plans/ade-t3-evidence/file-previews.md, T3-118..121). Every file
// is synthetic and every editor is a stand-in: ADE_FAKE_EDITORS points at a folder of programs that log their
// arguments, so nothing real is ever started.
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";
import { EDITOR } from "./editor";
import { inPreview } from "./native";

/** A stand-in for each of `names` that appends its name and arguments, one launch per line, to `launches.log`. */
function fakeEditors(home: string, names: string[]) {
  const folder = join(home, "fake-editors");
  mkdirSync(folder, { recursive: true });
  const log = join(folder, "launches.log");
  const editor = join(home, process.platform === "win32" ? "editor.exe" : "editor");
  execFileSync("rustc", ["e2e/fixtures/editor.rs", "-o", editor]);
  for (const name of names) copyFileSync(editor, join(folder, name));
  return { folder, launches: () => (existsSync(log) ? readFileSync(log, "utf8").trim().split("\n") : []) };
}

function project(home: string) {
  const folder = join(home, "work");
  mkdirSync(join(folder, "logs"), { recursive: true });
  mkdirSync(join(folder, "data"), { recursive: true });
  mkdirSync(join(folder, "site"), { recursive: true });
  mkdirSync(join(folder, "docs"), { recursive: true });
  // Past the 4 MiB editor limit, so the virtual viewer takes it: 120k lines, `needle` on every 1000th.
  const lines: string[] = [];
  for (let i = 0; i < 120_000; i++)
    lines.push(`${String(i).padStart(7, "0")} INFO ${i % 1000 === 0 ? "needle " : ""}${"x".repeat(30)}`);
  writeFileSync(join(folder, "logs", "big.log"), lines.join("\n") + "\n");
  const rows = ['id,name,"note, quoted"'];
  for (let i = 1; i <= 5000; i++) rows.push(`${i},Name ${i},"said ""hi"" ${i}"`);
  writeFileSync(join(folder, "data", "table.csv"), rows.join("\r\n"));
  writeFileSync(
    join(folder, "site", "page.html"),
    '<h1>Static page</h1><script>document.title="ran";document.body.insertAdjacentHTML("beforeend","<p>script ran</p>")</script>',
  );
  writeFileSync(join(folder, "docs", "guide.md"), "# Guide\n\nline two\nline three\n");
  writeFileSync(join(folder, "README.md"), "# Demo\n\nRead the [guide](docs/guide.md#L3).\n");
  writeFileSync(join(folder, "run.command"), "#!/bin/sh\necho hi\n");
  chmodSync(join(folder, "run.command"), 0o755);
  // Launches name the canonical path: /tmp is /private/tmp on macOS.
  return realpathSync(folder);
}

test("The files tab previews large logs and tables virtually, renders Markdown and sandboxes HTML", async ({
  launch,
}) => {
  const home = newHome();
  const folder = project(home);
  seedIndex(home, [{ id: "t", title: "T", cwd: folder, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
  const app = await launch(home);
  await app.page.locator('[data-tab="files"]').click();
  const files = app.page.getByTestId("files");

  await files.getByRole("treeitem", { name: /logs/ }).click();
  await files.getByRole("treeitem", { name: /big\.log/ }).click();
  const log = files.getByRole("document", { name: "logs/big.log, 120,000 lines" });
  await expect(log).toBeVisible();
  await expect(files.getByRole("status").filter({ hasText: "120,000 lines" })).toContainText("5.0 MB");
  await expect(log).toBeFocused();
  // Only the rows on screen are in the page.
  expect(await log.locator("[data-row]").count()).toBeLessThan(200);
  await app.page.keyboard.press("ControlOrMeta+f");
  const search = files.getByRole("textbox", { name: "Find in file" });
  await expect(search).toBeFocused();
  await search.fill("needle");
  await expect(files).toContainText(/120 results|1 of 120/);
  await search.press("Escape");
  await expect(log).toBeFocused();
  await files.getByRole("button", { name: "Back to the files" }).click();

  await files.getByRole("treeitem", { name: /data/ }).click();
  await files.getByRole("treeitem", { name: /table\.csv/ }).click();
  const grid = files.getByRole("grid", { name: "data/table.csv" });
  await expect(grid).toBeFocused();
  await expect(files.getByRole("status").filter({ hasText: "5,000 rows" })).toContainText("3 columns");
  await expect(grid.getByRole("rowheader").first()).toHaveText("1");
  expect((await grid.getByRole("rowheader").first().boundingBox())!.width).toBe(56);
  await expect(grid.getByRole("columnheader", { name: "note, quoted" })).toBeVisible();
  await expect(grid.getByRole("gridcell", { name: 'said "hi" 1', exact: true })).toBeVisible();
  await app.page.keyboard.press("ControlOrMeta+f");
  const tableFind = files.getByRole("textbox", { name: "Find in table" });
  await tableFind.fill("Name 5000");
  await expect(grid.getByRole("gridcell", { name: "Name 5000" })).toHaveAttribute("data-match", "active");
  await expect(grid.getByRole("rowheader").last()).toHaveText("5000");
  await tableFind.press("Escape");
  await expect(grid).toBeFocused();
  await files.getByRole("button", { name: "Show source" }).click();
  await expect(files.locator(EDITOR)).toContainText('id,name,"note, quoted"');
  await files.getByRole("button", { name: "Back to the files" }).click();

  await files.getByRole("treeitem", { name: /README\.md/ }).click();
  await files.getByRole("button", { name: "Show rendered Markdown" }).click();
  await expect(files.getByRole("heading", { name: "Demo" })).toBeVisible();
  // A link to a project file opens it in the tab, at its line.
  await files.getByRole("link", { name: "guide" }).click();
  await expect(files.getByRole("navigation")).toContainText("guide.md");
  await files.getByRole("button", { name: "Back to the files" }).click();

  await files.getByRole("treeitem", { name: /site/ }).click();
  await files.getByRole("treeitem", { name: /page\.html/ }).click();
  await expect(files.getByRole("document", { name: "site/page.html" })).toBeVisible();
  const page = () => inPreview<string>(app.page, "site/page.html", "document.body.innerText.trim()");
  await expect.poll(page).toBe("Static page");
  await app.quit();
});

const REVEAL =
  { darwin: "Reveal in Finder", win32: "Reveal in File Explorer" }[process.platform as string] ?? "Reveal in Files";

test("Open in runs only the chosen stand-in editor, reveals in the file manager and refuses to run programs", async ({
  launch,
}) => {
  const home = newHome();
  const folder = project(home);
  const fake = fakeEditors(home, ["code", "zed", "file-manager"]);
  seedIndex(home, [{ id: "t", title: "T", cwd: folder, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
  const app = await launch(home, { ADE_FAKE_EDITORS: fake.folder });
  await app.page.locator('[data-tab="files"]').click();
  const files = app.page.getByTestId("files");

  await files.getByRole("treeitem", { name: /docs/ }).click();
  await files.getByRole("treeitem", { name: /guide\.md/ }).click({ button: "right" });
  await expect(app.page.getByRole("menuitem", { name: "Open", exact: true })).toBeEnabled();
  const openWith = app.page.getByRole("menuitem", { name: "Open with", exact: true });
  const vscode = app.page.getByRole("menuitem", { name: "VS Code", exact: true });
  await expect(openWith).toHaveAttribute("aria-haspopup", "menu");
  await expect(vscode).toHaveCount(0);
  await openWith.hover();
  await vscode.click();
  await expect.poll(fake.launches).toEqual([`code ${join(folder, "docs", "guide.md")}`]);

  await files.getByRole("treeitem", { name: /guide\.md/ }).click({ button: "right" });
  await app.page.getByRole("menuitem", { name: REVEAL }).click();
  await expect.poll(() => fake.launches().at(-1)).toBe(`file-manager --reveal ${join(folder, "docs", "guide.md")}`);

  // Opening an executable with the default app would run it: the item is disabled and the command refuses it.
  await files.getByRole("treeitem", { name: /run\.command/ }).click({ button: "right" });
  await expect(app.page.getByRole("menuitem", { name: "Open", exact: true })).toBeDisabled();
  await expect(openWith).toBeEnabled();
  await expect(app.page.getByRole("menuitem", { name: REVEAL })).toBeEnabled();
  await openWith.press("ArrowRight");
  await expect(vscode).toBeEnabled();
  await app.page.keyboard.press("ArrowLeft");
  await expect(vscode).toHaveCount(0);
  await app.page.keyboard.press("Escape");
  await expect(openWith).toHaveCount(0);
  const guide = files.getByRole("treeitem", { name: /guide\.md/ });
  // The tree has the keyboard for its rows.
  const [tree, current] = [files.getByRole("tree"), files.locator("[data-current]")];
  await tree.focus();
  await app.page.keyboard.press("Home");
  await app.page.keyboard.press("ArrowDown");
  await app.page.keyboard.press("ArrowDown");
  await expect(current).toHaveAccessibleName("guide.md");
  await app.page.keyboard.press("Shift+F10");
  await expect(openWith).toBeVisible();
  await app.page.keyboard.press("Escape");
  await expect(tree).toBeFocused();
  await expect(current).toHaveAccessibleName("guide.md");
  const count = fake.launches().length;
  const refused = await app.page.evaluate(async () => {
    type Tauri = { __TAURI_INTERNALS__: { invoke: (command: string, args: unknown) => Promise<unknown> } };
    const tauri = (window as unknown as Tauri).__TAURI_INTERNALS__;
    const attempt = (target: Record<string, unknown>) =>
      tauri.invoke("open_in_editor", { id: "t", target }).then(
        () => "ran",
        (error: unknown) => String(error),
      );
    return [
      await attempt({ path: "run.command", editor: "file-manager", line: null, column: null, reveal: false }),
      await attempt({ path: "../outside.txt", editor: "vscode", line: null, column: null, reveal: false }),
      await attempt({ path: "README.md", editor: "/bin/sh", line: null, column: null, reveal: false }),
    ];
  });
  expect(refused[0]).toMatch(/^refused-executable:/);
  expect(refused[1]).toMatch(/outside the session's folder/);
  expect(refused[2]).toMatch(/^unknown-editor:/);
  expect(fake.launches()).toHaveLength(count);

  // The opened file's picker remembers the last editor.
  await files.getByRole("treeitem", { name: /README\.md/ }).click();
  await files.getByRole("button", { name: "Choose editor" }).click();
  await app.page.getByRole("menuitem", { name: "Zed" }).click();
  await expect.poll(() => fake.launches().at(-1)).toBe(`zed ${join(folder, "README.md")}`);
  await files.getByRole("button", { name: "Open in preferred editor" }).click();
  await expect.poll(() => fake.launches().length).toBe(count + 2);
  await app.page.keyboard.press("ControlOrMeta+o");
  await expect.poll(() => fake.launches().length).toBe(count + 3);
  expect(fake.launches().at(-1)).toBe(`zed ${join(folder, "README.md")}`);
  await app.quit();
});
