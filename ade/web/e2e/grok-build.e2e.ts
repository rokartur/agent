import { withOnePassword } from "./op-fixture";
import { mkdirSync, symlinkSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readSession, seedIndex, seedSession, test, type Launch } from "./app";

test.skip(process.platform === "win32", "The isolated PATH and browser terminal fixture use POSIX.");
async function setup(launch: Launch) {
  const home = newHome(),
    root = join(home, ".agents", "app"),
    sdk = join(root, "grok-build-sdk", "1.5.5", "node_modules", "@cursor", "sdk"),
    log = join(sdk, "calls.jsonl");
  const bin = join(home, "bin");
  mkdirSync(bin, { recursive: true });
  symlinkSync(process.execPath, join(bin, "node"));
  mkdirSync(sdk, { recursive: true });
  writeFileSync(log, "");
  writeFileSync(
    join(sdk, "package.json"),
    JSON.stringify({ name: "@cursor/sdk", version: "1.5.5", type: "module", exports: "./fixture.mjs" }),
  );
  writeFileSync(
    join(sdk, "fixture.mjs"),
    String.raw`
import {appendFileSync} from "node:fs";
import {join} from "node:path";
const record=(entry)=>appendFileSync(join(import.meta.dirname,"calls.jsonl"),JSON.stringify(entry)+"\n");
export class FileCredentialStore{
 constructor(file){this.file=file;}
 async load(){record({loaded:this.file});return{apiKey:"fixture"};}
 async clear(){record({logout:this.file});}
}
export class JsonlLocalAgentStore{
 constructor(file){
  this.file=file;
  this.agents={get:async({agentId})=>({agentId,status:"idle",latestCheckpoint:{rootBlobId:"newer"}}),update:async({agent})=>record({restored:agent.latestCheckpoint.rootBlobId})};
  this.runs={get:async({agentId,runId})=>({agentId,runId,status:"finished",latestCheckpointRef:{schemaVersion:1,rootBlobId:"checkpoint-"+runId}})};
  this.checkpoints={get:async({blobId})=>blobId==="checkpoint-first"?new Uint8Array([1]):null};
 }
}
export const Cursor={models:{list:async ({apiKey})=>{if(apiKey!=="fixture")throw Error();return [{id:"auto",displayName:"Automatic"}];}},auth:{login:async({store})=>record({login:store.file})}};
export const Agent={create:async opts=>make("s1",opts,false),resume:async(id,opts)=>make(id,opts,true)};
function make(id,opts,resumed){
 if(process.env.CURSOR_API_KEY||opts.apiKey!=="fixture")throw Error();
 const path=opts.local.store.file;
 record({path,resumed,project:opts.local.settingSources.includes("project"),sandbox:opts.local.sandboxOptions.enabled,review:opts.local.autoReview,tools:opts.tools});
 return {agentId:id,close(){},async send({text}){
 let done; const held = new Promise(r=>done=r);
 return {id:text==="First"?"first":"later",async *stream(){
 yield {type:"thinking",text:"Thinking"};
 if(text==="Task"){
 yield {type:"tool_call",call_id:"review",name:"task",status:"running",args:{description:"Read notes",secret:"private-marker"}};
 yield {type:"task",text:"Review in progress"};
 yield {type:"tool_call",call_id:"review",name:"task",status:"completed",result:{success:{conversationSteps:[{type:"assistantMessage",message:{text:"Checked notes"}},{type:"tool",text:"private-marker"}],resultSuffix:"Finished"}}};
 }
 yield {type:"assistant",message:{content:[{type:"text",text:"Fixture complete"}]}};
 record({path,hold:text==="Hold",prior:text.includes("Prior note"),followup:text.endsWith("Follow-up")});
 if(text==="Hold")await held;
 },async wait(){return {status:"finished"};},async cancel(){done();},async steer(v){record({steer:v});done();return "complete_delivered";}};
 }};
}
`,
  );
  const accounts = ["red", "blue"];
  seedIndex(home, [
    { id: "sample", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 5 },
    ...accounts.map((account, i) => ({
      id: account,
      title: account,
      cwd: home,
      command: ["ade-grok", "acp"],
      account,
      updated: i + 1,
    })),
    { id: "old", title: "Legacy", cwd: home, command: ["grok", "acp"], agent_session: "prior", updated: 0 },
  ]);
  seedSession(home, "old", [{ seq: 0, at: 1, event: { type: "user", text: "Prior note", attachments: [] } }]);
  writeFileSync(join(root, "settings.json"), JSON.stringify({ agents: { "Grok Build": { accounts } } }));
  const app = await launch(
    home,
    {
      PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin",
      CURSOR_API_KEY: "fake-ambient",
    },
    { inheritEnv: false },
  );
  const send = (id: string, text: string) => invoke(app.page, "send_prompt", { id, text, attachments: [] });
  return {
    home,
    app,
    send,
    calls: () =>
      readFileSync(log, "utf8")
        .split("\n")
        .filter(Boolean)
        .map((row) => JSON.parse(row)),
    profile: (account: string) => join(root, "accounts", "Grok Build", account),
  };
}
test("AGT-13: browser authentication and references are per instance", async ({ launch }) => {
  const { app, calls, profile } = await setup(launch);
  const { page } = app;
  try {
    const key = (account: string, value?: string) => invoke(page, "provider_grok_key", { account, value });
    await expect(key("red", "not-a-reference")).rejects.toThrow(/reference/);
    expect(await key("red", "op://fixture/entry/key")).toBe(true);
    expect(await key("blue")).toBe(false);
    expect(await key("red", "")).toBe(false);
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="cursor"]').click();
    const view = page.getByRole("region", { name: "Providers", exact: true });
    await expect(view.getByRole("textbox", { name: "CURSOR_API_KEY reference", exact: true })).toHaveCount(1);
    for (const [button, event] of [
      ["Sign in", "login"],
      ["Sign out", "logout"],
    ] as const) {
      await view.getByRole("button", { name: button, exact: true }).click();
      await expect.poll(calls).toContainEqual({ [event]: join(profile(".default"), "login.json") });
      await view.getByRole("button", { name: "Done", exact: true }).click();
    }
  } finally {
    await app.quit();
  }
});
test("AGT-13: changing a credential interrupts only its active instance and preserves history", async ({ launch }) => {
  const { home, app, send, calls, profile } = await setup(launch);
  const { page } = app;
  try {
    const pending = send("red", "Hold").catch(() => "cancelled");
    await expect
      .poll(calls)
      .toContainEqual(expect.objectContaining({ path: join(profile("red"), "sessions"), hold: true }));
    expect(await send("blue", "Hello")).toBe("end_turn");
    await invoke(page, "provider_auth_command", { id: "cursor", account: "red", action: "logout", method: null });
    expect(await pending).not.toBe("end_turn");
    expect(JSON.stringify(readSession(home, "red"))).toContain("Hold");
    expect(await send("blue", "Again")).toBe("end_turn");
    expect(calls().filter((row) => row.loaded === join(profile("blue"), "login.json"))).toHaveLength(1);
  } finally {
    await app.quit();
  }
});
test("AGT-13 + AGT-14: legacy history survives a portable switch and fork", async ({ launch }) => {
  const { home, app, calls, send } = await setup(launch);
  const { page } = app;
  try {
    await invoke(page, "switch_agent", { id: "old", command: ["ade-grok", "acp"] });
    expect(await send("old", "Continue")).toBe("end_turn");
    expect(calls()).toContainEqual(expect.objectContaining({ prior: true }));
    expect(JSON.stringify(readSession(home, "old"))).toContain("Prior note");
    const branch = (await invoke(page, "branch_fork", {
      request: { source: "old", id: "fork13", turns: 1000, summary: false },
    })) as { id: string };
    expect(await send(branch.id, "Follow-up")).toBe("end_turn");
    expect(calls()).toContainEqual(expect.objectContaining({ prior: true, followup: true }));
  } finally {
    await app.quit();
  }
});
test("AGT-14: local streams, steering, task output and project settings policy", async ({ launch }) => {
  const { home, app, calls, send } = await setup(launch);
  const { page } = app;
  try {
    const mode = (current: string, value: string, confirmed = false) =>
      invoke(page, "set_option", { id: "red", option: { id: "mode", category: "mode", current }, value, confirmed });
    expect(await send("red", "Start")).toBe("end_turn");
    expect(calls()).toContainEqual(
      expect.objectContaining({
        project: false,
        review: true,
        sandbox: true,
        tools: ["read", "grep", "glob", "ls", "readLints", "readTodos"],
      }),
    );
    await expect(mode("ask", "full-access")).rejects.toThrow(/Confirm/);
    await mode("ask", "auto");
    expect(calls().at(-1)).toMatchObject({ project: false, review: true, sandbox: true, resumed: true });
    expect(calls().at(-1)).not.toHaveProperty("tools");
    expect(await send("red", "Task")).toBe("end_turn");
    const records = JSON.stringify(readSession(home, "red"));
    expect(records).toContain("Review in progress");
    expect(records).toContain('"kind":"subagent"');
    expect(records).toContain("Read notes");
    expect(records).toContain("Checked notes");
    expect(records).toContain("Finished");
    expect(records).not.toContain("private-marker");
    await mode("auto", "full-access", true);
    expect(calls().at(-1)).toMatchObject({ project: true, review: false, sandbox: false, resumed: true });
    const pending = send("red", "Hold");
    await expect.poll(calls).toContainEqual(expect.objectContaining({ hold: true }));
    expect(await invoke(page, "claude_steer", { id: "red", text: "Correct" })).toBe(true);
    expect(await pending).toBe("end_turn");
    expect(calls()).toContainEqual({ steer: "Correct" });
  } finally {
    await app.quit();
  }
});
test("AGT-14: rewind restores the previous SDK checkpoint, then starts fresh at the first prompt", async ({
  launch,
}) => {
  const { app, calls, send } = await setup(launch);
  const { page } = app;
  try {
    const rewind = (nth: number, expected: string) =>
      invoke(page, "rewind_session", { id: "red", nth, expected, scope: "conversation" });
    expect(await send("red", "First")).toBe("end_turn");
    expect(await send("red", "Second")).toBe("end_turn");
    await expect(rewind(1, "Stale")).rejects.toThrow(/changed/);
    expect(await rewind(1, "Second")).toBe("Rewound the conversation");
    expect(await send("red", "Updated")).toBe("end_turn");
    expect(calls()).toContainEqual({ restored: "checkpoint-first" });
    expect(calls()).toContainEqual(expect.objectContaining({ resumed: true }));
    expect(await rewind(0, "First")).toBe("Rewound the conversation");
    expect(await send("red", "Restart")).toBe("end_turn");
    expect(calls().filter((row) => row.restored)).toHaveLength(1);
    expect(calls().filter((row) => row.resumed === false)).toHaveLength(2);
  } finally {
    await app.quit();
  }
});
test("AGT-13: a live account switch validates its target before stopping and hands off locally", async ({ launch }) => {
  const { home, app, calls, send, profile } = await setup(launch);
  const { page } = app;
  try {
    const change = (expected: string, account: string) =>
      invoke(page, "provider_grok_switch", { id: "red", expected, account });
    const held = send("red", "Hold").catch(() => "cancelled");
    await expect
      .poll(calls)
      .toContainEqual(expect.objectContaining({ path: join(profile("red"), "sessions"), hold: true }));
    await expect(change("red", "missing")).rejects.toThrow(/existing/);
    await expect(change("stale", "blue")).rejects.toThrow(/active local/);
    await change("red", "blue");
    expect(await held).not.toBe("end_turn");
    expect(await send("red", "Follow-up")).toBe("end_turn");
    expect(calls()).toContainEqual(
      expect.objectContaining({ path: join(profile("blue"), "sessions"), followup: true }),
    );
    expect(JSON.stringify(readSession(home, "red"))).toContain("Hold");
    expect(JSON.stringify(readSession(home, "red"))).toContain('"type":"handoff"');
  } finally {
    await app.quit();
  }
});

test("INT-09: Grok consumes an account reference through op without a browser login", async ({ launch }) => {
  const { home, app, calls, send, profile } = await setup(withOnePassword(launch, "fixture"));
  try {
    await invoke(app.page, "secret_provider", { request: { action: "save", mode: "desktop" } });
    await invoke(app.page, "provider_grok_key", { account: "red", value: "op://Work/Agent/field" });
    expect(await send("red", "Hello")).toBe("end_turn");
    expect(calls().filter((row) => row.loaded === join(profile("red"), "login.json"))).toHaveLength(0);
    expect(JSON.stringify(readSession(home, "red"))).not.toContain("op://");
    expect(await send("blue", "Hello")).toBe("end_turn");
    expect(calls().filter((row) => row.loaded === join(profile("blue"), "login.json"))).toHaveLength(1);
    await invoke(app.page, "secret_provider", { request: { action: "remove" } });
    expect(await invoke(app.page, "provider_grok_key", { account: "red" })).toBe(false);
  } finally {
    await app.quit();
  }
});
