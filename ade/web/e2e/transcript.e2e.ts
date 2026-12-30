// The transcript as T3 Code draws it (plans/ade-t3-evidence/transcript.md): a reply's Markdown, a sent message, the
// actions under prompts and replies, the link menu, the turn rail, a finished turn's fold, a prompt just sent held under
// the top while its reply streams, the last turn's error, and what the window does with a reply: Cite, Reply, Retry
// and Open diff. Fork, side chat and the settings have their unit tests.
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import type { Page } from "@playwright/test";
import type { Page as NativePage } from "./gpui/page";
import { fakeTools, removeFakeTools } from "./media-fixtures";
import { expect, invoke, newHome, seedDocked as seedIndex, seedSession, test } from "./app";
import { pageCalled } from "./reading";

const session = (cwd: string, id: string, updated: number) => ({
  id,
  title: id.toUpperCase(),
  cwd,
  updated,
  command: [],
});
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * seq, event }));
const prompt = (text: string) => ({ type: "user", text, attachments: [] });
const turn = (...events: unknown[]) => [
  { type: "turn_start" },
  ...events,
  { type: "turn_end", stop_reason: "end_turn", tokens: null },
];
const native = (page: Page) => page as unknown as NativePage;

test("CHAT-49: thread links resolve from the project and executable files are only revealed", async ({ launch }) => {
  const home = newHome();
  const project = join(home, "project");
  const docs = join(project, "docs");
  mkdirSync(docs, { recursive: true });
  const doc = join(docs, "notes.md");
  const executable = join(project, "run.command");
  writeFileSync(doc, "Project notes");
  writeFileSync(executable, "#!/bin/sh\nexit 1\n");
  chmodSync(executable, 0o755);
  const tools = fakeTools();
  seedIndex(home, [session(project, "other", 1), session(project, "t", 2)]);
  const text = "[Website](https://example.com/docs) · [Other](ade://session/other) · [Notes](docs/notes.md)";
  seedSession(home, "t", records([prompt("Links"), ...turn({ type: "agent_text", text })]));
  const app = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  try {
    const thread = app.page.getByTestId("chat");
    await expect(thread).toHaveAttribute("data-thread", "t");
    const open = (url: string) => invoke(app.page, "open_link", { id: "t", url });
    await open("docs/notes.md:1");
    await open("docs");
    await open("run.command");
    await open("docs/missing.txt");
    await thread.getByRole("link", { name: "Website" }).click();
    await expect
      .poll(tools.opened)
      .toEqual([doc, "reveal " + docs, "reveal " + executable, "https://example.com/docs"]);
    await thread.getByRole("link", { name: "Other", exact: true }).click();
    await expect(thread).toHaveAttribute("data-thread", "other");
  } finally {
    await app.quit();
    removeFakeTools();
  }
});

test("the browser that shows a link keeps no socket or file of Agent's (CHAT-49)", async ({ launch }) => {
  test.skip(process.platform !== "linux", "macOS and Windows start the browser through a system service");
  const home = newHome();
  const bin = join(home, "bin");
  const inherited = join(home, "inherited");
  mkdirSync(bin);
  // Stands in for a browser that was not running yet: it is Agent's child, and stays open after Agent quits.
  writeFileSync(join(bin, "xdg-open"), `#!/bin/sh\nls -l /proc/$$/fd > '${inherited}'\necho end >> '${inherited}'\n`, {
    mode: 0o755,
  });
  seedIndex(home, [session(home, "t", 1)]);
  const text = "Read [docs](https://example.com/docs).";
  seedSession(home, "t", records([prompt("Links"), ...turn({ type: "agent_text", text })]));
  const app = await launch(home, { PATH: [bin, process.env.PATH].join(delimiter) });
  await app.page.getByTestId("chat").getByRole("link", { name: "docs" }).click();
  await expect.poll(() => (existsSync(inherited) ? readFileSync(inherited, "utf8") : "")).toMatch(/end\n$/);
  expect(readFileSync(inherited, "utf8")).not.toMatch(/socket:|cef-profile|ade-remote-debugging/);
  await app.quit();
});

test("the settings scroll where an HTML answer lies below them, and the answer is back once they close", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "plot", 1)]);
  seedSession(
    home,
    "plot",
    records([prompt("Plot"), ...turn({ type: "agent_html", uri: "plot.html", html: "<strong>Plot ready</strong>" })]),
  );
  const { page, quit } = await launch(home);
  const frame = page.locator('iframe[title="Agent frame"]');
  await expect(frame).toBeVisible();
  const { x, y, width, height } = (await frame.boundingBox())!;
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await expect(settings).toBeVisible();
  const scrolled = () =>
    settings.evaluate((dialog) => Math.max(...[...dialog.querySelectorAll("*")].map((element) => element.scrollTop)));
  await page.mouse.move(x + width / 2, y + height / 2);
  await expect
    .poll(async () => {
      await page.mouse.wheel(0, 40);
      return scrolled();
    })
    .toBeGreaterThan(0);
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);
  await expect(frame).toBeVisible();
  await expect
    .poll(async () => (await pageCalled(page, "Agent frame").source("strong")).map(({ text }) => text))
    .toEqual(["Plot ready"]);
  await quit();
});

test("CHAT-35: protect a paste, rename a key, confirm explicit plain text and bypass the detector", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(home, "t", records([prompt("Hello"), ...turn({ type: "agent_text", text: "Ready." })]));
  const app = await launch(home);
  const { page } = app;
  const field = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  const sample = "sk-" + "SyntheticTestOnly1".repeat(3);
  const paste = async (value: string, bypass = false) => {
    await field.click();
    await native(page).clipboard(value);
    await page.keyboard.press(bypass ? "ControlOrMeta+Shift+V" : "ControlOrMeta+v");
  };
  await paste("Build this\nVITE_PUBLIC=" + sample + "\nAPP_KEY=" + sample + "\n" + sample);
  const dialog = page.getByRole("dialog", { name: "Secure pasted keys" });
  await expect(dialog.getByLabel("Key name")).toHaveCount(2);
  await expect(field).toHaveValue("Build this\nVITE_PUBLIC=" + sample);
  await dialog.getByLabel("Key name").first().fill("MY_TOKEN");
  await dialog.getByRole("button", { name: "Preview" }).first().click();
  await expect(dialog.getByText(sample, { exact: true })).toBeVisible();
  await dialog.getByRole("button", { name: "Hide", exact: true }).click();
  await dialog.getByRole("button", { name: "Secure all" }).click();
  await expect(dialog).toBeHidden();
  await expect(field).toHaveValue(/MY_TOKEN \(saved in .*OPENAI_API_KEY \(saved in /s);
  const value = await field.inputValue();
  expect(value.split(sample)).toHaveLength(2);
  expect(value.match(/secrets[\\/]files[\\/][0-9a-f]{32}/g)).toHaveLength(2);
  await field.fill("");
  await paste(sample);
  await dialog.getByRole("button", { name: "Secure key", exact: true }).click();
  await expect(field).toHaveValue(/^OPENAI_API_KEY \(saved in /);
  await field.fill("");
  await paste(sample);
  await dialog.getByRole("button", { name: "Paste as is" }).click();
  await expect(field).toHaveValue("");
  await page.getByRole("button", { name: "Paste unprotected", exact: true }).click();
  await expect(field).toHaveValue(sample);
  await field.fill("");
  await paste(sample, true);
  await expect(field).toHaveValue(sample);
  await expect(dialog).toHaveCount(0);
  await app.quit();
});

test("CHAT-73: an ACP session starts ADE's real html_render server and replays its sandboxed result", async ({
  launch,
}) => {
  const home = newHome();
  const program = join(home, "visual-agent.cjs");
  writeFileSync(
    program,
    String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
const update=update=>send({method:"session/update",params:{sessionId:"current",update}});
let server;
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params}=JSON.parse(line);
  if(id===undefined)return;
  if(method==="initialize")return send({id,result:{protocolVersion:params.protocolVersion,agentCapabilities:{}}});
  if(method==="session/new"){
    server=params.mcpServers.find(item=>item.name==="ade-visual");
    return send({id,result:{sessionId:"current"}});
  }
  if(method!=="session/prompt")return send({id,result:{}});
  const args={html:'<h2>Rendered data</h2><script>document.body.innerText="wrong"</script><img src="http://127.0.0.1:32199/private">'};
  const input=[
    {id:1,method:"initialize",params:{protocolVersion:"2025-06-18"}},
    {method:"notifications/initialized"},
    {id:2,method:"tools/list"},
    {id:3,method:"tools/call",params:{name:"html_render",arguments:args}},
  ].map(m=>JSON.stringify({jsonrpc:"2.0",...m})).join("\n")+"\n";
  const replies=require("node:child_process").execFileSync(server.command,server.args,{input,encoding:"utf8",timeout:10000}).trim().split("\n").map(line=>JSON.parse(line).result);
  if(replies[1].tools[0].name!=="html_render"||replies[2].content[0].resource.text!==args.html)throw Error("Invalid resource");
  update({sessionUpdate:"tool_call",toolCallId:"draw",title:"mcp__ade-visual__html_render",kind:"other",status:"in_progress",rawInput:args});
  update({sessionUpdate:"tool_call_update",toolCallId:"draw",status:"completed",content:replies[2].content.map(content=>({type:"content",content}))});
  update({sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Drawing ready."}});
  send({id,result:{stopReason:"end_turn"}});
});
`,
  );
  seedIndex(home, [{ ...session(home, "plot", 1), command: [process.execPath, program] }]);
  let app = await launch(home);
  const input = app.page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  await input.fill("Draw");
  await input.press("Enter");
  for (const replay of [false, true]) {
    if (replay) app = await launch(home);
    await expect(app.page.getByText("Drawing ready.", { exact: true })).toBeVisible();
    const frame = app.page.locator('iframe[title="Agent frame"]');
    await expect(frame).toHaveCount(1);
    const shown = pageCalled(app.page, "Agent frame");
    expect(await shown.attribute("sandbox")).toBe("");
    expect((await shown.source("h1,h2")).map(({ text }) => text)).toEqual(["Rendered data"]);
    expect(await shown.source("script,img[src]")).toEqual([]);
    await app.quit();
  }
});
