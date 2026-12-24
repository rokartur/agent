// PLG-09. Launch the same CLI and isolated app as the other session tests.
// The plugin only talks to its parent over stdio. Neither account has a
// provider that can fetch usage or refresh its login.
import type { Page } from "@playwright/test";
import { mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { invoke, workspaceViewport } from "./app";
import { capture, chat, checkPrivatePanel, dialog, input, openSource, submit } from "./serve-command-fixture";
import { expect, test, transcriptOf, type Shared } from "./serve-fixture";

const marker = "Orchard meter";
const orchard = "Pear harvest";
const backup = "Apple harvest";
const accountId = "d4444444-baaa-4abc-8012-345678912345";
const hidden = [accountId, "fixture-apple-id", "fixture-unknown-id", "Unknown pool", "no-output-value", "uf_demo"];
const status = (page: Page) => page.getByRole("status", { name: "Plugin status", exact: true });
const readStatus = (page: Page, id: string) => invoke(page, "session_plugin_status", { id });

function install({ home }: Shared) {
  const root = join(home, ".agents");
  const directory = join(root, "plugins", "orchard");
  mkdirSync(directory, { recursive: true });
  const account = (accountId: string) => ({
    type: "oauth",
    name: "Local pool",
    accountId,
    access: "unused-test-value",
    refresh: "unused-test-refresh",
    expires: Number.MAX_SAFE_INTEGER,
  });
  const accounts = { "orchard-a": [account(accountId)], "orchard-b": [account("fixture-apple-id")] };
  writeFileSync(join(root, "accounts.json"), JSON.stringify(accounts));
  const plugin = { version: "1.0.0", command: [process.execPath, "plugin.cjs"], commands: [{ name: "orchard" }] };
  writeFileSync(join(directory, "plugin.json"), JSON.stringify(plugin));
  const fixture = { marker, orchard, backup, accountId };
  writeFileSync(join(directory, "plugin.cjs"), "const fixture = " + JSON.stringify(fixture) + ";\n" + pluginSource);
}

const pluginSource = String.raw`
const send = value => process.stdout.write(JSON.stringify({jsonrpc:"2.0", ...value}) + "\n");
const status = text => send({method:"ui.setStatus",params:{text}});
const labels = labels => send({method:"ui.setAccountLabels",params:{labels}});
const show = () => {
  status([{text:fixture.marker+" "},{text:"18%",tone:"ok"},{text:" 53%",tone:"warn"},{text:" 95%",tone:"error"}]);
  labels({[fixture.accountId]:fixture.orchard, "fixture-apple-id":fixture.backup, "fixture-unknown-id":"Unknown pool"});
};
if (require("node:fs").existsSync("show-on-start")) show();
require("node:readline").createInterface({input:process.stdin}).on("line", line => {
  const {method, params, id, error} = JSON.parse(line);
  if (id === "unknown-call") {
    require("node:fs").writeFileSync("reply.json", JSON.stringify({id, error}));
    process.stderr.write("Earlier message\nLast fixture line\n", () => process.exit(7));
    return;
  }
  if (method === "input") return send({id,result:{action:"allow"}});
  if (method === "event" && params.type === "panel_select" && params.id === "fruit-1") {
    status("Selected pear");
    return;
  }
  if (method !== "command") return;
  switch (params.args.trim()) {
    case "clear":
      status(null);
      labels({});
      break;
    case "short":
      status(null);
      labels({[fixture.accountId]:"uf_demo…"});
      break;
    case "close":
      send({method:"ui.showPanel",params:null});
      break;
    case "fail":
      send({id:"unknown-call",method:"ui.unknown",params:{}});
      return;
    case "unsafe":
      status([{text:"s"},{text:"k-no-output-value",tone:"warn"}]);
      labels({[fixture.accountId]:"password no-output-value", "fixture-apple-id":fixture.accountId});
      break;
    case "panel":
      send({method:"ui.showPanel",params:{title:"Fruit selection",hint:"Select one",rows:[{
        id:"fruit-1",left:"Choose a pear",right:"API_KEY=no-output-value"
      }]}});
      break;
    default:
      show();
  }
  send({id,result:{text:"Applied"}});
});
`;

async function command(page: Page, text: string) {
  await submit(page, text + " ");
  const reply = dialog(page, "/orchard");
  await expect(reply).toContainText("Applied");
  await reply.getByRole("button", { name: "Done" }).click();
  await expect(reply).toHaveCount(0);
}

async function visibleStatus(page: Page) {
  const bar = status(page);
  await expect(bar).toBeVisible();
  await expect(bar).toHaveText("Orchard meter 18% 53% 95%");
  const colours = new Set<string>();
  for (const [tone, percentage] of [
    ["ok", "18%"],
    ["warn", "53%"],
    ["error", "95%"],
  ] as const) {
    const part = bar.locator('[data-tone="' + tone + '"]');
    await expect(part).toHaveText(percentage);
    colours.add(await part.evaluate((element) => getComputedStyle(element).color));
  }
  expect(colours.size).toBe(3);
}

async function accounts(page: Page, shown: boolean) {
  await submit(page, "/account ");
  const panel = dialog(page, "/account");
  const pears = panel.getByRole("button", { name: /orchard-a · Local pool/ });
  const apples = panel.getByRole("button", { name: /orchard-b · Local pool/ });
  await expect(pears).toBeVisible();
  await expect(apples).toBeVisible();
  if (shown) {
    await expect(pears).toContainText(orchard);
    await expect(apples).toContainText(backup);
    await expect(pears).not.toContainText(backup);
    await expect(apples).not.toContainText(orchard);
    await capture(page, "plg-09-accounts");
  } else {
    await expect(panel).not.toContainText(orchard);
    await expect(panel).not.toContainText(backup);
  }
  for (const value of hidden) await expect(panel).not.toContainText(value);
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
}

async function providers(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Providers", exact: true })
    .click();
  await settings.locator('button[data-provider="agent"]').click();
  await settings.getByRole("button", { name: "Accounts", exact: true }).click();
  for (const [provider, label, other] of [
    ["orchard-a", orchard, backup],
    ["orchard-b", backup, orchard],
  ] as const) {
    const row = settings.getByText(provider + " · Local pool", { exact: true }).locator("..");
    await expect(row).toContainText(label);
    await expect(row).not.toContainText(other);
  }
  for (const value of hidden) await expect(settings).not.toContainText(value);
  await capture(page, "plg-09-providers");
  await settings.getByRole("button", { name: "Done", exact: true }).click();
  await expect(input(page)).toBeVisible();
}

function noPrivateFiles(directory: string, markers: string[], root = directory) {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const path = join(directory, entry.name);
    // The test itself seeded these two inputs. The CLI and ADE must not have
    // written any of their display data to a session, index or backup file.
    if (path === join(root, "accounts.json") || path === join(root, "plugins", "orchard", "plugin.cjs")) continue;
    if (entry.isDirectory()) noPrivateFiles(path, markers, root);
    else if (entry.isFile()) {
      // On Windows no one reads a lock file while it is held. An empty one holds no values.
      if (statSync(path).size === 0) continue;
      const file = readFileSync(path);
      for (const marker of markers) expect(file.includes(marker), "No plugin values in " + entry.name).toBe(false);
    }
  }
}

test("PLG-09 renders live plugin status, labels and a private row without retaining them", async ({ shared }) => {
  install(shared);
  const { page, server, id } = await openSource(shared);
  await workspaceViewport(page, 1100);
  const before = server.history();
  await expect(status(page)).toHaveCount(0);
  await command(page, "/orchard");
  await expect.poll(server.terminal.screen).toContain(marker);
  await visibleStatus(page);
  const data = await readStatus(page, id);
  expect(data).toMatchObject([
    {
      plugin: "orchard",
      labels: expect.arrayContaining([
        { provider: "orchard-a", account: "Local pool", label: orchard },
        { provider: "orchard-b", account: "Local pool", label: backup },
      ]),
    },
  ]);
  for (const value of hidden) expect(JSON.stringify(data).includes(value)).toBe(false);
  await capture(page, "plg-09-status");
  await workspaceViewport(page, 720);
  await visibleStatus(page);
  await capture(page, "plg-09-status");
  await workspaceViewport(page, 1100);
  await accounts(page, true);
  await providers(page);

  await submit(page, "/orchard panel ");
  const panel = dialog(page, "Fruit selection");
  const row = panel.getByRole("button", { name: /Choose a pear/ });
  await expect(row).toContainText("[secret]");
  await expect(panel).not.toContainText("no-output-value");
  await capture(page, "plg-09-panel");
  await row.press("Enter");
  await expect(panel).toHaveCount(0);
  const receipt = dialog(page, "/plugins");
  await expect(receipt).toContainText("Selection sent.");
  await receipt.getByRole("button", { name: "Done" }).click();
  await expect(receipt).toHaveCount(0);
  await expect(status(page)).toHaveText("Selected pear");

  await command(page, "/orchard clear");
  await expect(status(page)).toHaveCount(0);
  await expect.poll(() => readStatus(page, id)).toEqual([]);
  await accounts(page, false);
  await command(page, "/orchard short");
  await expect
    .poll(() => readStatus(page, id))
    .toEqual([
      { plugin: "orchard", parts: [], labels: [{ provider: "orchard-a", account: "Local pool", label: "••••" }] },
    ]);
  await expect(status(page)).toHaveCount(0);
  await command(page, "/orchard");
  await visibleStatus(page);
  await command(page, "/orchard unsafe");
  await expect(status(page)).toHaveCount(0);
  await expect.poll(() => readStatus(page, id)).toEqual([]);
  await accounts(page, false);

  const markers = [marker, orchard, backup, "Selected pear", "Choose a pear", "Fruit selection", ...hidden];
  const events = (await transcriptOf(page, id)).records;
  await checkPrivatePanel(shared, page, server.session, markers, events);
  for (const marker of markers) expect(JSON.stringify(server.observer.lines).includes(marker)).toBe(false);
  noPrivateFiles(join(shared.home, ".agents"), markers);
  expect(server.history()).toEqual(before);
  expect(shared.model.requests).toHaveLength(1);
});

test("PLG-09 drops the current values on detach or disable and requests fresh values on reconnect", async ({
  shared,
}) => {
  install(shared);
  const { page, id, server } = await openSource(shared);
  await command(page, "/orchard");
  await visibleStatus(page);
  const peer = await server.watch(undefined, ["events", "session_controls", "plugin_status"]);
  const latest = () => peer.lines.findLast((line) => "plugin_status" in line);
  await expect.poll(latest).toMatchObject({ plugin_status: [{ plugin: "orchard" }] });
  await submit(page, "/detach ");
  await expect(chat(page)).toContainText("Detached. Your session is still running.");
  await expect(status(page)).toHaveCount(0);
  await expect.poll(() => readStatus(page, id)).toEqual([]);
  server.terminal.prompt("/orchard clear");
  await expect.poll(latest).toEqual({ plugin_status: [] });
  await chat(page).getByRole("button", { name: "Reconnect" }).click();
  await expect(input(page)).toBeVisible();
  await accounts(page, false);
  await expect(status(page)).toHaveCount(0);
  server.terminal.prompt("/orchard");
  await visibleStatus(page);
  await submit(page, "/plugins ");
  const plugins = dialog(page, "/plugins");
  await plugins.getByRole("button", { name: "disable orchard", exact: true }).click();
  await expect(plugins.getByRole("button", { name: "enable orchard", exact: true })).toBeVisible();
  await expect(status(page)).toHaveCount(0);
  await expect.poll(() => readStatus(page, id)).toEqual([]);
  await plugins.getByRole("button", { name: "Done" }).click();
  await accounts(page, false);
});

test("PLG-09 a private server never supplies account labels or status to the attached window", async ({ shared }) => {
  install(shared);
  const { page, id, server } = await openSource(shared, { noSession: true });
  await command(page, "/orchard");
  await expect.poll(server.terminal.screen).toContain(marker);
  await accounts(page, false);
  await expect(status(page)).toHaveCount(0);
  expect(await readStatus(page, id)).toEqual([]);
});

test("PLG-09 another client's panel cannot replace /account, and plugin exit retires its live labels", async ({
  shared,
}) => {
  install(shared);
  const { page, id, server } = await openSource(shared);
  await command(page, "/orchard");
  await visibleStatus(page);
  await submit(page, "/account ");
  const accounts = dialog(page, "/account");
  await expect(accounts).toContainText(orchard);
  const peer = await server.watch(undefined, ["events", "session_controls", "plugin_panels", "panel_request_ids"]);
  const run = (id: number, text: string) => peer.send({ control: { id, method: "command", text } });
  const panel = (id: number) => peer.lines.find((line) => "panel_request" in line && line.panel_request === id);
  run(61, "/orchard panel");
  await expect.poll(() => panel(61)).toMatchObject({ plugin_panel: { title: "Fruit selection" } });
  await expect(accounts).toBeVisible();
  await expect(dialog(page, "Fruit selection")).toHaveCount(0);
  run(62, "/orchard close");
  await expect.poll(() => panel(62)).toMatchObject({ plugin_panel: null });
  await expect(accounts).toContainText(orchard);
  run(63, "/orchard fail");
  await expect
    .poll(() => peer.lines.find((line) => line.control?.id === 63)?.control?.error)
    .toContain("did not answer");
  const path = join(shared.home, ".agents", "plugins", "orchard", "reply.json");
  expect(JSON.parse(readFileSync(path, "utf8"))).toEqual({
    id: "unknown-call",
    error: { code: -32601, message: "Method not found" },
  });
  await expect.poll(() => readStatus(page, id)).toEqual([]);
  await expect(accounts).toBeVisible();
  await expect(accounts).not.toContainText(orchard);
  await expect(accounts).not.toContainText(backup);
  await page.keyboard.press("Escape");
  await expect(accounts).toHaveCount(0);
  await expect(status(page)).toHaveCount(0);
  await submit(page, "/plugins ");
  const plugins = dialog(page, "/plugins");
  await expect(plugins.locator("pre")).toContainText(/Exited \([^)]*7\): Last fixture line/);
  await expect(plugins).not.toContainText("Earlier message");
});

test("PLG-09 a transferred session with a mode limit drops the previous labels on resume", async ({ shared }) => {
  install(shared);
  const { app, page, id, server } = await openSource(shared);
  await command(page, "/orchard");
  await visibleStatus(page);
  await app.quit();
  await shared.stopServer();
  // Use only the temporary host's transfer receipt. A plugin that sets its
  // status at launch makes the absence of the window's label meaningful.
  const root = join(shared.home, ".agents");
  writeFileSync(
    join(root, "sessions", server.session + ".move"),
    JSON.stringify({ maxMode: "ask", ticket: "private-receipt" }),
  );
  writeFileSync(join(root, "plugins", "orchard", "show-on-start"), "");
  const next = await shared.open();
  await expect(chat(next.page)).toHaveAttribute("data-thread", id);
  await expect(input(next.page)).toBeVisible();
  const resumed = await shared.attach();
  expect(resumed.session).toBe(server.session);
  await expect.poll(resumed.terminal.screen).toContain(marker);
  const observer = await resumed.watch(undefined, ["events", "session_controls", "thread_handoff"]);
  expect(observer.lines.find((line) => line.session)).toMatchObject({ maxMode: "ask" });
  expect(JSON.stringify(observer.lines)).not.toContain("private-receipt");
  await submit(next.page, "/account ");
  await expect(chat(next.page).getByRole("alert")).toContainText("This moved thread has limited access.");
  await expect(input(next.page)).toHaveValue(/^\/account\s*$/);
  await expect(dialog(next.page, "/account")).toHaveCount(0);
  await expect(status(next.page)).toHaveCount(0);
  expect(await readStatus(next.page, id)).toEqual([]);
});
