import type { Locator } from "@playwright/test";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { png } from "./media-fixtures";
import { copy } from "./paste";
import { chat, dialog, input, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

test("PKEY-08 and KEY-24: model filter, pins, effort and Alt+Shift+P reach the running agent", async ({ shared }) => {
  const { page } = await openSource(shared);
  const settings = () => JSON.parse(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8"));
  const model = (name: string) => chat(page).getByRole("button", { name: "Model: fixture/" + name, exact: true });
  const panel = dialog(page, "/model");
  const search = panel.getByRole("combobox", { name: "Filter models" });
  const selected = panel.getByRole("option", { selected: true });
  const open = async () => {
    await submit(page, "/model ");
    await expect(search).toBeFocused();
  };
  const key = (value: string) => page.keyboard.press(value);
  await open();
  await expect(selected).toContainText("fixture/first");
  await key("ArrowDown");
  await expect(selected).toContainText("fixture/second");
  await key("ArrowLeft");
  await expect(selected).toContainText(" · medium");
  await key("ArrowUp");
  await expect(selected).toContainText(" · high");
  await key("ArrowRight");
  await expect(selected).toContainText(" · xhigh");
  await key("Escape");
  await expect(panel).toHaveCount(0);
  expect(settings().thinking ?? "high").toBe("high");
  await open();
  const pin = async (name: string, expected: string[]) => {
    await search.fill(name);
    await expect(panel.getByRole("option")).toHaveCount(1);
    await key("Tab");
    await expect.poll(() => settings().pinned_models ?? []).toEqual(expected);
    if (expected.includes("fixture/fixture/" + name)) await expect(selected).toContainText("★");
    else await expect(selected).not.toContainText("★");
    await expect(search).toBeFocused();
  };
  const pins = ["fixture/fixture/second", "fixture/fixture/first"];
  await pin("second", pins.slice(0, 1));
  await pin("first", pins);
  await search.fill("missing");
  await expect(panel.getByRole("option")).toHaveCount(0);
  await key("Enter");
  await expect(search).toBeFocused();
  await search.fill("second");
  await key("ArrowLeft");
  await key("Enter");
  await expect(panel).toContainText("Model set to fixture/second. Effort: medium");
  await key("Escape");
  await expect(model("second")).toBeVisible();
  expect(settings().thinking).toBe("medium");
  await input(page).fill("Keep this draft");
  for (const name of ["first", "second"]) {
    await input(page).press("Alt+Shift+P");
    await expect(model(name)).toBeVisible();
    await expect(input(page)).toHaveValue("Keep this draft");
  }
  await open();
  await pin("second", pins.slice(1));
  await pin("first", []);
  await key("Escape");
  await input(page).press("Alt+Shift+P");
  shared.model.replies.push({ text: "Last selection acknowledged." });
  await submit(page, "Report the final selection.");
  await expect(replies(page).last()).toContainText("Last selection acknowledged.");
  expect(shared.model.requests.map((request) => request.model)).toEqual(["first", "second"]);
});

test("PKEY-08: setting keys navigate values, cancel without writing and commit a choice", async ({ shared }) => {
  const { page } = await openSource(shared);
  const settings = () => JSON.parse(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8"));
  const panel = page.getByRole("dialog");
  const option = (name: string) => panel.getByRole("button", { name, exact: true });
  await submit(page, "/theme ");
  await expect(option("auto")).toBeFocused();
  await page.keyboard.press("End");
  await expect(option("ansi")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  expect(settings().theme ?? "auto").toBe("auto");
  await submit(page, "/theme ");
  await expect(option("auto")).toBeFocused();
  await page.keyboard.press("End");
  await page.keyboard.press("Home");
  await expect(option("auto")).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(option("dark")).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(option("auto")).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect.poll(() => settings().theme).toBe("dark");
  await expect(panel).toContainText("Theme · dark");
  expect(shared.model.requests).toHaveLength(1);
});

test("KEY-20 KEY-23: question mark toggles help only on an empty field and Shift+Tab cycles effort", async ({
  shared,
}) => {
  const { page } = await openSource(shared);
  const field = input(page);
  const settings = () => JSON.parse(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8"));
  const help = dialog(page, "/hotkeys");
  await field.press("?");
  await expect(help.locator("pre")).toContainText("Ctrl+");
  await page.keyboard.press("?");
  await expect(help).toHaveCount(0);
  await field.fill("why");
  await field.press("?");
  await expect(field).toHaveValue("why?");
  await expect(help).toHaveCount(0);
  await field.press("Shift+Tab");
  await expect.poll(() => settings().thinking).toBe("xhigh");
  const effort = chat(page).getByRole("button", { name: /^Effort: / });
  await expect(effort).toHaveAttribute("aria-label", /xhigh/i);
  await field.press("Shift+Tab");
  await expect(effort).toHaveAttribute("aria-label", /max/i);
  expect(settings().thinking).toBe("xhigh");
  await field.press("Shift+Tab");
  await expect.poll(() => settings().thinking).toBe("off");
  await expect(field).toHaveValue("why?");
  expect(shared.model.requests).toHaveLength(1);
});

test("KEY-38 KEY-39 KEY-40: Alt+T cycles effort, Alt+P opens the model picker and Alt+O changes the speed", async ({
  shared,
}) => {
  const { page } = await openSource(shared);
  const field = input(page);
  const settings = () => JSON.parse(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8"));
  await field.fill("Keep this draft");
  const effort = chat(page).getByRole("button", { name: /^Effort: / });
  await field.press("Alt+t");
  await expect(effort).toHaveAttribute("aria-label", /xhigh/i);
  await expect.poll(() => settings().thinking).toBe("xhigh");
  await field.press("Alt+t");
  await expect(effort).toHaveAttribute("aria-label", /max/i);
  const picker = page.locator("[data-model-picker-content]");
  await field.press("Alt+p");
  await expect(picker).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  for (const speed of ["fast", "ultrafast", "standard"]) {
    await field.press("Alt+o");
    await expect.poll(() => settings().speed ?? "standard").toBe(speed);
  }
  await expect(field).toHaveValue("Keep this draft");
  expect(shared.model.requests).toHaveLength(1);
});

test("KEY-17: Control+C preserves selections and clears an unselected draft without sending", async ({ shared }) => {
  const { page } = await openSource(shared);
  const field = input(page);
  await field.fill("keep selected");
  await field.selectText();
  await field.press("Control+c");
  await expect(field).toHaveValue("keep selected");
  await field.press("ArrowRight");
  await field.press("Control+c");
  await expect(field).toHaveValue("");
  await field.fill("another draft");
  await field.press("Control+Shift+c");
  await expect(field).toHaveValue("another draft");
  // Without one of its own the field copies what is selected in the transcript. The user's clipboard is put back.
  const clipboard = () => page.evaluate(() => navigator.clipboard.readText());
  const before = await clipboard();
  await replies(page).getByText("Original answer.").click({ clickCount: 3 });
  await field.focus();
  await field.press("ControlOrMeta+c");
  const copied = await clipboard();
  await page.evaluate((text) => navigator.clipboard.writeText(text ?? ""), before);
  expect(copied.trim()).toBe("Original answer.");
  await field.press("Control+c");
  await expect(field).toHaveValue("another draft");
  expect(shared.model.requests).toHaveLength(1);
});

test("KEY-08 EVT-15: Control+V numbers clipboard images and leaves the draft unchanged on empty paste", async ({
  shared,
}) => {
  test.skip(process.platform !== "darwin", "Ctrl+V is the native text paste key off macOS.");
  const { page } = await openSource(shared);
  const field = input(page);
  const done = chat(page).locator('[data-slot="attachment"][data-state="done"]');
  // The app starts with a clipboard of its own, which is empty.
  await field.fill("Read ");
  await field.press("Control+v");
  await expect(chat(page)).toContainText("No image in the clipboard");
  await expect(field).toHaveValue("Read ");
  await copy(page, "photo.png", png(10, 10, [255, 255, 255]), "image");
  await field.press("Control+v");
  await expect(done).toHaveCount(1);
  await expect(field).toHaveValue("Read [Image #1] ");
  await field.press("Control+v");
  await expect(done).toHaveCount(2);
  await expect(field).toHaveValue("Read [Image #1] [Image #2] ");
  expect(shared.model.requests).toHaveLength(1);
  // PKEY-30: the pasted picture has a thumbnail, which opens it.
  const drawn = (image: Locator) => image.evaluate((node) => (node as HTMLImageElement).naturalWidth);
  await expect.poll(() => drawn(done.first().locator("img"))).toBe(10);
  const viewer = page.getByRole("dialog", { name: /clipboard/ });
  for (const open of [
    () =>
      done
        .first()
        .getByRole("button", { name: /^Preview / })
        .press("Enter"),
    () =>
      done
        .last()
        .getByRole("button", { name: /^Preview / })
        .click(),
  ]) {
    await open();
    await expect.poll(() => drawn(viewer.locator("img"))).toBe(10);
    await page.keyboard.press("Escape");
    await expect(viewer).toHaveCount(0);
  }
  await expect(done).toHaveCount(2);
  await expect(field).toHaveValue("Read [Image #1] [Image #2] ");
  shared.model.replies.push({ text: "The images arrived." });
  await field.press("Enter");
  await expect(replies(page).last()).toContainText("The images arrived.");
  const prompt = chat(page).locator('[data-row="user"]').last();
  await expect(prompt.locator("[data-image-index]")).toHaveText(["[Image #1]", "[Image #2]"]);
  expect(JSON.stringify(shared.model.requests.at(-1)?.messages.at(-1)).match(/"type":"image"/g)).toHaveLength(2);
});

test("PKEY-33: Shift+Tab in the model panel goes through the provider tabs", async ({ shared }) => {
  const path = join(shared.home, ".agents", "settings.json");
  const settings = JSON.parse(readFileSync(path, "utf8"));
  settings.custom_providers.push({
    ...settings.custom_providers[0],
    name: "orchard",
    models: ["pear", "plum", "quince"].map((id) => ({ id, context_window: 128000, max_tokens: 8192 })),
  });
  writeFileSync(path, JSON.stringify(settings));
  const { page } = await openSource(shared);
  const panel = dialog(page, "/model");
  const search = panel.getByRole("combobox", { name: "Filter models" });
  const rows = panel.getByRole("option");
  const tab = (name: string) =>
    panel.getByRole("toolbar", { name: "Model providers" }).getByRole("button", { name, exact: true });
  await submit(page, "/model ");
  await expect(search).toBeFocused();
  await expect(tab("All")).toHaveAttribute("aria-pressed", "true");
  await expect(rows).toHaveCount(5);
  for (const [name, count] of [
    ["fixture", 2],
    ["orchard", 3],
    ["All", 5],
    ["fixture", 2],
    ["orchard", 3],
  ] as const) {
    await page.keyboard.press("Shift+Tab");
    await expect(tab(name)).toHaveAttribute("aria-pressed", "true");
    await expect(rows).toHaveCount(count);
    await expect(search).toBeFocused();
  }
  await search.fill("first");
  await expect(rows).toHaveCount(0);
  await tab("All").click();
  await expect(rows).toHaveCount(1);
  await expect(search).toBeFocused();
  await search.fill("");
  await tab("orchard").click();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(panel).toContainText("Model set to orchard/plum");
  await page.keyboard.press("Escape");
  await expect(chat(page).getByRole("button", { name: "Model: orchard/plum", exact: true })).toBeVisible();
});

test("CMD-10: the shortcut toggles the provider picker and jumps within the filtered models", async ({ shared }) => {
  const path = join(shared.home, ".agents", "settings.json");
  const settings = JSON.parse(readFileSync(path, "utf8"));
  settings.custom_providers.push({
    ...settings.custom_providers[0],
    name: "orchard",
    models: Array.from({ length: 9 }, (_, i) => ({ id: "pear-" + (i + 1), context_window: 128000, max_tokens: 8192 })),
  });
  writeFileSync(path, JSON.stringify(settings));
  const { page } = await openSource(shared);
  const field = input(page);
  await field.fill("Keep the unsent draft");
  const key = (value: string) => page.keyboard.press(value);
  const toggle = () => key("ControlOrMeta+Shift+m");
  const search = page.getByRole("textbox", { name: "Search models" });
  const providers = page.getByRole("toolbar", { name: "Model providers" });
  const owner = (name: string) => providers.getByRole("button", { name, exact: true });
  const row = (name: string) => page.getByRole("menuitemradio", { name, exact: true });
  await toggle();
  await expect(search).toBeFocused();
  await expect(owner("fixture")).toHaveAttribute("aria-pressed", "true");
  await expect(row("fixture/first")).toHaveAttribute("aria-checked", "true");
  await expect(row("fixture/first")).toContainText("200k context");
  await toggle();
  await expect(search).toHaveCount(0);
  await expect(field).toBeFocused();
  await expect(field).toHaveValue("Keep the unsent draft");
  await toggle();
  await expect(search).toBeFocused();
  for (const enter of ["ArrowLeft", "Shift+Tab"]) {
    await key(enter);
    await expect(owner("fixture")).toBeFocused();
    await key("ArrowRight");
    await expect(search).toBeFocused();
  }
  await key("ControlOrMeta+Shift+ArrowDown");
  await expect(owner("orchard")).toHaveAttribute("aria-pressed", "true");
  await expect(row("orchard/pear-9")).toContainText("128k context");
  await key("ControlOrMeta+Shift+ArrowUp");
  await expect(owner("fixture")).toHaveAttribute("aria-pressed", "true");
  await key("ControlOrMeta+9");
  await expect(search).toBeFocused();
  await search.fill("pear-9");
  await expect(page.getByRole("menuitemradio")).toHaveCount(1);
  await key("ControlOrMeta+1");
  await expect(search).toHaveCount(0);
  await expect(chat(page).getByRole("button", { name: "Model: orchard/pear-9", exact: true })).toBeVisible();
  for (let n = 1; n <= 9; n++) {
    await toggle();
    await expect(search).toBeFocused();
    await key("ControlOrMeta+" + n);
    await expect(search).toHaveCount(0);
    await expect(chat(page).getByRole("button", { name: "Model: orchard/pear-" + n, exact: true })).toBeVisible();
  }
  await expect(field).toHaveValue("Keep the unsent draft");
  expect(shared.model.requests).toHaveLength(1);
});

test("CMD-10: a full model id only filters and the panel lists usable custom models without logins", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const panel = dialog(page, "/model");
  await submit(page, "/model fixture/second");
  await expect(panel.getByRole("combobox", { name: "Filter models" })).toBeFocused();
  await expect(panel.getByRole("option")).toHaveCount(1);
  await expect(panel.getByRole("option")).toContainText("fixture/second · fixture · 200k context");
  const filter = panel.getByRole("combobox", { name: "Filter models" });
  await expect(filter).toHaveValue("fixture/second");
  await filter.fill("");
  await expect(panel.getByRole("option")).toHaveCount(2);
  await filter.fill("first");
  await expect(panel.getByRole("option")).toContainText("fixture/first");
  await page.keyboard.press("Escape");
  await expect(chat(page).getByRole("button", { name: "Model: fixture/first", exact: true })).toBeVisible();
  await submit(page, "/model no-such-model");
  await expect(filter).toHaveValue("no-such-model");
  await expect(panel.getByText("No matching models.", { exact: true })).toBeVisible();
  await filter.fill("");
  await expect(panel.getByRole("option")).toHaveCount(2);
  await page.keyboard.press("Escape");
  server.terminal.prompt("/model fixture/second");
  await expect.poll(server.terminal.screen).toContain("200k context");
  server.terminal.key("Esc");
  expect(shared.model.requests).toHaveLength(1);
});

test("CMD-10: T3 aliases can rebind the picker and its model jumps only while open", async ({ shared }) => {
  const dir = join(shared.home, ".agents", "app");
  mkdirSync(dir, { recursive: true });
  writeFileSync(
    join(dir, "keybindings.json"),
    JSON.stringify([
      { key: "mod+shift+u", command: "modelPicker.toggle", when: "!terminalFocus" },
      { key: "mod+alt+2", command: "modelPicker.jump.2", when: "modelPickerOpen && isDesktop" },
    ]),
  );
  const { page } = await openSource(shared);
  const field = input(page);
  await field.fill("Preserve me");
  const search = page.getByRole("textbox", { name: "Search models" });
  await field.press("ControlOrMeta+Shift+m");
  await expect(search).toHaveCount(0);
  await field.press("ControlOrMeta+Shift+u");
  await expect(search).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(page.getByRole("menuitemradio", { name: "fixture/first", exact: true })).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await expect(
    page.getByRole("toolbar", { name: "Model providers" }).getByRole("button", { name: "fixture" }),
  ).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect(search).toBeFocused();
  await page.keyboard.press("ControlOrMeta+Alt+2");
  await expect(search).toHaveCount(0);
  await expect(chat(page).getByRole("button", { name: "Model: fixture/second", exact: true })).toBeVisible();
  await expect(field).toHaveValue("Preserve me");
});
