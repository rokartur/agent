import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, readSession, seedIndex, test } from "./app";
import { App as NativeApp } from "./gpui/app";
import { Page as NativePage } from "./gpui/page";

test.skip(process.platform === "win32", "Isolated agents use POSIX launchers.");
const programs = [
  "agent",
  "codex",
  "gemini",
  "opencode",
  "claude-agent-acp",
  "claude",
  "copilot",
  "qwen",
  "auggie",
  "cline",
  "goose",
  "cursor-agent",
  "vibe-acp",
];
function fixture(twin = false) {
  const home = newHome(),
    bin = join(home, "bin"),
    program = join(home, "driver.cjs"),
    log = join(home, "lifecycle.jsonl");
  mkdirSync(bin);
  for (const name of programs)
    writeFileSync(join(bin, name), `#!/bin/sh\nexec "${process.execPath}" "${program}" "${log}" "${name}" "$@"\n`, {
      mode: 0o755,
    });
  writeFileSync(log, "");
  writeFileSync(
    program,
    String.raw`
process.stdout.on("error",err=>{if(err.code==="EPIPE")process.exit(0);throw err;});
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
const [log,name]=process.argv.slice(2);
const fs=require("node:fs");
const sessionId=name+"-id";
function waitFor(marker,done){
 const check=()=>fs.existsSync(log+marker)?done():setTimeout(check,40);
 check();
}
let pending;
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params,result}=JSON.parse(line);
 if(id==="orchard-permission"){
  fs.appendFileSync(log,JSON.stringify({name,method:result?.outcome?.outcome})+"\n");
  return;
 }
 if(method==="session/cancel"&&name==="goose")return send({id:pending,result:{stopReason:"cancelled"}});
 if(id===undefined)return;
 fs.appendFileSync(log,JSON.stringify({name,method,choice:params?.modeId,resume:params?.sessionId,home:process.env[name==="codex"?"CODEX_HOME":"CLAUDE_CONFIG_DIR"],cwd:process.cwd(),pid:process.pid,args:process.argv.slice(4),tag:process.env.ORCHARD_TAG})+"\n");
 if(method==="initialize")return send({id,result:{protocolVersion:1,agentCapabilities:{sessionCapabilities:{resume:{}}}}});
 if(method==="thread/start"||method==="thread/resume")return send({id,result:{thread:{id:params.threadId??sessionId},model:"fixture"}});
 if(method==="turn/start"){
  send({id,result:{turn:{id:"turn"}}});
  send({method:"item/agentMessage/delta",params:{threadId:params.threadId,turnId:"turn",delta:"Reply from "+process.env.CODEX_HOME}});
  return send({method:"turn/completed",params:{threadId:params.threadId,turn:{id:"turn",status:"completed"}}});
 }
 if(method==="session/resume")return send({id,result:{sessionId:params.sessionId}});
 if(method==="session/new"){
    const ready=()=>send({id,result:{sessionId,...(["opencode","cursor-agent","claude-agent-acp"].includes(name)?{modes:{currentModeId:"ask",availableModes:[{id:"ask",name:"Ask"},{id:"plan",name:"Plan"}]}}:{})}});
    return name==="gemini"?waitFor(".ready",ready):ready();
 }
 if(method==="session/prompt"){
  if(name==="goose"&&fs.existsSync(log+".ask")){
   pending=id;
   return send({id:"orchard-permission",method:"session/request_permission",params:{sessionId,toolCall:{toolCallId:"a",title:"Check fruit",kind:"read",status:"pending"},options:[{optionId:"yes",name:"Yes",kind:"allow_once"}]}});
  }
  const done=()=>{
   send({method:"session/update",params:{sessionId,update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Reply from "+name}}}});
   send({id,result:{stopReason:"end_turn"}});
  };
  return name==="claude-agent-acp"?waitFor(".done",done):done();
 }
 send({id,result:{}});
});
`,
  );
  const base = { cwd: home, updated: 2, command: ["claude-agent-acp"] };
  seedIndex(
    home,
    twin
      ? [
          { ...base, id: "first", title: "Orchard", account: "red" },
          { ...base, id: "second", title: "Plum", account: "green", updated: 1 },
        ]
      : [{ ...base, id: "first", command: ["gemini", "--experimental-acp"] }],
  );
  if (twin)
    writeFileSync(
      join(home, ".agents", "app", "settings.json"),
      JSON.stringify({
        agents: {
          "Claude Code": {
            accounts: ["red", "green"],
            args: ["--tag", "June orchard"],
            env: { ORCHARD_TAG: "summer" },
          },
        },
      }),
    );
  return {
    home,
    env: { PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin" },
    release: (suffix: string) => writeFileSync(log + suffix, ""),
    calls: () =>
      readFileSync(log, "utf8")
        .trim()
        .split("\n")
        .filter(Boolean)
        .map(
          (line) =>
            JSON.parse(line) as {
              name: string;
              method: string;
              choice?: string;
              resume?: string;
              home?: string;
              cwd?: string;
              pid: number;
              args: string[];
              tag?: string;
            },
        ),
  };
}
test("AGT-40/41/46: isolate two Claude accounts and refuse switching during a turn", async ({ launch }) => {
  const f = fixture(true);
  const app = await launch(f.home, f.env);
  const { page } = app;
  try {
    const turn = (id: string) => invoke(page, "send_prompt", { id, text: "Inspect fruit.", attachments: [] });
    const turns = Promise.all([turn("first"), turn("second")]);
    const sent = () => f.calls().filter((call) => call.method === "session/prompt");
    await expect.poll(() => sent().length).toBe(2);
    const expected = ["red", "green"].map((account) =>
      join(f.home, ".agents", "app", "accounts", "Claude Code", account),
    );
    expect(
      sent()
        .map((call) => call.home)
        .sort(),
    ).toEqual(expected.sort());
    for (const call of sent()) expect(call).toMatchObject({ args: ["--tag", "June orchard"], tag: "summer" });
    await expect(invoke(page, "session_switch_account", { id: "first", account: "green" })).rejects.toThrow(
      /turn is running/,
    );
    expect(await invoke(page, "session_limits", { id: "first" })).toMatchObject({ account: "red" });
    f.release(".done");
    await turns;
    await expect
      .poll(() => readSession(f.home, "first").map((row) => row.event))
      .toContainEqual(expect.objectContaining({ type: "turn_end" }));
    expect(await invoke(page, "session_limits", { id: "first" })).toMatchObject({ account: "red" });
  } finally {
    f.release(".done");
    await app.quit();
  }
});

// `open` hands the app to Launch Services, as a click in Finder does: launchd's environment, and / as its folder.
test("AGT-41: an app that Launch Services starts takes PATH and variables from the login shell", async () => {
  test.skip(process.platform !== "darwin", "Launch Services belongs to macOS.");
  test.setTimeout(120_000);
  const f = fixture(),
    copy = join(f.home, "Orchard.app"),
    plist = join(copy, "Contents", "Info.plist");
  // The copy has a name of its own and claims no links or files: the computer's defaults stay as they are.
  execFileSync("/bin/cp", ["-cR", join(process.env.ADE_APP!, "..", "..", ".."), copy]);
  const entitlements = join(f.home, "entitlements.plist");
  writeFileSync(
    entitlements,
    execFileSync("/usr/bin/codesign", ["-d", "--entitlements", "-", "--xml", copy], {
      stdio: ["ignore", "pipe", "ignore"],
    }),
  );
  execFileSync("/usr/bin/plutil", [
    "-replace",
    "CFBundleIdentifier",
    "-string",
    "com.rokartur.agent.e2e-finder",
    plist,
  ]);
  for (const key of ["CFBundleURLTypes", "CFBundleDocumentTypes"])
    spawnSync("/usr/bin/plutil", ["-remove", key, plist], { stdio: "ignore" });
  execFileSync("/usr/bin/codesign", ["--force", "--sign", "-", "--entitlements", entitlements, copy], {
    stdio: "ignore",
  });
  const profile = `export PATH="${join(f.home, "bin")}:/usr/bin:/bin"\nexport ORCHARD_TAG="from the login shell"\n`;
  writeFileSync(join(f.home, ".zshrc"), `echo "a greeting"\n${profile}`);
  mkdirSync(join(f.home, "tmp"));
  const port = Number(process.env.ADE_E2E_PORT ?? 9333) + 1;
  const env = {
    HOME: f.home,
    CFFIXED_USER_HOME: f.home,
    TMPDIR: join(f.home, "tmp"),
    SHELL: "/bin/zsh",
    ADE_ONBOARDING: "off",
    ADE_ALL_PROVIDERS: "on",
    ADE_E2E_LISTEN: String(port),
  };
  const pids = () =>
    spawnSync("/usr/bin/pgrep", ["-f", join(copy, "Contents", "MacOS")], { encoding: "utf8" })
      .stdout.split("\n")
      .filter(Boolean);
  try {
    execFileSync(
      "/usr/bin/open",
      ["-n", "-g", ...Object.entries(env).flatMap(([name, value]) => ["--env", `${name}=${value}`]), copy],
      // What this test runs with must not be what the app finds.
      { env: { HOME: process.env.HOME!, PATH: "/usr/bin:/bin" } },
    );
    const browser = await NativeApp.connect(port, () => true, 40_000);
    const page = new NativePage(browser) as unknown as Page;
    await page.locator('[data-session="first"]').waitFor();
    // Started by launchd in /, so nothing here comes from the shell that runs the tests.
    const [pid] = pids();
    expect(execFileSync("/bin/ps", ["-o", "ppid=", "-p", pid!]).toString().trim()).toBe("1");
    expect(execFileSync("/usr/sbin/lsof", ["-a", "-p", pid!, "-d", "cwd", "-Fn"]).toString()).toMatch(/^n\/$/m);
    f.release(".ready");
    await invoke(page, "send_prompt", { id: "first", text: "Inspect fruit.", attachments: [] });
    await expect(page.getByTestId("chat").getByText("Reply from gemini")).toBeVisible();
    // Found on the login shell's PATH, and given its variable.
    expect(f.calls()).toContainEqual(
      expect.objectContaining({ name: "gemini", method: "session/prompt", tag: "from the login shell", cwd: f.home }),
    );
    await invoke(page, "quit").catch(() => {});
    browser.close();
    await expect.poll(pids, { timeout: 30_000 }).toEqual([]);
  } finally {
    for (const pid of pids()) spawnSync("/bin/kill", ["-9", pid]);
    const support = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support";
    spawnSync(join(support, "lsregister"), ["-u", copy]);
  }
});
