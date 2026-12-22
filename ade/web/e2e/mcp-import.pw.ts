// The private reply dialog talks to a real CLI through the fixture's socket bridge.
import { existsSync, readFileSync } from "node:fs";
import { seedImport } from "./mcp-import-fixture";
import { expect, test } from "./serve-fixture";

for (const scope of ["global", "project"]) {
  test(`/mcp import ${scope} keeps selection private until Enter`, async ({ shared, page }) => {
    const file = seedImport(shared, scope);
    shared.startCLI();
    const server = await shared.attach();
    const limited = server.handshake({ capabilities: ["events", "session_controls", "mode_limit"], max_mode: "ask" });
    await expect.poll(() => limited.lines.some((line) => line.live)).toBe(true);
    limited.send({ control: { id: 1, method: "command", text: "/mcp import " + scope } });
    await expect
      .poll(() => limited.lines.find((line) => line.control?.id === 1)?.control?.error)
      .toContain("full access");
    expect(existsSync(file)).toBe(false);
    const peer = await server.managed();
    let next = 0;
    await page.exposeFunction("command", async (text: string) => {
      const id = ++next;
      peer.send({ control: { id, method: "command", text } });
      const reply = () => peer.lines.find((line) => line.control?.id === id)?.control;
      await expect.poll(reply).toBeDefined();
      expect(reply()?.error).toBeUndefined();
      return reply()?.result;
    });
    await page.route("**/mcp-import.html*", async (route) => {
      const response = await route.fetch({ url: new URL("/index.html", route.request().url()).href });
      await route.fulfill({
        response,
        body: (await response.text()).replace("/src/main.tsx", "/e2e/mcp-import-harness.tsx"),
      });
    });
    await page.goto("/mcp-import.html?" + scope);
    const dialog = page.getByRole("dialog");
    await expect(dialog).toContainText("0 selected");
    await page.keyboard.press("Enter");
    await expect(dialog).toContainText("0 selected");
    await page.keyboard.press("a");
    await expect(dialog).toContainText("2 selected");
    await page.keyboard.press("a");
    await expect(dialog).toContainText("0 selected");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Space");
    await expect(dialog).toContainText("1 selected");
    expect(existsSync(file)).toBe(false);
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    expect(existsSync(file)).toBe(false);
    await page.reload();
    await expect(dialog).toContainText("0 selected");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Space");
    await expect(dialog).toContainText("1 selected");
    await page.keyboard.press("Enter");
    await expect(dialog).toContainText("Imported pear");
    expect(JSON.parse(readFileSync(file, "utf8")).mcpServers).toEqual({ pear: { command: "fixture-pear" } });
    expect(shared.model.requests).toHaveLength(0);
    expect(JSON.stringify(server.observer.lines)).not.toContain("fixture-pear");
  });
}
