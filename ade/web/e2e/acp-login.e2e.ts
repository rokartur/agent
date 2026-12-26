import { mkdirSync, writeFileSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readSession, seedIndex, test, type Launch } from "./app";

test.skip(process.platform === "win32", "The temporary ACP executable needs a POSIX shebang.");
async function setup(launch: Launch, fallback = false) {
  const home = newHome(),
    bin = join(home, "bin"),
    agent = join(bin, "fixture"),
    log = join(home, "calls.jsonl");
  mkdirSync(bin, { recursive: true });
  writeFileSync(log, "");
  const command = [agent, "two words", "$NO_EXPANSION", fallback ? "legacy" : "current"];
  const id = "custom:Fixture";
  writeFileSync(
    agent,
    "#!" +
      process.execPath +
      "\n" +
      String.raw`
const fs=require("node:fs"),path=require("node:path"),args=process.argv.slice(2);
const record=v=>fs.appendFileSync(path.join(process.env.HOME,"calls.jsonl"),JSON.stringify(v)+"\n");
if(args.at(-1)==="login"){record({terminal:args});console.log("Logged in");process.exit(0)}
const send=v=>console.log(JSON.stringify({jsonrpc:"2.0",...v}));
let auth;
require("node:readline").createInterface({input:process.stdin}).on("line",l=>{
 const {id,method,params:p,result}=JSON.parse(l);
 const ok=result=>send({id,result});
 if(method==="initialize"){
  record({v:p.protocolVersion,args});
  if(p.protocolVersion===2&&args.includes("legacy"))return send({id,error:{code:-32602,message:"Unsupported protocol version"}});
  return ok({protocolVersion:p.protocolVersion,agentCapabilities:{sessionCapabilities:{resume:{}}},authMethods:[{type:"terminal",id:"term",name:"Local",args:["login"]},{type:"agent",id:"web",name:"Online"},{type:"env_var",id:"key",name:"Private",vars:[{name:"FIXTURE_API_KEY"}]}]});
 }
 if(method==="authenticate"){
  auth=id;
  return send({method:"elicitation/create",id:"web-open",params:{mode:"url",elicitationId:"flow",url:"https://login.example.invalid/authorize?code=private-marker"}});
 }
 if(id==="web-open"){record({decision:result.action});return send({id:auth,error:{code:-33,message:"private-marker"}})}
 if(method==="session/new"||method==="session/resume"){record({start:method,pid:process.pid});return ok({sessionId:"remote-1"})}
 if(method==="session/prompt"){send({method:"session/update",params:{sessionId:p.sessionId,update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Fixture reply"}}}});return ok({stopReason:"end_turn"})}
 if(id!==undefined)return ok({});
});
`,
    { mode: 0o755 },
  );
  seedIndex(home, [
    { id: "home", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 4 },
    { id: "reg", title: "Fixture", cwd: home, command, updated: 2 },
  ]);
  const app = await launch(home, { PATH: bin, SHELL: "/bin/sh" }, { inheritEnv: false }),
    page = app.page;
  const calls = () =>
    readFileSync(log, "utf8")
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line));
  const send = (text: string) => invoke(page, "send_prompt", { id: "reg", text, attachments: [] });
  const request = (request: Record<string, unknown>) => invoke(page, "provider_acp_login", { id, request });
  await invoke(page, "provider_change", { change: { type: "add_custom", name: "Fixture", command } });
  const open = async () => {
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="custom:Fixture"]').click();
    await page.getByRole("button", { name: "Refresh provider status" }).click();
    await page.getByRole("button", { name: "Find sign-in methods" }).click();
    return page.getByRole("region", { name: "ACP sign-in" });
  };
  return { home, app, page, send, request, calls, open, command };
}
for (const fallback of [false, true])
  test("AGT-26 custom ACP literal arguments and v2 negotiation, fallback " + fallback, async ({ launch }) => {
    const { app, send, calls, command } = await setup(launch, fallback);
    try {
      expect(await send("Hello")).toBe("end_turn");
      expect(calls().filter((c) => c.v)).toEqual((fallback ? [2, 1] : [2]).map((v) => ({ v, args: command.slice(1) })));
    } finally {
      await app.quit();
    }
  });
test("AGT-26 shared browser login is consent-only and leaves history intact", async ({ launch }) => {
  const { home, app, page, send, calls, open } = await setup(launch);
  try {
    expect(await send("First message")).toBe("end_turn");
    const section = await open();
    await section.getByRole("button", { name: "Online · Browser" }).click();
    await section.getByRole("button", { name: "Continue sign-in" }).click();
    await expect(section).toContainText("https://login.example.invalid");
    await expect(section).not.toContainText("private-marker");
    await section.getByRole("button", { name: "Decline" }).click();
    await expect.poll(calls).toContainEqual({ decision: "decline" });
    await expect(section.getByRole("alert")).toContainText("could not complete sign-in");
    await expect(page.locator("body")).not.toContainText("private-marker");
    expect(await send("After the change")).toBe("end_turn");
    const starts = calls().filter((c) => c.start);
    expect(starts).toHaveLength(2);
    expect(starts[1].pid).not.toBe(starts[0].pid);
    expect(starts[1].start).toBe("session/resume");
    const history = JSON.stringify(readSession(home, "reg"));
    expect(history).toContain("First message");
    expect(history).toContain("After the change");
  } finally {
    await app.quit();
  }
});
test("AGT-26 terminal method runs inside the app and keys require references", async ({ launch }) => {
  const { app, page, request, calls, open, command } = await setup(launch);
  try {
    const section = await open();
    await section.getByRole("button", { name: "Private · API key" }).click();
    await section.getByLabel("FIXTURE_API_KEY reference").fill("not-a-reference");
    await expect(section.getByRole("button", { name: "Save key references" })).toBeDisabled();
    await expect(
      request({
        action: "start",
        confirmed: true,
        method: "key",
        kind: "env_var",
        credentials: { FIXTURE_API_KEY: "fake-key" },
      }),
    ).rejects.toThrow(/keychain/);
    await section.getByRole("button", { name: "Local · Terminal" }).click();
    await section.getByRole("button", { name: "Continue sign-in" }).click();
    await page.getByTestId("provider-auth-terminal").waitFor();
    await expect.poll(calls).toContainEqual({ terminal: [...command.slice(1), "login"] });
    // The settings page has a "Done" of its own, and the dialog's says "Close" until the command has ended.
    await page.getByRole("dialog", { name: "ACP sign-in" }).getByRole("button", { name: "Done", exact: true }).click();
    await page.getByTestId("provider-auth-terminal").waitFor({ state: "detached" });
  } finally {
    await app.quit();
  }
});
