// The browser an agent shares with the user (WEB-11), in the packaged app: the tools, called over the server each
// session gets as its agent would call them, against a fixture on 127.0.0.1; "Take control"; and the setting, for the
// device and for a project, which a running session keeps until its agent starts again.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, test, type Launch } from "./app";
import { browserSettings, closedPort, nativePages, openBrowser, serve } from "./browser-helpers";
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
const floating = (page: Page) => page.getByRole("region", { name: "Floating browser preview" });

test("WEB-11: an agent opens, reads, uses, resizes and records a tab the user sees", async ({ launch }) => {
  test.setTimeout(180_000);
  const { home, one, app, start } = await open(launch);
  const { page } = app;
  const { child, port } = await serve(one, ROUTES);
  const site = `http://localhost:${port}`;
  const native = await nativePages(app.browser);
  try {
    const tools = toolsOf(home, browserOf(await start(page, "a"))!);
    expect((await tools.list()).toSorted()).toEqual(TOOLS.toSorted());
    expect(await tools.call("preview_status")).toMatchObject({ available: true, tabId: null, tabs: [] });
    expect(await tools.refused("preview_snapshot")).toContain("Call preview_open");
    expect(await tools.refused("preview_open", { url: "file:///etc/hosts" })).toContain("http");

    // A dev server by its port, in the floating preview over the conversation.
    const opened = await tools.call("preview_open", { target: { kind: "environment-port", port } });
    expect(opened).toMatchObject({ url: `${site}/`, title: "Shop", loading: false, control: { owner: "agent" } });
    const tabId = opened.tabId as string;
    await expect(floating(page)).toBeVisible();
    await expect(strip(page)).toContainText("Agent has control");
    await expect(floating(page).getByRole("textbox", { name: "Address" })).toHaveValue(new RegExp(String(port)));
    await expect.poll(async () => (await tools.call("preview_status")).visible).toBe(true);

    // What the page says: refs to act on, no password, its console and network, a picture when asked.
    const seen = await tools.raw("preview_snapshot", { includeImage: true, save: true });
    const snapshot = seen.structuredContent;
    expect(snapshot.accessibilityTree).toContain('- heading "Shop"');
    expect(snapshot.accessibilityTree).not.toContain("hunter2");
    expect(snapshot.consoleEntries).toContainEqual(expect.objectContaining({ text: "fixture ready", level: "log" }));
    expect(snapshot.networkEntries).toContainEqual(expect.objectContaining({ url: `${site}/`, status: 200 }));
    expect(seen.content.find((part) => part.type === "image")!.data!.slice(0, 8)).toBe("iVBORw0K");
    expect(readFileSync(snapshot.screenshotPath).subarray(1, 4).toString()).toBe("PNG");
    const ref = (tree: string, name: string) =>
      `aria-ref=${new RegExp(`${name}[^\\n]*\\[ref=(\\w+)\\]`).exec(tree)![1]}`;

    const out = () => tools.call("preview_evaluate", { expression: "out.textContent" }).then(({ value }) => value);
    const act = (input: object) => tools.call("preview_act", input);
    await act({ action: "type", locator: ref(snapshot.accessibilityTree, 'textbox "Name"'), text: "tea" });
    await act({ action: "type", selector: "#name", text: "Mint tea", clear: true });
    await act({ action: "click", locator: 'role=button[name="Save"]' });
    await expect.poll(async () => (await tools.call("preview_status")).title).toBe("Saved Mint tea");
    await act({ action: "hover", locator: "text=Menu" });
    expect(await out()).toBe("menu open");
    expect(await act({ action: "select", selector: "#size", values: ["Large"] })).toEqual({ selected: ["l"] });
    await act({ action: "press", key: "k", modifiers: ["Control"] });
    expect(await out()).toBe("key true");
    await act({ action: "drag", source: "#card", target: "#bin" });
    expect(await out()).toBe("dropped card");
    writeFileSync(join(one, "notes.txt"), "notes");
    await act({ action: "upload", selector: "#file", paths: [join(one, "notes.txt")] });
    expect(await out()).toBe("files notes.txt");
    await act({ action: "click", locator: "text=Attach" });
    await expect.poll(async () => (await tools.call("preview_status")).fileChooser).toEqual({ multiple: false });
    writeFileSync(join(one, "more.txt"), "more");
    await act({ action: "upload", paths: [join(one, "more.txt")] });
    expect(await out()).toBe("files more.txt");
    expect(await act({ action: "scroll", deltaY: 600 })).toEqual({ moved: true });
    expect(await tools.refused("preview_act", { action: "click", locator: "text=Nothing", timeoutMs: 300 })).toContain(
      "No element",
    );

    // A dialog holds the page and nothing else: no system alert, and the window goes on.
    expect(await act({ action: "click", locator: "text=Delete" })).toEqual({
      dialog: { type: "confirm", message: "Delete it?", defaultValue: "" },
    });
    await expect(page.getByRole("group", { name: "Browser dialog" })).toContainText("Take control to respond.");
    expect(await tools.refused("preview_evaluate", { expression: "1" })).toContain("dialog is pending");
    expect(await tools.call("preview_dialog", { accept: true })).toMatchObject({ dialog: null });
    await expect(page.getByRole("group", { name: "Browser dialog" })).toHaveCount(0);
    expect(await out()).toBe("confirmed true");
    await act({ action: "click", locator: "text=Greet" });
    await tools.call("preview_dialog", { accept: true, promptText: "Ola" });
    expect(await out()).toBe("hello Ola");

    // A device's size, drawn smaller in the preview: what the page measures is what was asked, and clicks land.
    expect(
      await tools.call("preview_resize", { mode: "preset", preset: "ipad-mini", orientation: "landscape" }),
    ).toMatchObject({ viewport: { width: 1024, height: 768 } });
    await expect(page.locator(`[data-browser-tab="${tabId}"]`)).toHaveAttribute("data-browser-device", "1024x768");
    await act({ action: "drag", source: "#card", target: "#bin" });
    expect(await out()).toBe("dropped card");
    await act({ action: "hover", locator: "text=Menu" });
    expect(await out()).toBe("menu open");
    await tools.call("preview_set_appearance", { colorScheme: "dark" });
    const dark = { expression: "matchMedia('(prefers-color-scheme: dark)').matches" };
    expect(await tools.call("preview_evaluate", dark)).toEqual({ value: true });

    // A recording is a file the agent can read.
    expect(await tools.call("preview_recording_start")).toMatchObject({ tabId, recording: true });
    for (const step of [1, 2, 3, 4, 5])
      await tools.call("preview_evaluate", { expression: `out.textContent = "frame ${step}"` });
    await page.waitForTimeout(1_500);
    const video = await tools.call("preview_recording_stop");
    expect(video).toMatchObject({ tabId, mimeType: "video/webm" });
    expect(readFileSync(video.path)).toHaveLength(video.sizeBytes);
    expect(readFileSync(video.path).subarray(0, 4).toString("hex")).toBe("1a45dfa3");
    expect(await tools.refused("preview_recording_stop")).toBe("No recording is active for this tab.");

    // Navigation, by the agent and by the page, and a wait for each.
    const old = ref((await tools.call("preview_snapshot")).accessibilityTree, 'link "Next page"');
    await act({ action: "click", locator: old });
    await tools.call("preview_wait_for", { urlIncludes: "/next", text: "Second page" });
    expect(await tools.refused("preview_act", { action: "click", locator: old })).toContain("stale");
    expect(await tools.call("preview_navigate", { url: `localhost:${port}` })).toMatchObject({ title: "Shop" });
    const dead = await tools.call("preview_navigate", { url: `http://127.0.0.1:${await closedPort()}/` });
    expect(dead.loadError.description).toContain("ERR_CONNECTION_REFUSED");
    await tools.call("preview_navigate", { url: site });

    // In the panel, where the user moved it; the same page goes on.
    await floating(page).getByRole("button", { name: "Open in right panel" }).click();
    await expect(floating(page)).toHaveCount(0);
    await expect(page.locator(`[data-tab="browser:agent-${tabId}"]`)).toHaveAttribute("data-active-tab", "true");
    await expect(strip(page)).toHaveCount(1);
    await expect.poll(async () => (await tools.call("preview_status")).visible).toBe(true);
    await act({ action: "hover", locator: "text=Menu" });
    expect(await out()).toBe("menu open");

    // A second tab in the background is the agent's to use too, and out of sight it still draws.
    const second = await tools.call("preview_open", { url: `${site}/next`, reuseExistingTab: false, open: false });
    expect(second.tabId).not.toBe(tabId);
    const { sessions } = await tools.call("agent_preview_list");
    expect(sessions.map((tab: { tabId: string }) => tab.tabId)).toEqual([tabId, second.tabId]);
    expect(await tools.refused("preview_snapshot")).toContain("Pass a tabId");
    const hidden = await tools.call("preview_snapshot", { tabId: second.tabId });
    expect(hidden.visibleText).toContain("Second page");
    expect(
      await tools.call("preview_resize", { tabId: second.tabId, mode: "freeform", width: 1100, height: 700 }),
    ).toMatchObject({ viewport: { width: 1100, height: 700 } });
    expect((await tools.call("preview_snapshot", { tabId: second.tabId })).screenshot.width).toBeGreaterThan(1090);
    await tools.call("preview_act", { tabId: second.tabId, action: "click", locator: "text=Far" });
    expect(await tools.call("preview_status", { tabId: second.tabId })).toMatchObject({ title: "Far", visible: false });
    await tools.call("agent_preview_close", { tabId: second.tabId });
    await expect(page.locator(`[data-tab="browser:agent-${second.tabId}"]`)).toHaveCount(0);

    // The user closes the agent's tab as any other. It does not come back.
    await page.locator(`[data-tab="browser:agent-${tabId}"]`).click({ button: "middle" });
    await expect(page.locator(`[data-tab="browser:agent-${tabId}"]`)).toHaveCount(0);
    await expect.poll(() => native.find(site)).toBeUndefined();
    expect(await tools.refused("preview_snapshot", { tabId })).toContain("closed");
  } finally {
    await native.close();
    child.kill();
    await app.quit();
  }
});

test("WEB-11: Take control stops the agent until the user releases the tab", async ({ launch }) => {
  test.setTimeout(120_000);
  const { home, one, app, start } = await open(launch);
  const { page } = app;
  const { child, port } = await serve(one, ROUTES);
  const site = `http://127.0.0.1:${port}/`;
  const native = await nativePages(app.browser);
  try {
    const tools = toolsOf(home, browserOf(await start(page, "a"))!);
    const { tabId } = await tools.call("preview_open", { url: site });
    const before = (await tools.call("preview_snapshot")).accessibilityTree as string;
    const save = `aria-ref=${/button "Save" \[ref=(\w+)\]/.exec(before)![1]}`;

    // Whatever runs when the user takes the tab ends there.
    const waiting = tools.refused("preview_evaluate", { expression: "new Promise(() => {})" });
    await page.waitForTimeout(500);
    await strip(page).getByRole("button", { name: "Take control", exact: true }).click();
    await expect(strip(page)).toContainText("You have control");
    expect(await waiting).toContain("Browser control changed");
    for (const [tool, input] of [
      ["preview_act", { action: "click", locator: 'role=button[name="Save"]' }],
      ["preview_navigate", { url: `${site}next` }],
      ["preview_evaluate", { expression: "document.title = 'taken'" }],
      ["preview_resize", { mode: "fill" }],
      ["preview_set_appearance", { colorScheme: "dark" }],
      ["preview_recording_start", {}],
      ["agent_preview_close", { tabId }],
    ] as const)
      expect(await tools.refused(tool, input), tool).toBe(HUMAN);
    // It may look. The page is as the user has it.
    expect(await tools.call("preview_status")).toMatchObject({ control: { owner: "human" }, title: "Shop" });
    expect((await tools.call("preview_snapshot")).visibleText).toContain("Shop");

    // A dialog is the user's to answer while they have the tab, beside the page.
    const greeting = native.evaluate(site, "document.querySelectorAll('button')[2].click()").catch(() => undefined);
    const dialog = page.getByRole("group", { name: "Browser dialog" });
    await expect(dialog).toContainText("Who are you?");
    expect(await tools.refused("preview_dialog", { accept: true })).toBe(HUMAN);
    await dialog.getByRole("textbox", { name: "Dialog response" }).fill("Eva");
    await dialog.getByRole("button", { name: "Accept" }).click();
    await expect(dialog).toHaveCount(0);
    await greeting;
    expect(await native.evaluate(site, "out.textContent")).toBe("hello Eva");

    await strip(page).getByRole("button", { name: "Release control", exact: true }).click();
    await expect(strip(page)).toContainText("Agent has control");
    // What the agent knew of the page is from before.
    expect(await tools.refused("preview_act", { action: "click", locator: save })).toContain("stale");
    await tools.call("preview_act", { action: "click", locator: 'role=button[name="Save"]' });
    await expect.poll(async () => (await tools.call("preview_status")).title).toBe("Saved");

    // Another session has tools of its own, and none of this tab. What it opens waits until the user comes to it.
    await floating(page).getByRole("button", { name: "Open in right panel" }).click();
    const docked = (id: string) => page.locator(`[data-tab="browser:agent-${id}"]`);
    await expect(docked(tabId)).toHaveAttribute("data-active-tab", "true");
    const others = toolsOf(home, browserOf(await start(page, "b", "two"))!);
    expect((await others.call("agent_preview_list")).sessions).toEqual([]);
    expect(await others.refused("preview_snapshot", { tabId })).toContain("belongs to another agent session");
    const theirs = await others.call("preview_open", { url: `${site}next` });
    await expect(page.locator(`[data-browser-tab="${tabId}"]`)).toHaveCount(1);
    await expect(floating(page)).toHaveCount(0);
    await expect.poll(async () => (await others.call("preview_status")).title).toBe("Next");
    await expect(docked(theirs.tabId), "the panel beside this conversation has only its own agent's tabs").toHaveCount(
      0,
    );
    await page
      .getByRole("button", { name: /Second/ })
      .first()
      .click();
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "b");
    await expect(floating(page).locator(`[data-browser-tab="${theirs.tabId}"]`)).toBeVisible();
    await expect(docked(tabId)).toHaveCount(0);
    // The page the user left in front is there when they come back.
    await page.getByRole("button", { name: /First/ }).first().click();
    await expect(docked(tabId)).toHaveAttribute("data-active-tab", "true");
    await expect(page.locator(`[data-browser-tab="${tabId}"]`)).toBeVisible();
    expect(await tools.call("preview_status")).toMatchObject({ tabId, title: "Saved", tabs: [{ tabId }] });
  } finally {
    await native.close();
    child.kill();
    await app.quit();
  }
});

test("WEB-11: a page that logs, polls and throws all the time leaves the tools and the window answering", async ({
  launch,
}) => {
  const { home, one, app, start } = await open(launch);
  const { child, port } = await serve(one, ROUTES);
  const site = `http://127.0.0.1:${port}/`;
  try {
    const tools = toolsOf(home, browserOf(await start(app.page, "a"))!);
    expect(await tools.call("preview_open", { url: `${site}busy` })).toMatchObject({ title: "Busy" });
    for (let round = 0; round < 10; round++) {
      expect(await tools.call("preview_status")).toMatchObject({ title: "Busy", viewport: expect.any(Object) });
      await invoke(app.page, "desktop_state");
    }
    const { consoleEntries, networkEntries } = await tools.call("preview_snapshot");
    expect(consoleEntries).toContainEqual(expect.objectContaining({ text: "tick" }));
    expect(networkEntries).toContainEqual(expect.objectContaining({ url: `${site}next`, status: 200 }));
    expect(await tools.call("preview_navigate", { url: site })).toMatchObject({ title: "Shop" });
  } finally {
    child.kill();
    await app.quit();
  }
});

test("WEB-11: Take control ends an action that waits for the page, and gets past a dialog", async ({ launch }) => {
  test.setTimeout(120_000);
  const { home, one, app, start } = await open(launch);
  const { page } = app;
  const { child, port } = await serve(one, ROUTES);
  const site = `http://127.0.0.1:${port}/`;
  const native = await nativePages(app.browser);
  const take = () => strip(page).getByRole("button", { name: "Take control", exact: true }).click();
  const release = () => strip(page).getByRole("button", { name: "Release control", exact: true }).click();
  try {
    const tools = toolsOf(home, browserOf(await start(page, "a"))!);
    await tools.call("preview_open", { url: `${site}late` });
    for (const [input, handBack] of [
      [{ action: "click", selector: "button.late" }, false],
      [{ action: "type", selector: "input.late", text: "typed by agent" }, false],
      [{ action: "select", selector: "select.late", values: ["b"] }, false],
      // Control that came back does not revive it: the agent has to look again.
      [{ action: "click", selector: "button.late" }, true],
    ] as const) {
      await tools.call("preview_navigate", { url: `${site}late` });
      const waiting = tools.refused("preview_act", input);
      await page.waitForTimeout(700);
      await take();
      await expect(strip(page)).toContainText("You have control");
      if (handBack) await release();
      await native.evaluate(
        `${site}late`,
        `document.body.insertAdjacentHTML("beforeend", '<button class="late" onclick="document.title=1">Pay</button><input class="late"><select class="late"><option>a<option>b</select>')`,
      );
      expect(await waiting, JSON.stringify(input)).toContain("Browser control changed");
      // Longer than an action takes to notice what it waited for.
      await page.waitForTimeout(700);
      const page_ = `document.title + "|" + document.querySelector("input").value + "|" + document.querySelector("select").value`;
      expect(await native.evaluate(`${site}late`, page_), JSON.stringify(input)).toBe("Late||a");
      if (!handBack) await release();
    }

    // The page waits on a question of its own, which answers nothing until someone answers it.
    await tools.call("preview_navigate", { url: site });
    expect(await tools.call("preview_act", { action: "click", locator: "text=Greet" })).toHaveProperty("dialog");
    const dialog = page.getByRole("group", { name: "Browser dialog" });
    await expect(dialog).toContainText("Take control to respond.");
    await take();
    await expect(strip(page)).toContainText("You have control", { timeout: 3_000 });
    expect(await tools.refused("preview_dialog", { accept: true })).toBe(HUMAN);
    await dialog.getByRole("textbox", { name: "Dialog response" }).fill("Eva");
    await dialog.getByRole("button", { name: "Accept" }).click();
    await expect(dialog).toHaveCount(0);
    await expect.poll(() => native.evaluate(site, "out.textContent")).toBe("hello Eva");
    await release();
    // The page's file pickers are the agent's again.
    await tools.call("preview_act", { action: "click", locator: "text=Attach" });
    await expect.poll(async () => (await tools.call("preview_status")).fileChooser).toEqual({ multiple: false });
  } finally {
    await native.close();
    child.kill();
    await app.quit();
  }
});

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

test("WEB-11: with access off a found Claude in Chrome is not the agent's, and the user's own --chrome still is", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const chrome =
    process.platform === "darwin"
      ? ["Library", "Application Support", "Google", "Chrome"]
      : process.platform === "win32"
        ? ["Local", "Google", "Chrome", "User Data"]
        : [".config", "google-chrome"];
  for (const { access, launchArgs, extraArgs } of [
    { access: true, launchArgs: [], extraArgs: { chrome: null } },
    { access: false, launchArgs: [], extraArgs: undefined },
    { access: false, launchArgs: ["--chrome"], extraArgs: { chrome: null } },
  ]) {
    const home = newHome();
    const driver = join(home, "agent.cjs");
    writeFileSync(driver, AGENT);
    mkdirSync(join(home, ...chrome, "Default", "Extensions", "fcoeoabgfenejglbffodgkkbkcdhcgfn"), { recursive: true });
    seedIndex(home, [{ id: "a", title: "Claude", cwd: home, updated: 1, command: ["claude-agent-acp"] }]);
    writeFileSync(
      join(home, ".agents", "app", "settings.json"),
      JSON.stringify({
        promptSuggestionsEnabled: false,
        enableAgentBrowserAccess: access,
        agents: { "Claude Code": { command: [process.execPath, driver, "acp"] } },
        providers: { profiles: { claudeAgent: { "account:": { detectChrome: true, launchArgs } } } },
      }),
    );
    const app = await launch(home, { LOCALAPPDATA: join(home, "Local"), XDG_CONFIG_HOME: join(home, ".config") });
    await invoke(app.page, "warm_session", { id: "a" });
    const log = join(home, "sessions");
    await expect.poll(() => existsSync(log) && readFileSync(log, "utf8").endsWith("\n"), SOON).toBe(true);
    const [started] = readFileSync(log, "utf8").split("\n");
    const session = JSON.parse(started!) as { servers: Server[]; extraArgs?: object };
    expect(session.extraArgs).toEqual(extraArgs);
    expect(!!browserOf(session.servers)).toBe(access);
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
