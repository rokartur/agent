// What a release offers: Agent and Antigravity, each with as many accounts as the user adds. The other suites launch
// with `ADE_ALL_PROVIDERS`, which this one turns off. Every file is in a home of its own and no key is real.
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, show, test } from "./app";

test.skip(process.platform === "win32", "The fake CLIs are POSIX executables.");

const OFFERED = { ADE_ALL_PROVIDERS: "off" };

/** A home whose PATH has an `agent` and an `agy` that only answer `--version`, and `agent` with `usage.json` its limits. */
function setUp() {
  const home = newHome();
  const bin = join(home, "fake-bin");
  mkdirSync(bin, { recursive: true });
  for (const name of ["agent", "agy"])
    writeFileSync(
      join(bin, name),
      `#!/bin/sh\n[ "$1" = --version ] && echo "${name} 9.9.9" && exit 0\n[ "$1" = --account-usage ] && exec cat "${join(home, "usage.json")}"\nexit 1\n`,
      { mode: 0o755 },
    );
  writeFileSync(join(home, "usage.json"), "[]");
  const env = { ...OFFERED, PATH: [bin, "/usr/bin", "/bin", "/usr/sbin", "/sbin"].join(":") };
  const json = (name: string) => JSON.parse(readFileSync(join(home, ".agents", name), "utf8"));
  return { home, env, json };
}

async function openProviders(page: Page) {
  await show(page, "/settings/providers");
  const region = page.getByRole("region", { name: "Providers", exact: true });
  await expect(region.getByRole("region", { name: "Accounts" }).first()).toBeVisible({ timeout: 20_000 });
  return region;
}

test("Providers offers Agent and Antigravity only; API keys are added, ordered and removed", async ({ launch }) => {
  const { home, env, json } = setUp();
  // A Codex thread from before keeps its agent, though nothing offers Codex any more.
  seedIndex(home, [{ id: "old", title: "Old thread", cwd: home, command: ["codex", "app-server"], updated: 1 }]);
  const { page, quit } = await launch(home, env);
  const region = await openProviders(page);
  const view = (await invoke(page, "providers_view")) as { providers: { id: string; offered: boolean }[] };
  expect(
    view.providers
      .filter((entry) => entry.offered)
      .map((entry) => entry.id)
      .sort(),
  ).toEqual(["agent-serve", "antigravity"]);
  await expect(region.getByText("Antigravity", { exact: true }).first()).toBeVisible();
  for (const name of ["Codex", "Claude Code", "Cursor", "OpenCode"])
    await expect(region.getByText(name, { exact: true })).toHaveCount(0);

  const accounts = region.getByRole("region", { name: "Accounts" });
  const addKey = async (name: string | null, key: string) => {
    await accounts.getByRole("button", { name: "Add API key" }).click();
    const form = accounts.getByRole("form", { name: "Add API key" });
    await form.getByRole("combobox", { name: "API key provider" }).click();
    await page.getByRole("option", { name: "OpenAI", exact: true }).click();
    if (name) await form.getByLabel("Account name").fill(name);
    await expect(form.getByLabel("API key", { exact: true })).toHaveAttribute("type", "password");
    await form.getByLabel("API key", { exact: true }).fill(key);
    await form.getByRole("button", { name: "Save API key" }).click();
    await expect(form).toHaveCount(0);
  };
  await addKey(null, "sk-first-fixture");
  await addKey("work", "sk-second-fixture");
  const names = () => json("accounts.json").openai.map((account: { name: string }) => account.name);
  expect(json("accounts.json").openai).toEqual([
    { name: "openai", type: "api_key", key: "sk-first-fixture" },
    { name: "work", type: "api_key", key: "sk-second-fixture" },
  ]);
  expect(statSync(join(home, ".agents", "accounts.json")).mode & 0o777).toBe(0o600);
  const openai = accounts.getByRole("group", { name: "OpenAI" });
  const act = async (name: string, action: string) => {
    await openai.getByRole("button", { name: `Actions for ${name}` }).click();
    await page.getByRole("menuitem", { name: action, exact: true }).click();
  };
  if (process.env.ADE_SHOTS) {
    await accounts.scrollIntoViewIfNeeded();
    await page.screenshot({ path: join(process.env.ADE_SHOTS, "agent-accounts.png") });
  }
  await act("work", "Move up");
  await expect.poll(names).toEqual(["work", "openai"]);
  // SET-57: the default account goes first, whatever the order.
  const fallback = region.getByRole("combobox", { name: "Default account for openai" });
  await fallback.click();
  await page.getByRole("option", { name: "openai", exact: true }).click();
  // This choice is the first thing written to the settings, so the file may not be there yet.
  await expect(() => expect(json("settings.json").accounts?.default).toEqual({ openai: "openai" })).toPass();
  await fallback.click();
  await page.getByRole("option", { name: "Account order", exact: true }).click();
  await expect.poll(() => json("settings.json").accounts.default).toEqual({});
  // The window lists the accounts and never the keys.
  expect(JSON.stringify(await invoke(page, "device_accounts", { change: null }))).not.toContain("fixture");
  await expect(page.locator("body")).not.toContainText("sk-first-fixture");

  await act("openai", "Remove…");
  expect(names()).toEqual(["work", "openai"]);
  await openai.getByRole("button", { name: "Remove openai", exact: true }).click();
  await expect.poll(names).toEqual(["work"]);
  await quit();
});

test("Each account shows its limits, and the line on its bars sets when a thread leaves it", async ({ launch }) => {
  const { home, env, json } = setUp();
  const login = (name: string) => ({ name, type: "oauth", access: "a", refresh: "r", expires: 1 });
  mkdirSync(join(home, ".agents"));
  writeFileSync(
    join(home, ".agents", "accounts.json"),
    JSON.stringify({
      anthropic: [{ name: "key", type: "api_key", key: "sk-fixture" }, login("work"), login("private")],
      "github-copilot": [login("copilot")],
    }),
  );
  const [hour, day] = [3_600_000, 86_400_000];
  const row = (provider: string, name: string, known: object) => ({
    provider,
    name,
    next: false,
    windows: [],
    read_at: null,
    error: null,
    spent: null,
    ...known,
  });
  const windows = (session: number, week: number) => [
    { window: "5h", used: session, resets_at: Date.now() + 2.2 * hour },
    { window: "week", used: week, resets_at: Date.now() + 3.5 * day },
  ];
  writeFileSync(
    join(home, "usage.json"),
    JSON.stringify([
      row("anthropic", "work", { next: true, windows: windows(42, 61), read_at: Date.now() - 12 * 60_000 }),
      row("anthropic", "private", {
        windows: windows(18, 93),
        read_at: Date.now(),
        error: "Usage request failed (429).",
      }),
      row("anthropic", "key", { spent: 12.4 }),
      row("github-copilot", "copilot", { next: true }),
    ]),
  );
  const { page, quit } = await launch(home, env);
  const region = await openProviders(page);
  const accounts = region.getByRole("region", { name: "Accounts" });
  const of = (name: string) => accounts.locator(`[data-account$="/${name}"]`);
  await expect(of("work")).toContainText("Next thread");
  await expect(of("work").getByRole("progressbar", { name: "work Week" })).toHaveAttribute("aria-valuenow", "61");
  await expect(of("work")).toContainText("read 12 min ago");
  await expect(of("private")).toContainText("Past its line");
  await expect(of("private")).toContainText("Usage request failed (429).");
  await expect(of("key")).toContainText("After subscriptions");
  await expect(of("key")).toContainText("$12.40 in 30 days");
  await expect(of("copilot")).toContainText("No limits reported");
  // The key is saved first, but no request goes to it while a subscription is left.
  expect(await accounts.getByRole("group", { name: "Anthropic" }).locator("[data-account]").allTextContents()).toEqual([
    expect.stringContaining("work"),
    expect.stringContaining("private"),
    expect.stringContaining("key"),
  ]);

  const line = accounts.getByRole("slider", { name: "Switch from private at" });
  await expect(line).toHaveValue("90");
  await line.focus();
  for (let press = 0; press < 5; press += 1) await page.keyboard.press("ArrowRight");
  // The first thing written to the settings, so the file may not be there yet.
  await expect(() =>
    expect(json("settings.json").accounts?.switch_at).toEqual({ anthropic: { private: 95 } }),
  ).toPass();
  await expect(line).toBeFocused();
  await expect(of("private")).not.toContainText("Past its line");
  await accounts.getByRole("button", { name: "Soonest reset" }).click();
  await expect.poll(() => json("settings.json").accounts.start_on).toBe("soonest-reset");
  // Only the order has a default account.
  await expect(region.getByRole("combobox", { name: "Default account for anthropic" })).toHaveCount(0);
  if (process.env.ADE_SHOTS) {
    await accounts.scrollIntoViewIfNeeded();
    await page.screenshot({ path: join(process.env.ADE_SHOTS, "agent-account-limits.png") });
  }

  // The mouse goes to a point of the window, and macOS runners have one low enough to leave the bar below it.
  await of("work").scrollIntoViewIfNeeded();
  const bar = (await of("work").getByRole("progressbar", { name: "work Week" }).boundingBox())!;
  const at = (percent: number) => [bar.x + (bar.width * percent) / 100, bar.y + bar.height / 2] as const;
  await page.mouse.click(...at(30));
  await expect(accounts.getByRole("slider", { name: "Switch from work at" })).toHaveValue("90");
  await page.mouse.move(...at(90));
  await page.mouse.down();
  await page.mouse.move(...at(70), { steps: 5 });
  await page.mouse.up();
  await expect.poll(() => json("settings.json").accounts.switch_at.anthropic.work).toBe(70);
  await of("work").getByRole("button", { name: "Actions for work" }).click();
  await page.getByRole("menuitem", { name: "Use the shared 90%" }).click();
  await expect.poll(() => json("settings.json").accounts.switch_at.anthropic).toEqual({ private: 95 });
  await quit();
});

test("Antigravity takes several accounts, and Agent's CLI reads them in their order", async ({ launch }) => {
  const { home, env, json } = setUp();
  const { page, quit } = await launch(home, env);
  const region = await openProviders(page);
  await region.getByText("Antigravity", { exact: true }).first().click();
  const field = region.getByLabel("New account");
  for (const name of ["work", "home"]) {
    await field.fill(name);
    await region.getByRole("button", { name: "Add account", exact: true }).click();
    await expect(region.getByRole("button", { name: `Show ${name}`, exact: true })).toBeVisible();
  }
  // Nobody signed in to them yet, so Agent's CLI keeps to agy's own sign-in.
  expect(existsSync(join(home, ".agents", "antigravity.json"))).toBe(false);
  for (const name of ["work", "home"]) {
    const profile = join(home, ".agents", "app", "accounts", "Antigravity", name, "antigravity-acp");
    mkdirSync(profile, { recursive: true });
    writeFileSync(join(profile, "antigravity-oauth-token"), "fixture");
  }
  await invoke(page, "provider_status", { id: "antigravity", account: "work", refresh: true, loadModels: false });
  const names = () => json("antigravity.json").accounts.map((account: { name: string }) => account.name);
  await expect.poll(() => names().slice(0, 2)).toEqual(["work", "home"]);

  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "antigravity-accounts.png") });
  await region.getByRole("button", { name: "Show home", exact: true }).click();
  const connection = region.getByRole("region", { name: "Antigravity connection" });
  await expect(connection.getByRole("heading")).toHaveText("Connection · home");
  await connection.getByRole("combobox", { name: "Antigravity sign-in method" }).click();
  await page.getByRole("option", { name: /Gemini API key/i }).click();
  const key = connection.getByLabel("API key reference");
  // A key itself is refused: only where it is kept goes into the file.
  await key.fill("AIza-not-a-reference");
  await connection.getByRole("button", { name: "Save connection" }).click();
  await expect(connection.getByRole("alert")).toBeVisible();
  await key.fill("keychain:gemini-fixture");
  await connection.getByRole("button", { name: "Save connection" }).click();
  await expect(connection.getByRole("status")).toContainText("Connection saved");
  await expect
    .poll(() => json("antigravity.json").accounts.find((account: { name: string }) => account.name === "home").key)
    .toBe("keychain:gemini-fixture");
  expect(readFileSync(join(home, ".agents", "antigravity.json"), "utf8")).not.toContain("AIza");
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "antigravity-key.png") });
  await quit();
});

test("The welcome page sets up Agent and Antigravity and names no other agent", async ({ launch }) => {
  const { home, env } = setUp();
  const { page, quit } = await launch(home, { ...env, ADE_ONBOARDING: "on" });
  const agents = page.getByRole("main", { name: "Welcome" }).getByRole("region", { name: "Agents" });
  await expect(agents.getByText("Antigravity", { exact: true }).first()).toBeVisible({ timeout: 20_000 });
  await expect(agents.getByText("Agent", { exact: true }).first()).toBeVisible();
  for (const name of ["Codex", "Claude Code"]) await expect(agents.getByText(name, { exact: true })).toHaveCount(0);
  await expect(agents.getByRole("button", { name: "Add more agents" })).toHaveCount(0);
  // Agent has no account yet: Set up leads to its own sign-in.
  await agents.getByRole("button", { name: "Set up Agent" }).click();
  await expect(
    agents
      .getByRole("listitem")
      .filter({ hasText: /sign in/i })
      .first(),
  ).toBeVisible();
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "welcome-agents.png") });
  await quit();
});

const GOOGLE =
  "https://accounts.google.com/o/oauth2/auth?response_type=code&state=S1&redirect_uri=https%3A%2F%2Fantigravity.google%2Foauth-callback";

// `agy` as the sign-in and the session after it use it: the token appears in the profile only with the right code.
const AGY = String.raw`
const fs=require("node:fs"),path=require("node:path"),lines=require("node:readline").createInterface({input:process.stdin});
const token=path.join(process.env.GEMINI_HOME||"","antigravity-acp","antigravity-oauth-token");
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
if(process.argv.includes("--version")){console.log("agy 9.9.9");process.exit(0);}
if(process.argv.includes("--login")){
  console.log("Open this link:\n"+GOOGLE);
  lines.once("line",code=>{if(code!=="good/code"&&code!=="refused/code")process.exit(1);fs.writeFileSync(token,code);process.exit(0);});
}else lines.on("line",line=>{
  const {id,method}=JSON.parse(line);
  if(method==="initialize")return send({id,result:{protocolVersion:1,agentCapabilities:{},authMethods:[{id:"oauth-personal"}]}});
  if(method==="session/new"){
    if(!fs.existsSync(token)||fs.readFileSync(token,"utf8")!=="good/code")return send({id,error:{code:-32000,message:"Sign in"}});
    return send({id,result:{sessionId:"s",configOptions:[{id:"model",category:"model",name:"Model",type:"select",currentValue:"g",options:[{name:"Gemini",value:"g"}]}]}});
  }
  send({id,result:{}});
});
`;

test("As in T3 Code, Antigravity is ready only after Google's code and a session that answers", async ({ launch }) => {
  const { home, env, json } = setUp();
  const program = join(home, "agy.cjs");
  writeFileSync(program, `const GOOGLE=${JSON.stringify(GOOGLE)};${AGY}`);
  writeFileSync(join(home, "fake-bin", "agy"), `#!/bin/sh\nexec "${process.execPath}" "${program}" "$@"\n`);
  const browser = join(home, "browser.log");
  const { page, quit } = await launch(home, { ...env, ADE_ONBOARDING: "on", ADE_FAKE_BROWSER: browser });
  const agents = page.getByRole("main", { name: "Welcome" }).getByRole("region", { name: "Agents" });
  const setup = agents.getByRole("button", { name: "Set up Antigravity" });
  await expect(setup).toBeVisible({ timeout: 20_000 });
  await expect(agents.getByText("Ready", { exact: true })).toHaveCount(0);
  await setup.click();

  const open = agents.getByRole("button", { name: "Open accounts.google.com" });
  await expect(open).toBeVisible();
  expect(existsSync(browser)).toBe(false);
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "agy-open.png") });
  await open.click();
  await expect.poll(() => existsSync(browser) && readFileSync(browser, "utf8").trim()).toBe(GOOGLE);
  const code = agents.getByPlaceholder("Code from accounts.google.com");
  await code.fill("two words");
  await code.press("Enter");
  await expect(agents.getByRole("alert")).toContainText("Paste the code from the Antigravity page");
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "agy-code.png") });
  // Halfway through, Agent's CLI still uses agy's own sign-in.
  expect(existsSync(join(home, ".agents", "antigravity.json"))).toBe(false);
  await code.fill("good/code");
  await code.press("Enter");
  await expect(agents.getByText("Ready", { exact: true })).toHaveCount(1, { timeout: 20_000 });
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "agy-ready.png") });
  expect(json("antigravity.json").accounts.map((account: { name: string }) => account.name)).toEqual([
    "Default",
    "agy",
  ]);
  await quit();
});

test("An account Google accepts and Antigravity refuses is not ready, also after a restart", async ({ launch }) => {
  const { home, env } = setUp();
  const program = join(home, "agy.cjs");
  writeFileSync(program, `const GOOGLE=${JSON.stringify(GOOGLE)};${AGY}`);
  writeFileSync(join(home, "fake-bin", "agy"), `#!/bin/sh\nexec "${process.execPath}" "${program}" "$@"\n`);
  const start = () => launch(home, { ...env, ADE_ONBOARDING: "on", ADE_FAKE_BROWSER: join(home, "browser.log") });
  const list = (page: Page) => page.getByRole("main", { name: "Welcome" }).getByRole("region", { name: "Agents" });
  const first = await start();
  const agents = list(first.page);
  await agents.getByRole("button", { name: "Set up Antigravity" }).click({ timeout: 20_000 });
  await agents.getByRole("button", { name: "Open accounts.google.com" }).click();
  const code = agents.getByPlaceholder("Code from accounts.google.com");
  await code.fill("refused/code");
  await code.press("Enter");
  await expect(agents.getByText("could not initialize a session")).toBeVisible({ timeout: 20_000 });
  expect(existsSync(join(home, ".agents", "antigravity.json"))).toBe(false);
  await first.quit();

  const second = await start();
  await expect(list(second.page).getByRole("button", { name: "Set up Antigravity" })).toBeVisible({ timeout: 20_000 });
  await expect(list(second.page).getByText("Ready", { exact: true })).toHaveCount(0);
  await second.quit();
});
