import { mkdirSync, writeFileSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

test.skip(process.platform === "win32", "the fake Claude ACP uses a POSIX launcher");
function setup() {
  const home = newHome(),
    bin = join(home, "bin"),
    driver = join(home, "driver.cjs"),
    log = join(home, "wire.jsonl");
  mkdirSync(bin);
  writeFileSync(log, "");
  writeFileSync(
    join(bin, "claude-agent-acp"),
    '#!/bin/sh\nexec "' + process.execPath + '" "' + driver + '" "' + log + '"\n',
    { mode: 0o755 },
  );
  writeFileSync(
    driver,
    String.raw`
const fs=require("node:fs"),path=require("node:path"), log=process.argv[2];
const sessionId=path.basename(process.cwd());
const configOptions=[{id:"mode",name:"Mode",category:"mode",type:"select",currentValue:"plan",options:[{value:"plan",name:"Plan"}]}];
const send=msg=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...msg})+"\n");
let turn;
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params,result}=JSON.parse(line);
  if(id===undefined)return;
  if(method==="initialize")return send({id,result:{protocolVersion:1,agentCapabilities:{},_meta:{steering:{supported:true}}}});
  if(method==="session/new")return send({id,result:{sessionId,configOptions}});
  if(method==="session/set_config_option")return send({id,result:{configOptions}});
  if(method==="session/prompt"){
    if(params.prompt[0].text==="ready")return send({id,result:{stopReason:"end_turn"}});
    turn=id;
    const toolCall={toolCallId:"tool-1",kind:"edit",title:"Edit guide",status:"pending",_meta:{claudeCode:{toolName:"Write"}}};
    send({method:"session/update",params:{sessionId,update:{sessionUpdate:"tool_call",...toolCall}}});
    return send({id:"approval",method:"session/request_permission",params:{sessionId,toolCall,options:[{optionId:"allow",name:"Allow",kind:"allow_once"},{optionId:"reject",name:"Reject",kind:"reject_once"}]}});
  }
  if(method==="_session/steering"){
    fs.appendFileSync(log,JSON.stringify({sessionId,params})+"\n");
    return send({id,result:{outcome:"injected"}});
  }
  if(id==="approval"){
    fs.appendFileSync(log,JSON.stringify({sessionId,result})+"\n");
    return send({id:turn,result:{stopReason:"end_turn"}});
  }
  send({id,result:{}});
});`,
  );
  seedIndex(
    home,
    ["parent", "child"].map((id, index) => {
      const cwd = join(home, id);
      mkdirSync(cwd);
      return {
        id,
        title: id === "parent" ? "Lead" : "Verifier",
        cwd,
        parent: index ? "parent" : "",
        ...(index ? { max_mode: "plan" } : {}),
        updated: 8 - index,
        command: ["claude-agent-acp"],
      };
    }),
  );
  return {
    home,
    env: { PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin" },
    wire: () =>
      readFileSync(log, "utf8")
        .trim()
        .split("\n")
        .filter(Boolean)
        .map((row) => JSON.parse(row)),
  };
}

test("CHAT-41: only non-empty Claude feedback rejects, on the owning session and without a new turn", async ({
  launch,
}) => {
  const { home, env, wire } = setup();
  const { page, quit } = await launch(home, env);
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "parent");
    // A child runs only within the mode its parent confirmed.
    await invoke(page, "send_prompt", { id: "parent", text: "ready", attachments: [] });
    for (const [index, [id, name]] of [
      ["child", "Verifier"],
      ["parent", "Lead"],
    ].entries()) {
      const turn = invoke(page, "send_prompt", { id, text: "Inspect", attachments: [] });
      void turn.catch(() => {});
      const field = page.getByRole("textbox", { name: "Feedback for " + name });
      await expect(field).toBeVisible();
      await field.fill("   ");
      await field.press("Enter");
      await expect(page.getByRole("button", { name: "Decline with feedback" })).toBeDisabled();
      expect(wire()).toHaveLength(2 * index);
      const text = "Use a preview instead " + index;
      await field.fill(text);
      if (index === 0) await field.press("Enter");
      else await page.getByRole("button", { name: "Decline with feedback" }).click();
      await expect(field).toHaveCount(0);
      await turn;
      expect(wire().slice(2 * index)).toEqual([
        {
          sessionId: id,
          params: {
            sessionId: id,
            prompt: [{ type: "text", text }],
            _meta: { steering: { idleBehavior: "promptRequired" } },
          },
        },
        { sessionId: id, result: { outcome: { outcome: "selected", optionId: "reject" } } },
      ]);
    }
  } finally {
    await quit();
  }
});
