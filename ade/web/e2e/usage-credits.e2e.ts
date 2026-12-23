import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, invoke, newHome, seedIndex, test, type Launch } from "./app";

// Windows starts its own curl before one on PATH. Only a program in the app's folder comes before that.
const WINDOWS_CURL = join(dirname(process.env.ADE_APP ?? ""), "curl.exe");
test.afterEach(() => rmSync(WINDOWS_CURL, { force: true }));

// Only the two local executables are on PATH. Neither fixture reads a provider profile.
async function open(launch: Launch, enabled = true) {
  const home = newHome(),
    bin = join(home, "bin"),
    root = join(home, ".agents", "app");
  mkdirSync(bin);
  seedIndex(home, [{ id: "sample", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 5 }]);
  writeFileSync(
    join(root, "usage-access.json"),
    JSON.stringify({
      version: 1,
      agents: { codex: { access: enabled ? "allowed" : "denied", at: 1 }, claude: { access: "allowed", at: 1 } },
    }),
  );
  const script = String.raw`
const fs=require("node:fs");
const path=require("node:path");
const mark=name=>fs.appendFileSync(path.join(process.env.HOME,name),"1");
const has=name=>fs.existsSync(path.join(process.env.HOME,name));
if (Object.values(process.env).includes("test-only-value") || process.argv.some(arg=>arg.includes("test-only-value")))process.exit(41);
if(process.argv[2]==="codex"){
 require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params}=JSON.parse(line);
 if(id==null)return;
 let result={};
 if(method==="account/read")result={account:{type:"chatgpt",email:"sample@example.test",planType:"Fixture Pro"}};
 if(method==="account/rateLimits/read" && params.excludeResetCreditDetails===false){
 mark("read-code");
 result={accountId:has("change")?"account-two":"account-one",rateLimitResetCredits:{availableCount:has("used-code")?0:1},rateLimits:{primary:{usedPercent:84,resetsAt:1922222222}}};
 }
 if(method==="account/rateLimitResetCredit/consume"){
 if(!/^[a-f0-9-]{36}$/.test(params.idempotencyKey))process.exit(42);
 mark("used-code");result={outcome:"reset"};
 }
 console.log(JSON.stringify({id,jsonrpc:"2.0",result}));
 });
}else{
 const body=fs.readFileSync(0,"utf8");
 if(!body.includes('header = "Authorization: Bearer test-only-value"')||!body.includes('header = "anthropic-beta: oauth-2025-04-20"'))process.exit(43);
 const send=response=>process.stdout.write(JSON.stringify(response)+"200");
 if(body.includes('url = "https://api.anthropic.com/api/oauth/usage?cedar_ember=1&skip_spend=1"')){
 mark("read-claude");send({plan_type:"Fixture Max",five_hour:{utilization:42},cedar_ember:{eligible:true,next_grant_id:"sample",grants:[{id:"sample",resets_left:has("used-claude")?0:2,usable_now:true,type:"weekly"}]}});
 }else if(body.includes('url = "https://api.anthropic.com/api/organizations/org-test/reset_rate_limits"')){
 const arg=JSON.parse(JSON.parse(body.split("data = ")[1]));
 if(arg.program!=="cedar_ember"||arg.grant_id!=="sample"||!/^[a-f0-9-]{36}$/.test(arg.request_id))process.exit(44);
 mark("used-claude");send({result:"reset"});
 }else process.exit(45);
}
`;
  writeFileSync(join(home, "fixture.cjs"), script);
  // npm puts the script for a Unix shell on Windows too, beside the one Windows runs.
  for (const tool of ["curl", "codex"])
    writeFileSync(join(bin, tool), `#!/bin/sh\nexec "${process.execPath}" "${home}/fixture.cjs" "${tool}" "$@"\n`, {
      mode: 0o755,
    });
  if (process.platform === "win32") {
    writeFileSync(join(bin, "codex.cmd"), `@"${process.execPath}" "${home}\\fixture.cjs" codex %*\r\n`);
    const curl = `fn main() {
    let ran = std::process::Command::new(r"${process.execPath}").arg(r"${home}\\fixture.cjs").arg("curl").status().unwrap();
    std::process::exit(ran.code().unwrap());
}`;
    execFileSync("rustc", ["--crate-name", "curl", "-C", "debuginfo=0", "-o", WINDOWS_CURL, "-"], { input: curl });
  }
  const app = await launch(
    home,
    {
      PATH: bin,
      SHELL: "/bin/sh",
      CODEX_HOME: join(home, ".codex"),
      CLAUDE_CONFIG_DIR: join(home, ".claude"),
      // Keeps a real curl on this computer, should one run after all.
      HTTPS_PROXY: "http://127.0.0.1:9",
    },
    { inheritEnv: false },
  );
  const { page } = app;
  try {
    await page.getByRole("button", { name: "Usage", exact: true }).click();
    await page
      .getByRole("region", { name: "Usage", exact: true })
      .getByRole("group", { name: "Show", exact: true })
      .getByRole("button", { name: "Limits", exact: true })
      .click();
    const region = page.getByRole("region", { name: "Plan and reset credits" });
    await expect(region).toBeVisible();
    return {
      app,
      home,
      region,
      api: (request: Record<string, unknown>) => invoke(page, "usage_credits", { request }),
      count: (file: string) => (existsSync(join(home, file)) ? readFileSync(join(home, file), "utf8").length : 0),
    };
  } catch (error) {
    await app.quit();
    throw error;
  }
}
test("USE-07: consent, confirmation and live account validation for Codex and Claude", async ({ launch }) => {
  const { app, home, region, api, count } = await open(launch);
  try {
    const click = (name: string) => region.getByRole("button", { name, exact: true }).click();
    await expect(api({ provider: "codex", action: "read" })).rejects.toThrow(/Allow usage/);
    await expect(api({ provider: "claude", action: "reset", consent: true })).rejects.toThrow(/Allow usage/);
    expect([count("read-code"), count("read-claude")]).toEqual([0, 0]);
    await click("Read Codex plan");
    await expect(region).toContainText("Fixture Pro");
    await expect(region).toContainText("Session used 84%");
    await click("Use reset");
    await click("Cancel");
    expect(count("used-code")).toBe(0);
    await click("Use reset");
    writeFileSync(join(home, "change"), "1");
    await click("Confirm reset");
    await expect(region).toContainText("account or reset credit changed");
    expect(count("used-code")).toBe(0);
    await click("Read Codex plan");
    await click("Use reset");
    await click("Confirm reset");
    await expect(region).toContainText("Limits reset.");
    expect(count("used-code")).toBe(1);
    await click("Read Codex plan");
    await expect(region).toContainText("Reset credits available — 0");
    expect(count("read-claude")).toBe(0);
    await region.getByLabel("Claude organization ID").fill("org-test");
    await region.getByLabel("Claude usage token").fill("test-only-value");
    await click("Allow Claude for this session");
    await expect(region.getByRole("button", { name: "Remove Claude access" })).toBeVisible();
    expect(count("read-claude")).toBe(0);
    await click("Read Claude plan");
    await expect(region).toContainText("Fixture Max");
    await expect(region).toContainText("Reset credits available — 2");
    await click("Use reset");
    expect(count("used-claude")).toBe(0);
    await click("Confirm reset");
    await expect(region).toContainText("Limits reset.");
    expect(count("used-claude")).toBe(1);
    await expect(region).not.toContainText("test-only-value");
    await click("Remove Claude access");
    await expect(region.getByLabel("Claude usage token")).toHaveValue("");
    await expect(api({ provider: "claude", action: "read", consent: true })).rejects.toThrow(/macOS Keychain/);
    await api({
      provider: "claude",
      action: "configure",
      consent: true,
      organization: "org-test",
      token: "test-only-value",
    });
    await invoke(app.page, "usage_access_set", { input: { choices: [{ agent: "claude", allowed: false }] } });
    await invoke(app.page, "usage_access_set", { input: { choices: [{ agent: "claude", allowed: true }] } });
    await expect(api({ provider: "claude", action: "read", consent: true })).rejects.toThrow(/macOS Keychain/);
    expect(readFileSync(join(home, ".agents", "app", "usage-access.json"), "utf8")).not.toContain("test-only-value");
  } finally {
    await app.quit();
  }
});
test("USE-07: no Codex access and no Claude Keychain fallback", async ({ launch }) => {
  const { app, region, api, count } = await open(launch, false);
  try {
    await expect(region.getByRole("button", { name: "Read Codex plan" })).toHaveCount(0);
    await expect(api({ action: "read", provider: "codex", consent: true })).rejects.toThrow(/Allow usage/);
    await expect(region).toContainText("macOS Keychain");
    await expect(api({ action: "read", provider: "claude", consent: true })).rejects.toThrow(/macOS Keychain/);
    expect([count("read-code"), count("read-claude")]).toEqual([0, 0]);
  } finally {
    await app.quit();
  }
});
