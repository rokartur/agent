// What ADE takes from the OS below its window: the end of an agent's whole process tree and the sockets of a long home.
// The accent color is in app.e2e.ts.
import { spawnSync } from "node:child_process";
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

const agent = resolve(process.env.ADE_AGENT_CLI ?? "../../cli/target/debug/agent");

// Starts a process of its own, as an agent does for a dev server. Neither of them ends with its input or on SIGTERM.
const adapter = String.raw`
const stay='process.on("SIGTERM",()=>{});setInterval(()=>{},1000)';
const child=require("node:child_process").spawn(process.execPath,["-e",stay],{stdio:"ignore"});
process.on("SIGTERM",()=>{});
require("node:fs").writeFileSync("pids.json",JSON.stringify([process.pid,child.pid]));
setInterval(()=>{},1000);
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params={}}=JSON.parse(line);
  const result=method==="initialize"?{protocolVersion:params.protocolVersion,agentCapabilities:{}}:method==="session/new"?{sessionId:"tree"}:{stopReason:"end_turn"};
  if(id!=null)console.log(JSON.stringify({jsonrpc:"2.0",id,result}));
});
`;

function alive(pid: number) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

for (const end of ["quit", "kill"] as const)
  test(`OPS-17: ${end === "quit" ? "quitting" : "killing"} the app ends an agent and the process it started`, async ({
    launch,
  }) => {
    test.skip(end === "kill" && process.platform !== "win32", "Only a Windows job ends the tree of a killed app");
    const home = newHome();
    const file = join(home, "tree.cjs");
    writeFileSync(file, adapter);
    seedIndex(home, [{ id: "home", title: "Welcome", command: ["absent"], cwd: home, updated: 1 }]);
    const app = await launch(home);
    const id = await invoke(app.page, "start_session", { command: [process.execPath, file], cwd: home });
    expect(await invoke(app.page, "send_prompt", { id, text: "Start", attachments: [] })).toBe("end_turn");
    const pids = JSON.parse(readFileSync(join(home, "pids.json"), "utf8")) as number[];
    try {
      expect(pids.map(alive)).toEqual([true, true]);
      if (end === "quit") await app.quit();
      else app.process.kill("SIGKILL");
      await expect.poll(() => pids.map(alive), { timeout: 15_000 }).toEqual([false, false]);
    } finally {
      for (const pid of pids.filter(alive)) process.kill(pid, "SIGKILL");
    }
  });

test("OPS-17: the sockets of a home with a long path still take a status", async ({ launch }) => {
  const root = newHome();
  const home = join(root, "a home with a long path ".padEnd(110 - Math.min(root.length, 70), "-"));
  const project = join(home, "orchard");
  mkdirSync(project, { recursive: true });
  // Past every system's limit for a socket's path: 103 bytes on macOS, 107 on Linux and Windows.
  expect(join(home, ".agents", "app", "ade.sock").length).toBeGreaterThan(107);
  seedIndex(home, [{ id: "row", title: "Thread", cwd: project, updated: 1, command: [] }]);
  const app = await launch(home);
  const row = app.page.locator('[data-session="row"]');
  await expect(row).toBeVisible();
  const sent = spawnSync(agent, ["status", "Collecting pears"], {
    cwd: project,
    encoding: "utf8",
    env: { ...process.env, HOME: home, USERPROFILE: home },
  });
  expect(sent.status, sent.stderr).toBe(0);
  await expect(row.locator(".sb-project")).toHaveText("Collecting pears");
  // The socket of `agent app` sits in the temporary folder, which moves to /tmp on macOS and Linux.
  if (process.platform === "win32") {
    const folder = readdirSync(join(home, "tmp")).find((name) => name.startsWith("agent-app-"));
    expect(readdirSync(join(home, "tmp", folder!)).some((name) => name.endsWith(".sock"))).toBe(true);
  }
  // Listed, not looked up: on Windows Node cannot stat a socket file.
  expect(readdirSync(join(home, ".agents", "app"))).toContain("ade.sock");
  await app.quit();
});
