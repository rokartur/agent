import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { dialogOver, expect, invoke, type Launch, newHome, seedIndex, test } from "./app";

test.skip(process.platform === "win32", "The temporary npm and provider launchers are POSIX scripts.");

const linux = process.platform === "linux";

async function setup(launch: Launch, id: "codex" | "claudeAgent") {
  const home = newHome(),
    bin = join(home, "bin"),
    log = join(home, "calls");
  mkdirSync(bin);
  seedIndex(home, []);
  writeFileSync(
    join(home, ".agents", "app", "settings.json"),
    JSON.stringify({ agents: { Codex: { env: { OPENAI_API_KEY: "op://fixture.invalid/test/password" } } } }),
  );
  writeFileSync(log, "");
  const script = (name: string, body: string) => writeFileSync(join(bin, name), "#!/bin/sh\n" + body, { mode: 0o755 });
  script("op", `[ "$1" = read ] && [ "$4" = op://fixture.invalid/test/password ] && printf fixture-stdin`);
  script(
    "npm",
    `printf 'npm %s\\n' "$*" >>"$HOME/calls"
case "$*" in
 'install -g @openai/codex') /bin/cp "$HOME/bin/code-fixture" "$HOME/bin/codex";;
 'install -g @agentclientprotocol/claude-agent-acp @anthropic-ai/claude-code')
 /bin/cp "$HOME/bin/claude-fixture" "$HOME/bin/claude"
 /bin/cp "$HOME/bin/claude-fixture" "$HOME/bin/claude-agent-acp";;
 *) exit 5;;
esac`,
  );
  script(
    "claude-fixture",
    `case "$*" in
 '--version') echo 'Claude 2.0.1';;
 'auth status --json') if [ -f "$HOME/signed" ];then echo '{"loggedIn":true,"email":"test@example.invalid"}';else echo '{"loggedIn":false}';fi;;
 'auth login --claudeai') echo 'subscription refused' >>"$HOME/calls";exit 1;;
 'auth login --console') echo 'console' >>"$HOME/calls";echo done >"$HOME/signed";;
 *) exit 5;;
esac`,
  );
  script(
    "code-fixture",
    `case "$*" in
 'login') echo 'browser' >>"$HOME/calls";;
 'login --device-auth') ${linux ? "" : '[ -z "$DISPLAY" ] || exit 3; '}echo 'device' >>"$HOME/calls";;
 'login --with-api-key')
 [ -z "$OPENAI_API_KEY" ] && [ "$(/bin/cat)" = fixture-stdin ] || exit 4
 echo 'key via stdin' >>"$HOME/calls"
 echo done >"$HOME/signed";;
 'app-server'*) exec "${process.execPath}" "$HOME/codex.cjs";;
 *) exit 5;;
esac`,
  );
  writeFileSync(
    join(home, "codex.cjs"),
    String.raw`
 require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method}=JSON.parse(line);
 if(id===undefined)return;
 const result=method==="initialize"?{userAgent:"ade/0.165.0"}:method==="account/read"?{account:require("node:fs").existsSync(process.env.HOME+"/signed")?{type:"apiKey"}:null,requiresOpenaiAuth:true}:{data:[],nextCursor:null};
 process.stdout.write(JSON.stringify({jsonrpc:"2.0",id,result})+"\n");
 });`,
  );
  const app = await launch(
    home,
    {
      PATH: bin,
      SHELL: "/bin/sh",
      npm_config_offline: "true",
      npm_config_prefix: home,
      // On Linux the window itself needs the display.
      DISPLAY: linux ? process.env.DISPLAY! : "",
    },
    { inheritEnv: false },
  );
  const { page } = app;
  async function terminal(button: string) {
    await page.getByRole("button", { name: button, exact: true }).click();
    await page.getByTestId("provider-auth-terminal").waitFor();
    await dialogOver(page).getByRole("button", { name: "Done", exact: true }).click();
    await page.getByTestId("provider-auth-terminal").waitFor({ state: "detached" });
  }
  try {
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="' + id + '"]').click();
    await terminal("Install with npm");
    await expect(page.getByRole("button", { name: "Sign in", exact: true })).toBeEnabled();
    return { app, terminal, calls: () => readFileSync(log, "utf8").trim().split("\n") };
  } catch (error) {
    await app.quit();
    throw error;
  }
}

test("AGT-01: install Codex, open browser and device flows, send a referenced API key only over stdin", async ({
  launch,
}) => {
  const { app, terminal, calls } = await setup(launch, "codex");
  try {
    await terminal("Sign in");
    await terminal("Sign in with a device code");
    await app.page.getByRole("button", { name: "Sign in with API key", exact: true }).click();
    await expect.poll(calls).toEqual(["npm install -g @openai/codex", "browser", "device", "key via stdin"]);
    await expect
      .poll(
        async () =>
          await invoke(app.page, "provider_status", { id: "codex", account: "", refresh: true, loadModels: false }),
      )
      .toMatchObject({ auth: { state: "signed_in" } });
    expect(JSON.stringify(await invoke(app.page, "providers_view"))).not.toContain("fixture-stdin");
  } finally {
    await app.quit();
  }
});
test("AGT-06: install Claude, recover after a rejected subscription login and sign in through Console", async ({
  launch,
}) => {
  const { app, terminal, calls } = await setup(launch, "claudeAgent");
  try {
    await terminal("Sign in with Claude.ai");
    await expect(app.page.getByText(/Choose Claude.ai or the Anthropic Console to try again/)).toBeVisible();
    await terminal("Sign in with the Anthropic Console");
    await expect(app.page.getByText(/Signed in as test@example.invalid/).first()).toBeVisible();
    expect(calls()).toEqual([
      "npm install -g @agentclientprotocol/claude-agent-acp @anthropic-ai/claude-code",
      "subscription refused",
      "console",
    ]);
  } finally {
    await app.quit();
  }
});
