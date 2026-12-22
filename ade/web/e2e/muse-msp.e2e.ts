import { mkdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readSession, seedIndex, test, type Launch } from "./app";

test.skip(process.platform === "win32", "The temporary Muse executable needs a POSIX shebang.");
async function setup(launch: Launch) {
  const home = newHome(),
    bin = join(home, "bin"),
    log = join(home, "calls.jsonl"),
    cli = join(bin, "fixture-muse");
  mkdirSync(bin, { recursive: true });
  symlinkSync(process.execPath, join(bin, "node"));
  writeFileSync(log, "");
  writeFileSync(
    cli,
    "#!" +
      process.execPath +
      "\n" +
      String.raw`
const fs=require("node:fs"),path=require("node:path"),args=process.argv.slice(2);
const record=v=>fs.appendFileSync(path.join(process.env.HOME,"calls.jsonl"),JSON.stringify(v)+"\n");
record({hasKey:"META_API_KEY" in process.env,probe:args.includes("--disable-write"),full:args.includes("--disable-sandbox")});
if(args[0]!=="serve")process.exit(1);
let sessionId,turnId,initialized=false;
const send=v=>console.log(JSON.stringify({jsonrpc:"2.0",...v}));
const emit=(method,params)=>send({method,params:{sessionId,...params}});
function finish(){
 const item={itemId:"reply",kind:"agentMessage",turnId,text:""};
 emit("item/started",{item});
 emit("item/delta",{itemId:"reply",delta:"Muse "});
 emit("item/completed",{item:{...item,text:"Muse response"}});
 emit("turn/completed",{turnId,terminal:"completed"});
}
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params:p}=JSON.parse(line);
 const ok=result=>send({id,result});
 if(method==="initialize")return ok({grantedCapabilities:p.capabilities.requestedCapabilities});
 if(method==="initialized"){initialized=true;return}
 if(!initialized)process.exit(2);
 if(method==="model/list")return ok({providerId:"meta",models:[{providerId:"meta",modelId:"muse-a",displayLabel:"Muse A",isDefault:true}]});
 if(!p.commandId||!p.sessionId||args.includes("--disable-write"))process.exit(3);
 switch(method){
 case "session/start":case "session/resume":
 sessionId=p.sessionId;
 record({open:method,profile:p.permissionProfile,mcp:p.config?.mcpServers?.orchard?.mode});
 return ok({session:{sessionId,modelId:"muse-a",activeTurnId:null}});
 case "session/setModel":record({select:p.model.modelId});return ok({});
 case "session/setApprovalMode":record({mode:p.mode});return ok({});
 case "turn/start":
 turnId=p.commandId;
 if(p.input.some(v=>v.text==="Offline"))return send({id,error:{code:-32100,message:"Signed out"}});
 ok({turnId});
 if(p.input.some(v=>v.text==="Review"))return emit("approval/requested",{turnId,approvalId:"a",currentRequirementId:{approvalId:"a",sourceIndex:4},toolName:"Muse review",availableChoices:[{decision:"approvedForSession",choiceId:"keep",scope:"session"},{decision:"approved",choiceId:"yes1",scope:"once"},{decision:"denied",choiceId:"no1",scope:"once"}]});
 return finish();
 case "approval/decide":record({decision:p.choiceId,requirement:p.requirementId.sourceIndex});ok({});return finish();
 default:process.exit(4);
 }
});
`,
    { mode: 0o755 },
  );
  seedIndex(home, [
    { id: "home", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 4 },
    { id: "m", title: "Muse", cwd: home, command: ["muse", "msp"], updated: 2 },
  ]);
  writeFileSync(
    join(home, ".agents", "app", "settings.json"),
    JSON.stringify({
      mcp_servers: [{ name: "orchard", command: "fixture-orchard", args: [], env: [] }],
      env: { META_API_KEY: "fake-global" },
    }),
  );
  const app = await launch(
      home,
      { PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin", META_API_KEY: "fake-inherited" },
      { inheritEnv: false },
    ),
    page = app.page;
  const calls = () =>
    readFileSync(log, "utf8")
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line));
  const send = (text: string) => invoke(page, "send_prompt", { id: "m", text, attachments: [] });
  const set = (id: string, value: string, current = "", confirmed = false) =>
    invoke(page, "set_option", { id: "m", option: { id, category: id, current }, value, confirmed });
  const status = () => invoke(page, "provider_status", { id: "muse", account: "", refresh: true, loadModels: true });
  const enable = async () => {
    await invoke(page, "provider_change", { change: { type: "enable", id: "muse", enabled: true } });
    await invoke(page, "provider_save_profile", {
      id: "muse",
      account: "",
      value: { binaryPath: cli, customModels: ["muse-extra"] },
    });
  };
  return { app, page, calls, send, set, enable, status, home };
}

test("AGT-23 Muse requires opt-in, ignores host keys, refreshes custom models and explains login", async ({
  launch,
}) => {
  const { app, page, home, calls, send, set, enable, status } = await setup(launch);
  try {
    expect(await status()).toMatchObject({ health: "disabled" });
    expect(calls()).toEqual([]);
    await enable();
    expect(await status()).toMatchObject({
      models: expect.arrayContaining([
        expect.objectContaining({ id: "muse-a" }),
        expect.objectContaining({ id: "muse-extra" }),
      ]),
    });
    expect(calls()).toContainEqual({ probe: true, hasKey: false, full: false });
    expect(await send("Hello")).toBe("end_turn");
    await set("model", "muse-extra", "muse-a");
    expect(calls()).toContainEqual({ select: "muse-extra" });
    expect(await send("Offline")).toBe("error");
    expect(JSON.stringify(readSession(home, "m"))).toContain("muse login");
    expect(await invoke(page, "provider_auth_command", { id: "muse", account: "", action: "login" })).toMatchObject({
      command: expect.arrayContaining(["login", expect.stringMatching(/fixture-muse$/)]),
    });
    expect(calls().some((v) => v.hasKey)).toBe(false);
  } finally {
    await app.quit();
  }
});
test("AGT-24 Muse reviewer, one-time decisions, optional MCP and explicit Full access", async ({ launch }) => {
  const { app, page, calls, send, set, enable, home } = await setup(launch);
  try {
    await enable();
    expect(await send("First")).toBe("end_turn");
    expect(calls()).toContainEqual({ open: "session/start", profile: ":ask-me", mcp: "optional" });
    const pending = send("Review").catch(() => null);
    const permission = () =>
      JSON.stringify(readSession(home, "m").find((row) => JSON.stringify(row).includes('"title":"Muse review"')) ?? {});
    await expect.poll(permission).toContain("Allow once");
    const request = permission().match(/"request":"([^"]+)"/)?.[1];
    expect(request).toBeTruthy();
    await invoke(page, "answer", { id: "m", request, answer: { outcome: { outcome: "selected", optionId: "no" } } });
    expect(await pending).toBe("end_turn");
    expect(calls()).toContainEqual({ decision: "no1", requirement: 4 });
    await expect(set("mode", "accept-edits", "ask")).rejects.toThrow();
    await set("mode", "auto", "ask");
    expect(calls()).toContainEqual({ open: "session/resume", profile: ":auto-review", mcp: "optional" });
    await expect(set("mode", "full-access", "auto")).rejects.toThrow(/Confirm/);
    await set("mode", "full-access", "auto", true);
    expect(calls()).toContainEqual({ mode: "allowAll" });
    expect(calls()).toContainEqual({ probe: false, hasKey: false, full: true });
    await set("mode", "ask", "full-access");
    expect(calls()).toContainEqual({ open: "session/resume", profile: ":ask-me", mcp: "optional" });
  } finally {
    await app.quit();
  }
});
