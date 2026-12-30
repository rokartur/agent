// Phones are set aside for now (features.rs, phones.ts). Without the `phones` flag nothing about them shows or runs,
// even on a home where devices were set up and the Device tab was left open. Runs against fake tools only.
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import { fakeTools, removeFakeTools } from "./media-fixtures";

test.skip(process.platform === "win32", "the fake capture tools are sh scripts");
test.afterEach(removeFakeTools);

test("no phone option shows by default, no device tool runs, and what was set up stays saved", async ({ launch }) => {
  const home = newHome();
  const tools = fakeTools();
  const dump = join(home, ".harness", "agents");
  mkdirSync(dump, { recursive: true });
  const group = (tabs: unknown[]) => ({ kind: "tabs", tabs, active: 0 });
  const layout = {
    left: null,
    bottom: null,
    center: group([{ kind: "chat" }]),
    right: { open: true, size: 540, node: group([{ kind: "device" }, { kind: "files" }]) },
  };
  const agent = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    { id: "a", cwd: home, title: "A", command: agent, updated: 1 },
    { kind: "layout", dock: { version: 2, layout } },
  ]);
  // Devices and the agents' access to them were on before.
  const devices = join(home, ".agents", "app", "devices.json");
  const saved = JSON.stringify({ enabled: true, agent_access: true });
  writeFileSync(devices, saved);

  const app = await launch(home, { ADE_MEDIA_TOOLS: tools.dir, ADE_FAKE_DUMP: dump });
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  expect(await invoke(page, "device_state")).toMatchObject({ enabled: true, agent_access: true });

  // The panel: the saved Device tab is gone, its neighbour stays, and the menu does not offer another.
  await expect(page.locator('[data-tab="files"]')).toBeVisible();
  await expect(page.locator('[data-tab="device"]')).toHaveCount(0);
  await page.getByRole("button", { name: "Add panel surface", exact: true }).click();
  await expect(page.getByRole("menuitem", { name: "Subagents", exact: true })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Device", exact: true })).toHaveCount(0);
  await page.keyboard.press("Escape");

  // The composer: windows only, and adb is never asked.
  await page.getByRole("button", { name: "Add files and more" }).click();
  await expect(page.getByRole("menuitem", { name: "Annotate an image" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: /device/i })).toHaveCount(0);
  await expect(page.getByRole("menuitem", { name: "Record a window", exact: true })).toHaveCount(
    process.platform === "darwin" ? 1 : 0,
  );
  await page.keyboard.press("Escape");
  const sources = (await invoke(page, "media_sources")) as { windows: unknown[] };
  expect(sources).toMatchObject({ devices: [], notes: [] });
  expect(sources.windows).toHaveLength(2);
  expect(tools.asked()).toEqual([]);

  // The agent's session has no device tools, and nothing listens for them.
  await expect.poll(() => readdirSync(dump).length, { timeout: 15_000 }).toBeGreaterThan(0);
  for (const file of readdirSync(dump)) expect(readFileSync(join(dump, file), "utf8")).not.toContain("--device-mcp");
  expect(existsSync(join(home, ".agents", "app", "devices.sock"))).toBe(false);

  // Settings: no Devices page, while Sharing & access stays for browsers and other apps.
  await page.keyboard.press("ControlOrMeta+Comma");
  const pages = page.getByRole("region", { name: "Settings" }).getByRole("navigation", { name: "Settings pages" });
  await expect(pages.getByRole("button", { name: "Sharing & access", exact: true })).toBeVisible();
  await expect(pages.getByRole("button", { name: "Devices", exact: true })).toHaveCount(0);

  await app.quit();
  expect(readFileSync(devices, "utf8")).toBe(saved);
});
