// WIN-26..40: the first run and the welcome page, each test on a home of its own. Fakes stand in for npm, Claude Code
// and the GitHub CLI, first on a PATH that has only the system's folders after them, so nothing installs, signs in or
// reaches a network, and `ADE_FAKE_BROWSER` takes every link Agent would open. `ADE_ONBOARDING: "on"` gives these
// launches the production first run that the other suites turn off.
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { delimiter, dirname, join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, readIndex, test } from "./app";

const CLAUDE_INSTALL = "npm install -g @agentclientprotocol/claude-agent-acp @anthropic-ai/claude-code";
const SIGN_IN_PAGE = "https://claude.ai/oauth/authorize?code=true&state=e2e";

// Claude Code as the probe and the sign-in call it: signed out until the sign-in gets the right code.
const CLAUDE = `case "$1 $2" in
"--version "*) echo "2.1.0 (Claude Code)" ;;
"auth status") if [ -f "$ADE_TEST_DIR/claude-in" ]; then echo '{"loggedIn": true, "authMethod": "claude.ai"}'; else echo '{"loggedIn": false}'; fi ;;
"auth login") "$BROWSER" '${SIGN_IN_PAGE}'; echo 'Browser did not open? Visit: ${SIGN_IN_PAGE}'; read code; [ "$code" = good-code ] && touch "$ADE_TEST_DIR/claude-in" && exit 0; echo "Invalid code" >&2; exit 1 ;;
*) exit 2 ;;
esac`;

// npm puts a `.cmd` beside each script for a Unix shell, and Windows runs that one. The others install a program.
const NPM_MAKES = new Set<string>(["npm", "claude", "claude-agent-acp", "codex"] satisfies Fake[]);
let shell = "";
let program = "";

/** Lets Windows run `file`, a script for a Unix shell, by its name: with the shell that comes with Git. */
function runOnWindows(file: string, name: string) {
  shell ||= join(execFileSync("git", ["--exec-path"], { encoding: "utf8" }).trim(), "..", "..", "..", "bin", "sh.exe");
  if (NPM_MAKES.has(name)) return writeFileSync(`${file}.cmd`, `@"${shell}" "%~dp0${name}" %*\r\n`);
  if (!program) {
    program = join(newHome(), "run.exe");
    const source = `fn main() {
    let script = std::env::current_exe().unwrap().with_extension("");
    let ran = std::process::Command::new(r"${shell}").arg(script).args(std::env::args_os().skip(1)).status().unwrap();
    std::process::exit(ran.code().unwrap());
}`;
    execFileSync("rustc", ["--crate-name", "run", "-o", program, "-"], { input: source });
  }
  copyFileSync(program, `${file}.exe`);
}

/** The folders of the system's own programs, git among them. */
function systemFolders() {
  if (process.platform !== "win32") return ["/usr/bin", "/bin", "/usr/sbin", "/sbin"];
  const root = process.env.SystemRoot!;
  const git = execFileSync("where", ["git.exe"], { encoding: "utf8" }).split(/\r?\n/)[0]!;
  return [join(root, "System32"), root, join(root, "System32", "WindowsPowerShell", "v1.0"), dirname(git)];
}

type Fake = "agent" | "agy" | "codex" | "npm" | "claude" | "claude-agent-acp" | "gh";

/** A home with `fakes` first on PATH, and the launch environment for it. */
function setUp(fakes: Partial<Record<Fake, string>>, home = newHome()) {
  const bin = join(home, "fake-bin");
  const dir = join(home, "test");
  mkdirSync(bin, { recursive: true });
  mkdirSync(dir, { recursive: true });
  for (const [name, body] of Object.entries(fakes)) {
    const file = join(bin, name);
    writeFileSync(file, `#!/bin/sh\n${body}\n`);
    chmodSync(file, 0o755);
    if (process.platform === "win32") runOnWindows(file, name);
  }
  const env = {
    ADE_ONBOARDING: "on",
    PATH: [bin, ...systemFolders()].join(delimiter),
    ADE_FAKE_BROWSER: join(home, "browser.log"),
    ADE_TEST_DIR: dir,
  };
  const read = (name: string) => (existsSync(join(dir, name)) ? readFileSync(join(dir, name), "utf8") : "");
  const lines = (name: string) => read(name).split("\n").filter(Boolean);
  const opened = () =>
    existsSync(env.ADE_FAKE_BROWSER) ? readFileSync(env.ADE_FAKE_BROWSER, "utf8").split("\n").filter(Boolean) : [];
  return { home, dir, env, read, lines, opened };
}

/** Which of the two the window shows: the welcome page takes the workspace's place. */
const route = async (page: Page) => ((await welcome(page).count()) ? "#/welcome" : "#/");
async function expectHome(page: Page) {
  await expect(page.getByRole("button", { name: "Start without a project" })).toBeVisible({ timeout: 20_000 });
  expect(await route(page)).toMatch(/^(?:#\/)?$/);
}
const welcome = (page: Page) => page.getByRole("main", { name: "Welcome" });
const agents = (page: Page) => welcome(page).getByRole("region", { name: "Agents" });

test("DOC-01: on Windows a folder the installer adds to the saved PATH counts without a restart", async ({
  launch,
}) => {
  test.skip(process.platform !== "win32" || !process.env.CI, "Changes the user's saved PATH: only for a CI runner.");
  const key = "[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)";
  const read = `${key}.GetValue('Path', '', 'DoNotExpandEnvironmentNames')`;
  const powershell = (script: string, value = "") =>
    execFileSync("powershell.exe", ["-NoProfile", "-Command", script], {
      encoding: "utf8",
      env: { ...process.env, ADE_TEST_PATH: value },
    });
  // As install.ps1 does: the folder goes to the end of the saved PATH, not to that of any running program.
  const fake = setUp({
    npm: `echo "$*" >> "$ADE_TEST_DIR/npm.log"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$ADE_TEST_DIR/add.ps1"`,
  });
  const added = join(fake.home, "added");
  mkdirSync(added);
  for (const [name, body] of [
    ["claude", CLAUDE],
    ["claude-agent-acp", `echo "claude-agent-acp 0.5.0"`],
  ] as const) {
    writeFileSync(join(added, name), `#!/bin/sh\n${body}\n`);
    runOnWindows(join(added, name), name);
  }
  writeFileSync(join(fake.dir, "add.ps1"), `${key}.SetValue('Path', "$(${read});${added}", 'ExpandString')\n`);
  const saved = powershell(`[Console]::Out.Write(${read})`);
  try {
    const app = await launch(fake.home, fake.env);
    await expect.poll(() => route(app.page), { timeout: 20_000 }).toBe("#/welcome");
    const setUpClaude = agents(app.page).getByRole("button", { name: "Set up Claude Code" });
    await expect(setUpClaude).toHaveAttribute("title", `Runs ${CLAUDE_INSTALL}`);
    await setUpClaude.click();
    // The programs are there only through the new folder. The row goes on to the sign-in in the same window.
    const steps = agents(app.page).getByRole("list", { name: "Set up Claude Code" });
    await expect(steps.getByRole("button", { name: "Open claude.ai" })).toBeVisible({ timeout: 30_000 });
    expect(fake.lines("npm.log")).toHaveLength(1);
    await app.quit();
  } finally {
    powershell(`${key}.SetValue('Path', $env:ADE_TEST_PATH, 'ExpandString')`, saved);
  }
});

/** A git repository at `dir` whose origin is `remote`. */
function repository(dir: string, remote: string) {
  mkdirSync(dir, { recursive: true });
  execFileSync("git", ["init", "-q", dir]);
  execFileSync("git", ["-C", dir, "remote", "add", "origin", remote]);
}

/** Claude Code sessions in `cwd`, as Claude Code writes them under `~/.claude/projects`, active an hour ago. */
function claudeSessions(home: string, cwd: string, ids: string[]) {
  const dir = join(home, ".claude", "projects", cwd.replace(/[^A-Za-z0-9]/g, "-"));
  mkdirSync(dir, { recursive: true });
  const at = new Date(Date.now() - 60 * 60 * 1000).toISOString();
  for (const id of ids) {
    const records = [
      { type: "user", sessionId: id, cwd, timestamp: at, message: { role: "user", content: `Prompt of ${id}` } },
      {
        type: "assistant",
        sessionId: id,
        cwd,
        timestamp: at,
        message: { role: "assistant", model: "claude-x", content: [{ type: "text", text: `Answer of ${id}` }] },
      },
    ];
    writeFileSync(join(dir, `${id}.jsonl`), records.map((record) => JSON.stringify(record)).join("\n") + "\n");
  }
}

/** The store's sessions imported from Claude Code session `id`, by their own id. */
function importedFrom(home: string, id: string) {
  try {
    return new Set(
      readIndex(home)
        .filter((record) => record.agent_session === id)
        .map((record) => record.id),
    );
  } catch {
    return new Set();
  }
}

test("WIN-38 imported prompts keep their order and the next turn resumes each provider's original id", async ({
  launch,
}) => {
  const bridge = `exec "${process.execPath}" "$ADE_TEST_DIR/bridge.cjs"`;
  const fake = setUp({ codex: bridge, "claude-agent-acp": bridge });
  const repo = join(fake.home, "code", "resume");
  repository(repo, "https://github.com/example/resume.git");
  const claude = "0f1e2d3c-0000-4000-8000-000000000001";
  const codex = "0199a213-81c0-7800-8aa1-bbab2a035a53";
  claudeSessions(fake.home, repo, [claude]);
  const dir = join(fake.home, ".codex", "sessions", "2026", "12", "01");
  mkdirSync(dir, { recursive: true });
  const messages = [
    "<environment_context>\n  <cwd>/hidden</cwd>\n</environment_context>",
    "First request",
    "Second request",
  ];
  const records = [
    { type: "session_meta", payload: { id: codex, cwd: repo, source: "cli" } },
    ...messages.map((text) => ({
      type: "response_item",
      payload: { type: "message", role: "user", content: [{ type: "input_text", text }] },
    })),
  ];
  writeFileSync(
    join(dir, `rollout-2026-12-01T10-00-00-${codex}.jsonl`),
    records.map((item) => JSON.stringify({ ...item, timestamp: new Date().toISOString() })).join("\n") + "\n",
  );
  writeFileSync(
    join(fake.dir, "bridge.cjs"),
    String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  require("node:fs").appendFileSync(__dirname+"/calls",line+"\n");
  const {id,method,params}=JSON.parse(line);
  if(id===undefined)return;
  if(method==="initialize")return send({id,result:{protocolVersion:params.protocolVersion,agentCapabilities:{sessionCapabilities:{resume:{}}}}});
  if(method==="thread/resume")return send({id,result:{thread:{id:params.threadId},model:"fixture"}});
  if(method==="model/list")return send({id,result:{data:[],nextCursor:null}});
  if(method==="turn/start"){
    const turn={id:"t1",status:"completed"};
    send({id,result:{turn}});
    return send({method:"turn/completed",params:{threadId:params.threadId,turn}});
  }
  if(method==="session/prompt")return send({id,result:{stopReason:"end_turn"}});
  send({id,result:{}});
});
`,
  );
  const app = await launch(fake.home, { ...fake.env, ADE_ONBOARDING: "off" });
  await expectHome(app.page);
  expect(await invoke(app.page, "onboarding_import", { path: repo, sources: ["claudeAgent", "codex"] })).toMatchObject({
    imported: 2,
  });
  await app.quit();
  const next = await launch(fake.home, { ...fake.env, ADE_ONBOARDING: "off" });
  const chat = next.page.getByTestId("chat");
  const calls = () => fake.lines("calls").map((line) => JSON.parse(line));
  for (const id of [codex, claude]) {
    const [thread] = importedFrom(fake.home, id);
    await next.page.locator(`[data-session="${thread}"]`).click();
    await expect(chat.locator('[data-row="user"]')).toHaveText(
      id === codex ? [/First request/, /Second request/] : [/Prompt of/],
    );
    await expect(chat).not.toContainText("environment_context");
    const composer = chat.getByRole("textbox", { name: "Message" });
    await composer.fill("Continue.");
    await composer.press("Enter");
    const key = id === codex ? "threadId" : "sessionId";
    for (const method of id === codex ? ["thread/resume", "turn/start"] : ["session/resume", "session/prompt"]) {
      await expect.poll(() => calls().find((call) => call.method === method)?.params[key]).toBe(id);
    }
  }
  expect(calls().some((call) => ["thread/start", "session/new"].includes(call.method))).toBe(false);
  await next.quit();
});
