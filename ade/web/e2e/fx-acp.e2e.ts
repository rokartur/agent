import { mkdirSync, writeFileSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readSession, seedIndex, test, type Launch } from "./app";
test.skip(process.platform === "win32", "The temporary fx executable needs a POSIX shebang.");
async function setup(launch: Launch, version = "0.0.14") {
  const home = newHome(),
    bin = join(home, "bin"),
    log = join(home, "calls.jsonl"),
    profile = join(home, ".fx");
  mkdirSync(bin, { recursive: true });
  for (const name of ["Check", "check"]) {
    const dir = join(profile, "skills", name + "-dir-" + (name === "check" ? 1 : 2));
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "SKILL.md"), "---\nname: " + name + "\ndescription: Check fixture\n---\nBody");
  }
  const settings = join(profile, "settings.json");
  writeFileSync(settings, JSON.stringify({ providers: { fixture: {} } }));
  writeFileSync(join(profile, "mcp.json"), JSON.stringify({ mcpServers: {} }));
  writeFileSync(log, "");
  const cli = join(bin, "fx");
  writeFileSync(
    cli,
    "#!" +
      process.execPath +
      "\n" +
      String.raw`
const fs=require("node:fs"),path=require("node:path"),args=process.argv.slice(2);
const version=${JSON.stringify(version)},legacy=version==="0.0.13";
const record=v=>fs.appendFileSync(path.join(process.env.HOME,"calls.jsonl"),JSON.stringify(v)+"\n");
const send=v=>console.log(JSON.stringify(v));
const backend=process.env.FX_PROVIDER||"gateway";
const names=["gateway","google","codex","grok","fixture"];
if(args[0]==="--version"){console.log("fx "+version);process.exit(0);}
if(args[0]==="status"){send({auth:backend==="grok"?"missing":"cli",model:backend+"-a"});process.exit(0)}
if(args[0]==="models"){record({catalog:backend});send({ids:[backend+"-a"],models:[{id:backend+"-a",name:"Example",efforts:["low","medium"]}]});process.exit(0)}
if(args.join(" ")!=="acp"){record({unexpected:args});process.exit(1)}
let state={mode:"auto",model:"gateway-a",provider:"gateway",effort:"auto"};
const rows=()=>({configOptions:Object.entries({mode:["ask",legacy?"code":"auto","full-access"],model:[state.provider+"-a"],provider:names,effort:["auto","low","medium"]}).map(([id,values])=>({id,name:id,category:id,type:"select",currentValue:state[id],options:values.map(value=>({value,name:value}))}))});
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const p=JSON.parse(line),v=p.params;
 const reply=result=>send({jsonrpc:"2.0",id:p.id,result});
 switch(p.method){
 case "initialize":return reply({protocolVersion:1,agentInfo:{name:"fx",version},agentCapabilities:{sessionCapabilities:{resume:{},close:{}}}});
 case "session/new":case "session/resume":
 record({open:p.method,mcp:v._meta.fx.profileMcpServers,backend,fixture:v.mcpServers.some(s=>s.name==="orchard")});
 return reply({sessionId:"same",...rows()});
 case "session/set_config_option":
 state[v.configId]=v.value;
 if(v.configId==="provider")state.model=v.value+"-a";
 record({set:v.configId,value:v.value});return reply(rows());
 case "session/prompt":
 record({prompt:v.prompt[0].text,...state});
 send({jsonrpc:"2.0",method:"session/update",params:{sessionId:"same",update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Fixture complete"}}}});
 return reply({stopReason:"end_turn"});
 default:return reply({});
 }
});
`,
    { mode: 0o755 },
  );
  seedIndex(home, [
    { id: "home", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 4 },
    { id: "f", title: "fx", cwd: home, command: ["fx", "acp"], updated: 2 },
  ]);
  writeFileSync(
    join(home, ".agents", "app", "settings.json"),
    JSON.stringify({ mcp_servers: [{ name: "orchard", command: "fixture-orchard", args: [], env: [] }] }),
  );
  const app = await launch(home, { PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin" }, { inheritEnv: false }),
    page = app.page;
  const send = (text: string) => invoke(page, "send_prompt", { id: "f", text, attachments: [] });
  const calls = () =>
    readFileSync(log, "utf8")
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line));
  const set = (id: string, value: string, current = "", confirmed = false) =>
    invoke(page, "set_option", {
      id: "f",
      option: { id, category: id === "mode" ? "mode" : "model", current },
      value,
      confirmed,
    });
  return { app, page, send, home, calls, set, cli, settings };
}
test("AGT-21 fx backend groups, sign-in help and standalone upgrade without changing the CLI default", async ({
  launch,
}) => {
  const { app, page, send, calls, set, cli, settings } = await setup(launch);
  try {
    const before = readFileSync(settings, "utf8");
    await invoke(page, "provider_save_profile", { id: "fx", account: "", value: { binaryPath: cli } });
    const status = await invoke(page, "provider_status", { id: "fx", account: "", refresh: true, loadModels: true });
    expect(status).toMatchObject({
      version: "0.0.14",
      steps: expect.arrayContaining([expect.objectContaining({ detail: "fx login grok" })]),
      models: expect.arrayContaining([
        expect.objectContaining({ id: "google:google-a", description: "Google" }),
        expect.objectContaining({ id: "fixture:fixture-a" }),
      ]),
    });
    expect(calls()).not.toContainEqual({ catalog: "grok" });
    await expect(invoke(page, "provider_fx_update", { confirmed: false })).rejects.toThrow(/Confirm/);
    expect(await invoke(page, "provider_fx_update", { confirmed: true })).toMatchObject({
      command: [expect.stringMatching(/\/bin\/fx$/), "upgrade"],
    });
    await send("First");
    await set("ade.fx.model", "google:google-a");
    await send("Second");
    expect(calls()).toContainEqual({
      prompt: "Second",
      provider: "google",
      model: "google-a",
      mode: "ask",
      effort: "medium",
    });
    expect(calls().filter((v) => v.unexpected)).toEqual([]);
    expect(readFileSync(settings, "utf8")).toBe(before);
  } finally {
    await app.quit();
  }
});
for (const version of ["0.0.13", "0.0.14"])
  test("AGT-22 fx profile MCP, skills, reload and versioned permission choices " + version, async ({ launch }) => {
    const { app, send, calls, set, home } = await setup(launch, version);
    try {
      expect(await send("First")).toBe("end_turn");
      expect(calls()).toContainEqual({ open: "session/new", mcp: true, backend: "gateway", fixture: true });
      const history = JSON.stringify(readSession(home, "f"));
      expect(history).toContain("skill:check");
      expect(history).toContain("skill:Check");
      await set("mode", "auto", "ask");
      expect(calls()).toContainEqual({ open: "session/resume", mcp: true, backend: "gateway", fixture: true });
      expect(calls()).toContainEqual({ set: "mode", value: version === "0.0.13" ? "code" : "auto" });
      if (version === "0.0.13") {
        await expect(set("mode", "full-access", "auto", true)).rejects.toThrow();
        expect(calls()).not.toContainEqual({ set: "mode", value: "full-access" });
      } else {
        await expect(set("mode", "full-access", "auto")).rejects.toThrow(/Confirm/);
        await set("mode", "full-access", "auto", true);
        expect(calls()).toContainEqual({ set: "mode", value: "full-access" });
      }
    } finally {
      await app.quit();
    }
  });
