import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readIndex, readSession, seedIndex, seedSession, test } from "./app";

const adapter = String.raw`
const {appendFileSync}=require("node:fs");
const [log,behavior]=process.argv.slice(2);
const send=m=>console.log(JSON.stringify({jsonrpc:"2.0",...m}));
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params={}}=JSON.parse(line);
  if(id==null)return;
  const reply=result=>send({id,result});
  if(method==="initialize")return reply({protocolVersion:1,agentCapabilities:{sessionCapabilities:{resume:{},close:{}}}});
  if(method==="session/new")return reply({sessionId:"fresh"});
  if(method==="session/prompt"){
    const {sessionId,prompt}=params;
    appendFileSync(log,JSON.stringify({sessionId,prompt})+"\n");
    const update=update=>send({method:"session/update",params:{sessionId,update}});
    if(behavior==="acted")update({sessionUpdate:"tool_call",toolCallId:"tool-1",kind:"execute",title:"Build",status:"completed"});
    if(behavior==="always" || sessionId==="old")return send({id,error:{code:-32000,message:"context_length_exceeded"}});
    update({sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Done on "+sessionId}});
    return reply({stopReason:"end_turn"});
  }
  reply({});
});
`;
type Block = { type: string; text?: string; _meta?: { adeContext?: boolean } };
function fixture(behavior = "recover", size = 0) {
  const home = newHome(),
    script = join(home, "portable.cjs"),
    log = join(home, "sent.jsonl");
  writeFileSync(script, adapter);
  const command = [process.execPath, script, log, behavior];
  seedIndex(home, [{ id: "t", cwd: home, title: "Portable", agent_session: "old", command, updated: 1 }]);
  const events: unknown[] = Array.from({ length: 100 }, (_, i) => [
    { type: "user", text: "Request " + i, attachments: [] },
    { type: "turn_start" },
    { type: "thought", text: "internal chain" },
    { type: "agent_text", text: "ł".repeat(1000) },
    { type: "turn_end", stop_reason: "end_turn" },
  ]).flat();
  events.push({ type: "agent_text", text: "Last progress" });
  if (size) events.push({ type: "usage", used: 1, size });
  seedSession(
    home,
    "t",
    events.map((event, seq) => ({ event, seq, at: seq + 1 })),
  );
  const sent = () =>
    existsSync(log)
      ? readFileSync(log, "utf8")
          .trim()
          .split("\n")
          .map((line) => JSON.parse(line) as { sessionId: string; prompt: Block[] })
      : [];
  return { home, sent, command };
}
const message = "Keep this request intact. " + "ą".repeat(600);
function verify(prompt: Block[], cap: number) {
  expect(prompt).toHaveLength(2);
  expect(prompt[0]._meta?.adeContext).toBe(true);
  const history = prompt[0].text!;
  expect(Buffer.byteLength(history)).toBeLessThanOrEqual(cap);
  expect(history).toContain("Request 0");
  expect(history).toContain("Last progress");
  expect(history).not.toContain("internal chain");
  expect(history).not.toContain(message);
  expect(prompt[1]).toEqual({ type: "text", text: message });
}
test("CMD-28: context overflow retries once in a fresh session without copying the current prompt into history", async ({
  launch,
}) => {
  const { home, sent } = fixture();
  const app = await launch(home);
  expect(await invoke(app.page, "send_prompt", { id: "t", text: message, attachments: [] })).toBe("end_turn");
  expect(sent().map((s) => s.sessionId)).toEqual(["old", "fresh"]);
  verify(sent()[1].prompt, 64000);
  expect(Buffer.byteLength(sent()[1].prompt[0].text!)).toBeGreaterThan(61800);
  await expect.poll(() => readIndex(home).findLast((row) => row.id === "t")?.agent_session).toBe("fresh");
  await app.quit();
  expect(readSession(home, "t").filter((row) => (row.event as { text?: string }).text === message)).toHaveLength(1);
});
test("CMD-28: restart through the command palette and a non-native fork both use the operator cap", async ({
  launch,
}) => {
  const { home, sent } = fixture();
  const app = await launch(home, { T3CODE_CONTEXT_HANDOFF_TOKEN_CAP: "1024" });
  const { page } = app;
  const field = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  await field.fill(message);
  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByPlaceholder("Search commands, projects, and threads...").fill("Restart agent session");
  await palette.getByRole("option", { name: "Restart agent session" }).click();
  await expect.poll(() => readIndex(home).findLast((row) => row.id === "t")?.agent_session).toBe("fresh");
  await expect(field).toHaveValue(message);
  await field.press("Enter");
  await expect(page.getByTestId("chat")).toContainText("Done on fresh");
  verify(sent()[0].prompt, 4096);
  const branch = (await invoke(page, "branch_fork", {
    request: { source: "t", id: "branch28", turns: 1000, summary: false },
  })) as { id: string };
  expect(await invoke(page, "send_prompt", { id: branch.id, text: "Follow-up", attachments: [] })).toBe("end_turn");
  const copy = sent().at(-1)!;
  expect(copy.sessionId).toBe("fresh");
  expect(copy.prompt[0]._meta?.adeContext).toBe(true);
  expect(Buffer.byteLength(copy.prompt[0].text!)).toBeLessThanOrEqual(4096);
  expect(copy.prompt.at(-1)?.text).toBe("Follow-up");
  await app.quit();
});
test("CMD-28: a request over the reported window keeps the unsent text and attachment", async ({ launch }) => {
  const { home, sent } = fixture("recover", 4096);
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  const field = chat.getByRole("textbox", { name: "Message" });
  await chat
    .locator('input[type="file"]')
    .setInputFiles({ name: "notes.md", mimeType: "text/markdown", buffer: Buffer.from("content") });
  const file = chat.locator('[data-slot="attachment"][data-state="done"]');
  await expect(file).toHaveCount(1);
  await field.fill("Read this");
  await field.press("Enter");
  await expect(chat).toContainText("remove an attachment");
  await expect(field).toHaveValue("Read this");
  await expect(file).toHaveCount(1);
  expect(sent()).toEqual([]);
  await app.quit();
});
for (const behavior of ["acted", "always"]) {
  test("CMD-28: overflow is bounded after " + behavior, async ({ launch }) => {
    const { home, sent } = fixture(behavior);
    const app = await launch(home);
    expect(await invoke(app.page, "send_prompt", { id: "t", text: message, attachments: [] })).toBe("error");
    expect(sent().map((row) => row.sessionId)).toEqual(behavior === "acted" ? ["old"] : ["old", "fresh"]);
    await app.quit();
  });
}
test("CMD-28: UTF-8 bytes alone cannot reject an intact prompt with an unknown window", async ({ launch }) => {
  const { home, sent } = fixture();
  const app = await launch(home);
  const text = "ą".repeat(65000);
  await invoke(app.page, "restart_provider", { id: "t" });
  expect(await invoke(app.page, "send_prompt", { id: "t", text, attachments: [] })).toBe("end_turn");
  expect(sent()).toEqual([{ sessionId: "fresh", prompt: [{ type: "text", text }] }]);
  await app.quit();
});
