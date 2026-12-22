import { mkdirSync, writeFileSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readSession, seedIndex, test, type Launch } from "./app";
test.skip(process.platform === "win32", "The temporary Kiro executable needs a POSIX shebang.");
async function setup(launch: Launch) {
  const home = newHome(),
    bin = join(home, "bin"),
    log = join(home, "calls.jsonl"),
    agents = join(home, ".kiro", "agents");
  mkdirSync(bin, { recursive: true });
  mkdirSync(agents, { recursive: true });
  writeFileSync(join(agents, "local.json"), JSON.stringify({ name: "local", model: "agent-model" }));
  writeFileSync(log, "");
  const cli = join(bin, "kiro-cli");
  writeFileSync(
    cli,
    "#!" +
      process.execPath +
      "\n" +
      String.raw`
const fs=require("node:fs"),path=require("node:path"),args=process.argv.slice(2);
const record=v=>fs.appendFileSync(path.join(process.env.HOME,"calls.jsonl"),JSON.stringify(v)+"\n");
const send=v=>console.log(JSON.stringify(v));
if(args[0]==="--version"){console.log("2.27.1");process.exit(0);}
if(args[0]==="whoami"){send({accountType:process.env.KIRO_API_KEY==="fake-test"?"ApiKey":"Builder"});process.exit(0)}
if(args[0]==="chat"){send({default_model:"auto",models:[{model_id:"auto"},{model_id:"session-model",model_name:"Session model"}]});process.exit(0)}
if(args.join(" ")!=="acp --agent-engine=v3 --auth-method=cli")process.exit(1);
const agent=JSON.parse(fs.readFileSync(path.join(process.env.HOME,".kiro","agents","local.json"),"utf8"));
let config={mode:"default",model:"auto",autopilot:"on",effortLevel:"low"},pending,seq=0,sessionId="root";
const rows=()=>({configOptions:Object.entries({mode:["default",agent.name],model:["auto","session-model",agent.model],autopilot:["on","off"],effortLevel:["low","high"]}).map(([id,values])=>({id,name:id,category:id==="mode"?"mode":"other",type:"select",currentValue:config[id],options:values.map(value=>({value,name:value}))}))});
const notify=update=>send({jsonrpc:"2.0",method:"session/update",params:{sessionId,update}});
function finish(){notify({sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Fixture complete"}});pending({stopReason:"end_turn"})}
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const p=JSON.parse(line),v=p.params;
 const reply=result=>send({jsonrpc:"2.0",id:p.id,result});
 if(!p.method){record({answer:p.result?.outcome?.optionId});return finish()}
 switch(p.method){
 case "initialize":return reply({protocolVersion:1,agentCapabilities:{_meta:{kiro:{extensionMethods:["_kiro/session/compact"]}},sessionCapabilities:{resume:{},close:{},fork:{_meta:{kiro:{messageId:true}}}}}});
 case "session/fork":record({fork:v.sessionId,at:v._meta.kiro.messageId});sessionId="fork";
 return reply({sessionId,...rows()});
 case "session/new":case "session/resume":return reply({sessionId,...rows()});
 case "session/set_config_option":
 config[v.configId]=v.value;
 if(v.configId==="mode")config.model=agent.model;
 record({set:v.configId,value:v.value});return reply(rows());
 case "_session/steer":record({steered:v.message});reply({queued:true,messageId:"s1"});return finish();
 case "_kiro/session/compact":record({compacted:sessionId});return reply({success:true});
 case "session/prompt":{
 pending=reply; const prompt=v.prompt[0].text;
 record({prompt,...config});
 notify({sessionUpdate:"session_info_update",_meta:{kiro:{kind:"user_message_id_assigned",userMessageId:"u"+(++seq)}}});
 if(prompt==="Hold")return;
 if(["Review","Always","Autopilot"].includes(prompt)){
 const options=[{kind:"allow_always",optionId:"always",name:"Always allow"},{kind:"reject_once",optionId:"reject",name:"Deny"}];
 if(prompt!=="Always")options.push({kind:"allow_once",optionId:"once",name:"Allow once"});
 return send({jsonrpc:"2.0",id:"review-"+seq,method:"session/request_permission",params:{sessionId,toolCall:{toolCallId:"file",title:"Review edits "+seq},options}});
 }
 return finish();
 }
 default:return reply({});
 }
});
`,
    { mode: 0o755 },
  );
  seedIndex(home, [
    { id: "home", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 4 },
    {
      id: "k",
      title: "Kiro",
      cwd: home,
      command: ["kiro-cli", "acp", "--agent-engine=v3", "--auth-method=cli"],
      updated: 2,
    },
  ]);
  const app = await launch(
      home,
      { PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin", KIRO_API_KEY: "fake-test" },
      { inheritEnv: false },
    ),
    page = app.page;
  const send = (text: string, id = "k") => invoke(page, "send_prompt", { id, text, attachments: [] });
  const calls = () =>
    readFileSync(log, "utf8")
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line));
  const set = (id: string, value: string, category = id, confirmed = false) =>
    invoke(page, "set_option", { id: "k", option: { id, category, current: "ask" }, value, confirmed });
  const answer = (request: string, optionId: string) =>
    invoke(page, "answer", { id: "k", request, answer: { outcome: { outcome: "selected", optionId } } });
  return { app, page, send, home, calls, set, answer, cli };
}
test("AGT-19 Kiro V3 custom agent, reasoning, session model and API key status", async ({ launch }) => {
  const { app, page, send, calls, set, cli } = await setup(launch);
  try {
    await invoke(page, "provider_save_profile", { id: "kiro", account: "", value: { binaryPath: cli } });
    const status = await invoke(page, "provider_status", { id: "kiro", account: "", refresh: true, loadModels: true });
    expect(status).toMatchObject({
      version: "2.27.1",
      auth: { method: "Kiro API key" },
      models: expect.arrayContaining([expect.objectContaining({ id: "session-model" })]),
    });
    expect(JSON.stringify(status)).not.toContain("fake-test");
    expect(await send("Hello")).toBe("end_turn");
    await set("model", "session-model");
    await set("mode", "local", "agent");
    await set("effortLevel", "high", "thought_level");
    await send("Continue");
    expect(calls()).toContainEqual({
      prompt: "Continue",
      mode: "local",
      model: "session-model",
      autopilot: "off",
      effortLevel: "high",
    });
  } finally {
    await app.quit();
  }
});
test("AGT-20 Kiro supervised review prefers one-time, autopilot still refuses permanent grants", async ({ launch }) => {
  const { app, home, send, answer, set, calls } = await setup(launch);
  const review = (id: number) =>
    JSON.stringify(readSession(home, "k").find((r) => JSON.stringify(r).includes("Review edits " + id)) ?? {});
  try {
    await send("Hello");
    const pending = send("Review");
    await expect.poll(() => review(2)).toContain("Allow once");
    expect(review(2)).not.toContain("Always allow");
    await answer("review-2", "reject");
    await pending;
    await expect(set("ade.kiro.mode", "full-access", "mode")).rejects.toThrow(/Confirm/);
    await set("ade.kiro.mode", "full-access", "mode", true);
    await send("Autopilot");
    expect(calls()).toContainEqual({ answer: "once" });
    const always = send("Always");
    await expect.poll(() => review(4)).toContain("Always allow");
    await answer("review-4", "reject");
    await always;
    expect(calls()).not.toContainEqual({ answer: "always" });
  } finally {
    await app.quit();
  }
});
test("AGT-20 Kiro message fork, queued steering and native compact", async ({ launch }) => {
  const { app, page, send, calls } = await setup(launch);
  try {
    await send("First");
    const hold = send("Hold");
    await expect.poll(calls).toContainEqual(expect.objectContaining({ prompt: "Hold" }));
    expect(await invoke(page, "claude_steer", { id: "k", text: "Correction" })).toBe(true);
    expect(await hold).toBe("end_turn");
    expect(calls()).toContainEqual({ steered: "Correction" });
    const branch = (await invoke(page, "branch_fork", {
      request: { source: "k", id: "child20", turns: 1, expected: "First", summary: false },
    })) as { id: string };
    expect(await send("Child", branch.id)).toBe("end_turn");
    expect(calls()).toContainEqual({ fork: "root", at: "u1" });
    await send("/compact");
    expect(calls()).toContainEqual({ compacted: "root" });
    expect(calls()).not.toContainEqual(expect.objectContaining({ prompt: "/compact" }));
  } finally {
    await app.quit();
  }
});
for (const mode of ["auto", "accept-edits"])
  test("AGT-20 Kiro starts supervised when defaults specify " + mode, async ({ launch }) => {
    const { app, page, send, calls } = await setup(launch);
    try {
      await invoke(page, "provider_save_agent_defaults", { id: "kiro", value: { mode } });
      expect(await send("Check default")).toBe("end_turn");
      expect(calls()).toContainEqual(expect.objectContaining({ prompt: "Check default", autopilot: "off" }));
      expect(calls()).not.toContainEqual({ set: "autopilot", value: "on" });
    } finally {
      await app.quit();
    }
  });
