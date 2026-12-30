// CFG-22 and CFG-23 in the built app: a managed policy names the organization at every lock and links its support page,
// a policy that does not read stops the start, and each hard limit is refused by the app itself, not by the page alone.
//
// A debug build reads the policy from ADE_POLICY_FILE. A release build ignores that variable, so on GitHub's runners,
// which are thrown away after the job, the policy goes to the system's own place: the file with sudo, on Windows the
// registry value a GPO sets, on macOS the managed preferences an MDM profile writes. A developer's computer never gets
// one.
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, newHome, readSession, seedIndex, test } from "./app";

const RUNNER = process.env.GITHUB_ACTIONS === "true";
const WINDOWS = process.platform === "win32";
const MACOS = process.platform === "darwin";
const SYSTEM = WINDOWS
  ? "C:\\ProgramData\\Agent\\policy.json"
  : MACOS
    ? "/Library/Application Support/Agent/policy.json"
    : "/etc/agent/policy.json";
const REGISTRY = "HKLM\\SOFTWARE\\Policies\\Rokartur\\Agent";
const PREFERENCES = "/Library/Managed Preferences/com.rokartur.agent.plist";
const HELP = "https://example.org/help";

/** Takes both sources off a runner, whichever of them a test installed. */
function uninstall() {
  if (!RUNNER) return;
  if (WINDOWS) {
    rmSync(SYSTEM, { force: true });
    // It fails when there is no such key.
    spawnSync("reg", ["delete", REGISTRY, "/f"]);
    expect(spawnSync("reg", ["query", REGISTRY]).status).not.toBe(0);
  } else execFileSync("sudo", ["rm", "-f", SYSTEM, ...(MACOS ? [PREFERENCES] : [])]);
}
test.afterEach(uninstall);

/** Installs `text` as the policy file and returns what a launch needs to read it. */
function policyFile(home: string, text: string): Record<string, string> {
  const own = join(home, "policy.json");
  writeFileSync(own, text);
  if (!RUNNER) return { ADE_POLICY_FILE: own };
  if (WINDOWS) {
    mkdirSync(dirname(SYSTEM), { recursive: true });
    writeFileSync(SYSTEM, text);
  } else {
    execFileSync("sudo", ["mkdir", "-p", dirname(SYSTEM)]);
    execFileSync("sudo", ["cp", own, SYSTEM]);
    execFileSync("sudo", ["chmod", "644", SYSTEM]);
  }
  return {};
}

const policy = (rest: Record<string, unknown>) =>
  JSON.stringify({ schemaVersion: 1, organization: "Orchard", supportUrl: HELP, ...rest });

// An ACP agent and a program in a terminal, each writing down that it ran and what it was asked.
const AGENT = String.raw`
const fs = require("node:fs");
const log = process.argv[2];
const note = (line) => fs.appendFileSync(log, line + "\n");
note("started");
if (process.argv[3] === "acp") {
  const send = (message) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
  const modes = { currentModeId: "ask", availableModes: [{ id: "ask", name: "Ask" }, { id: "full-access", name: "Full access" }] };
  require("node:readline").createInterface({ input: process.stdin }).on("line", (line) => {
    const { id, method, params } = JSON.parse(line);
    if (id === undefined) return;
    note(method + (params && params.modeId ? " " + params.modeId : ""));
    if (method === "initialize") return send({ id, result: { protocolVersion: 1, agentCapabilities: {} } });
    if (method === "session/new") return send({ id, result: { sessionId: "s", modes } });
    if (method === "session/prompt") return send({ id, result: { stopReason: "end_turn" } });
    send({ id, result: {} });
  });
} else setInterval(() => {}, 1000);
`;

test("a session set to start in full access under a limit of ask ends in an error before any prompt", async ({
  launch,
}) => {
  test.skip(WINDOWS, "The stand-in agents use POSIX launchers; ipc::state's tests cover the refusal there.");
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin);
  writeFileSync(join(home, "agent.cjs"), AGENT);
  const script = (name: string, kind: string) =>
    writeFileSync(
      join(bin, name),
      `#!/bin/sh\nexec "${process.execPath}" "${join(home, "agent.cjs")}" "${join(home, `${kind}.log`)}" ${kind}\n`,
      { mode: 0o755 },
    );
  script("claude-agent-acp", "acp");
  script("claude", "terminal");
  const ran = (kind: string) =>
    existsSync(join(home, `${kind}.log`))
      ? readFileSync(join(home, `${kind}.log`), "utf8")
          .trim()
          .split("\n")
      : [];
  seedIndex(home, [
    { id: "acp", title: "Apple", command: ["claude-agent-acp"], cwd: home, updated: 2 },
    { id: "tui", title: "Pear", command: ["terminal", "claude"], cwd: home, updated: 1 },
  ]);
  const saved = join(home, ".agents", "app", "settings.json");
  writeFileSync(saved, JSON.stringify({ agents: { "Claude Code": { mode: "full-access" } } }));
  const env = policyFile(home, policy({ limits: { maxRuntimeMode: "approval-required" } }));
  const app = await launch(home, { ...env, PATH: `${bin}:/usr/bin:/bin:/usr/sbin:/sbin`, SHELL: "/bin/sh" });
  const { page } = app;
  const chat = page.locator('[data-session="acp"]').first();
  await chat.click();
  const message = page.getByRole("textbox", { name: "Message", exact: true });
  await message.fill("Count the apples");
  await message.press("Enter");
  await expect(page.getByRole("alert").filter({ hasText: "limited to ask" }).first()).toBeVisible();
  expect(ran("acp")).toContain("session/new");
  expect(ran("acp").filter((line) => line.includes("full-access") || line === "session/prompt")).toEqual([]);
  expect(readSession(home, "acp").filter((record) => (record.event as { type: string }).type === "turn_start")).toEqual(
    [],
  );

  // A program in a terminal sets its own permissions, so under a limit it is not started at all.
  await page.locator('[data-session="tui"]').first().click();
  await expect(page.getByText("where Agent cannot keep the ask permission limit").first()).toBeVisible();
  expect(ran("terminal")).toEqual([]);
  await app.quit();
});
