// A session whose agent is a script, and the server of tools Agent gives it, called as the agent would call it. The folder
// is a checkout of `me/api` with a fake gh and a bare repository to push to.
import { execFileSync, spawn } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import { expect, invoke, newHome, seedIndex, type Launch } from "./app";

/** What the name of a program of the test's own ends in. */
export const EXE = process.platform === "win32" ? ".exe" : "";
export const SOON = { timeout: 15_000 };
export const URL = "https://github.com/me/api/pull/9";
export const PR = {
  number: 9,
  title: "Add API",
  body: "Why",
  url: URL,
  author: { login: "ann" },
  headRefName: "topic",
  headRefOid: "oid9",
  baseRefName: "main",
  state: "OPEN",
  mergeable: "MERGEABLE",
  mergeStateStatus: "CLEAN",
  isDraft: false,
  statusCheckRollup: [{ name: "test", conclusion: "FAILURE" }],
  files: [],
  comments: [],
  reviews: [],
  autoMergeRequest: null,
};
// The first matching prefix wins.
export const ANSWERS: [string, unknown][] = [
  ["pr list", []],
  ["pr view 9", PR],
  ["pr create", URL + "\n"],
  ["pr merge 9", ""],
  ["pr diff", ""],
  ["api user", "me"],
  ["read --no-newline -- op://Work/Agent/field", "pw-e2e-from-1password"],
  ["api graphql", { data: { repository: { pullRequest: { reviewThreads: { nodes: [] }, files: { nodes: [] } } } } }],
];

/** Trusts `folder` in the settings of `home`: Agent gives its tools only to sessions of trusted projects. */
export function trust(home: string, folder: string) {
  const file = join(home, ".agents", "settings.json");
  writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), trusted_projects: [folder] }));
}

let compiledGh: string | undefined;

/** Records what the host's tool answers from now on. */
export function record(bin: string, answers: [string, unknown][]) {
  writeFileSync(join(bin, "commands"), answers.map(([prefix]) => prefix).join("\n"));
  answers.forEach(([, reply], index) => {
    writeFileSync(join(bin, `answer-${index}`), typeof reply === "string" ? reply : JSON.stringify(reply));
  });
}

/** A home whose folder is a checkout of `me/api` on `topic`, one commit ahead, with two hooks a push would run. */
export function repository(home = newHome(), folder = "repo") {
  const [bin, repo, bare] = ["bin", folder, "origin.git"].map((name) => join(home, name)) as [string, string, string];
  mkdirSync(bin, { recursive: true });
  mkdirSync(repo, { recursive: true });
  if (!compiledGh) {
    compiledGh = join(newHome(), "gh" + EXE);
    execFileSync("rustc", ["e2e/fixtures/forge-gh.rs", "-o", compiledGh]);
  }
  // 1Password's CLI answers from the same list.
  for (const tool of ["gh", "op"]) copyFileSync(compiledGh, join(bin, tool + EXE));
  writeFileSync(join(bin, "calls"), "");
  record(bin, ANSWERS);
  const git = (...args: string[]) => execFileSync("git", args, { cwd: repo, encoding: "utf8" }).trim();
  const commit = (message: string) =>
    git("-c", "user.name=A", "-c", "user.email=a@example.com", "commit", "-q", "--allow-empty", "-m", message);
  execFileSync("git", ["init", "-q", "--bare", "-b", "main", bare]);
  git("init", "-q", "-b", "main");
  commit("first");
  git("remote", "add", "origin", bare);
  git("push", "-q", "-u", "origin", "main");
  git("remote", "set-url", "origin", "https://github.com/me/api.git");
  git("remote", "set-url", "--push", "origin", bare);
  git("switch", "-q", "-c", "topic");
  commit("second");
  writeFileSync(join(repo, ".git", "hooks", "pre-push"), "#!/bin/sh\necho ran >> ran.txt\n", { mode: 0o755 });
  git("config", "hook.audit.event", "pre-push");
  git("config", "hook.audit.command", "true");
  return {
    home,
    bin,
    repo,
    calls: () => readFileSync(join(bin, "calls"), "utf8"),
    pushed: () => execFileSync("git", ["branch", "--list", "topic"], { cwd: bare, encoding: "utf8" }).trim(),
    ran: () => existsSync(join(repo, "ran.txt")),
  };
}

// Keeps what the session was started with and each prompt it got, and holds each prompt until it is cancelled.
const AGENT = String.raw`
const [log,mode]=process.argv.slice(2);
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
const configOptions=[{id:"mode",name:"Mode",category:"mode",type:"select",currentValue:mode,options:[{value:"default",name:"Ask"},{value:"plan",name:"Plan"},{value:"bypassPermissions",name:"Full access"}]}];
let turn;
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params}=JSON.parse(line);
  if(method==="session/cancel"){send({id:turn,result:{stopReason:"cancelled"}});return;}
  if(id===undefined)return;
  if(method==="initialize")return send({id,result:{protocolVersion:1,agentCapabilities:{}}});
  if(method==="session/new"){require("node:fs").writeFileSync(log,JSON.stringify(params));return send({id,result:{sessionId:"s",configOptions}});}
  if(method==="session/set_config_option")return send({id,result:{configOptions}});
  if(method==="session/prompt"){require("node:fs").appendFileSync(log+".prompts",JSON.stringify(params.prompt)+"\n");turn=id;return;}
  send({id,result:{}});
});`;

type Result = { isError?: boolean; content: { text: string }[]; structuredContent?: Record<string, unknown> };

/** The open session of an agent in `mode`, in a running turn, and its bridge. `setUp` changes the place before. */
export async function session(
  launch: Launch,
  mode: string,
  more: Record<string, string> = {},
  setUp?: (place: ReturnType<typeof repository>) => void,
) {
  const place = repository();
  setUp?.(place);
  const [driver, log] = [join(place.home, "agent.cjs"), join(place.home, "session.json")];
  writeFileSync(driver, AGENT);
  const command = [process.execPath, driver, log, mode];
  seedIndex(place.home, [{ id: "a", title: "A", cwd: place.repo, updated: 1, command }]);
  writeFileSync(join(place.home, ".agents", "settings.json"), JSON.stringify({ trusted_projects: [place.repo] }));
  const env = { PATH: place.bin + delimiter + process.env.PATH, ...more };
  const app = await launch(place.home, env);
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  const start = () => {
    const turn = invoke(page, "send_prompt", { id: "a", text: "Open a pull request", attachments: [] });
    void turn.catch(() => {});
    return turn;
  };
  start();
  await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeVisible(SOON);
  await expect.poll(() => existsSync(log), SOON).toBe(true);
  const server = JSON.parse(readFileSync(log, "utf8")).mcpServers.find(
    ({ name }: { name: string }) => name === "ade-pull-requests",
  );
  const request = (method: string, params: unknown) =>
    new Promise<Record<string, unknown>>((resolve, reject) => {
      const bridge = spawn(server.command, server.args, {
        stdio: ["pipe", "pipe", "ignore"],
        env: {
          ...process.env,
          ...env,
          HOME: place.home,
          USERPROFILE: place.home,
          ...Object.fromEntries(server.env.map((each: { name: string; value: string }) => [each.name, each.value])),
        },
      });
      let out = "";
      bridge.stdout.on("data", (chunk) => (out += chunk));
      bridge.on("error", reject);
      bridge.on("close", () => {
        try {
          resolve(JSON.parse(out).result);
        } catch {
          reject(new Error("The bridge answered " + JSON.stringify(out)));
        }
      });
      bridge.stdin.end(JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) + "\n");
    });
  const call = (name: string, input: unknown) =>
    request("tools/call", { name, arguments: input }) as unknown as Promise<Result>;
  /** What the agent was sent, one entry for each prompt. */
  const prompts = () =>
    readFileSync(log + ".prompts", "utf8")
      .trim()
      .split("\n");
  return { ...place, app, page, start, request, call, prompts };
}
