import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { invoke, seedIndex } from "./app";
import { chat, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

// Google's CLI as ADE's managed runtime, absent from PATH: it lists one model.
const agy = `#!${process.execPath}
const send=data=>console.log(JSON.stringify({jsonrpc:"2.0",...data}));
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params={}}=JSON.parse(line);
  if(id==null||!method)return;
  if(method==="initialize")return send({id,result:{protocolVersion:params.protocolVersion,agentCapabilities:{}}});
  if(method==="session/new")return send({id,result:{sessionId:"agy",configOptions:[{id:"model",name:"Model",category:"model",type:"select",currentValue:"gemini-demo",options:[{value:"gemini-demo",name:"Gemini Demo"}]}]}});
  send({id,result:{}});
});
`;

test("every thread runs on Agent: one model picker with Antigravity's models, and the account's limits only in the card", async ({
  shared,
}) => {
  test.skip(process.platform === "win32", "the fake agy is a script");
  const { home, cwd, env } = shared;
  // Half of the week is left, so the pace tick stands in the middle.
  const reset = Math.floor(Date.now() / 1000) + 3.5 * 86_400;
  const at = new Date(reset * 1000).toISOString();
  const server = createServer((req, res) => {
    req.resume();
    if (req.method === "GET") {
      res.setHeader("content-type", "application/json");
      const models = { data: [{ id: "claude-demo", max_input_tokens: 1_000_000, max_tokens: 8192 }] };
      const scoped = { kind: "weekly_scoped", percent: 0, resets_at: at, scope: { model: { display_name: "Fable" } } };
      const usage = { seven_day: { utilization: 3, resets_at: at }, limits: [scoped] };
      const answer = req.url?.startsWith("/v1/models") ? models : req.url?.startsWith("/api/oauth/usage") ? usage : {};
      res.end(JSON.stringify(answer));
      return;
    }
    res.writeHead(200, {
      "content-type": "text/event-stream",
      "anthropic-ratelimit-unified-7d-utilization": "0.03",
      "anthropic-ratelimit-unified-7d-reset": String(reset),
    });
    for (const event of [
      { type: "message_start", message: { id: "local", usage: { input_tokens: 341_000 } } },
      { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
      { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "pong" } },
      { type: "content_block_stop", index: 0 },
      { type: "message_delta", delta: { stop_reason: "end_turn" }, usage: { output_tokens: 1 } },
      { type: "message_stop" },
    ])
      res.write("data: " + JSON.stringify(event) + "\n\n");
    res.end();
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  try {
    env.ANTHROPIC_BASE_URL = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    writeFileSync(
      join(home, ".agents", "accounts.json"),
      JSON.stringify({
        anthropic: [{ type: "oauth", name: "test", access: "sample", refresh: "unused", expires: 4100000000000 }],
      }),
      { mode: 0o600 },
    );
    const runtime = join(home, ".agents", "app", "antigravity-runtime");
    mkdirSync(runtime, { recursive: true });
    writeFileSync(join(runtime, "agy"), agy, { mode: 0o755 });
    writeFileSync(join(runtime, "version"), "1.5.22");
    // A branch with one committed file, and uncommitted ones of every kind.
    const git = (...args: string[]) =>
      execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", ...args], { cwd });
    const write = (name: string, lines: number) => {
      mkdirSync(join(cwd, name, ".."), { recursive: true });
      writeFileSync(join(cwd, name), "line\n".repeat(lines));
    };
    write("src/app.ts", 10);
    git("init", "-q", "-b", "main");
    git("add", ".");
    git("commit", "-qm", "start");
    git("checkout", "-qb", "topic");
    write("src/app.ts", 4);
    write("src/new.ts", 1200);
    git("add", ".");
    git("commit", "-qm", "topic");
    write("src/new.test.ts", 30);
    write("src/__mocks__/api.ts", 12);
    write("bun.lock", 250);
    write("README.md", 5);
    seedIndex(home, [{ id: "t", title: "New thread", command: ["agent", "serve"], cwd, updated: 1 }]);

    const { page } = await shared.open();
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Emulation.setDeviceMetricsOverride", {
      width: 2200,
      height: 840,
      deviceScaleFactor: 2,
      mobile: false,
    });
    const model = (name: string) => chat(page).getByRole("button", { name: "Model: " + name, exact: true });
    await model("fixture/first").click();
    await expect(chat(page).getByRole("button", { name: /^Agent: / })).toHaveCount(0);
    const rail = page.getByRole("tablist", { name: "Model providers" }).or(page.getByLabel("Model providers"));
    await rail.getByRole("button", { name: "antigravity", exact: true }).click();
    await expect(page.locator("[data-model-picker-row]")).toHaveText([/antigravity\/gemini-demo/]);
    await page.screenshot({ path: test.info().outputPath("one-model-picker.png") });
    await rail.getByRole("button", { name: "anthropic", exact: true }).click();
    await page.getByRole("menuitemradio", { name: "claude-demo", exact: true }).click();
    await expect(model("claude-demo")).toBeVisible();

    await submit(page, "ping");
    await expect(chat(page)).toContainText("pong");
    const limits = async () => (await invoke(page, "session_limits", { id: "t" })) as { limits: unknown };
    await expect
      .poll(async () => (await limits()).limits)
      .toMatchObject({
        windows: [
          { window: "7d", used: 3, resets_at: reset },
          { window: "7d fable", used: 0, resets_at: reset },
        ],
        reached: false,
      });
    // Off until the user turns it on, and never in the composer.
    const card = page.getByRole("region", { name: "Thread details", exact: true });
    const usage = card.getByRole("region", { name: "Usage limits" });
    await expect(card).toBeVisible();
    await expect(usage).toHaveCount(0);
    await expect(page.getByRole("form", { name: "Composer" })).not.toContainText("97%");
    await card.getByRole("button", { name: "Customize thread details" }).click();
    await page.getByRole("checkbox", { name: "Usage limits", exact: true }).click();
    await page.getByRole("checkbox", { name: "Context window", exact: true }).click();
    await page.keyboard.press("Escape");
    await expect(card.getByRole("button", { name: "Choose workspace, topic" })).toHaveText("Local checkout");
    const changes = card.getByRole("button", { name: /^Changes, vs main: / });
    await expect(changes).toContainText("+1,497-6");
    const load = card.getByRole("region", { name: "Machine load" });
    await expect(load).toHaveCount(0);
    await card.getByRole("button", { name: "Customize thread details" }).click();
    await page.getByRole("checkbox", { name: "Machine load", exact: true }).click();
    await page.keyboard.press("Escape");
    await expect(load.getByRole("meter")).toHaveText([/^CPU\d+%$/, /^Memory.+ \/ .+B$/, /^Disk.+ \/ .+B$/]);
    // Closed: the provider and its week. Open: a tile for each window. Below: the context.
    const context = card.getByRole("region", { name: "Context window" });
    await expect(context.getByRole("meter", { name: "Context" })).toContainText("341k / 1m");
    const group = usage.getByRole("button", { name: /Claude/ });
    await expect(group).toHaveAttribute("aria-expanded", "false");
    await expect(group).toContainText("Weekly");
    await expect(group).toContainText("97%");
    await page.evaluate(() => (document.documentElement.dataset.theme = "dark"));
    await card.screenshot({ path: test.info().outputPath("card-closed.png") });
    await group.click();
    const tiles = [/^Weekly: 97% left\. Under pace · 50% of the window left/, /^Fable: 100% left/].map((name) =>
      usage.getByRole("button", { name }),
    );
    for (const tile of tiles) await expect(tile).toBeVisible();
    await expect(usage.locator("[data-pace-tick]")).toHaveCount(2);
    await expect(group).not.toContainText("97%");
    const [first, second] = await Promise.all(tiles.map((tile) => tile.boundingBox()));
    expect(first).toMatchObject({ y: second!.y, width: second!.width, height: 32 });
    await page.mouse.move(0, 0);
    await page.waitForTimeout(400);
    await card.screenshot({ path: test.info().outputPath("card-open.png") });
    await changes.hover();
    await expect(page.getByRole("tooltip")).toHaveText(
      "Code+1,200-6Tests+30-0Mocks+12-0Generated+250-0Docs+5-0Total+1,497-6",
    );
    await page.waitForTimeout(300);
    await page.screenshot({ path: test.info().outputPath("changes-in-card.png") });
    await tiles[0]!.hover();
    await expect(page.getByRole("tooltip").filter({ hasText: "Open usage" })).toBeVisible();
    await page.screenshot({ path: test.info().outputPath("limits-in-card.png") });
    await tiles[0]!.click();
    await expect(page.getByRole("button", { name: "Limits", exact: true })).toHaveAttribute("aria-pressed", "true");
  } finally {
    server.closeAllConnections();
    server.close();
  }
});
