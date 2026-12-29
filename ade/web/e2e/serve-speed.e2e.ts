import { once } from "node:events";
import { readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { chat, dialog, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

test("CMD-17: the Responses speed picker maps each choice to a service tier and disappears on a standard model", async ({
  shared,
}) => {
  const tiers: string[] = [];
  const endpoint = createServer(async (request, response) => {
    let body = "";
    for await (const part of request) body += part;
    if (request.url !== "/responses") {
      response.writeHead(404).end();
      return;
    }
    const input = JSON.parse(body);
    const tier = input.service_tier ?? "standard";
    if (input.tools?.length) tiers.push(tier);
    response.writeHead(200, { "content-type": "text/event-stream" });
    for (const event of [
      { type: "response.output_item.added", output_index: 0, item: { type: "message", id: "msg_1" } },
      { type: "response.output_text.delta", output_index: 0, delta: "Applied " + tier },
      { type: "response.completed", response: { status: "completed", usage: { input_tokens: 100, output_tokens: 7 } } },
    ])
      response.write("data: " + JSON.stringify(event) + "\n\n");
    response.end();
  });
  endpoint.listen(0, "127.0.0.1");
  await once(endpoint, "listening");
  try {
    const address = endpoint.address();
    if (!address || typeof address === "string") throw new Error("Missing local model port");
    const file = join(shared.home, ".agents", "settings.json");
    const settings = JSON.parse(readFileSync(file, "utf8"));
    settings.custom_providers.push({
      name: "orchard",
      base_url: "http://127.0.0.1:" + address.port,
      api: "responses",
      models: [{ id: "swift", context_window: 200000, max_tokens: 8192 }],
    });
    writeFileSync(file, JSON.stringify(settings));
    const { page } = await openSource(shared);
    const model = chat(page).getByRole("button", { name: /^Model:/ });
    const speeds = page.getByRole("radiogroup", { name: "Speed" });
    // The speeds stand under the models.
    const shown = async (name: string) => {
      await model.click();
      await expect(speeds.getByRole("radio", { name, exact: true })).toBeChecked();
    };
    const close = async () => {
      await page.keyboard.press("Escape");
      await expect(speeds).toHaveCount(0);
    };
    await model.click();
    await expect(page.getByRole("menuitemradio", { name: "fixture/first" })).toBeVisible();
    await expect(speeds).toHaveCount(0);
    await page
      .getByRole("toolbar", { name: "Model providers" })
      .getByRole("button", { name: "orchard", exact: true })
      .click();
    await page.getByRole("menuitemradio", { name: "orchard/swift" }).click();
    await shown("Standard");
    await close();
    for (const [name, tier] of [
      ["Fast", "priority"],
      ["Ultrafast", "ultrafast"],
      ["Standard", "standard"],
    ] as const) {
      await model.click();
      await speeds.getByRole("radio", { name, exact: true }).click();
      await expect(speeds.getByRole("radio", { name, exact: true })).toBeChecked();
      await close();
      await submit(page, "Use " + name);
      await expect(replies(page).last()).toContainText("Applied " + tier);
    }
    // CMD-87: the command names the value instead of stepping, and the picker follows it.
    for (const [value, name, tier] of [
      ["on", "Fast", "priority"],
      ["off", "Standard", "standard"],
    ] as const) {
      await submit(page, "/fast " + value + " ");
      const panel = dialog(page, "/fast");
      await expect(panel).toContainText("Speed: " + name.toLowerCase());
      await panel.getByRole("button", { name: "Done" }).click();
      await shown(name);
      await close();
      await submit(page, "Say " + name);
      await expect(replies(page).last()).toContainText("Applied " + tier);
      await expect.poll(() => tiers.at(-1)).toBe(tier);
    }
    expect(tiers).toEqual(["priority", "ultrafast", "standard", "priority", "standard"]);
    await model.click();
    await page
      .getByRole("toolbar", { name: "Model providers" })
      .getByRole("button", { name: "fixture", exact: true })
      .click();
    await page.getByRole("menuitemradio", { name: "fixture/first" }).click();
    await model.click();
    await expect(page.getByRole("menuitemradio", { name: "fixture/first" })).toBeChecked();
    await expect(speeds).toHaveCount(0);
  } finally {
    endpoint.closeAllConnections();
    endpoint.close();
  }
});
