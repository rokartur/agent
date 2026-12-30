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
