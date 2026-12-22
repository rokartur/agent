import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";

test("CHAT-27: pick a model, a machine and an absolute project path, open each from its chip", async ({ launch }) => {
  const home = newHome(),
    orchard = join(home, "Peach Orchard"),
    active = join(home, "Current");
  mkdirSync(orchard);
  mkdirSync(active);
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    { id: "orchard", title: "Inventory", cwd: orchard, project: orchard, command, updated: 1 },
    { id: "current", title: "Here", cwd: active, project: active, command, updated: 2 },
  ]);
  const app = await launch(home, { ADE_FAKE_MODELS: "opencode/sonnet,opencode/opus" });
  const { page } = app;
  try {
    const chat = page.getByTestId("chat");
    await expect(chat).toHaveAttribute("data-thread", "current");
    const field = chat.getByRole("textbox", { name: "Message", exact: true });
    const pick = async (prefix: string, label: string) => {
      await field.fill("@" + prefix);
      await page.getByRole("option", { name: new RegExp(label) }).click({ timeout: 4000 });
    };
    await pick("opus", "opencode/opus");
    await expect(field).toHaveValue("@opus:opencode ");
    await chat.getByRole("button", { name: "Open model opencode/opus" }).click({ timeout: 3000 });
    await expect(page.getByRole("menuitemradio", { name: "opencode/sonnet" })).toHaveAttribute("aria-checked", "true");
    await page.keyboard.press("Escape");
    await pick("local", "This computer");
    await expect(field).toHaveValue("@local ");
    await chat.getByRole("button", { name: "Open machine This computer" }).click({ timeout: 3000 });
    await expect(
      page
        .getByRole("navigation", { name: "Settings pages" })
        .getByRole("button", { name: "Environments", exact: true }),
    ).toHaveAttribute("aria-current", "page");
    await page.keyboard.press("Escape");
    await pick("Peach", "Peach Orchard");
    await expect(field).toHaveValue(orchard + " ");
    await chat.getByRole("button", { name: "Open project Peach Orchard" }).click({ timeout: 3000 });
    await expect(chat).toHaveAttribute("data-thread", "orchard");
  } finally {
    await app.quit();
  }
});
