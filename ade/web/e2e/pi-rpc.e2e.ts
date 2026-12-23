import { existsSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readSession, seedIndex, test, type Launch } from "./app";

test.skip(process.platform === "win32", "The temporary Pi executable needs a POSIX shebang.");
async function setup(launch: Launch) {
  const home = newHome(),
    bin = join(home, "bin"),
    log = join(home, "calls.jsonl");
  mkdirSync(bin, { recursive: true });
  symlinkSync(process.execPath, join(bin, "node"));
  writeFileSync(log, "");
  writeFileSync(
    join(bin, "pi"),
    "#!" +
      process.execPath +
      "\n" +
      String.raw`
const fs=require("node:fs"),path=require("node:path"),args=process.argv.slice(2);
if(args[0]==="--version"){console.log("0.84.3");process.exit(0);}
if(args[0]!=="--mode"||args[1]!=="rpc"||!args.includes("--extension"))process.exit(1);
const record=v=>fs.appendFileSync(path.join(process.env.HOME,"calls.jsonl"),JSON.stringify(v)+"\n");
const dir=path.join(process.env.HOME,".pi","agent","sessions");
fs.mkdirSync(dir,{recursive:true});
let sessionFile=args.includes("--session")?args[args.indexOf("--session")+1]:path.join(dir,process.pid+".jsonl");
const forked=args.includes("--fork");
const original=forked?args[args.indexOf("--fork")+1]:sessionFile;
let entries=fs.existsSync(original)?JSON.parse(fs.readFileSync(original,"utf8")):[];
function save(){fs.writeFileSync(sessionFile,JSON.stringify(entries))}
function append(role,text){entries.push({id:role+entries.length,parentId:entries.at(-1)?.id??null,type:"message",message:{role,text}});save()}
save();
const send=v=>console.log(JSON.stringify(v));
const ui=(method,v)=>send({type:"extension_ui_request",method,...v});
const models=[{provider:"mock",id:"sample",name:"Sample",reasoning:true,thinkingLevelMap:{max:"max",minimal:null},serviceTiers:[{id:"fast",name:"Fast"}]},{provider:"another",id:"claude-opus-5-5",api:"anthropic-messages"}];
let model=models[0],thinkingLevel="low",next,confirm;
const hooks={},ctx={ui:{setStatus:(statusKey,statusText)=>ui("setStatus",{statusKey,statusText}),confirm:(title,message)=>new Promise(resolve=>{confirm=resolve;ui("confirm",{id:"guard",title,message})})},get model(){return model}};
const finish=()=>{send({type:"message_update",assistantMessageEvent:{type:"text_delta",delta:"Fixture complete"}});send({type:"agent_end"})};
(async()=>{
const ext=await import(args[args.indexOf("--extension")+1]);
ext.default({on:(name,fn)=>{hooks[name]=fn}});
hooks.session_start({},ctx);
record({resumed:args.includes("--session"),noApproval:args.includes("--no-approve")});
require("node:readline").createInterface({input:process.stdin}).on("line",async line=>{
 const v=JSON.parse(line);
 if(v.type==="extension_ui_response"){
 record(v);if(v.id==="guard")confirm(v.confirmed);else next();return;
 }
 const reply=(data,success=true)=>send({type:"response",id:v.id,command:v.type,success,data});
 switch(v.type){
 case "get_entries":return reply({entries,leafId:entries.at(-1)?.id??null});
 case "fork":{
 const idx=entries.findIndex(e=>e.id===v.entryId);
 if(idx<0)return reply({},false);
 entries=entries.slice(0,idx);sessionFile=path.join(dir,"cut-"+process.pid+".jsonl");save();
 record({fork:forked,kept:entries.map(e=>e.message.text)});
 return reply({cancelled:false});
 }
 case "get_state":return reply({model,thinkingLevel,sessionFile});
 case "get_available_models":return reply({models},!fs.existsSync(path.join(process.env.HOME,"empty")));
 case "set_model":model=models.find(m=>m.id===v.modelId);return reply({});
 case "set_thinking_level":thinkingLevel=v.level;return reply({});
 case "prompt":{
 record({received:v.message,prior:entries.map(e=>e.message.text)});
 append("user",v.message);append("assistant","Fixture complete");
 reply({});record({id:model.id,thinkingLevel,body:hooks.before_provider_request({payload:{}},ctx)||{}});
 if(v.message==="Dialog"){
 ui("notify",{message:"Pi notice"});
 send({type:"tool_execution_start",toolCallId:"sub",toolName:"subagent",args:{}});
 send({type:"tool_execution_end",toolCallId:"sub",result:{content:[{type:"text",text:"Child result"}]}});
 const questions=["select","confirm","input","editor"];
 next=()=>{const method=questions.shift();if(!method)return finish();ui(method,{id:method,title:"Pi "+method,options:["First","Second"]})};
 return next();
 }
 if(v.message==="Guard"){
 const result=await hooks.tool_call({toolName:"bash",input:{command:"fixture only"}},ctx);
 record({blocked:result?.block===true});
 }
 return finish();
 }
 default:return reply({});
 }
});
})();
`,
    { mode: 0o755 },
  );
  seedIndex(home, [
    { id: "home", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 4 },
    { id: "p", title: "Pi", cwd: home, command: ["pi", "--mode", "rpc"], updated: 2 },
  ]);
  const open = () => launch(home, { PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin" }, { inheritEnv: false });
  const app = await open(),
    page = app.page;
  const send = (text: string) => invoke(page, "send_prompt", { id: "p", text, attachments: [] });
  const calls = () =>
    readFileSync(log, "utf8")
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line));
  const set = (id: string, value: string, category = id) =>
    invoke(page, "set_option", { id: "p", option: { id, category }, value });
  const answer = (request: string, value: string | boolean) =>
    invoke(page, "answer", { id: "p", request, answer: { action: "accept", content: { value } } });
  return { app, page, send, home, calls, set, answer, open };
}
test("AGT-17 Pi profile validation, fallback, model-specific tiers and thinking", async ({ launch }) => {
  const { app, page, calls, send, set, home } = await setup(launch);
  try {
    const save = (launchArgs: string[]) =>
      invoke(page, "provider_save_profile", { id: "pi", account: "", value: { launchArgs } });
    await expect(save(["--provider", "mock"])).rejects.toThrow(/--model/);
    await expect(save(["--mode", "json"])).rejects.toThrow();
    await save(["--provider", "mock", "--model", "sample", "--no-approve"]);
    const status = () => invoke(page, "provider_status", { id: "pi", account: "", refresh: true, loadModels: true });
    expect(await status()).toMatchObject({
      version: "0.84.3",
      models: expect.arrayContaining([expect.objectContaining({ id: "mock/sample" })]),
    });
    writeFileSync(join(home, "empty"), "");
    expect(await status()).toMatchObject({ models: [expect.objectContaining({ name: "Pi default" })] });
    const { unlinkSync } = await import("node:fs");
    unlinkSync(join(home, "empty"));
    expect(await send("Hello")).toBe("end_turn");
    await set("thinking", "max", "thought_level");
    await set("serviceTier", "fast", "other");
    await send("Fast");
    expect(calls()).toContainEqual({ id: "sample", thinkingLevel: "max", body: { service_tier: "fast" } });
    await set("model", "another/claude-opus-5-5");
    await set("serviceTier", "fast", "other");
    await send("Anthropic");
    expect(calls()).toContainEqual(expect.objectContaining({ id: "claude-opus-5-5", body: { speed: "fast" } }));
    expect(calls()).toContainEqual({ resumed: false, noApproval: true });
  } finally {
    await app.quit();
  }
});
test("AGT-18 Pi extension dialogs, activity, read-only subagent and refusal", async ({ launch }) => {
  const { app, send, calls, answer, home } = await setup(launch);
  const history = () => (existsSync(join(home, ".agents", "app", "sessions", "p.log")) ? readSession(home, "p") : []);
  try {
    const task = send("Dialog");
    for (const [method, value] of [
      ["select", "Second"],
      ["confirm", true],
      ["input", "Reply"],
      ["editor", "Edited"],
    ] as const) {
      await expect.poll(() => JSON.stringify(history())).toContain("Pi " + method);
      const question = history().find((e) => JSON.stringify(e).includes("Pi " + method))!;
      const request = JSON.stringify(question).match(/pi-\d+/)?.[0];
      if (!request) throw Error("Missing Pi request");
      await answer(request, value);
    }
    expect(await task).toBe("end_turn");
    expect(JSON.stringify(history())).toContain("Pi notice");
    expect(JSON.stringify(history())).toContain("Child result");
    expect(calls()).toContainEqual(expect.objectContaining({ id: "editor", value: "Edited" }));
    const guard = send("Guard");
    await expect.poll(() => JSON.stringify(history())).toContain("Allow Pi to run bash?");
    const request = JSON.stringify(history().find((e) => JSON.stringify(e).includes("Allow Pi to run bash?"))).match(
      /pi-\d+/,
    )?.[0];
    if (!request) throw Error("Missing Pi approval");
    await answer(request, false);
    await guard;
    expect(calls()).toContainEqual({ blocked: true });
  } finally {
    await app.quit();
  }
});
test("AGT-18 Pi native resume, fork before a later turn and rewind without touching the parent", async ({ launch }) => {
  const { app, send, calls, open } = await setup(launch);
  try {
    expect(await send("First")).toBe("end_turn");
  } finally {
    await app.quit();
  }
  const reopened = await open();
  const { page } = reopened;
  const ask = (id: string, text: string) => invoke(page, "send_prompt", { id, text, attachments: [] });
  try {
    expect(await ask("p", "Second")).toBe("end_turn");
    expect(calls()).toContainEqual({ resumed: true, noApproval: false });
    const branch = (await invoke(page, "branch_fork", {
      request: { source: "p", id: "child18", turns: 1, expected: "First", summary: false },
    })) as { id: string };
    expect(await ask(branch.id, "Child")).toBe("end_turn");
    expect(calls()).toContainEqual({ received: "Child", prior: ["First", "Fixture complete"] });
    expect(await ask("p", "Third")).toBe("end_turn");
    expect(calls()).toContainEqual({
      received: "Third",
      prior: ["First", "Fixture complete", "Second", "Fixture complete"],
    });
    expect(await invoke(page, "rewind_session", { id: "p", nth: 1, expected: "Second", scope: "conversation" })).toBe(
      "Rewound the conversation",
    );
    expect(await ask("p", "Replacement")).toBe("end_turn");
    expect(calls()).toContainEqual({ received: "Replacement", prior: ["First", "Fixture complete"] });
    expect(calls().filter((e) => e.fork === true)).toHaveLength(2);
  } finally {
    await reopened.quit();
  }
});
