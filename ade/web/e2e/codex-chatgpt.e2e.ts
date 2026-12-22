import { mkdirSync, writeFileSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";
test.skip(process.platform === "win32", "The temporary Codex executable uses a POSIX launcher.");
test("AGT-04: verify a separate ChatGPT profile, hide paid tiers and switch back to the existing CLI", async ({
  launch,
}) => {
  const home = newHome(),
    bin = join(home, "bin"),
    log = join(home, "calls");
  seedIndex(home, []);
  mkdirSync(bin);
  writeFileSync(log, "");
  writeFileSync(join(bin, "codex"), `#!/bin/sh\nexec "${process.execPath}" "${home}/fake.cjs" "$@"\n`, { mode: 0o755 });
  writeFileSync(
    join(home, "fake.cjs"),
    String.raw`
const fs=require("node:fs"),path=require("node:path"),dir=process.env.CODEX_HOME||"",managed=path.basename(dir).startsWith("codex-chatgpt-");
const marker=path.join(dir,"fixture-ok");
if(process.argv.includes("--version")){console.log("codex 0.165.0");process.exit(0)}
if(process.argv[2]==="login"){
 if(!managed||dir!==process.env.CODEX_SQLITE_HOME||process.argv[3]!=="--device-auth"||process.env.OPENAI_API_KEY||process.env.CODEX_API_KEY) process.exit(1);
 if(!fs.existsSync(__dirname+"/allow")){console.log("Waiting");setInterval(()=>{},1000);}
 else {fs.writeFileSync(marker,"");process.exit(0)}
}else{
 require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method}=JSON.parse(line);
 if(id===undefined)return;
 fs.appendFileSync(__dirname+"/calls",(managed?"private":"existing")+":"+method+"\n");
 const result=method==="initialize"?{userAgent:"ade/0.165.0"}:
 method==="account/read"?{account:{type:!managed||fs.existsSync(marker)?"chatgpt":"apiKey"}}:
 method==="model/list"?{data:[{model:"fixture",displayName:"Fixture",serviceTiers:["fast","ultrafast"],additionalSpeedTiers:["fast"]}],nextCursor:null}:
 method==="thread/start"?{thread:{id:"thread"},model:"fixture"}:
 method==="account/rateLimits/read"?{rateLimits:{primary:{usedPercent:42,windowDurationMins:300},secondary:{usedPercent:15,windowDurationMins:10080}}}:{};
 process.stdout.write(JSON.stringify({jsonrpc:"2.0",id,result})+"\n");
 });
}`,
  );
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
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="codex"]').click();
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
