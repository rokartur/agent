// The browser an agent shares with the user (WEB-11), in the packaged app: the tools, called over the server each
// session gets as its agent would call them, against a fixture on 127.0.0.1; "Take control"; and the setting, for the
// device and for a project, which a running session keeps until its agent starts again.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, test, type Launch } from "./app";
import { browserSettings, nativePages, openBrowser, serve } from "./browser-helpers";
import { test as cli } from "./serve-fixture";

const SOON = { timeout: 20_000 };
const TOOLS = [
  "preview_status",
  "preview_open",
  "preview_dialog",
  "preview_navigate",
  "preview_resize",
  "preview_set_appearance",
  "preview_snapshot",
  "preview_act",
  "preview_evaluate",
  "preview_wait_for",
  "preview_recording_start",
  "preview_recording_stop",
  "agent_preview_list",
  "agent_preview_close",
];
const HUMAN = "A human controls this browser tab. Wait until they release control.";

const SHOP = `<!doctype html><title>Shop</title><h1>Shop</h1>
<label>Name <input id="name"></label> <label>Password <input type="password" value="hunter2"></label>
<button onclick="document.title='Saved '+document.querySelector('#name').value">Save</button>
<button onclick="out.textContent='confirmed '+confirm('Delete it?')">Delete</button>
<button onclick="out.textContent='hello '+prompt('Who are you?','Ana')">Greet</button>
<label>Size <select id="size"><option value="s">Small</option><option value="l">Large</option></select></label>
<span id="menu" onmouseenter="out.textContent='menu open'">Menu</span>
<input type="file" id="file" onchange="out.textContent='files '+[...this.files].map((f)=>f.name)">
<button onclick="file.click()">Attach</button>
<div id="card" draggable="true" ondragstart="event.dataTransfer.setData('text/plain','card')">Card</div>
<div id="bin" style="padding:20px" ondragover="event.preventDefault()" ondrop="event.preventDefault();out.textContent='dropped '+event.dataTransfer.getData('text/plain')">Bin</div>
<p id="out" onclick="1"></p><a href="/next">Next page</a><div style="height:3000px"></div><p>End of page</p>
<script>console.log("fixture ready");onkeydown=(event)=>{if(event.key==="k")out.textContent="key "+event.ctrlKey}</script>`;
const ROUTES = {
  "/": SHOP,
  "/next": `<!doctype html><title>Next</title><h1>Second page</h1>
<button style="position:absolute;left:1000px;top:600px" onclick="document.title='Far'">Far</button>`,
  // What a dev server's page does all the time: it logs, polls and throws.
  "/busy": `<!doctype html><title>Busy</title><h1>Busy page</h1><script>
setInterval(()=>console.log("tick"),10);setInterval(()=>fetch("/next").catch(()=>0),25);setInterval(()=>{throw new Error("again")},50)</script>`,
  "/late": `<!doctype html><title>Late</title><h1>Late page</h1>`,
};

// An ACP agent and a Codex app-server in one: it notes what its session was started with, and answers nothing else.
const AGENT = String.raw`
if(process.argv.includes("--version")){console.log("fixture 0.165.0");process.exit(0);}
const send=(message)=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
require("node:readline").createInterface({input:process.stdin}).on("line",(line)=>{
  const {id,method,params}=JSON.parse(line);
  if(id===undefined)return;
  if(method==="session/new"||method==="session/resume"||method==="thread/start"){
    const config=params.config||{};
    const servers=params.mcpServers||Object.keys(config).filter((key)=>key.startsWith("mcp_servers.")).map((key)=>({name:key.slice(12),...config[key]}));
    require("node:fs").appendFileSync(__dirname+"/sessions",JSON.stringify({folder:require("node:path").basename(params.cwd),servers,extraArgs:params._meta?.claudeCode?.options?.extraArgs})+"\n");
  }
  const result=method==="initialize"?{userAgent:"ade/0.165.0",protocolVersion:1,agentCapabilities:{sessionCapabilities:{resume:{}}}}:
    method==="session/new"?{sessionId:"sid"}:
    method==="thread/start"?{thread:{id:"thread"},model:"m"}:
    method==="model/list"?{data:[],nextCursor:null}:{};
  send({id,result});
});`;

type Server = {
  name: string;
  command: string;
  args: string[];
  env: { name: string; value: string }[] | Record<string, string>;
};
type Answer = { isError?: boolean; content: { type: string; text?: string; data?: string }[]; structuredContent?: any };

/** The tools as the agent of one session has them: one bridge process a call, as an agent would start it. */
function toolsOf(home: string, server: Server) {
  const own = Array.isArray(server.env)
    ? Object.fromEntries(server.env.map(({ name, value }) => [name, value]))
    : server.env;
  const request = (method: string, params: unknown) =>
    new Promise<any>((resolve, reject) => {
      const bridge = spawn(server.command, server.args, {
        stdio: ["pipe", "pipe", "ignore"],
        env: { ...process.env, HOME: home, USERPROFILE: home, ...own },
      });
      let out = "";
      bridge.stdout.on("data", (chunk) => (out += chunk));
      bridge.on("error", reject);
      bridge.on("close", () => {
        try {
          resolve(JSON.parse(out).result);
        } catch {
          reject(new Error("The bridge answered " + JSON.stringify(out)));
        }
      });
      bridge.stdin.end(JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) + "\n");
    });
  const raw = (name: string, input: object = {}) =>
    request("tools/call", { name, arguments: input }) as Promise<Answer>;
  return {
    list: async () => (await request("tools/list", {})).tools.map((tool: { name: string }) => tool.name) as string[],
    raw,
    /** What the tool gives; a refusal fails the test with its words. */
    call: async (name: string, input: object = {}) => {
      const answer = await raw(name, input);
      if (answer.isError) throw new Error(`${name}: ${answer.content[0]?.text}`);
      return answer.structuredContent ?? JSON.parse(answer.content[0]!.text!);
    },
    refused: async (name: string, input: object = {}) => {
      const answer = await raw(name, input);
      expect(answer.isError, JSON.stringify(answer)).toBe(true);
      return answer.content[0]!.text!;
    },
  };
}

/** A home with two project folders and the agent; `start` opens a session and gives the MCP servers it got. */
async function open(launch: Launch, settings: object = {}) {
  const home = newHome();
  const [one, two, bin] = ["one", "two", "bin"].map((name) => join(home, name)) as [string, string, string];
  for (const folder of [one, two, bin]) mkdirSync(folder);
  const driver = join(home, "agent.cjs");
  writeFileSync(driver, AGENT);
  if (process.platform !== "win32")
    writeFileSync(join(bin, "codex"), `#!/bin/sh\nexec "${process.execPath}" "${driver}" "$@"\n`, { mode: 0o755 });
  const acp = [process.execPath, driver, "acp"];
  seedIndex(home, [
    { id: "a", title: "First", cwd: one, updated: 2, command: acp },
    { id: "b", title: "Second", cwd: two, updated: 1, command: acp },
  ]);
  writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify({ trusted_projects: [one, two] }));
  writeFileSync(
    join(home, ".agents", "app", "settings.json"),
    JSON.stringify({ promptSuggestionsEnabled: false, ...settings }),
  );
  const relaunch = () => launch(home, { PATH: bin + (process.platform === "win32" ? ";" : ":") + process.env.PATH });
  const app = await relaunch();
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  const sessions = () =>
    existsSync(join(home, "sessions"))
      ? readFileSync(join(home, "sessions"), "utf8")
          .trim()
          .split("\n")
          .map((line) => JSON.parse(line) as { folder: string; servers: Server[] })
      : [];
  // The window starts the agent of the chat it shows on its own, so a start counts from the last one asked for here.
  const seen = { one: 0, two: 0 };
  const start = async (page: Page, id: string, folder: keyof typeof seen = "one") => {
    await invoke(page, "warm_session", { id });
    const started = () => sessions().filter((session) => session.folder === folder);
    await expect.poll(() => started().length, SOON).toBeGreaterThan(seen[folder]);
    seen[folder] = started().length;
    return started().at(-1)!.servers;
  };
  return { home, one, two, app, relaunch, start };
}
const browserOf = (servers: Server[]) => servers.find((server) => server.name === "ade-browser");

const strip = (page: Page) => page.getByRole("group", { name: "Agent browser" });
/** Sends the app's browser tab, in the right panel, to `url` as the user does. */
async function visit(page: Page, url: string) {
  const address = page.getByTestId("browser").getByRole("textbox", { name: "Address" });
  await address.fill(url);
  await address.press("Enter");
}

test("WEB-11: an agent reads the tab the user opened beside it, and acts there only once the user lets it", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const { home, one, app, start } = await open(launch);
  const { page } = app;
  const { child, port } = await serve(one, ROUTES);
  const site = `http://127.0.0.1:${port}/`;
  const native = await nativePages(app.browser);
  try {
    const tools = toolsOf(home, browserOf(await start(page, "a"))!);
    await openBrowser(page);
    await visit(page, site);
    await expect.poll(() => native.title(site)).toBe("Shop");
    // Nothing in the user's tab speaks of agents until one looks.
    await expect(strip(page)).toHaveCount(0);

    await expect.poll(async () => (await tools.call("preview_status")).title).toBe("Shop");
    const status = await tools.call("preview_status");
    expect(status).toMatchObject({
      url: site,
      title: "Shop",
      visible: true,
      control: { owner: "human", ownedByCaller: false },
    });
    expect(status.tabs).toEqual([
      expect.objectContaining({ tabId: status.tabId, owner: "human", ownedByCaller: false }),
    ]);
    const { tabId } = status;
    await expect(strip(page)).toContainText("You have control");
    await expect(page.locator(`[data-tab^="browser:agent-"]`)).toHaveCount(0);
    expect((await tools.call("preview_snapshot")).visibleText).toContain("Shop");
    for (const [tool, input] of [
      ["preview_act", { action: "click", locator: 'role=button[name="Save"]' }],
      ["preview_navigate", { url: `${site}next` }],
      ["preview_open", { tabId, url: `${site}next` }],
      ["preview_evaluate", { expression: "document.title = 'taken'" }],
    ] as const)
      expect(await tools.refused(tool, input), tool).toBe(HUMAN);

    await strip(page).getByRole("button", { name: "Release control", exact: true }).click();
    await expect.poll(async () => (await tools.call("preview_status")).control.owner).toBe("unclaimed");
    await tools.call("preview_act", { action: "type", selector: "#name", text: "tea" });
    await tools.call("preview_act", { action: "click", locator: 'role=button[name="Save"]' });
    await expect.poll(() => native.title(site)).toBe("Saved tea");
    expect(await tools.call("preview_resize", { mode: "freeform", width: 500, height: 400 })).toMatchObject({
      viewport: { width: 500, height: 400 },
    });
    await expect(page.locator(`[data-browser-tab="${tabId}"]`)).toHaveAttribute("data-browser-device", "500x400");
    expect(await tools.refused("agent_preview_close", { tabId })).toContain("Ask the user to close it");
    await strip(page).getByRole("button", { name: "Take control", exact: true }).click();
    await expect(strip(page)).toContainText("You have control");
    expect(await tools.refused("preview_act", { action: "press", key: "k" })).toBe(HUMAN);

    // What the agent opens is a tab of its own, and from then on the one it means.
    const own = await tools.call("preview_open", { url: `${site}next`, open: false });
    expect(own.tabId).not.toBe(tabId);
    expect((await tools.call("agent_preview_list")).sessions).toHaveLength(2);
    expect((await tools.call("preview_snapshot")).visibleText).toContain("Second page");
    // The user's tab goes on out of sight, and the agent still sees it.
    await page.locator(`[data-tab="browser:agent-${own.tabId}"]`).click();
    await expect.poll(async () => (await tools.call("preview_status", { tabId })).visible).toBe(false);
    const hidden = await tools.call("preview_snapshot", { tabId });
    expect(hidden).toMatchObject({ title: "Saved tea", screenshot: { width: expect.any(Number) } });

    // Beside another conversation the tab is no business of that agent, until the user opens a page there.
    const others = toolsOf(home, browserOf(await start(page, "b", "two"))!);
    await page
      .getByRole("button", { name: /Second/ })
      .first()
      .click();
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "b");
    expect(await others.call("preview_status")).toMatchObject({ tabId: null, tabs: [] });
    expect(await others.refused("preview_snapshot", { tabId })).toContain("belongs to another agent session");
    // Its panel is its own, and the first conversation keeps the tab that is in the other one.
    await openBrowser(page);
    await visit(page, `${site}late`);
    await expect.poll(async () => (await others.call("preview_status")).title).toBe("Late");
    expect(await others.refused("preview_snapshot", { tabId })).toContain("belongs to another agent session");
    expect((await tools.call("preview_status", { tabId })).title).toBe("Saved tea");
  } finally {
    await native.close();
    child.kill();
    await app.quit();
  }
});

test("WEB-11: access turned off keeps a running session's browser and gives the next none, by project too", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const { home, one, two, app: first, relaunch, start } = await open(launch);
  let app = first;
  const { child, port } = await serve(one, ROUTES);
  const settings = () => JSON.parse(readFileSync(join(home, ".agents", "app", "settings.json"), "utf8"));
  try {
    const running = toolsOf(home, browserOf(await start(app.page, "a"))!);
    const { settings: pageOf, close } = await browserSettings(app.page);
    const row = pageOf.locator("#setting-enableAgentBrowserAccess");
    const access = row.getByRole("switch", { name: "Agent browser access" });
    await expect(row).toContainText("Allow agents to use the shared browser. Projects can override it.");
    await expect(access).toBeChecked();
    await access.click();
    await expect(access).not.toBeChecked();
    await expect.poll(() => settings().enableAgentBrowserAccess).toBe(false);
    await close();

    // The session that runs has what it started with.
    expect(await running.call("preview_open", { url: `http://127.0.0.1:${port}/` })).toMatchObject({ title: "Shop" });
    expect(browserOf(await start(app.page, "b", "two"))).toBeUndefined();
    await app.quit();

    // Its next agent has nothing.
    app = await relaunch();
    expect(browserOf(await start(app.page, "a"))).toBeUndefined();

    // On for the project of the chat that is open, over the device's off.
    const again = await browserSettings(app.page);
    await again.settings.getByRole("tablist", { name: "Scope" }).getByRole("tab").filter({ hasText: "one" }).click();
    const own = again.settings.locator("#setting-enableAgentBrowserAccess");
    await expect(own).toContainText("Applies when the agent session next starts.");
    await own.getByRole("switch", { name: "Agent browser access" }).click();
    await expect(own.getByRole("switch")).toBeChecked();
    await again.close();
    const beside = (folder: string) =>
      invoke(app.page, "start_session", { command: [process.execPath, join(home, "agent.cjs"), "acp"], cwd: folder });
    expect(browserOf(await start(app.page, String(await beside(one))))).toBeDefined();
    expect(browserOf(await start(app.page, String(await beside(two)), "two"))).toBeUndefined();
    expect(settings().enableAgentBrowserAccess).toBe(false);

    if (process.platform === "win32") return;
    // Codex reads its servers from its configuration.
    const codex = String(await invoke(app.page, "start_session", { command: ["codex", "app-server"], cwd: one }));
    const server = browserOf(await start(app.page, codex))!;
    expect((await toolsOf(home, server).list()).toSorted()).toEqual(TOOLS.toSorted());
  } finally {
    child.kill();
    await app.quit();
  }
});

cli(
  "WEB-11: Agent's own CLI session opens a page for its model and has no browser once access is off",
  async ({ shared }) => {
    test.setTimeout(120_000);
    const { child, port } = await serve(shared.cwd, ROUTES);
    try {
      const app = await shared.open();
      const { page } = app;
      const begin = async () => {
        const id = String(await invoke(page, "start_session", { command: ["agent", "serve"], cwd: shared.cwd }));
        const prompt = (text: string) =>
          void invoke(page, "send_prompt", { id, text, attachments: [] }).catch(() => undefined);
        // The CLI connects its servers beside the first turn.
        shared.model.replies.push({ text: "Ready." });
        prompt("Get ready " + id);
        await expect.poll(() => shared.model.received("Get ready " + id), SOON).toBe(true);
        await page.waitForTimeout(2_000);
        return prompt;
      };
      const prompt = await begin();
      const url = `http://127.0.0.1:${port}/`;
      shared.model.replies.push(
        { tool: { id: "open", name: "mcp__ade-browser__preview_open", input: { url } } },
        { text: "The shop is open." },
      );
      prompt("Open the shop");
      // The user allows the tool as any other.
      await page
        .getByRole("button", { name: /Shared window/ })
        .first()
        .click();
      await page.getByRole("button", { name: "Allow once", exact: true }).click(SOON);
      const last = () => JSON.stringify(shared.model.requests.at(-1)!.messages.slice(-2));
      await expect.poll(last, SOON).toContain('\\"title\\":\\"Shop\\"');
      expect(JSON.stringify(shared.model.requests.at(-1)!.tools)).toContain("mcp__ade-browser__preview_open");

      await invoke(page, "set_setting", { project: null, path: ["enableAgentBrowserAccess"], value: false });
      const next = await begin();
      shared.model.replies.push({ text: "No browser here." });
      next("Is there a browser?");
      await expect.poll(() => shared.model.received("Is there a browser?"), SOON).toBe(true);
      expect(JSON.stringify(shared.model.requests.at(-1)!.tools)).not.toContain("ade-browser");
    } finally {
      child.kill();
    }
  },
);
