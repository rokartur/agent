import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";

const session = (id: string) => ({ id, title: id.toUpperCase(), cwd: process.cwd(), updated: 1, command: [] });

test("a command rebound in keybindings.json runs on the new key and not the old", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  mkdirSync(join(home, ".agents", "app"), { recursive: true });
  writeFileSync(join(home, ".agents", "app", "keybindings.json"), '{"ade::ToggleSidebar": "secondary-shift-u"}');
  const app = await launch(home);
  const sidebar = app.page.getByRole("complementary", { name: "Sessions" });
  await expect(sidebar).toBeVisible();
  await app.page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar, "the old key still toggles the sidebar").toBeVisible();
  await app.page.keyboard.press("ControlOrMeta+Shift+u");
  await expect(sidebar, "the new key does not toggle the sidebar").toBeHidden();
  await app.quit();
});

test("the command palette runs a command, and the jump palette opens a session", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [
    { ...session("a"), title: "Alpha" },
    { ...session("b"), title: "Beta", updated: 2 },
  ]);
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "b");
  const bottom = app.page.getByRole("button", { name: "Bottom panel" });
  const was = await bottom.getAttribute("aria-pressed");
  await app.page.keyboard.press("ControlOrMeta+k");
  await app.page.keyboard.type("Toggle terminal");
  await app.page.keyboard.press("Enter");
  await expect(bottom).toHaveAttribute("aria-pressed", was === "true" ? "false" : "true");
  await app.page.keyboard.press("ControlOrMeta+j");
  await app.page.keyboard.type("Alpha");
  await app.page.keyboard.press("Enter");
  await expect(chat).toHaveAttribute("data-thread", "a");
  await app.quit();
});
