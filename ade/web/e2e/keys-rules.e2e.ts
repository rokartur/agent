// keybindings.json as T3 Code keeps its file (plans/ade-t3-evidence/keyrules.md): read again on every change, T3 Code's
// rules with `when` conditions and names, a warning for a file the window cannot use, and a write that never loses an
// edit made by hand.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

const session = (id: string) => ({ id, title: id.toUpperCase(), cwd: process.cwd(), updated: 1, command: [] });

function keybindings(home: string, text: string) {
  const file = join(home, ".agents", "app", "keybindings.json");
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, text);
  return file;
}

test("the app writes keybindings.json only over the text the window read", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const file = keybindings(home, '{"ade::ToggleSidebar": "secondary-shift-u"}');
  const app = await launch(home);
  const read = (await invoke(app.page, "keybinding_file")) as { path: string; text: string | null };
  expect(read.text).toBe('{"ade::ToggleSidebar": "secondary-shift-u"}');
  // An edit by hand meanwhile: the stale write is refused and the hand edit stays.
  writeFileSync(file, '[{"key": "mod+k", "command": "commandPalette.toggle"}]');
  await expect(
    invoke(app.page, "write_keybinding_file", { expected: read.text, text: '{"ade::ToggleSidebar": null}' }),
  ).rejects.toThrow(/changed on disk/);
  expect(readFileSync(file, "utf8")).toBe('[{"key": "mod+k", "command": "commandPalette.toggle"}]');
  const now = (await invoke(app.page, "keybinding_file")) as { text: string };
  const written = (await invoke(app.page, "write_keybinding_file", {
    expected: now.text,
    text: '{"ade::ToggleSidebar": null}\n',
  })) as { text: string };
  expect(JSON.parse(written.text)).toEqual({ "ade::ToggleSidebar": null });
  expect(JSON.parse(readFileSync(file, "utf8"))).toEqual({ "ade::ToggleSidebar": null });
  await app.quit();
});
