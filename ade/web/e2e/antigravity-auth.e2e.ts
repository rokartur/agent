import { storeBlob, silentWav } from "./media-fixtures";
import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, test, type Launch } from "./app";

test.skip(process.platform === "win32", "The fake CLI is a POSIX executable.");
async function setup(launch: Launch, trust?: boolean, extra: Record<string, string> = {}, tools?: string) {
  const home = newHome(),
    root = join(home, ".agents", "app"),
    bin = join(root, "antigravity-runtime"),
    program = join(home, "bridge.cjs"),
    log = join(home, "calls.jsonl");
  mkdirSync(bin, { recursive: true });
  writeFileSync(join(bin, "version"), "1.5.22");
  writeFileSync(join(bin, "agy"), `#!/bin/sh\nexec "${process.execPath}" "${program}" "${log}" "$@"\n`, {
    mode: 0o755,
  });
  writeFileSync(log, "");
  writeFileSync(
    program,
    String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
const record=chosen=>require("node:fs").appendFileSync(process.argv[2],JSON.stringify({chosen,hasKey:!!(process.env.GEMINI_API_KEY||process.env.GOOGLE_API_KEY),hasCloud:!!process.env.GOOGLE_CLOUD_PROJECT,home:process.env.GEMINI_HOME,args:process.argv.slice(3)})+"\n");
if(process.argv.includes("--version")){console.log("agy 1.5.22");process.exit(0);}
if(process.argv.includes("usage")){
 const path=require("node:path"),fs=require("node:fs");
 const profile=fs.realpathSync(path.join(process.env.HOME,".gemini","antigravity-cli"));
 if(!profile.endsWith("/accounts/Antigravity/.default/antigravity-acp"))process.exit(1);
 record("usage");
 console.log(JSON.stringify({status:"SUCCESS",command:{name:"usage",data:{groups:[{name:"Gemini models",buckets:[{id:"gemini-5h",window:"5h",remaining_fraction:0.75}]}]}}}));
 process.exit(0);
}
if(process.argv.includes("--login")){record("login"); console.log("Enter the fixture code");process.stdin.once("data",line=>{const code=line.toString().trim();if(!code.startsWith("sample"))process.exit(1);
 const dir=require("node:path").join(process.env.GEMINI_HOME,"antigravity-acp");require("node:fs").writeFileSync(require("node:path").join(dir,"antigravity-oauth-token"),code);record("completed");process.exit(0);});}
else if(process.argv[3]==="acp"){
const sessionId="test-session";
require("node:readline").createInterface({input:process.stdin}).on("line",async line=>{
  const {id,method,params}=JSON.parse(line);
  if(method==="initialize")return send({id,result:{protocolVersion:1,agentCapabilities:{promptCapabilities:{audio:!process.env.GEMINI_HOME.endsWith("/blue"),embeddedContext:true,image:true}},authMethods:["oauth-personal","oauth-business","gemini-api-key","agent-platform"].map(id=>({id}))}});
  if(method==="authenticate")record(params.methodId);
  if(method==="session/new"){
    if(require("node:fs").existsSync(require("node:path").join(__dirname,".gemini"))){
      record({fixture:params.mcpServers.some(server=>server.name==="orchard-fixture")});
    }
    send({id,result:{sessionId,configOptions:[{id:"model",category:"model",name:"Model",type:"select",currentValue:"fixture",options:[{name:"Fixture",value:"fixture"}]}]}});
    return send({method:"session/update",params:{sessionId,update:{sessionUpdate:"available_commands_update",availableCommands:["goal","plan","compact","clear"].map(name=>({name,description:name}))}}});
  }
  if(method==="session/prompt"){
    if(params.prompt[0]?.text?.startsWith("/"))record(params.prompt[0].text.trim());
    if(params.prompt.length>1)record(params.prompt.slice(1).map(block=>({type:block.type,mime:block.mimeType,name:block.name})));
    let text="Fixture complete";
    if(process.env.ORCHARD_SERVICE){
      const token=require("node:path").join(process.env.GEMINI_HOME,"antigravity-acp","antigravity-oauth-token");
      const stored=require("node:fs").existsSync(token)?require("node:fs").readFileSync(token,"utf8"):"";
      const answer=await fetch(process.env.ORCHARD_SERVICE,{headers:{"x-gemini":process.env.GEMINI_API_KEY||"","x-vertex":process.env.GOOGLE_API_KEY||"",authorization:stored}});
      text=await answer.text();
    }
    send({method:"session/update",params:{sessionId,update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text}}}});
    return send({id,result:{stopReason:"end_turn"}});
  }
  send({id,result:{}});
});}
`,
  );
  const accounts = ["red", "blue", "vertex"];
  seedIndex(home, [
    { id: "sample", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 5 },
    ...accounts.map((account, i) => ({
      id: account,
      title: account,
      cwd: home,
      command: ["agy", "acp"],
      account,
      updated: i + 1,
    })),
  ]);
  writeFileSync(join(root, "settings.json"), JSON.stringify({ agents: { Antigravity: { accounts } } }));
  if (trust !== undefined) {
    const config = join(home, ".gemini", "config");
    mkdirSync(join(config, "skills"), { recursive: true });
    writeFileSync(
      join(config, "mcp_config.json"),
      JSON.stringify({ mcpServers: { "orchard-fixture": { command: "unused-fixture" } } }),
    );
    writeFileSync(join(home, ".gemini", "AGENTS.md"), "fixture rules");
    writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify({ trusted_projects: trust ? [home] : [] }));
  }
  const app = await launch(
    home,
    {
      PATH: [...(tools ? [tools] : []), bin, "/usr/bin:/bin:/usr/sbin:/sbin"].join(":"),
      GEMINI_API_KEY: "fake-ambient",
      GOOGLE_API_KEY: "fake-ambient",
      GOOGLE_CLOUD_PROJECT: "ignore-ambient",
      ...extra,
    },
    { inheritEnv: false },
  );
  return {
    app,
    home,
    root,
    calls: () =>
      readFileSync(log, "utf8")
        .split("\n")
        .filter(Boolean)
        .map((row) => JSON.parse(row)),
  };
}
test("AGT-11: ACP connections use independent profiles without ambient Google keys", async ({ launch }) => {
  const { app, root, calls } = await setup(launch);
  const { page } = app;
  try {
    const save = (account: string, method: string, project = "", location = "") =>
      invoke(page, "provider_antigravity_auth", { account, value: { method, project, location } });
    await expect(save("red", "gemini-api-key")).rejects.toThrow(/GEMINI_API_KEY/);
    await expect(save("red", "agent-platform")).rejects.toThrow(/GOOGLE_API_KEY/);
    await expect(save("blue", "oauth-business", "demo")).rejects.toThrow(/project and location/);
    for (const [account, chosen, project, location] of [
      ["red", "oauth-personal", "", ""],
      ["blue", "oauth-business", "demo", "us-central1"],
      ["vertex", "agent-platform", "test", "global"],
    ] as const) {
      await save(account, chosen, project, location);
      await invoke(page, "send_prompt", { id: account, text: "Hello", attachments: [] });
      const home = join(root, "accounts", "Antigravity", account);
      await expect.poll(calls).toContainEqual({
        chosen,
        home,
        args: ["acp", "--gemini-dir", home, "--app-data-dir", "antigravity-acp"],
        hasKey: false,
        hasCloud: false,
      });
      expect(JSON.parse(readFileSync(join(home, "antigravity-acp", "settings.json"), "utf8"))).toEqual({
        auth: { type: chosen },
        ...(project ? { gcp: { project, location } } : {}),
      });
    }
  } finally {
    await app.quit();
  }
});
test("AGT-11: remote Google login terminal and Enterprise settings", async ({ launch }) => {
  const { app, calls } = await setup(launch);
  const { page } = app;
  page.setDefaultTimeout(5200);
  try {
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="antigravity"]').click();
    await page.getByRole("button", { name: "Sign in with Google" }).click();
    await expect
      .poll(calls)
      .toContainEqual(expect.objectContaining({ chosen: "login", hasKey: false, hasCloud: false }));
    await page.locator(".xterm").click();
    await page.keyboard.type("sample");
    await page.keyboard.press("Enter");
    await expect.poll(calls).toContainEqual(expect.objectContaining({ chosen: "completed" }));
    await page
      .getByRole("region", { name: "Providers", exact: true })
      .getByRole("button", { name: "Done", exact: true })
      .click();
    await page.getByLabel("Antigravity sign-in method").click();
    await page.getByRole("option", { name: "Gemini Enterprise" }).click();
    await page.getByLabel("GCP project").fill("demo");
    await page.getByLabel("GCP location").fill("us-central1");
    await page.getByRole("button", { name: "Save connection" }).click();
    await expect(page.getByText("Connection saved for new sessions.")).toBeVisible();
  } finally {
    await app.quit();
  }
});

/** A service that knows its callers by their credential alone, and answers each with its name. */
async function service(known: Record<string, string>) {
  const seen: { gemini: string; vertex: string; google: string }[] = [];
  const server = createServer((request, response) => {
    const header = (name: string) => String(request.headers[name] ?? "");
    const call = { gemini: header("x-gemini"), vertex: header("x-vertex"), google: header("authorization") };
    seen.push(call);
    const given = Object.values(call).filter(Boolean);
    response.end(given.length === 1 && known[given[0]!] ? `Answer for ${known[given[0]!]}` : "Refused");
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  return { seen, url: `http://127.0.0.1:${(server.address() as AddressInfo).port}/`, close: () => server.close() };
}

/** Stand-ins for the Keychain, the system keyring of Linux and 1Password, which hold the keys of three accounts. */
function keyTools() {
  const tools = join(newHome(), "tools");
  mkdirSync(tools);
  const tool = (name: string, body: string) =>
    writeFileSync(join(tools, name), `#!/bin/sh\n${body}\n`, { mode: 0o755 });
  tool("security", `case "$3" in red|vertex) echo "raw-$3";; *) exit 44;; esac`);
  tool("secret-tool", `case "$3" in red|vertex) echo "raw-$3";; *) exit 1;; esac`);
  tool("op", `for last; do :; done; [ "$last" = op://orchard/blue/key ] || exit 1; printf raw-blue`);
  return tools;
}

async function ask(page: Page, id: string, text: string) {
  await page.locator(`[data-session="${id}"]`).click();
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  await draft.fill(text);
  await draft.press("Enter");
}

test("AGT-11: key accounts answer with their own key, never with the ambient one, and no file holds a key", async ({
  launch,
}) => {
  const keys = { "raw-red": "red", "raw-blue": "blue", "raw-vertex": "vertex", "fake-ambient": "the ambient key" };
  const local = await service(keys);
  const tools = keyTools();
  const { app, home, root } = await setup(launch, undefined, { ORCHARD_SERVICE: local.url }, tools);
  const { page } = app;
  try {
    const save = (account: string, method: string, key: string) =>
      invoke(page, "provider_antigravity_auth", { account, value: { method, key } });
    await save("red", "gemini-api-key", "keychain:red");
    await save("blue", "gemini-api-key", "op://orchard/blue/key");
    await save("vertex", "agent-platform", "keychain:vertex");
    for (const account of ["red", "blue", "vertex"]) {
      await ask(page, account, "Who am I?");
      await expect(page.getByTestId("chat").getByText(`Answer for ${account}`)).toBeVisible();
    }
    expect(local.seen).toEqual([
      { gemini: "raw-red", vertex: "", google: "" },
      { gemini: "raw-blue", vertex: "", google: "" },
      { gemini: "", vertex: "raw-vertex", google: "" },
    ]);
  } finally {
    await app.quit();
    local.close();
  }
  for (const key of ["raw-red", "raw-blue", "raw-vertex"])
    expect(spawnSync("/usr/bin/grep", ["-rlaF", key, join(home, ".agents")], { encoding: "utf8" }).stdout).toBe("");
  expect(readFileSync(join(root, "settings.json"), "utf8")).toContain("keychain:red");
});

test("AGT-11: a key that cannot be read stops the session instead of using the ambient key", async ({ launch }) => {
  const local = await service({ "fake-ambient": "the ambient key" });
  const { app } = await setup(launch, undefined, { ORCHARD_SERVICE: local.url }, keyTools());
  const { page } = app;
  try {
    await invoke(page, "provider_antigravity_auth", {
      account: "red",
      value: { method: "gemini-api-key", key: "keychain:missing" },
    });
    await ask(page, "red", "Who am I?");
    await expect(page.getByText(/Cannot read the secret for GEMINI_API_KEY/).first()).toBeVisible();
    expect(local.seen).toEqual([]);
  } finally {
    await app.quit();
    local.close();
  }
});

test("AGT-11: two Google accounts sign in with their own remote codes and answer as themselves", async ({ launch }) => {
  const local = await service({ "sample-red": "red", "sample-blue": "blue", "fake-ambient": "the ambient key" });
  const { app, calls, root } = await setup(launch, undefined, { ORCHARD_SERVICE: local.url });
  const { page } = app;
  page.setDefaultTimeout(10_000);
  try {
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="antigravity"]').click();
    for (const account of ["red", "blue"]) {
      await page.getByRole("button", { name: `Show ${account}`, exact: true }).click();
      await page.getByRole("button", { name: "Sign in with Google" }).click();
      const home = join(root, "accounts", "Antigravity", account);
      await expect.poll(calls).toContainEqual(expect.objectContaining({ chosen: "login", home, hasKey: false }));
      await page.locator(".xterm").click();
      await page.keyboard.type(`sample-${account}`);
      await page.keyboard.press("Enter");
      await expect.poll(calls).toContainEqual(expect.objectContaining({ chosen: "completed", home, hasKey: false }));
      expect(readFileSync(join(home, "antigravity-acp", "antigravity-oauth-token"), "utf8")).toBe(`sample-${account}`);
      await page
        .getByRole("region", { name: "Providers", exact: true })
        .getByRole("button", { name: "Done", exact: true })
        .click();
    }
    await page
      .getByRole("region", { name: "Settings", exact: true })
      .getByRole("button", { name: "Done", exact: true })
      .click();
    for (const account of ["red", "blue"]) {
      await ask(page, account, "Who am I?");
      await expect(page.getByTestId("chat").getByText(`Answer for ${account}`)).toBeVisible();
    }
    expect(local.seen).toEqual(
      ["red", "blue"].map((account) => ({ gemini: "", vertex: "", google: `sample-${account}` })),
    );
  } finally {
    await app.quit();
    local.close();
  }
});

test("AGT-12: Antigravity negotiates audio before the first turn and links videos", async ({ launch }) => {
  const { app, root, calls } = await setup(launch);
  const { page } = app;
  try {
    const home = join(root, "..", "..");
    const attachments = [
      storeBlob(home, "sample.wav", silentWav(0.1)),
      storeBlob(home, "clip.mp4", Buffer.from("0000ftypisom")),
    ];
    for (const id of ["red", "blue"]) {
      await invoke(page, "send_prompt", { id, text: "Hello", attachments });
      const sound = id === "red" ? { type: "audio", mime: "audio/wav" } : { type: "resource_link", name: "sample.wav" };
      await expect
        .poll(calls)
        .toContainEqual(expect.objectContaining({ chosen: [sound, { type: "resource_link", name: "clip.mp4" }] }));
    }
  } finally {
    await app.quit();
  }
});
test("AGT-12: limits run on demand with the selected Google profile only", async ({ launch }) => {
  const { app, calls } = await setup(launch);
  const { page } = app;
  page.setDefaultTimeout(5800);
  try {
    await expect(invoke(page, "provider_antigravity_usage", { account: "", confirmed: false })).rejects.toThrow(
      /Request limits/,
    );
    await invoke(page, "provider_antigravity_auth", {
      account: "vertex",
      value: { method: "agent-platform", project: "test", location: "global" },
    });
    await expect(invoke(page, "provider_antigravity_usage", { account: "vertex", confirmed: true })).rejects.toThrow(
      /Google/,
    );
    await invoke(page, "provider_antigravity_auth", { account: "", value: { method: "oauth-personal" } });
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="antigravity"]').click();
    const check = page.getByRole("button", { name: "Check Antigravity limits" });
    await expect(check).toBeVisible();
    expect(calls()).toEqual([]);
    await check.click();
    await expect(page.getByText("25% used", { exact: true })).toBeVisible();
    expect(calls()).toEqual([expect.objectContaining({ chosen: "usage", hasKey: false, hasCloud: false })]);
  } finally {
    await app.quit();
  }
});

for (const trust of [false, true])
  test(
    "AGT-12: global MCP checks trust, a per-account switch and the session type · trusted=" + trust,
    async ({ launch }) => {
      const { app, root, calls } = await setup(launch, trust);
      const { page } = app;
      try {
        await invoke(page, "provider_antigravity_auth", {
          account: "red",
          value: { method: "oauth-personal", globalMcp: true },
        });
        await expect(invoke(page, "forge_write", { id: "red", kind: "commit", paths: [] })).rejects.toThrow(
          /global MCP servers/,
        );
        const status = await invoke(page, "provider_status", {
          id: "antigravity",
          account: "red",
          refresh: true,
          loadModels: true,
        });
        expect(status).toMatchObject({ models: [{ id: "fixture", name: "Fixture" }] });
        const requests = () =>
          calls()
            .map((c) => c.chosen)
            .filter((value) => typeof value === "object");
        expect(requests()).toEqual([{ fixture: false }]);
        for (const id of ["red", "blue"]) {
          await invoke(page, "send_prompt", { id, text: "Hello", attachments: [] });
          const profile = join(root, "accounts", "Antigravity", id);
          expect(readFileSync(join(profile, "AGENTS.md"), "utf8")).toEqual("fixture rules");
          expect(JSON.parse(readFileSync(join(profile, "config", "skills.json"), "utf8")).entries).toContainEqual({
            path: join(root, "..", "..", ".gemini", "config", "skills"),
          });
        }
        expect(requests()).toEqual([{ fixture: false }, { fixture: trust }, { fixture: false }]);
      } finally {
        await app.quit();
      }
    },
  );
test("AGT-12: advertised Antigravity commands reach the CLI and unsupported goal controls stay local", async ({
  launch,
}) => {
  const { app, calls } = await setup(launch);
  const { page } = app;
  page.setDefaultTimeout(5800);
  try {
    await page.locator('[data-session="red"]').click();
    const draft = page.getByRole("textbox", { name: "Message", exact: true });
    const submit = async (message: string) => {
      await draft.fill(message);
      await draft.press("Enter");
    };
    await submit("Start");
    await expect(page.getByTestId("chat").getByText("Fixture complete", { exact: true })).toBeVisible();
    await expect(
      invoke(page, "set_option", {
        id: "red",
        option: { id: "model", category: "model", choices: [{ value: "injected" }] },
        value: "injected",
      }),
    ).rejects.toThrow(/did not offer/);
    for (const command of ["/plan", "/compact", "/clear", "/goal Test objective"]) {
      await submit(command + " ");
      await expect.poll(calls).toContainEqual(expect.objectContaining({ chosen: command }));
      await expect(draft).toHaveValue("");
    }
    await submit("/goal pause ");
    await expect(page.getByText(/Antigravity needs a goal objective/).first()).toBeVisible();
    expect(calls().map((c) => c.chosen)).not.toContain("/goal pause");
  } finally {
    await app.quit();
  }
});
