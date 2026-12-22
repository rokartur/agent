import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "./serve-fixture";
import { openSource } from "./serve-command-fixture";
import { invoke } from "./app";

test("PKEY-12 and SET-23: sort, move, override and edit private Agent CLI preferences", async ({ shared }) => {
  const path = join(shared.home, ".agents", "settings.json");
  const read = () => JSON.parse(readFileSync(path, "utf8"));
  writeFileSync(
    path,
    JSON.stringify({
      ...read(),
      provider_sort: "manual",
      provider_order: ["xai-grok", "ddg", "future"],
      future_key: { keep: true },
    }),
  );
  const { page } = await openSource(shared);
  const before = readFileSync(path, "utf8");
  await page.keyboard.press("ControlOrMeta+Comma");
  const nav = page.getByRole("navigation", { name: "Settings pages" });
  await nav.getByRole("button", { name: "Providers", exact: true }).click();
  const section = page.getByRole("region", { name: "Agent CLI preferences" });
  const open = async (name: string) => {
    await section.getByRole("button", { name, exact: true }).click();
    await expect(page.getByRole("dialog", { name, exact: true })).toBeVisible();
  };
  const key = (name: string) => page.keyboard.press(name);
  const panel = page
    .getByRole("dialog")
    .filter({ has: page.locator("[data-agent-preference]") })
    .last();
  const selected = panel.getByRole("option", { selected: true });
  const field = panel.getByRole("combobox");
  const escape = async () => {
    await expect(panel).not.toContainText("Saving…");
    await key("Escape");
    await expect(panel).toHaveCount(0);
  };
  await open("Provider order");
  await expect(field).toBeFocused();
  await expect(selected).toHaveText("xai-grok");
  await expect(panel.getByRole("option").nth(1)).toHaveText("anthropic");
  expect(readFileSync(path, "utf8")).toEqual(before);
  await key("ArrowDown");
  await expect(selected).toHaveText("anthropic");
  await key("Shift+ArrowUp");
  await expect.poll(() => read().provider_order.slice(0, 2)).toEqual(["anthropic", "xai-grok"]);
  await expect(selected).toHaveText("anthropic");
  await key("Shift+ArrowDown");
  await expect.poll(() => read().provider_order.slice(0, 2)).toEqual(["xai-grok", "anthropic"]);
  await expect(selected).toHaveText("anthropic");
  await key("Tab");
  await expect(selected).toHaveText("ddg");
  await key("Shift+ArrowDown");
  await expect.poll(() => read().provider_order.slice(0, 4)).toEqual(["searxng", "ddg", "xai-grok", "anthropic"]);
  await expect(selected).toHaveText("ddg");
  await key("Shift+Tab");
  await expect(selected).toHaveText("xai-grok");
  await panel.getByText("Alphabetical", { exact: true }).click();
  await expect.poll(() => read().provider_sort).toBe("alphabetical");
  await expect(panel.getByRole("option").nth(1)).toHaveText("github-copilot");
  await panel.getByText("Default", { exact: true }).click();
  await expect.poll(() => read().provider_sort).toBe("default");
  await expect(panel.getByRole("option").nth(1)).toHaveText("openai-codex");
  await panel.getByText("Manual", { exact: true }).click();
  await expect.poll(() => read().provider_sort).toBe("manual");
  await expect(panel.getByRole("option").first()).toHaveText("xai-grok");
  await escape();
  await open("Context windows");
  await expect(field).toBeFocused();
  await expect(selected).toContainText("xai-grok");
  await key("ArrowRight");
  await expect(selected).toContainText("200k");
  expect(read().context_windows["xai-grok"]).toBe(200000);
  await key("Tab");
  await field.fill("second");
  await expect(selected).toContainText("fixture/fixture/second");
  await key("ArrowLeft");
  await expect(selected).toContainText("1000k");
  expect(read().context_windows["fixture/fixture/second"]).toBe(1000000);
  await key("ArrowRight");
  await expect(selected).toContainText("Auto");
  expect(read().context_windows).toEqual({ "xai-grok": 200000 });
  await key("Shift+Tab");
  await expect(selected).toContainText("200k");
  await key("ArrowLeft");
  await expect(selected).toContainText("Auto");
  expect(read().context_windows).toEqual({});
  await escape();
  await open("Headroom URL");
  const entry = panel.locator("input").first();
  await expect(entry).toBeFocused();
  await entry.fill("https://proxy.example.test///");
  await key("Enter");
  await expect(panel).toHaveCount(0);
  expect(read().headroom_url).toBe("https://proxy.example.test");
  await open("Headroom URL");
  await entry.fill("https://discard.example.test");
  await escape();
  expect(read().headroom_url).toBe("https://proxy.example.test");
  await open("Headroom token");
  await expect(entry).toHaveAttribute("type", "password");
  await entry.fill("   fixture-local-only   ");
  await key("Enter");
  await expect(section).toContainText("Token saved");
  expect(read().headroom_token).toBe("fixture-local-only");
  await open("Headroom token");
  await expect(entry).toHaveValue("");
  await entry.fill("discard");
  await escape();
  expect(read().headroom_token).toBe("fixture-local-only");
  expect(JSON.stringify(await invoke(page, "provider_routing", { change: null }))).not.toContain("fixture-local-only");
  expect(read().future_key).toEqual({ keep: true });
  expect(read().provider_order.at(-1)).toBe("future");
  expect(shared.model.requests).toHaveLength(1);
});
