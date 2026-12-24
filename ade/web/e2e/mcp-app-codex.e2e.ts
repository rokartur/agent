// CHAT-76: an MCP App of a Codex server. Codex names only the page's address, so Agent reads the page, keeps it beside
// the log, which would cut it, and passes the app's requests to its server through the running agent. The app-server
// here is a script; the shapes of its answers are those Codex 0.179.0 gave for a server of the same tools.

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import type { Locator } from "@playwright/test";
import { expect, invoke, newHome, readSession, seedIndex, seedSession, test } from "./app";

test.skip(process.platform === "win32", "The isolated app-server uses a POSIX launcher.");

const APP = `<!doctype html><html><body><p id="state">starting</p><pre id="result"></pre><pre id="tool"></pre>
<button id="look">Look</button><button id="save">Save</button><button id="secret">Secret</button>
<button id="read">Read</button><button id="note">Note</button><button id="file">File</button>
<button id="leave">Leave</button>
<script>/*${"x".repeat(200_000)}*/
  let next = 1;
  const waiting = new Map();
  const show = (id, text) => (document.getElementById(id).textContent = text);
  const ask = (method, params) => new Promise((resolve, reject) => {
    waiting.set(next, { resolve, reject });
    parent.postMessage({ jsonrpc: "2.0", id: next++, method, params }, "*");
  });
  addEventListener("message", ({ data }) => {
    if (data?.jsonrpc !== "2.0") return;
    if (data.id !== undefined && data.method === undefined) {
      const call = waiting.get(data.id);
      if (data.error) call?.reject(data.error); else call?.resolve(data.result);
    } else if (data.method === "ui/notifications/tool-result") show("result", JSON.stringify(data.params));
    else if (data.method === "ui/notifications/host-context-changed" && data.params.toolInfo)
      show("tool", data.params.toolInfo.tool.name);
  });
  const run = (id, method, params) => (document.getElementById(id).onclick = () => {
    show("state", "waiting");
    ask(method, params).then((done) => show("state", JSON.stringify(done)), (error) => show("state", error.message));
  });
  run("look", "tools/call", { name: "look", arguments: { row: 1 } });
  run("save", "tools/call", { name: "save", arguments: { row: 2 } });
  run("secret", "tools/call", { name: "secret", arguments: {} });
  run("read", "resources/read", { uri: "ui://demo/data" });
  run("note", "ui/update-model-context", { content: [{ type: "text", text: "Row 2 is picked" }] });
  run("file", "ui/download-file", { contents: [
    { type: "resource", resource: { uri: "file:///report.csv", mimeType: "text/csv", text: "a,b" } },
    { type: "resource_link", uri: "ui://demo/data", name: "data.txt" }] });
  document.getElementById("leave").onclick = () => (location.href = "about:blank");
  ask("ui/initialize", { protocolVersion: "2026-01-26", appInfo: { name: "demo", version: "1" }, appCapabilities: {} })
    .then(({ hostContext }) => {
      if (hostContext.toolInfo) show("tool", hostContext.toolInfo.tool.name);
      parent.postMessage({ jsonrpc: "2.0", method: "ui/notifications/initialized" }, "*");
      show("state", "ready");
    });
</script></body></html>`;

const DRIVER = String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
if(process.argv.includes("--version")){console.log("codex 0.179.0");process.exit(0);}
const {appendFileSync,readFileSync}=require("node:fs");
const threadId="history";let turn=0;
const tools={show:{name:"show",annotations:{readOnlyHint:true}},look:{name:"look",annotations:{readOnlyHint:true}},
 save:{name:"save",annotations:{title:"Save the row"}},secret:{name:"secret",_meta:{ui:{visibility:["model"]}}}};
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
const {id,method,params}=JSON.parse(line);
if(id===undefined)return;
appendFileSync(process.argv[2],JSON.stringify({method,params})+"\n");
const answer=result=>send({id,result});
if(method==="initialize")return answer({userAgent:"ade/0.179.0"});
if(method==="thread/start"||method==="thread/resume")return answer({thread:{id:threadId},model:"fixture"});
if(method==="model/list")return answer({data:[{model:"fixture",displayName:"Fixture",supportedReasoningEfforts:[]}],nextCursor:null});
if(method==="mcpServerStatus/list")return answer({data:[{name:"demo",tools}],nextCursor:null});
if(method==="mcpServer/tool/call")return answer({content:[{type:"text",text:"ran "+params.tool}],structuredContent:params.arguments});
if(method==="mcpServer/resource/read")return answer({contents:[params.uri==="ui://demo/app"
 ?{uri:params.uri,mimeType:"text/html;profile=mcp-app",text:readFileSync(process.argv[3],"utf8"),_meta:{ui:{prefersBorder:true}}}
 :{uri:params.uri,mimeType:"text/plain",text:"the data"}]});
if(method==="turn/start"){
 const turnId="t"+(++turn);
 // The last block is the message; one before it may hold the conversation so far.
 const said=params.input.at(-1).text;
 answer({turn:{id:turnId,status:"inProgress"}});
 if(said==="Show it"){
  const item={type:"mcpToolCall",id:"c1",server:"demo",tool:"show",arguments:{q:1},status:"inProgress",mcpAppResourceUri:"ui://demo/app",mcpAppUi:{resourceUri:"ui://demo/app",preferredModelDisplayMode:"inline"}};
  send({method:"item/started",params:{threadId,turnId,item}});
  send({method:"item/completed",params:{threadId,turnId,item:{...item,status:"completed",error:null,result:{content:[{type:"text",text:"Sunny"}],structuredContent:{degrees:3}}}}});
 }
 if(said==="Hold it")return;
 return send({method:"turn/completed",params:{threadId,turn:{id:turnId,status:"completed"}}});
}
answer({});
if(method==="turn/interrupt")send({method:"turn/completed",params:{threadId,turn:{id:params.turnId,status:"interrupted"}}});
});`;

/**
 * Clicks `button` of an app. While the thread still moves, a click can land beside the frame, and Playwright does not
 * hear of it from there. So the pointer is over the button first, as a user's is.
 */
async function click(button: Locator) {
  await expect
    .poll(async () => {
      await button.hover();
      return button.evaluate((element) => element.matches(":hover"));
    })
    .toBe(true);
  await button.click();
}

test("CHAT-76: a Codex server's app is read whole, works with its server and asks before it changes or saves", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const home = newHome();
  const bin = join(home, "bin");
  const [program, log, html] = ["driver.cjs", "calls.jsonl", "app.html"].map((name) => join(home, name));
  mkdirSync(bin);
  writeFileSync(join(bin, "codex"), `#!/bin/sh\nexec "${process.execPath}" "${program}" "${log}" "${html}" "$@"\n`, {
    mode: 0o755,
  });
  writeFileSync(log!, "");
  writeFileSync(html!, APP);
  writeFileSync(program!, DRIVER);
  const command = ["codex", "app-server"];
  seedIndex(home, [{ id: "sample", title: "Apps", updated: 1, cwd: home, command, agent_session: "history" }]);
  seedSession(home, "sample", [{ seq: 0, at: 1, event: { type: "user", text: "Earlier", attachments: [] } }]);
  writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ promptSuggestionsEnabled: false }));
  type Call = { method: string; params: Record<string, unknown> };
  const calls = (method: string) =>
    readFileSync(log!, "utf8")
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line) as Call)
      .filter((call) => call.method === method)
      .map((call) => call.params);
  const open = () => launch(home, { PATH: `${bin}:/usr/bin:/bin:/usr/sbin:/sbin` }, { inheritEnv: false });

  let app = await open();
  try {
    const { page } = app;
    const input = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
    const inside = page.frameLocator('iframe[title="demo app"]');
    const state = inside.locator("#state");
    const press = (id: string) => click(inside.locator(`#${id}`));
    await input.fill("Show it");
    await input.press("Enter");

    // The servers hear, through Codex, that apps are shown; the page and the result arrive whole.
    await expect(state).toHaveText("ready", { timeout: 15_000 });
    await expect(inside.locator("#result")).toContainText('"structuredContent":{"degrees":3}');
    await expect(inside.locator("#tool")).toHaveText("show");
    expect(calls("initialize")[0]).toMatchObject({
      capabilities: { extensions: { "io.modelcontextprotocol/ui": { mimeTypes: ["text/html;profile=mcp-app"] } } },
    });

    // A read-only tool runs at once, one that changes something only after a yes, one kept from apps never.
    await press("look");
    await expect(state).toContainText("ran look");
    await press("secret");
    await expect(state).toHaveText("This app cannot call that tool.");
    await press("save");
    const question = page.getByRole("dialog", { name: "Allow demo to run Save the row?" });
    await expect(question).toContainText('"row": 2');
    await question.getByRole("button", { name: "Don't run" }).click();
    await expect(state).toHaveText("Declined by the user.");
    expect(calls("mcpServer/tool/call").map((call) => call.tool)).toEqual(["look"]);
    await press("save");
    await question.getByRole("button", { name: "Run tool" }).click();
    await expect(state).toContainText("ran save");
    expect(calls("mcpServer/tool/call").at(-1)).toEqual({
      threadId: "history",
      server: "demo",
      tool: "save",
      arguments: { row: 2 },
    });
    await press("read");
    await expect(state).toContainText("the data");

    // Files are saved only after a yes; the click that saves them is caught here, so nothing lands on this computer.
    await page.evaluate(() => {
      const saved: Promise<[string, string]>[] = [];
      Object.assign(window, { saved });
      HTMLAnchorElement.prototype.click = function (this: HTMLAnchorElement) {
        const { download, href } = this;
        saved.push(fetchText(href).then((text) => [download, text]));
      };
      const fetchText = (url: string) =>
        new Promise<string>((resolve) => {
          const blob = blobs.get(url);
          resolve(blob ? blob.text() : "");
        });
      const blobs = new Map<string, Blob>();
      const create = URL.createObjectURL.bind(URL);
      URL.createObjectURL = (blob: Blob) => {
        const url = create(blob);
        blobs.set(url, blob);
        return url;
      };
    });
    const saved = () => page.evaluate(() => Promise.all((window as unknown as { saved: Promise<unknown>[] }).saved));
    const files = page.getByRole("dialog", { name: "Save these files from demo?" });
    await press("file");
    await expect(files).toContainText("report.csv");
    await files.getByRole("button", { name: "Don't save" }).click();
    await expect(state).toHaveText('{"isError":true}');
    expect(await saved()).toEqual([]);
    await press("file");
    await files.getByRole("button", { name: "Save", exact: true }).click();
    await expect(state).toHaveText("{}");
    expect(await saved()).toEqual([
      ["report.csv", "a,b"],
      ["data.txt", "the data"],
    ]);

    // What the app tells the agent goes with the next message, as untrusted text.
    expect(calls("turn/start")[0]).not.toHaveProperty("additionalContext");
    await press("note");
    await expect(state).toHaveText("{}");
    await input.fill("And now?");
    await input.press("Enter");
    await expect
      .poll(() => calls("turn/start")[1]?.additionalContext)
      .toEqual({ mcp_app_c1: { kind: "untrusted", value: "Row 2 is picked" } });

    // An app that leaves its page is stopped. The thread holds the prompt just sent at its top, above it the app, until
    // the user scrolls.
    await page.getByRole("log", { name: "Thread" }).hover();
    await page.mouse.wheel(0, -200);
    await press("leave");
    await expect(page.getByText("The app left its page.")).toBeVisible();
  } finally {
    await app.quit();
  }

  // After a restart the page comes from this computer, and the app says why its server does not answer.
  const reads = calls("mcpServer/resource/read").length;
  app = await open();
  try {
    const inside = app.page.frameLocator('iframe[title="demo app"]');
    await expect(inside.locator("#state")).toHaveText("ready", { timeout: 15_000 });
    await expect(inside.locator("#result")).toContainText('"structuredContent":{"degrees":3}');
    expect(calls("mcpServer/resource/read")).toHaveLength(reads);
    // The thread keeps its end in view, below the app, until the user scrolls.
    await app.page.getByRole("log", { name: "Thread" }).hover();
    await app.page.mouse.wheel(0, -200);
    await click(inside.locator("#look"));
    await expect(inside.locator("#state")).toHaveText(/^(The app's thread is not running\.|\{.*ran look)/);

    // The agent of the new window resumes the thread and still hears what the app told the one before it.
    const { page } = app;
    const input = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
    const send = async (text: string) => {
      const sent = calls("turn/start").length;
      await input.fill(text);
      await input.press("Enter");
      await expect.poll(() => calls("turn/start").length).toBe(sent + 1);
      return calls("turn/start").at(-1)!;
    };
    const kept = await send("After the restart");
    expect(calls("thread/resume").at(-1)).toMatchObject({ threadId: "history" });
    expect(kept.additionalContext).toEqual({ mcp_app_c1: { kind: "untrusted", value: "Row 2 is picked" } });
    // So does one restarted with the conversation as its first message.
    const started = calls("thread/start").length;
    await expect(page.getByRole("button", { name: "Stop" })).toHaveCount(0);
    await invoke(page, "restart_provider", { id: "sample" });
    const restarted = await send("After another agent");
    expect(calls("thread/start")).toHaveLength(started + 1);
    expect(JSON.stringify(restarted.input)).toContain("And now?");
    expect(restarted.additionalContext).toEqual({ mcp_app_c1: { kind: "untrusted", value: "Row 2 is picked" } });

    // /clear waits for an idle thread: not during a turn, over a queued message or with an attachment.
    const chat = page.getByTestId("chat");
    const stop = chat.getByRole("button", { name: "Stop", exact: true });
    const refusal = chat.getByText("Use /clear in an idle, non-private Codex thread", { exact: false });
    const refused = async () => {
      await input.fill("/clear");
      await input.press("Enter");
      await expect(refusal).toBeVisible();
      await expect(input).toHaveValue(/^\/clear\s*$/);
    };
    await expect(stop).toHaveCount(0);
    await send("Hold it");
    await expect(stop).toBeVisible();
    await refused();
    await input.fill("Later");
    await input.press("Enter");
    await expect(chat.getByRole("list", { name: "Queued messages" })).toHaveText(/Later/);
    await expect(refusal).toHaveCount(0);
    await stop.click();
    await expect(stop).toHaveCount(0);
    await refused();
    await chat.getByRole("button", { name: "Remove from queue" }).click();
    await input.fill("");
    await chat
      .locator('input[type="file"]')
      .setInputFiles({ name: "notes.md", mimeType: "text/markdown", buffer: Buffer.from("content") });
    const file = chat.locator('[data-slot="attachment"][data-state="done"]');
    await expect(file).toHaveCount(1);
    await refused();
    await chat.getByRole("button", { name: "Remove notes.md" }).click();
    await expect(file).toHaveCount(0);
    expect(calls("thread/start")).toHaveLength(started + 1);

    // /clear keeps the thread on the page and starts the agent anew, without the conversation and without the note.
    await input.fill("/clear");
    await input.press("Enter");
    await expect(page.getByText("New session", { exact: true }).last()).toBeVisible();
    await expect.poll(() => calls("thread/start").length).toBe(started + 2);
    await expect(page.getByText("After another agent", { exact: true })).toBeVisible();
    await expect(input).toHaveValue("");
    const cleared = await send("Something new");
    expect(cleared.additionalContext).toBeUndefined();
    expect(cleared.input).toEqual([expect.objectContaining({ text: "Something new" })]);

    // The app above the line is still on the page, but nothing it says reaches the new agent.
    await expect(async () => {
      if ((await page.locator('iframe[title="demo app"]').count()) === 0) {
        await chat.hover({ timeout: 2_000 });
        await page.mouse.wheel(0, -2_000);
      }
      // A frame out of view draws nothing, and a real click waits for its button to stand still.
      await inside.locator("#note").dispatchEvent("click", {}, { timeout: 2_000 });
      await expect(inside.locator("#state")).toContainText("started anew", { timeout: 2_000 });
    }).toPass({ timeout: 20_000 });
    await expect(stop).toHaveCount(0);
    expect((await send("Still new")).additionalContext).toBeUndefined();
    await expect(stop).toHaveCount(0);

    // A fork from the last reply above the line goes on with that conversation and what its app said.
    const events = readSession(home, "sample").map((record) => record.event as { type: string; fresh?: boolean });
    const above = events.slice(
      0,
      events.findIndex((event) => event.fresh),
    );
    const turns = above.filter((event) => event.type === "user").length;
    const request = { source: "sample", id: "above", turns, expected: "Hold it", summary: false };
    await invoke(page, "branch_fork", { request });
    await invoke(page, "send_prompt", { id: "above", text: "Go on", attachments: [] });
    const forked = calls("turn/start").at(-1)!;
    expect(JSON.stringify(forked.input)).toContain("And now?");
    expect(JSON.stringify(forked.input)).not.toContain("Something new");
    expect(forked.additionalContext).toEqual(kept.additionalContext);
  } finally {
    await app.quit();
  }
});

// The same path through an installed Codex and a real MCP server; only the model is a script, so no account is used:
// ADE_REAL_CODEX=/opt/homebrew/bin/codex bun run e2e e2e/mcp-app-codex.e2e.ts
const SERVER = String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
const {appendFileSync,readFileSync}=require("node:fs");
const object={type:"object",additionalProperties:true};
const tools=[{name:"show",description:"Show the app",inputSchema:object,annotations:{readOnlyHint:true},_meta:{ui:{resourceUri:"ui://demo/app"}}},
 {name:"look",description:"Look",inputSchema:object,annotations:{readOnlyHint:true}},
 {name:"save",description:"Save",inputSchema:object,annotations:{title:"Save the row"}},
 {name:"secret",description:"Secret",inputSchema:object,_meta:{ui:{visibility:["model"]}}}];
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
const {id,method,params}=JSON.parse(line);
appendFileSync(process.argv[2],JSON.stringify({method,params})+"\n");
if(id===undefined)return;
const answer=result=>send({id,result});
if(method==="initialize")return answer({protocolVersion:params.protocolVersion,capabilities:{tools:{},resources:{}},serverInfo:{name:"demo",version:"1"}});
if(method==="tools/list")return answer({tools});
if(method==="resources/list")return answer({resources:[]});
if(method==="resources/templates/list")return answer({resourceTemplates:[]});
if(method==="tools/call")return answer({content:[{type:"text",text:"ran "+params.name}],structuredContent:{degrees:3}});
if(method==="resources/read")return answer({contents:[params.uri==="ui://demo/app"
 ?{uri:params.uri,mimeType:"text/html;profile=mcp-app",text:readFileSync(process.argv[3],"utf8"),_meta:{ui:{prefersBorder:true}}}
 :{uri:params.uri,mimeType:"text/plain",text:"the data"}]});
send({id,error:{code:-32601,message:"Unknown method"}});
});`;

type Request = { input: { type: string }[]; tools?: { type: string; name?: string; tools?: { name: string }[] }[] };

/** A model that calls the server's `show` once, then answers with text. */
const model = async () => {
  let called = false;
  const requests: Request[] = [];
  const server = createServer((request, response) => {
    let body = "";
    request.on("data", (chunk) => (body += chunk));
    request.on("end", () => {
      if (request.method !== "POST" || !request.url?.endsWith("/responses"))
        return void response.writeHead(404).end("{}");
      const asked = JSON.parse(body) as Request;
      requests.push(asked);
      const space = asked.tools?.find((tool) => tool.tools?.some(({ name }) => name === "show"));
      const plain = asked.tools?.find((tool) => tool.name?.endsWith("__show"));
      const item =
        !called && (space || plain)
          ? {
              type: "function_call",
              id: "fc1",
              call_id: "c1",
              arguments: '{"q":1}',
              name: plain?.name ?? "show",
              namespace: space?.name,
            }
          : { type: "message", id: "m1", role: "assistant", content: [{ type: "output_text", text: "Done." }] };
      if (item.type === "function_call") called = true;
      const usage = { input_tokens: 1, output_tokens: 1, total_tokens: 2 };
      response.writeHead(200, { "content-type": "text/event-stream" });
      for (const event of [
        { type: "response.created", response: { id: "r1" } },
        { type: "response.output_item.done", output_index: 0, item },
        { type: "response.completed", response: { id: "r1", usage } },
      ])
        response.write(`event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`);
      response.end();
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  return { requests, port: (server.address() as AddressInfo).port, close: () => server.close() };
};

test("CHAT-76: an installed Codex shows the app of a real MCP server and passes its requests on", async ({
  launch,
}) => {
  const codex = process.env.ADE_REAL_CODEX;
  test.skip(!codex, "ADE_REAL_CODEX names no installed Codex.");
  const home = newHome();
  const [server, log, html] = ["server.cjs", "server.jsonl", "app.html"].map((name) => join(home, name));
  writeFileSync(server!, SERVER);
  writeFileSync(log!, "");
  writeFileSync(html!, APP);
  const fake = await model();
  mkdirSync(join(home, ".codex"));
  writeFileSync(
    join(home, ".codex", "config.toml"),
    `model = "fixture"
model_provider = "fixture"
[model_providers.fixture]
name = "Fixture"
base_url = "http://127.0.0.1:${fake.port}/v1"
wire_api = "responses"
[features]
plugins = false
[mcp_servers.demo]
command = ${JSON.stringify(process.execPath)}
args = ${JSON.stringify([server, log, html])}
`,
  );
  const session = { id: "sample", title: "Apps", updated: 1, cwd: home, command: [codex!, "app-server"] };
  seedIndex(home, [session]);
  seedSession(home, "sample", [{ seq: 0, at: 1, event: { type: "user", text: "Earlier", attachments: [] } }]);
  writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ promptSuggestionsEnabled: false }));
  type Call = { method: string; params: { name?: string; capabilities?: unknown } };
  const calls = (method: string) =>
    readFileSync(log!, "utf8")
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line) as Call)
      .filter((call) => call.method === method)
      .map((call) => call.params);
  const app = await launch(home, { PATH: "/usr/bin:/bin:/usr/sbin:/sbin" }, { inheritEnv: false });
  try {
    const { page } = app;
    const input = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
    await input.fill("Show it");
    await input.press("Enter");
    const inside = page.frameLocator('iframe[title="demo app"]');
    const state = inside.locator("#state");
    await expect(state).toHaveText("ready", { timeout: 30_000 });
    await expect(inside.locator("#result")).toContainText('"structuredContent":{"degrees":3}');
    expect(JSON.stringify(calls("initialize")[0]!.capabilities)).toContain("io.modelcontextprotocol/ui");
    await inside.locator("#look").click();
    await expect(state).toContainText("ran look");
    await inside.locator("#secret").click();
    await expect(state).toHaveText("This app cannot call that tool.");
    await inside.locator("#save").click();
    await page
      .getByRole("dialog", { name: "Allow demo to run Save the row?" })
      .getByRole("button", { name: "Run tool" })
      .click();
    await expect(state).toContainText("ran save");
    expect(calls("tools/call").map((call) => call.name)).toEqual(["show", "look", "save"]);
    await inside.locator("#read").click();
    await expect(state).toContainText("the data");
    await inside.locator("#note").click();
    await expect(state).toHaveText("{}");
    await input.fill("And now?");
    await input.press("Enter");
    await expect.poll(() => JSON.stringify(fake.requests.at(-1)?.input)).toContain("Row 2 is picked");

    // A new process of the agent is told again, and after /clear none is.
    const heard = async (text: string) => {
      await input.fill(text);
      await input.press("Enter");
      const asked = () => fake.requests.findLast((request) => JSON.stringify(request.input).includes(text));
      await expect.poll(asked, { timeout: 30_000 }).toBeDefined();
      await expect(page.getByRole("button", { name: "Stop" })).toHaveCount(0);
      return JSON.stringify(asked()!.input);
    };
    await expect(page.getByRole("button", { name: "Stop" })).toHaveCount(0);
    await invoke(page, "restart_provider", { id: "sample" });
    const restarted = await heard("After the restart");
    expect(restarted).toContain("Row 2 is picked");
    expect(restarted).toContain("And now?");
    await input.fill("/clear");
    await input.press("Enter");
    await expect(page.getByText("New session", { exact: true }).last()).toBeVisible();
    const cleared = await heard("Something new");
    expect(cleared).not.toContain("Row 2 is picked");
    expect(cleared).not.toContain("And now?");
    await expect(async () => {
      await inside.locator("#note").dispatchEvent("click", {}, { timeout: 2_000 });
      await expect(state).toContainText("started anew", { timeout: 2_000 });
    }).toPass({ timeout: 20_000 });
    expect(await heard("Still new")).not.toContain("Row 2 is picked");
  } finally {
    await app.quit();
    fake.close();
  }
});
