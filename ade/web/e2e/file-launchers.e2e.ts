import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedDocked as seedIndex, test } from "./app";
import { onLine } from "./editor";

// Keep this independent of both implementations of the catalog. Each shim
// writes its real argv as NUL-delimited entries. No installed IDE is opened.
const commands = [
  ["cursor", "cursor", "Cursor"],
  ["trae", "trae", "Trae"],
  ["kiro", "kiro", "Kiro"],
  ["vscode", "code", "VS Code"],
  ["vscode-insiders", "code-insiders", "VS Code Insiders"],
  ["vscodium", "codium", "VSCodium"],
  ["zed", "zed", "Zed"],
  ["antigravity", "antigravity-ide", "Antigravity"],
  ["idea", "idea", "IntelliJ IDEA"],
  ["aqua", "aqua", "Aqua"],
  ["clion", "clion", "CLion"],
  ["datagrip", "datagrip", "DataGrip"],
  ["dataspell", "dataspell", "DataSpell"],
  ["goland", "goland", "GoLand"],
  ["phpstorm", "phpstorm", "PhpStorm"],
  ["pycharm", "pycharm", "PyCharm"],
  ["rider", "rider", "Rider"],
  ["rubymine", "rubymine", "RubyMine"],
  ["rustrover", "rustrover", "RustRover"],
  ["webstorm", "webstorm", "WebStorm"],
  ["file-manager", "file-manager", process.platform === "darwin" ? "Finder" : "Files"],
  ["devin", "devin-desktop", "Devin"],
] as const;

test("all 22 Open in choices use the selected document and the correct positional arguments", async ({ launch }) => {
  test.skip(process.platform === "win32", "The isolated editor shims require /bin/sh.");
  const home = newHome();
  const bin = join(home, "editors");
  const cwd = join(home, "project with spaces");
  mkdirSync(bin);
  mkdirSync(cwd);
  const file = "notes Łódź.txt";
  writeFileSync(join(cwd, file), "// Hello\n// World\nlet title = 1;\n");
  writeFileSync(join(cwd, "README.md"), "[Jump](" + encodeURIComponent(file) + "#L3C5)\n");
  for (const [, command] of commands) {
    writeFileSync(join(bin, command), `#!/bin/sh\nprintf '%s\\0' "$@" >> "$0.args"\n`, { mode: 0o700 });
  }
  const id = "launchers";
  seedIndex(home, [{ id, title: "Launchers", cwd, updated: 1, command: [] }]);
  const app = await launch(home, { ADE_FAKE_EDITORS: bin }, { inheritEnv: false });
  const { page } = app;
  const files = page.getByTestId("files");
  await page.locator('[data-tab="files"]').click();
  await files.getByRole("treeitem").filter({ hasText: "README.md" }).click();
  await files.getByRole("button", { name: "Show rendered Markdown" }).click();
  await files.getByRole("link", { name: "Jump" }).click();
  await onLine(files, "let title = 1;");
  const root = realpathSync(cwd);
  const absolute = join(root, file);
  const position = absolute + ":3:5";
  const argv = (command: string) => {
    const path = join(bin, command + ".args");
    return existsSync(path) ? readFileSync(path, "utf8").split("\0").slice(0, -1) : [];
  };
  await expect(invoke(page, "external_editors", { refresh: true })).resolves.toMatchObject({
    editors: commands.map(([id]) => id),
  });
  // The whole list does not fit a low window: it scrolls to each choice.
  await page.setViewportSize({ width: 1100, height: 600 });
  for (const [index, [editor, command, label]] of commands.entries()) {
    const expected =
      editor === "file-manager"
        ? [absolute]
        : editor === "zed"
          ? [position]
          : index >= 8 && index < 20
            ? [root, "--line", "3", "--column", "4", absolute]
            : [...(editor === "cursor" ? ["--classic"] : editor === "kiro" ? ["ide"] : []), "--goto", position];
    await files.getByRole("button", { name: "Choose editor" }).click();
    const menu = page.getByRole("menuitem");
    await expect(menu).toHaveCount(22);
    await expect(menu.nth(index)).toHaveAccessibleName(label);
    await expect(menu.nth(index)).toBeEnabled();
    await menu.nth(index).click();
    await expect.poll(() => argv(command), { message: label }).toEqual(expected);
  }
  const original = argv("code");
  for (const path of ['file"with-quote.js', "two\nlines.js", "return\rline.js"]) {
    await expect(
      invoke(page, "open_in_editor", { id, target: { path, editor: "vscode", line: 3, column: 5, reveal: false } }),
    ).rejects.toThrow(/unsupported-target: Choose a path without line breaks or double quotes\./);
  }
  expect(argv("code")).toEqual(original);
  expect(await app.quit()).toBe(0);
});
