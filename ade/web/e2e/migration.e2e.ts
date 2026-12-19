import { cpSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readSession, test } from "./app";

const fixtures = join(import.meta.dirname, "../../tests/fixtures/store");

for (const version of readdirSync(fixtures)) {
  test(`a gpui ${version} store opens with its transcript and keeps device data`, async ({ launch }) => {
    const home = newHome();
    const root = join(home, ".agents", "app");
    cpSync(join(fixtures, version), root, { recursive: true });
    const records = readSession(home, "fixture");
    const preserved = {
      "settings.json": '{"hibernate_minutes":120}',
      "keybindings.json": '{"ade::ToggleSidebar":"secondary-shift-u"}',
      "terminals/kept.log": "scrollback\r\n",
    };
    mkdirSync(join(root, "terminals"), { recursive: true });
    for (const [file, text] of Object.entries(preserved)) writeFileSync(join(root, file), text);

    const app = await launch(home);
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "fixture");
    const opened = (await invoke(app.page, "session_records", { id: "fixture" })) as { records: unknown[] };
    expect(opened.records).toMatchObject(records);
    await app.page.keyboard.press("ControlOrMeta+Shift+u");
    await expect(app.page.getByRole("complementary", { name: "Sessions" })).toHaveCount(0);
    expect(await app.quit()).toBe(0);
    expect(readSession(home, "fixture")).toEqual(records);
    for (const [file, text] of Object.entries(preserved)) expect(readFileSync(join(root, file), "utf8")).toBe(text);
  });
}
