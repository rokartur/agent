import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test, type Launch } from "./app";

// Real stdio handshakes, with local providers that need neither credentials nor a model.
async function fixture(launch: Launch, name: string, version = "2.2.5") {
  const home = newHome(),
    log = join(home, "goals.jsonl"),
    program = join(home, name + ".cjs");
  writeFileSync(log, "");
  writeFileSync(
    program,
    String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
const threadId="orchard",sessionId="orchard";
let turn=0,goal=null,held;
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params}=JSON.parse(line);
 require("node:fs").appendFileSync(process.argv[2],JSON.stringify({method,params})+"\n");
 if(method==="initialize")return send({id,result:{userAgent:"ade/0.174.0",agentInfo:{name:"Agent",version:process.argv[3]},protocolVersion:1,agentCapabilities:{}}});
 if(method==="thread/start")return send({id,result:{thread:{id:threadId},model:"fixture"}});
 if(method==="model/list")return send({id,result:{data:[],nextCursor:null}});
 if(method==="thread/goal/get"){
   if(process.argv[3]==="off")return send({id,error:{code:-32601,message:"Method not found"}});
   return send({id,result:{goal}});
 }
 if(method==="thread/goal/set"){
   goal={...goal,...params};
   return send({id,result:{goal}});
 }
 if(method==="thread/goal/clear"){const cleared=!!goal;goal=null;return send({id,result:{cleared}});}
 if(method==="turn/start"){
  const item={id:"t"+(++turn),status:"inProgress"};
  send({id,result:{turn:item}});
  send({method:"item/agentMessage/delta",params:{threadId,turnId:item.id,delta:"Reply "+turn}});
  return;
 }
 if(method==="turn/interrupt"){
  send({id,result:{}});
  return send({method:"turn/completed",params:{threadId,turn:{id:params.turnId,status:"interrupted"}}});
 }
 if(method==="session/new"){
    send({id,result:{sessionId}});
    return send({method:"session/update",params:{sessionId,update:{sessionUpdate:"available_commands_update",availableCommands:[{name:"goal",description:"Manage goals"}]}}});
 }
 if(method==="session/prompt"){
   turn++;
   send({method:"session/update",params:{sessionId,update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Reply "+turn}}}});
   if(params.prompt[0]?.text==="/goal Begin" ||params.prompt[0]?.text==="Ordinary") held=id;
   else send({id,result:{stopReason:"end_turn"}});
   return;
 }
 if(method==="session/cancel" && held){send({id:held,result:{stopReason:"cancelled"}});held=undefined;return;}
 if(id!==undefined)send({id,result:{}});
});`,
  );
  const command = [process.execPath, program, log, version, ...(name === "codex" ? ["app-server"] : [])];
  seedIndex(home, [{ id: "goal", title: "Goals", cwd: home, command, updated: 1 }]);
  const app = await launch(home);
  const page = app.page;
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  const calls = () =>
    readFileSync(log, "utf8")
      .trim()
      .split("\n")
      .filter(Boolean)
      .map(
        (line) =>
          JSON.parse(line) as {
            method: string;
            params?: { status?: string; objective?: string; prompt?: { text: string }[] };
          },
      );
  const count = (method: string) => calls().filter((x) => x.method === method).length;
  const submit = async (message: string, key = "Enter") => {
    await draft.fill(message);
    await draft.press(key);
  };
  const reply = async (n: number) =>
    await expect(page.getByTestId("chat").getByText("Reply " + n, { exact: true })).toBeVisible();
  return { ...app, draft, submit, reply, calls, count };
}

test("CMD-47: Codex sets a paused goal, starts, activates, pauses, resumes and clears without interrupting unrelated work", async ({
  launch,
}) => {
  const { page, submit, reply, calls, count, quit } = await fixture(launch, "codex");
  try {
    await submit("Ordinary");
    await reply(1);
    await submit("/goal Begin");
    await reply(2);
    await expect
      .poll(() =>
        calls()
          .filter((x) => x.method === "thread/goal/set")
          .map((x) => x.params?.status),
      )
      .toEqual(["paused", "active"]);
    expect(count("turn/interrupt")).toBe(1);
    await submit("/goal  ");
    await expect(page.getByText("Goal (active): Begin", { exact: true })).toBeVisible();
    await submit("/goal pause ");
    await expect.poll(() => count("turn/interrupt")).toBe(2);
    await expect(page.getByText("Goal paused.", { exact: true })).toBeVisible();
    await submit("/goal resume ");
    await reply(3);
    await submit("/goal pause ");
    await expect.poll(() => count("turn/interrupt")).toBe(3);
    await submit("Ordinary");
    await reply(4);
    await submit("/goal clear ");
    await expect(page.getByText("Goal cleared.", { exact: true })).toBeVisible();
    expect(count("turn/interrupt")).toBe(3);
    await submit("/goal New", "Alt+Enter");
    await expect(page.getByText("/goal New", { exact: true }).first()).toBeVisible();
    expect(count("turn/interrupt")).toBe(3);
    expect(count("turn/start")).toBe(4);
  } finally {
    await quit();
  }
});

test("CMD-47: disabled Codex goals preserve a running turn and the draft", async ({ launch }) => {
  const { page, submit, reply, draft, count, quit } = await fixture(launch, "codex", "off");
  try {
    await submit("Ordinary");
    await reply(1);
    await submit("/goal Begin");
    await expect(page.getByText(/This Codex server does not support goals/).first()).toBeVisible();
    expect(count("turn/interrupt")).toBe(0);
    await expect(draft).toHaveValue("/goal Begin");
  } finally {
    await quit();
  }
});

for (const name of ["claude-agent-acp", "opencode", "antigravity"]) {
  test("CMD-47: " + name + " receives native commands only when advertised", async ({ launch }) => {
    const { submit, reply, count, calls, quit } = await fixture(launch, name);
    try {
      await submit("Ordinary");
      await reply(1);
      await submit("/goal Begin");
      await reply(2);
      await submit("/goal pause ");
      await reply(3);
      await submit("/goal resume ");
      await reply(4);
      await submit("/goal clear ");
      await reply(5);
      expect(count("session/cancel")).toBe(2);
      expect(
        calls()
          .filter((x) => x.method === "session/prompt")
          .map((x) => x.params?.prompt?.[0]?.text.trim()),
      ).toEqual(["Ordinary", "/goal Begin", "/goal pause", "/goal resume", "/goal clear"]);
    } finally {
      await quit();
    }
  });
}

test("CMD-47: local Codex controls reject malformed requests and no-goal resume, then preserve the goal on cancellation", async ({
  launch,
}) => {
  const { page, reply, count, quit } = await fixture(launch, "codex");
  const act = (action: string, objective = "") => invoke(page, "codex_goal", { id: "goal", action, objective });
  try {
    await expect(act("status")).resolves.toBe("No goal is set.");
    await expect(act("resume")).rejects.toThrow("No goal is set.");
    await expect(act("set", "x".repeat(4001))).rejects.toThrow("4,000");
    expect(count("turn/start")).toBe(0);
    const turn = act("set", "Review the orchard");
    await reply(1);
    await expect.poll(() => act("status")).toBe("Goal (active): Review the orchard");
    await invoke(page, "cancel_turn", { id: "goal" });
    await expect(turn).resolves.toBe("cancelled");
    await expect(act("status")).resolves.toBe("Goal (paused): Review the orchard");
    await expect(act("clear")).resolves.toBe("Goal cleared.");
    await expect(act("status")).resolves.toBe("No goal is set.");
  } finally {
    await quit();
  }
});
