import { existsSync, mkdirSync, writeFileSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { seedSettings } from "./sidebar-helpers";
import { expect, invoke, newHome, readSession, seedIndex, test } from "./app";
test.skip(process.platform === "win32", "The temporary Codex executable uses a POSIX launcher.");
/** A Codex whose CLI login and ChatGPT profile keep their conversations apart, as two `CODEX_HOME`s do. */
function fakeCodex(home: string) {
  const bin = join(home, "bin");
  mkdirSync(bin);
  writeFileSync(join(home, "calls"), "");
  writeFileSync(join(bin, "codex"), `#!/bin/sh\nexec "${process.execPath}" "${home}/fake.cjs" "$@"\n`, { mode: 0o755 });
  writeFileSync(
    join(home, "fake.cjs"),
    String.raw`
const fs=require("node:fs"),path=require("node:path"),dir=process.env.CODEX_HOME||"",managed=path.basename(dir).startsWith("codex-chatgpt-");
const marker=path.join(dir,"fixture-ok"),threads=path.join(managed?dir:__dirname,"fixture-threads"),who=managed?"private":"existing";
if(process.argv.includes("--version")){console.log("codex 0.165.0");process.exit(0)}
if(process.argv[2]==="login"){
 if(!managed||dir!==process.env.CODEX_SQLITE_HOME||process.argv[3]!=="--device-auth"||process.env.OPENAI_API_KEY||process.env.CODEX_API_KEY) process.exit(1);
 if(!fs.existsSync(__dirname+"/allow")){console.log("Waiting");setInterval(()=>{},1000);}
 else {fs.writeFileSync(marker,"");process.exit(0)}
}else{
 const send=m=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...m})+"\n");
 const known=()=>fs.existsSync(threads)?fs.readFileSync(threads,"utf8").split("\n").filter(Boolean):[];
 const rateLimits={primary:{usedPercent:42,windowDurationMins:300,resetsAt:Math.floor(Date.now()/1000)+3600},secondary:{usedPercent:15,windowDurationMins:10080,resetsAt:Math.floor(Date.now()/1000)+86400}};
 let turns=0;
 require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params}=JSON.parse(line);
 if(id===undefined)return;
 fs.appendFileSync(__dirname+"/calls",who+":"+method+"\n");
 if(method==="thread/resume"&&!known().includes(params.threadId))return send({id,error:{code:-32600,message:"no rollout found for thread id "+params.threadId}});
 if(method==="turn/start"){
  const text=params.input.map(i=>i.text||"").join(" "),turn={id:"turn-"+process.pid+"-"+(++turns)},at={threadId:params.threadId,turnId:turn.id};
  fs.appendFileSync(__dirname+"/prompts",JSON.stringify({who,text})+"\n");
  send({id,result:{turn}});
  send({method:"account/rateLimits/updated",params:{rateLimits}});
  if(text.endsWith("Use it up")){
   send({method:"error",params:{...at,willRetry:false,error:{message:"You've hit your usage limit.",codexErrorInfo:"usageLimitExceeded"}}});
   return send({method:"turn/completed",params:{threadId:params.threadId,turn:{...turn,status:"failed",error:{message:"You've hit your usage limit.",codexErrorInfo:"usageLimitExceeded"}}}});
  }
  send({method:"item/agentMessage/delta",params:{...at,delta:"Answer from the "+who+" login"}});
  return send({method:"turn/completed",params:{threadId:params.threadId,turn:{...turn,status:"completed"}}});
 }
 let thread=params?.threadId;
 if(method==="thread/start"){thread=who+"-"+process.pid;fs.appendFileSync(threads,thread+"\n");}
 const result=method==="initialize"?{userAgent:"ade/0.165.0"}:
 method==="account/read"?{account:{type:!managed||fs.existsSync(marker)?"chatgpt":"apiKey"}}:
 method==="model/list"?{data:[{model:"fixture",displayName:"Fixture",serviceTiers:["fast","ultrafast"],additionalSpeedTiers:["fast"]}],nextCursor:null}:
 method==="thread/start"||method==="thread/resume"?{thread:{id:thread},model:"fixture"}:
 method==="account/rateLimits/read"?{rateLimits}:{};
 send({id,result});
 });
}`,
  );
  return { bin, log: join(home, "calls") };
}

async function openCodex(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  await page
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Providers", exact: true })
    .click();
  await page.locator('[data-provider="codex"]').click();
}

test("AGT-04: verify a separate ChatGPT profile, hide paid tiers and switch back to the existing CLI", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, []);
  const { bin, log } = fakeCodex(home);
  const app = await launch(home, { PATH: bin, SHELL: "/bin/sh" }, { inheritEnv: false }),
    { page } = app;
  const action = (action: string) => invoke(page, "provider_chatgpt", { account: "", action });
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const tier = async (managed: boolean) => {
    const id = String(await invoke(page, "start_session", { command: ["codex", "app-server"], cwd: home }));
    await invoke(page, "warm_session", { id });
    const set = (value: string) =>
      invoke(page, "set_option", { id, option: { id: "serviceTier", category: "other" }, value, confirmed: true });
    for (const value of ["fast", "ultrafast"]) {
      if (managed) await expect(set(value)).rejects.toThrow();
      else await set(value);
    }
  };
  try {
    await openCodex(page);
    await expect(action("activate")).rejects.toThrow(/did not confirm/);
    const connect = button("Connect a ChatGPT account instead");
    await connect.click();
    await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).last().click();
    await expect(page.getByTestId("provider-auth-terminal")).toHaveCount(0);
    expect(await action("read")).toMatchObject({ active: false });
    writeFileSync(join(home, "allow"), "");
    await connect.click();
    await page.getByRole("dialog").getByRole("button", { name: "Done", exact: true }).click();
    await expect(button("Manage usage")).toBeVisible();
    expect(await action("read")).toMatchObject({ active: true });
    await expect(button("Sign in with API key")).toHaveCount(0);
    await tier(true);
    await button("Use existing CLI").click();
    await expect(connect).toBeVisible();
    expect(await action("read")).toMatchObject({ active: false });
    await tier(false);
    const calls = readFileSync(log, "utf8");
    expect(calls).toContain("private:thread/start");
    expect(calls).toContain("existing:thread/start");
    expect(calls).toContain("existing:account/rateLimits/read");
    expect(calls).not.toContain("private:account/rateLimits/read");
  } finally {
    await app.quit();
  }
});

test("AGT-04: speed options and limit bars give way to Manage usage, and a thread keeps its history across the switch", async ({
  launch,
}) => {
  const home = newHome();
  const { bin } = fakeCodex(home);
  writeFileSync(join(home, "allow"), "");
  const browser = join(home, "browser.log");
  seedIndex(home, [{ id: "chat", title: "Orchard", cwd: home, command: ["codex", "app-server"], updated: 1 }]);
  seedSettings(home, { thread_details: true, sidebar: { threadDetailsItems: { usage: true } } });
  // Codex's own history stays closed: the limits here are what this thread's agent reported.
  const denied = { access: "denied", at: 1 };
  writeFileSync(
    join(home, ".agents", "app", "usage-access.json"),
    JSON.stringify({ version: 1, agents: { claude: denied, codex: denied } }),
  );
  const app = await launch(
    home,
    { PATH: bin + ":/usr/bin:/bin", SHELL: "/bin/sh", ADE_FAKE_BROWSER: browser },
    { inheritEnv: false },
  );
  const { page } = app;
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 1900,
    height: 900,
    deviceScaleFactor: 1,
    mobile: false,
  });
  const links = () => (existsSync(browser) ? readFileSync(browser, "utf8").trim().split("\n") : []);
  const prompts = () =>
    readFileSync(join(home, "prompts"), "utf8")
      .trim()
      .split("\n")
      .map((line) => JSON.parse(line) as { who: string; text: string });
  const composer = page.getByRole("form", { name: "Composer" });
  const speed = composer.getByRole("button", { name: /^Service Tier/ });
  const limits = page
    .getByRole("region", { name: "Thread details", exact: true })
    .getByRole("region", { name: "Usage limits", exact: true });
  const usage = page.getByRole("region", { name: "Usage", exact: true });
  const chat = page.getByTestId("chat");
  const send = async (text: string) => {
    await page.getByRole("textbox", { name: "Message", exact: true }).fill(text);
    await page.keyboard.press("Enter");
  };
  const openUsage = async () => {
    await page.getByRole("button", { name: "Usage", exact: true }).click();
    await usage
      .getByRole("group", { name: "Show", exact: true })
      .getByRole("button", { name: "Limits", exact: true })
      .click();
  };
  const closeSettings = () =>
    page
      .getByRole("region", { name: "Settings", exact: true })
      .getByRole("button", { name: "Done", exact: true })
      .click();
  const closeUsage = async () => {
    await page.keyboard.press("Escape");
    await expect(usage).toHaveCount(0);
  };
  const models = async () => {
    await composer.getByRole("button", { name: /^Model: / }).click();
    const menu = page.getByRole("menu").filter({ has: page.locator("[data-model-picker-content]") });
    await expect(menu.getByRole("menuitemradio", { name: "Fixture" })).toBeVisible();
    return menu;
  };
  page.setDefaultTimeout(10_000);
  // The CLI's own login: speed options, both windows and no link.
  await send("Plant an apple tree");
  await expect(chat.getByText("Answer from the existing login")).toBeVisible();
  await speed.click();
  for (const name of ["Standard", "Fast", "Ultrafast"])
    await expect(page.getByRole("menu").getByText(name, { exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await limits.getByRole("button", { name: /^Codex/ }).click();
  await expect(limits.getByRole("button", { name: /^Session: 58% left/ })).toBeVisible();
  await expect(limits.getByRole("button", { name: /^Weekly: 85% left/ })).toBeVisible();
  let menu = await models();
  await expect(menu.getByText("Using ChatGPT plan")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await openUsage();
  await expect(usage.getByRole("progressbar", { name: /^Codex/ })).toHaveCount(2);
  await expect(usage.getByRole("button", { name: "Manage usage" })).toHaveCount(0);
  await closeUsage();

  await openCodex(page);
  await page.getByRole("button", { name: "Connect a ChatGPT account instead" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Done", exact: true }).click();
  const manage = page.getByRole("region", { name: "ChatGPT connection" }).getByRole("button", { name: "Manage usage" });
  await manage.click();
  await expect.poll(links).toEqual(["https://chatgpt.com/#settings/Usage"]);
  await closeSettings();

  // The same thread goes on with its history on the ChatGPT connection.
  await send("Water it");
  await expect(chat.getByText("Answer from the private login")).toBeVisible();
  await expect(chat.getByText("Handed off from the Codex CLI login to the ChatGPT connection")).toBeVisible();
  expect(prompts().at(-1)).toMatchObject({ who: "private", text: expect.stringContaining("Plant an apple tree") });
  await expect(speed).toHaveCount(0);
  await expect(limits.getByText("Using ChatGPT plan")).toBeVisible();
  await expect(limits.getByRole("button", { name: /% left/ })).toHaveCount(0);
  await limits.getByRole("button", { name: "Manage usage" }).click();
  await expect.poll(links).toHaveLength(2);
  menu = await models();
  await expect(menu.getByText("Using ChatGPT plan")).toBeVisible();
  await menu.getByText("Using ChatGPT plan").hover();
  await expect(page.getByRole("tooltip")).toContainText("Fast and Ultrafast are unavailable");
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "agt04-menu.png") });
  await menu.getByRole("menuitem", { name: "Manage usage" }).click();
  await expect.poll(links).toHaveLength(3);
  await openUsage();
  await expect(usage.getByText("ChatGPT shared usage")).toBeVisible();
  await expect(usage.getByRole("progressbar")).toHaveCount(0);
  await usage.getByRole("button", { name: "Manage usage" }).click();
  await expect.poll(links).toHaveLength(4);
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "agt04-usage.png") });
  await closeUsage();

  // A used-up plan says so without a bar, and is over once Codex answers again.
  await send("Use it up");
  const banner = page.getByRole("alert", { name: "Usage limit reached", exact: true });
  await expect(banner).toContainText("ChatGPT usage limit reached");
  await expect(banner.getByRole("progressbar")).toHaveCount(0);
  await banner.getByRole("button", { name: "Manage usage" }).click();
  await expect.poll(links).toHaveLength(5);
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "agt04-limit.png") });
  expect(new Set(links()).size).toBe(1);
  await send("Pick the apples");
  await expect(chat.getByText("Answer from the private login")).toHaveCount(2);
  await expect(banner).toHaveCount(0);

  // Back on the CLI's login, everything returns and the history came along.
  await openCodex(page);
  await page.getByRole("button", { name: "Use existing CLI" }).click();
  await expect(page.getByRole("button", { name: "Connect a ChatGPT account instead" })).toBeVisible();
  await closeSettings();
  await send("Make a pie");
  await expect(chat.getByText("Handed off from the ChatGPT connection to the Codex CLI login")).toBeVisible();
  await expect
    .poll(() => prompts().at(-1))
    .toMatchObject({ who: "existing", text: expect.stringContaining("Pick the apples") });
  const answers = () =>
    readSession(home, "chat").filter((record) => JSON.stringify(record).includes("Answer from the existing login"));
  await expect.poll(answers).toHaveLength(2);
  // The list keeps only the end of a long thread, so the first answer may be gone from it.
  await expect(chat.getByText("Answer from the existing login").last()).toBeVisible();
  await expect(banner).toHaveCount(0);
  await expect(speed).toBeVisible();
  await expect(limits.getByRole("button", { name: /^Session: 58% left/ })).toBeVisible();
  menu = await models();
  await expect(menu.getByText("Using ChatGPT plan")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await openUsage();
  await expect(usage.getByRole("progressbar", { name: /^Codex/ })).toHaveCount(2);
  await expect(usage.getByText("ChatGPT shared usage")).toHaveCount(0);
  await closeUsage();
  expect(
    readSession(home, "chat").filter((record) => (record.event as { type: string }).type === "handoff"),
  ).toHaveLength(2);
  // A failure must show itself, not the shutdown after it: the fixture ends an app a failed test leaves.
  await app.quit();
});
