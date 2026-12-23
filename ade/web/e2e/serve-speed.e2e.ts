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
    const speed = chat(page).getByRole("button", { name: /^Speed:/ });
    await expect(speed).toHaveCount(0);
    await model.click();
    await page
      .getByRole("toolbar", { name: "Model providers" })
      .getByRole("button", { name: "orchard", exact: true })
      .click();
    await page.getByRole("menuitemradio", { name: "orchard/swift" }).click();
    await expect(speed).toHaveAccessibleName("Speed: Standard");
    for (const [name, tier] of [
      ["Fast", "priority"],
      ["Ultrafast", "ultrafast"],
      ["Standard", "standard"],
    ] as const) {
      await speed.click();
      await page.getByRole("menuitemradio", { name, exact: true }).click();
      await expect(speed).toHaveAccessibleName("Speed: " + name);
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
      await expect(speed).toHaveAccessibleName("Speed: " + name);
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
    await expect(speed).toHaveCount(0);
  } finally {
    endpoint.closeAllConnections();
    endpoint.close();
  }
});
