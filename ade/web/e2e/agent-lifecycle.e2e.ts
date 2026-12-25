import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "@playwright/test";
import { expect, invoke, newHome, readIndex, readSession, seedIndex, seedSession, test } from "./app";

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
function stopped(pid: number) {
  try {
    process.kill(pid, 0);
    return false;
  } catch {
    return true;
  }
}
test("AGT-35/37: switch an agent during warm-up, reject its late events and discard the draft", async ({ launch }) => {
  const f = fixture();
  const app = await launch(f.home, f.env);
  const { page } = app;
  try {
    const warmed = (name: string) => f.calls().find((call) => call.name === name && call.method === "session/new");
    await expect.poll(() => warmed("gemini")).toBeTruthy();
    const old = warmed("gemini")!;
    const found = (await invoke(page, "agents_on_path", {})) as { name: string; command: string[] }[];
    expect(found).toHaveLength(15);
    expect(new Set(found.map((row) => (row.command[0] === "terminal" ? row.command[1] : row.command[0])))).toEqual(
      new Set(programs),
    );
    await invoke(page, "switch_agent", { id: "first", command: ["opencode", "acp"] });
    f.release(".ready");
    await invoke(page, "warm_session", { id: "first" });
    await expect.poll(() => stopped(old.pid)).toBe(true);
    await expect
      .poll(() => readSession(f.home, "first").map((row) => row.event))
      .toContainEqual(expect.objectContaining({ type: "started", agent_session: "opencode-id" }));
    expect(JSON.stringify(readSession(f.home, "first"))).not.toContain("gemini-id");
    const next = warmed("opencode")!;
    await invoke(page, "sidebar_views_delete", { ids: ["first"] });
    await expect.poll(() => stopped(next.pid)).toBe(true);
    await expect(invoke(page, "session_records", { id: "first" })).rejects.toThrow(/no session/);
  } finally {
    await app.quit();
  }
});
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

test("AGT-44: concurrent Codex status requests share a bounded probe while the window remains usable", async ({
  launch,
}) => {
  test.setTimeout(52000);
  const home = newHome(),
    bin = join(home, "bin"),
    log = join(home, "probes");
  mkdirSync(bin);
  seedIndex(home, [{ id: "sample", cwd: home, command: ["opencode", "acp"], updated: 1 }]);
  writeFileSync(
    join(bin, "codex"),
    `#!/bin/sh
if [ "$1" = "--version" ]; then echo "codex 0.165.0"; exit 0; fi
echo $$ >>"${log}"
exec /bin/sleep 90
`,
    { mode: 0o755 },
  );
  const app = await launch(home, { PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin" });
  const { page } = app;
  try {
    const status = () =>
      invoke(page, "provider_status", { id: "codex", account: "", refresh: false, loadModels: false });
    const start = Date.now();
    const checks = Promise.all([status(), status()]);
    await expect.poll(() => existsSync(log)).toBe(true);
    const provider = async () =>
      ((await invoke(page, "providers_view", {})) as { providers: { id: string; enabled: boolean }[] }).providers.find(
        (item) => item.id === "codex",
      );
    expect(await provider()).toMatchObject({ enabled: true });
    const [first, second] = await checks;
    expect(Date.now() - start).toBeGreaterThanOrEqual(19500);
    expect(first).toMatchObject({
      auth: { state: "unknown" },
      steps: expect.arrayContaining([expect.objectContaining({ detail: expect.stringContaining("within 20 s") })]),
    });
    expect(second).toEqual(first);
    expect(await status()).toEqual(first);
    const pids = readFileSync(log, "utf8").trim().split("\n");
    expect(pids).toHaveLength(1);
    await expect.poll(() => stopped(Number(pids[0]))).toBe(true);
    expect(
      await invoke(page, "provider_auth_command", { id: "codex", account: "", action: "login", method: "device" }),
    ).toMatchObject({ command: ["codex", "login", "--device-auth"] });
    await invoke(page, "provider_change", { change: { type: "enable", id: "codex", enabled: false } });
    expect(await provider()).toMatchObject({ enabled: false });
    expect(await status()).toMatchObject({ health: "disabled" });
    expect(readFileSync(log, "utf8").trim().split("\n")).toHaveLength(1);
  } finally {
    await app.quit();
  }
});

test("AGT-41: two Codex accounts keep two CODEX_HOME directories, and the default keeps its own", async ({
  launch,
}) => {
  const f = fixture();
  const accounts = ["red", "green", ""];
  seedIndex(
    f.home,
    accounts.map((account, i) => ({
      id: account || "own",
      title: account || "own",
      cwd: f.home,
      command: ["codex", "app-server"],
      account,
      updated: i + 1,
    })),
  );
  const app = await launch(f.home, f.env, { inheritEnv: false });
  try {
    const directory = (account: string) => join(f.home, ".agents", "app", "accounts", "Codex", account);
    for (const name of ["red", "green"])
      await invoke(app.page, "provider_change", { change: { type: "add_account", id: "codex", name } });
    await Promise.all(
      accounts.map((account) =>
        invoke(app.page, "send_prompt", { id: account || "own", text: "Inspect fruit.", attachments: [] }),
      ),
    );
    const turns = () => f.calls().filter((call) => call.name === "codex" && call.method === "turn/start");
    await expect.poll(() => turns().length).toBe(3);
    expect(
      turns()
        .map((call) => call.home ?? "")
        .sort(),
    ).toEqual(["", directory("green"), directory("red")]);
    expect(new Set(turns().map((call) => call.pid)).size).toBe(3);
    for (const account of ["red", "green"]) {
      expect(statSync(directory(account)).isDirectory()).toBe(true);
      await app.page.locator(`[data-session="${account}"]`).click();
      await expect(app.page.getByTestId("chat").getByText(`Reply from ${directory(account)}`)).toBeVisible();
    }
  } finally {
    await app.quit();
  }
});

// `open` hands the app to Launch Services, as a click in Finder does: launchd's environment, and / as its folder.
test("AGT-41: an app that Launch Services starts takes PATH and variables from the login shell", async () => {
  test.skip(process.platform !== "darwin", "Launch Services belongs to macOS.");
  test.setTimeout(120_000);
  const f = fixture(),
    copy = join(f.home, "Orchard.app"),
    plist = join(copy, "Contents", "Info.plist"),
    said = join(f.home, "stderr");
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
  };
  const pids = () =>
    spawnSync("/usr/bin/pgrep", ["-f", join(copy, "Contents", "MacOS")], { encoding: "utf8" })
      .stdout.split("\n")
      .filter(Boolean);
  try {
    execFileSync(
      "/usr/bin/open",
      [
        "-n",
        "-g",
        "--stderr",
        said,
        ...Object.entries(env).flatMap(([name, value]) => ["--env", `${name}=${value}`]),
        copy,
        "--args",
        `--remote-debugging-port=${port}`,
      ],
      // What this test runs with must not be what the app finds.
      { env: { HOME: process.env.HOME!, PATH: "/usr/bin:/bin" } },
    );
    const announced = () =>
      existsSync(said) ? /^DevTools listening on (ws:\S+)/m.exec(readFileSync(said, "utf8"))?.[1] : undefined;
    await expect.poll(announced, { timeout: 40_000 }).toMatch(new RegExp(`^ws://127\\.0\\.0\\.1:${port}/`));
    const browser = await chromium.connectOverCDP(announced()!);
    const main = () =>
      browser
        .contexts()
        .flatMap((context) => context.pages())
        .find((page) => /tauri(\.localhost|:\/\/localhost)\/(index\.html)?([?#]|$)/.test(page.url()));
    await expect.poll(() => !!main(), { timeout: 30_000 }).toBe(true);
    const page = main()!;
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
    await browser.close();
    await expect.poll(pids, { timeout: 30_000 }).toEqual([]);
  } finally {
    for (const pid of pids()) spawnSync("/bin/kill", ["-9", pid]);
    const support = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support";
    spawnSync(join(support, "lsregister"), ["-u", copy]);
  }
});

test("AGT-45: ask suggests only, auto switches once and leaves the old limit on the original account", async ({
  launch,
}) => {
  const f = fixture(true);
  const now = Date.now(),
    until = Math.floor(now / 1000) + 3600;
  const settings = { agents: { Codex: { accounts: ["red", "green"] } }, providers: { failover: { mode: "ask" } } };
  writeFileSync(join(f.home, ".agents", "app", "settings.json"), JSON.stringify(settings));
  const base = { cwd: f.home, title: "Limits", updated: 1 };
  seedIndex(f.home, [
    { ...base, id: "first", command: ["opencode", "acp"], updated: 3 },
    ...["account", "wait", "stop", "fallback"].map((id) => ({
      ...base,
      id,
      account: id === "account" ? "red" : "",
      command: id === "account" ? ["codex", "app-server"] : ["gemini", "--experimental-acp"],
    })),
  ]);
  for (const id of ["account", "wait", "stop", "fallback"])
    seedSession(f.home, id, [
      { seq: 0, at: now, event: { type: "started", agent_session: id } },
      {
        seq: 1,
        at: now,
        event: { type: "limits", limits: { reached: true, windows: [{ window: "5h", used: 100, resets_at: until }] } },
      },
    ]);
  const app = await launch(f.home, f.env);
  const { page } = app;
  try {
    const read = (id: string) => invoke(page, "session_limits", { id });
    const run = (id: string) => invoke(page, "session_failover", { id, seq: 1 });
    const auto = (when_all_limited: string) =>
      invoke(page, "provider_change", {
        change: { type: "failover", policy: { mode: "auto", when_all_limited, fallback: "codex", resume: false } },
      });
    expect(await read("account")).toMatchObject({
      account: "red",
      suggestion: { type: "switch_account", account: "green" },
    });
    expect(await run("account")).toMatchObject({ done: { type: "nothing" }, limits: { account: "red" } });
    await auto("wait");
    expect(await run("account")).toMatchObject({
      done: { type: "switched_account", from: "red", to: "green" },
      limits: { account: "green", seq: 0, limits: null },
    });
    expect(await run("account")).toMatchObject({ done: { type: "nothing" }, limits: { account: "green" } });
    expect(await run("wait")).toMatchObject({
      done: { type: "nothing" },
      limits: { suggestion: { type: "wait", until } },
    });
    await auto("stop");
    expect(await run("stop")).toMatchObject({ done: { type: "nothing" }, limits: { suggestion: { type: "stop" } } });
    await auto("fallback");
    expect(await run("fallback")).toMatchObject({ done: { type: "switched_agent", name: "Codex" } });
    expect(await run("fallback")).toMatchObject({ done: { type: "nothing" } });
  } finally {
    await app.quit();
  }
});

test("AGT-42: retire only the hidden idle process and resume its native session", async ({ launch }) => {
  test.setTimeout(110000);
  const f = fixture();
  const row = (id: string, name: string, extra = {}) => ({
    id,
    cwd: f.home,
    title: id,
    command: [name, "acp"],
    updated: 1,
    ...extra,
  });
  seedIndex(f.home, [
    row("visible", "opencode", { updated: 5 }),
    row("hidden", "goose"),
    row("parent", "cursor-agent"),
    row("child", "claude-agent-acp", { command: ["claude-agent-acp"], parent: "parent" }),
  ]);
  writeFileSync(join(f.home, ".agents", "app", "settings.json"), JSON.stringify({ hibernate_minutes: 1 }));
  const app = await launch(f.home, f.env);
  const { page } = app;
  try {
    const send = (id: string) => invoke(page, "send_prompt", { id, text: "Inspect fruit.", attachments: [] });
    for (const id of ["visible", "hidden", "parent"]) await send(id);
    const pending = send("child");
    const pid = (name: string) => f.calls().find((call) => call.name === name && call.method === "session/prompt")?.pid;
    await expect.poll(() => pid("claude-agent-acp")).toBeTruthy();
    const idle = pid("goose")!;
    const asleep = () =>
      readIndex(f.home)
        .filter((s) => s.id === "hidden")
        .at(-1)?.asleep === true;
    await expect.poll(() => stopped(idle), { timeout: 85000, intervals: [2000] }).toBe(true);
    expect(asleep()).toBe(true);
    for (const name of ["opencode", "cursor-agent", "claude-agent-acp"]) expect(stopped(pid(name)!), name).toBe(false);
    await send("hidden");
    expect(f.calls().find((call) => call.name === "goose" && call.method === "session/resume")).toMatchObject({
      resume: "goose-id",
    });
    expect(f.calls().filter((call) => call.name === "goose" && call.method === "session/new")).toHaveLength(1);
    await expect.poll(asleep).toBe(false);
    f.release(".done");
    await pending;
  } finally {
    f.release(".done");
    await app.quit();
  }
});

test("AGT-43: a local close cancels the pending permission and awaits process exit after crash recovery", async ({
  launch,
}) => {
  const f = fixture();
  seedIndex(f.home, [
    {
      id: "first",
      title: "Recovered",
      updated: 4,
      cwd: f.home,
      command: ["goose", "acp"],
      agent_session: "goose-id",
      working: true,
    },
  ]);
  seedSession(f.home, "first", [
    { seq: 0, at: 1, event: { type: "user", text: "A previous message", attachments: [] } },
    { seq: 1, at: 2, event: { type: "turn_start" } },
  ]);
  f.release(".ask");
  const app = await launch(f.home, f.env);
  const { page } = app;
  const events = () => readSession(f.home, "first").map((row) => row.event);
  try {
    await invoke(page, "warm_session", { id: "first" });
    await expect.poll(events).toContainEqual(expect.objectContaining({ type: "turn_end", stop_reason: "aborted" }));
    const pending = invoke(page, "send_prompt", { id: "first", text: "Inspect apples", attachments: [] });
    await expect.poll(events).toContainEqual(expect.objectContaining({ type: "permission" }));
    const processId = f.calls().find((call) => call.method === "session/prompt")!.pid;
    await invoke(page, "close_session", { id: "first" });
    expect(stopped(processId)).toBe(true);
    expect(await pending).toBe("cancelled");
    expect(f.calls().some((call) => call.method === "cancelled")).toBe(true);
    expect(events()).toContainEqual(
      expect.objectContaining({
        type: "answered",
        request: "orchard-permission",
        answer: { outcome: { outcome: "cancelled" } },
      }),
    );
    expect(events()).toContainEqual(expect.objectContaining({ type: "turn_end", stop_reason: "cancelled" }));
  } finally {
    await app.quit();
  }
});

test("AGT-40: start in the configured mode before prompting and edit defaults without changing the environment", async ({
  launch,
}) => {
  const f = fixture();
  seedIndex(f.home, [{ id: "first", cwd: f.home, title: "Configured", updated: 1, command: ["opencode", "acp"] }]);
  const settings = join(f.home, ".agents", "app", "settings.json");
  const provider = {
    mode: "plan",
    command: ["opencode", "acp", "--local"],
    args: ["--tag", "June orchard"],
    accent: "#123abc",
    env: { ORCHARD_TAG: "autumn" },
  };
  writeFileSync(
    settings,
    JSON.stringify({ agents: { OpenCode: provider }, sidebar: { sidebarRowLayout: { bottom: ["agents"] } } }),
  );
  const app = await launch(f.home, f.env);
  try {
    const { page } = app;
    await invoke(page, "send_prompt", { id: "first", text: "Read orchard.", attachments: [] });
    const requests = f.calls().filter((call) => call.name === "opencode");
    expect(requests.find((call) => call.method === "session/set_mode")).toMatchObject({ choice: "plan" });
    expect(requests.findIndex((call) => call.method === "session/set_mode")).toBeLessThan(
      requests.findIndex((call) => call.method === "session/prompt"),
    );
    expect(requests.find((call) => call.method === "session/prompt")).toMatchObject({
      tag: "autumn",
      args: ["acp", "--local", "--tag", "June orchard"],
    });
    await expect(page.locator('[data-agent-accent="#123abc"]').first()).toHaveCSS("color", "rgb(18, 58, 188)");
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="opencode"]').click();
    await page.getByText("Agent defaults", { exact: true }).click();
    const accent = page.getByLabel("Agent accent", { exact: true });
    await expect(accent).toHaveValue("#123abc");
    await accent.fill("#9463bd");
    await page.getByRole("button", { name: "Save agent defaults" }).click();
    await expect(page.getByText("Agent defaults saved.", { exact: true })).toBeVisible();
    expect(await invoke(page, "sidebar_views_state", {})).toMatchObject({
      sessions: expect.arrayContaining([
        expect.objectContaining({ id: "first", sidebar: expect.objectContaining({ agentAccent: "#9463bd" }) }),
      ]),
    });
    await expect(
      invoke(page, "provider_save_agent_defaults", { id: "opencode", value: { mode: "full-access" } }),
    ).rejects.toThrow(/Full access/);
    expect(JSON.parse(readFileSync(settings, "utf8")).agents.OpenCode).toMatchObject({
      ...provider,
      accent: "#9463bd",
    });
  } finally {
    await app.quit();
  }
});
test("AGT-40: refuse the first prompt if the agent does not offer the requested mode", async ({ launch }) => {
  const f = fixture();
  seedIndex(f.home, [{ id: "first", cwd: f.home, title: "Configured", updated: 1, command: ["opencode", "acp"] }]);
  writeFileSync(
    join(f.home, ".agents", "app", "settings.json"),
    JSON.stringify({ agents: { OpenCode: { mode: "code" } } }),
  );
  const app = await launch(f.home, f.env);
  try {
    await expect(
      invoke(app.page, "send_prompt", { id: "first", text: "Read orchard.", attachments: [] }),
      // The window may have warmed the agent already. Then this start resumes, and the fixture's resume names no modes.
    ).rejects.toThrow(/did not offer (this value|a starting mode)/);
    expect(f.calls().some((call) => call.method === "session/new")).toBe(true);
    expect(f.calls().some((call) => call.method === "session/prompt")).toBe(false);
  } finally {
    await app.quit();
  }
});
