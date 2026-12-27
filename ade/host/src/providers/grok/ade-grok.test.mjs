import { test } from "node:test";
import { strict as assert } from "node:assert";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

test(
  "Grok Build keeps Windows restricted, isolates MCP settings and renders task messages only",
  { timeout: 10000 },
  async (t) => {
    const dir = mkdtempSync(join(tmpdir(), "ade-grok-contract-"));
    t.after(() => rmSync(dir, { recursive: true, force: true }));
    const sdk = join(dir, "node_modules", "@cursor", "sdk");
    mkdirSync(sdk, { recursive: true });
    writeFileSync(
      join(sdk, "package.json"),
      JSON.stringify({ name: "@cursor/sdk", version: "1.5.5", type: "module", exports: "./sdk.mjs" }),
    );
    writeFileSync(
      join(sdk, "sdk.mjs"),
      `
 import assert from "node:assert/strict";
 export class FileCredentialStore{async load(){return{apiKey:"isolated-fixture"}}}
 export class JsonlLocalAgentStore{}
 export const Cursor={models:{list:async()=>[]}};
 function agent(options,full){
   assert.equal(options.local.sandboxOptions.enabled,false);
   assert.equal(options.local.autoReview,!full);
   assert.equal(options.local.settingSources.includes("project"),full);
   assert(options.local.settingSources.includes("user"));
   assert(options.local.settingSources.includes("plugins"));
   assert.equal(options.mcpServers.orchard.command,"sample-not-executed");
   assert.equal(options.mcpServers.citrus.headers.Accept,"text/plain");
   return {agentId:"isolated",close(){},async send(){return{
     async *stream(){
       yield {type:"tool_call",call_id:"t",name:"task",status:"running",args:{description:"Read notes",unused:"private-marker"}};
       yield {type:"tool_call",call_id:"t",name:"task",status:"completed",result:{success:{conversationSteps:[{type:"assistantMessage",message:{text:"Checked notes"}},{type:"tool",text:"private-marker"}],resultSuffix:"Finished"}}};
     },async wait(){return {status:"finished"};}
   };}};
 }
 export const Agent={create:async opts=>agent(opts,false),resume:async(id,opts)=>agent(opts,true)};
 `,
    );
    copyFileSync(new URL("./ade-grok.mjs", import.meta.url), join(dir, "ade-grok.mjs"));
    // Only the child sees the platform stub. No platform SDK or actual credentials are loaded.
    writeFileSync(
      join(dir, "fixture.mjs"),
      'Object.defineProperty(process,"platform",{value:"win32"});await import("./ade-grok.mjs");',
    );
    const child = spawn(process.execPath, ["fixture.mjs", "acp", dir], { cwd: dir, env: { HOME: dir } });
    t.after(() => child.kill());
    const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    let id = 0;
    const updates = [];
    async function request(method, params = {}) {
      child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id: ++id, method, params }) + "\n");
      for (;;) {
        const { value, done } = await lines.next();
        assert(!done, "bridge stopped before replying");
        assert(!value.includes("private-marker"));
        const packet = JSON.parse(value);
        if (packet.id === id) return packet;
        updates.push(packet.params.update);
      }
    }
    const sessionId = "isolated";
    const opened = await request("session/new", {
      cwd: dir,
      mcpServers: [
        { name: "orchard", command: "sample-not-executed" },
        {
          name: "citrus",
          type: "http",
          url: "https://example.invalid",
          headers: [{ name: "Accept", value: "text/plain" }],
        },
      ],
    });
    assert.equal(opened.result.sessionId, sessionId);
    assert(!opened.result.configOptions[0].options.some(({ value }) => value === "accept-edits"));
    const mode = (value) => request("session/set_config_option", { sessionId, configId: "mode", value });
    assert((await mode("accept-edits")).error);
    assert.equal((await mode("full-access")).result.configOptions[0].currentValue, "full-access");
    const turn = await request("session/prompt", { sessionId, prompt: [{ type: "text", text: "Review" }] });
    assert.equal(turn.result.stopReason, "end_turn");
    assert.equal(updates[0].kind, "subagent");
    assert.equal(updates[0].title, "Read notes");
    assert.deepEqual(updates[1].rawOutput.grokTaskMessages, ["Checked notes", "Finished"]);
    child.stdin.end();
  },
);
