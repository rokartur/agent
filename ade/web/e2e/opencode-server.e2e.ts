import { withOnePassword } from "./op-fixture";
import { mkdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createServer } from "node:http";
import { expect, invoke, newHome, readSession, seedIndex, test, type Launch } from "./app";

test.skip(process.platform === "win32", "The temporary OpenCode executable uses a POSIX shebang.");
async function setup(launch: Launch, version = "2.3.1", content = '{"check":"ok","compaction":{"buffer":4}}') {
  const home = newHome(),
    bin = join(home, "bin"),
    log = join(home, "calls.jsonl"),
    root = join(home, ".agents", "app");
  mkdirSync(bin, { recursive: true });
  symlinkSync(process.execPath, join(bin, "node"));
  writeFileSync(log, "");
  writeFileSync(join(home, "opencode.json"), JSON.stringify({ model: "sample/project-model" }));
  writeFileSync(
    join(bin, "opencode"),
    "#!" +
      process.execPath +
      "\n" +
      String.raw`
const fs=require("node:fs"),http=require("node:http"),path=require("node:path");
const version=${JSON.stringify(version)},v2=version.startsWith("2.");
const log=${JSON.stringify(log)};
const record=value=>fs.appendFileSync(log,JSON.stringify(value)+"\n");
if(process.argv[2]==="--version"){console.log(version);process.exit(0);}
if(process.argv[2]!=="serve"||!process.argv.includes("--hostname=127.0.0.1")||!process.argv.includes("--port=0"))process.exit(1);
const key=process.env[v2?"OPENCODE_PASSWORD":"OPENCODE_SERVER_PASSWORD"];
record({started:true,correctPassword:key==="ambient-fixture",isolated:!process.env[v2?"OPENCODE_SERVER_PASSWORD":"OPENCODE_PASSWORD"],config:process.env.OPENCODE_CONFIG_CONTENT});
let active=false,held=false,approval=false;
const messages=[];
const server=http.createServer(async(req,res)=>{
 const url=new URL(req.url,"http://127.0.0.1");
 const at=url.pathname;
 const send=(v,code=200)=>{res.writeHead(code,{"Content-Type":"application/json"});res.end(JSON.stringify(v));};
 if(req.headers.authorization!=="Basic "+Buffer.from("opencode:"+key).toString("base64"))return send({},401);
 let raw=""; for await(const buf of req)raw+=buf;
 const data=raw?JSON.parse(raw):{};
 const reply=()=>{const id="m"+messages.length,parts=[{type:"text",text:"Fixture complete"}];messages.push(v2?{id,type:"assistant",finish:"stop",content:parts}:{info:{id,role:"assistant",finish:"stop"},parts});active=false;};
 if(at==="/api/info")return v2?send({version}):res.end("<!doctype html><html></html>");
 if(at==="/global/health"&&!v2)return send({version,healthy:true});
 if(at===(v2?"/api/session":"/session")){
 record({rules:data.permissions??data.permission,dir:data.location?.directory??url.searchParams.get("directory")});
 return send(v2?{data:{id:"local"}}:{id:"local"});
 }
 if(at==="/api/model"||at==="/config/providers"){
 const cwd=url.searchParams.get(v2?"location[directory]":"directory");
 const model=JSON.parse(fs.readFileSync(path.join(cwd,"opencode.json"),"utf8")).model.split("/")[1];
 return send(v2?{data:[{id:model,providerID:"sample",name:"Project model"}]}:{providers:[{id:"sample",models:{[model]:{name:"Project model"}}}]});
 }
 if(at==="/api/session/local/model"){record({model:data.model.id});return send(null,204);}
 if(at==="/api/session/local"&&req.method==="PATCH"){record({rules:data.permissions});return send(null,204);}
 if(at.endsWith("/message"))return send(v2?{data:messages.slice().reverse()}:messages);
 if(at.endsWith("/prompt")||at.endsWith("/prompt_async")){
 const value=v2?data.text:data.parts[0].text;
 active=true;held=value==="Hold";approval=value==="Read env";
 record({value,delivery:data.delivery,model:data.model?.modelID});
 if(!held&&!approval)reply();
 return send({},v2?200:204);
 }
 if(at.endsWith("/background")){record({background:true});return send(null,204);}
 if(at.endsWith("/permission")){const items=approval?[{sessionID:"local",id:"approval",action:"read",resources:[".env.local"]}]:[];return send(v2?{data:items}:items);}
 if(at.endsWith("/reply")){record({decision:data.decision});approval=false;reply();return send(null,204);}
 if(at.endsWith("/active")||at.endsWith("/status")){const status=active?{local:{type:"running"}}:{};return send(v2?{data:status}:status);}
 if(at.endsWith("/compact")||at.endsWith("/summarize")){record({compact:at,model:data.modelID});reply();return send({});}
 if(at.endsWith("/interrupt")||at.endsWith("/abort")){active=false;return send({},204);}
 return send({},404);
});
server.listen(0,"127.0.0.1",()=>console.log("opencode server listening on http://127.0.0.1:"+server.address().port));
`,
    { mode: 0o755 },
  );
  seedIndex(home, [
    { id: "home", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 4 },
    { id: "oc", title: "OpenCode", cwd: home, command: ["opencode", "acp"], updated: 2 },
  ]);
  const app = await launch(
    home,
    {
      PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin",
      OPENCODE_SERVER_PASSWORD: "ambient-fixture",
      OPENCODE_CONFIG_CONTENT: content,
    },
    { inheritEnv: false },
  );
  const { page } = app;
  const save = (value: Record<string, unknown>) => invoke(page, "provider_opencode", { value });
  const send = (text: string) => invoke(page, "send_prompt", { id: "oc", text, attachments: [] });
  return {
    home,
    root,
    app,
    save,
    send,
    calls: () =>
      readFileSync(log, "utf8")
        .split("\n")
        .filter(Boolean)
        .map((line) => JSON.parse(line)),
  };
}
for (const verify of [false, true])
  test(
    verify
      ? "INT-09: OpenCode receives only the explicitly referenced password"
      : "AGT-15: an external server never receives local credentials or follows redirects",
    async ({ launch }) => {
      const { home, app, save, send, calls } = await setup(
        verify ? withOnePassword(launch, "only-secret-fixture") : launch,
      );
      const requests: string[] = [];
      const server = createServer((req, res) => {
        if (
          req.headers.authorization !==
          (verify && !req.url?.startsWith("/redirect/")
            ? "Basic " + Buffer.from("opencode:only-secret-fixture").toString("base64")
            : undefined)
        ) {
          requests.push("unexpected header");
          res.writeHead(401);
          res.end();
          return;
        }
        const url = new URL(req.url ?? "/", "http://127.0.0.1");
        requests.push(url.pathname);
        res.setHeader("Content-Type", "application/json");
        if (url.pathname === "/redirect/api/info") {
          res.writeHead(307, { Location: "/unreachable" });
          res.end();
          return;
        }
        const data: Record<string, unknown> = {
          "/api/info": { version: "2.3.1" },
          "/api/session": { data: { id: "external" } },
          "/api/model": { data: [] },
          "/api/session/external/message": {
            data: requests.includes("/api/session/external/prompt")
              ? [{ id: "a", type: "assistant", content: [{ type: "text", text: "External reply" }], finish: "stop" }]
              : [],
          },
          "/api/session/external/prompt": {},
          "/api/session/external/permission": { data: [] },
          "/api/session/active": { data: {} },
        };
        res.end(JSON.stringify(data[url.pathname] ?? {}));
      });
      await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
      const address = server.address();
      if (!address || typeof address === "string") throw new Error("Missing test listener");
      const url = "http://127.0.0.1:" + address.port;
      try {
        await expect(save({ transport: "external", url: "https://bad:input@example.invalid" })).rejects.toThrow(
          /Server URL/,
        );
        await expect(save({ transport: "external", url, password: "inline" })).rejects.toThrow(/reference/);
        expect(await save({ transport: "external", url, password: "keychain:fixture" })).toMatchObject({
          configured: true,
        });
        expect(await save({ transport: "external", url: url + "/redirect" })).toMatchObject({ configured: false });
        await expect(send("Check")).rejects.toThrow();
        expect(requests).toEqual(["/redirect/api/info"]);
        if (verify) await invoke(app.page, "secret_provider", { request: { action: "save", mode: "desktop" } });
        await save({ transport: "external", url, ...(verify ? { password: "op://Work/Agent/field" } : {}) });
        expect(await send("Hello")).toBe("end_turn");
        expect(requests).not.toContain("unexpected header");
        expect(calls()).toEqual([]);
        if (verify) {
          expect(JSON.stringify(readSession(home, "oc"))).not.toContain("only-secret-fixture");
          await invoke(app.page, "secret_provider", { request: { action: "remove" } });
          expect(readFileSync(join(home, ".agents", "app", "settings.json"), "utf8")).not.toContain("op://");
        }
        expect(JSON.stringify(readSession(home, "oc"))).toContain("External reply");
      } finally {
        server.closeAllConnections();
        server.close();
        await app.quit();
      }
    },
  );
test("AGT-15/16: managed 2.x applies project models, restricted permissions, background steering and compact", async ({
  launch,
}) => {
  const { home, app, save, send, calls } = await setup(launch);
  const { page } = app;
  try {
    await save({ transport: "managed", background: false });
    await expect(invoke(page, "provider_opencode_update", { confirmed: false })).rejects.toThrow(/Confirm/);
    expect(await send("Hello")).toBe("end_turn");
    const started = calls().find((call) => call.started);
    expect(started).toMatchObject({ correctPassword: true, isolated: true });
    expect(JSON.parse(started.config)).toEqual({ check: "ok", compaction: { buffer: 4, background: false } });
    const first = calls().find((call) => call.rules);
    expect(first.dir).toBe(home);
    expect(first.rules).toEqual(
      expect.arrayContaining([
        { action: "read", resource: "*.env", effect: "ask" },
        { action: "read", resource: "*.env.*", effect: "ask" },
        { action: "read", resource: "*.env.example", effect: "allow" },
      ]),
    );
    await invoke(page, "set_option", {
      id: "oc",
      option: { id: "model", category: "model" },
      value: "sample/project-model",
    });
    expect(calls()).toContainEqual({ model: "project-model" });
    const pending = send("Hold");
    await expect.poll(calls).toContainEqual({ value: "Hold" });
    await expect(save({ transport: "acp" })).rejects.toThrow(/Finish running/);
    expect(await invoke(page, "claude_steer", { id: "oc", text: "Correct" })).toBe(true);
    expect(await pending).toBe("end_turn");
    expect(calls().slice(-2)).toEqual([{ background: true }, { value: "Correct", delivery: "steer" }]);
    expect(await send("/compact")).toBe("end_turn");
    expect(calls()).toContainEqual({ compact: "/api/session/local/compact" });
    const ask = send("Read env");
    await expect.poll(() => JSON.stringify(readSession(home, "oc"))).toContain(".env.local");
    await invoke(page, "answer", {
      id: "oc",
      request: "approval-1",
      answer: { outcome: { outcome: "selected", optionId: "reject" } },
    });
    expect(await ask).toBe("end_turn");
    expect(calls()).toContainEqual({ decision: "reject" });
  } finally {
    await app.quit();
  }
});
test("AGT-16: invalid inline config survives and 1.x uses manual summarization", async ({ launch }) => {
  const { app, save, send, calls, home } = await setup(launch, "1.14.19", "not-json");
  try {
    await save({ transport: "managed", background: true });
    expect(await send("Hello")).toBe("end_turn");
    expect(calls()).toContainEqual(
      expect.objectContaining({ started: true, config: "not-json", correctPassword: true, isolated: true }),
    );
    expect(JSON.stringify(readSession(home, "oc"))).toContain("OPENCODE_CONFIG_CONTENT");
    expect(await send("/compact")).toBe("end_turn");
    expect(calls()).toContainEqual({ compact: "/session/local/summarize", model: "project-model" });
  } finally {
    await app.quit();
  }
});
