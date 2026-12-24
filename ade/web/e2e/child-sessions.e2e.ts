import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readSession, seedIndex, test } from "./app";
import { appearanceAgent, cancels, holds, release } from "./appearance-agent";

test("AUTO-04 parent controls, archive guard, nesting and review report", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "Parent", cwd: home, updated: 1, command: appearanceAgent(home, true) }]);
  const { page, quit } = await launch(home);
  try {
    const chat = page.getByTestId("chat");
    await expect(chat).toHaveAttribute("data-thread", "a");
    await invoke(page, "send_prompt", { id: "a", text: "first", attachments: [] });
    const newChild = (id: string, mode: string) =>
      invoke(page, "start_child", { id, provider: null, mode, review: false });
    await expect(newChild("a", "ask")).rejects.toThrow(/broader/);
    await page.keyboard.press("ControlOrMeta+t");
    await page.getByRole("menuitem", { name: "Subagents", exact: true }).click();
    const panel = page.getByRole("region", { name: "Child sessions" });
    await panel.getByRole("button", { name: "New subagent" }).click();
    await panel.getByRole("textbox", { name: "Subagent task" }).fill("hold");
    await panel.getByRole("button", { name: "Start subagent" }).click();
    await expect.poll(() => holds(home)).toBe(1);
    await expect(panel.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
    const children = () => invoke(page, "child_sessions", { id: "a" }) as Promise<[string, string, boolean][]>;
    const [[child]] = await children();
    await expect(newChild(child, "plan")).rejects.toThrow(/top-level/);
    for (const command of ["file_sessions", "sidebar_views_update"]) {
      await expect(
        invoke(page, command, { ids: ["a"], archived: true, section: null, patch: {}, unread: null }),
      ).rejects.toThrow(/running subagents/);
    }
    const row = page.locator('[data-session="' + child + '"]').first();
    await expect(row).toBeVisible();
    await page.getByRole("button", { name: "Fold", exact: true }).first().click();
    await expect(row).toHaveCount(0);
    await page.getByRole("button", { name: "Show 1 more", exact: true }).first().click();
    await expect(row).toBeVisible();
    await invoke(page, "cancel_turn", { id: "a" });
    await expect.poll(() => cancels(home)).toBe(1);
    release(home);
    await expect.poll(async () => (await children())[0][2]).toBe(false);
    await panel.getByRole("button", { name: "New subagent" }).click();
    await panel.getByRole("button", { name: "Review changes in plan mode" }).click();
    await expect(chat.getByText("Report from Review", { exact: true })).toHaveCount(1);
    const reviews = (await children()).filter((child) => child[1] === "Review");
    expect(reviews).toHaveLength(1);
    const logs = readSession(home, "a").map(
      (record) => record.event as { type: string; session: string; text: string },
    );
    const reports = logs.filter((entry) => entry.type === "report" && entry.session === reviews[0][0]);
    expect(reports).toHaveLength(1);
    expect(reports[0].text).toBe("Every answer received.");
    expect(JSON.stringify(readSession(home, reviews[0][0]))).toContain("Do not edit any file.");
    await panel.getByRole("button", { name: "Review", exact: true }).click();
    await expect(chat).toHaveAttribute("data-thread", reviews[0][0]);
    await expect(chat.getByRole("textbox", { name: "Message", exact: true })).toBeVisible();
  } finally {
    await quit();
  }
});

const witness = String.raw`
const fs = require("node:fs");
const log = (msg) => fs.appendFileSync(process.argv[2], JSON.stringify({...msg, cwd:process.cwd(), provider:process.argv[3]})+"\n");
const send = msg => process.stdout.write(JSON.stringify({jsonrpc:"2.0", ...msg})+"\n");
const values = {mode:"ask",model:"base"};
const configOptions = () => Object.entries(values).map(([id,currentValue]) => ({
  id, currentValue, type:"select", name:id, category:id,
  options:(id==="mode"?["ask","plan","full-access"]:["base","smart"]).map(value=>({value,name:value}))
}));
const sessionId = "delegate-"+process.pid;
let held;
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params} = JSON.parse(line);
  const reply = result => send({id,result});
  if(method==="initialize") return reply({protocolVersion:1,agentCapabilities:{}});
  if(method==="session/new")return reply({sessionId,configOptions:configOptions()});
  if(method==="session/set_config_option"){
    values[params.configId]=params.value;
    return reply({configOptions:configOptions()});
  }
  if(method==="session/prompt"){
    const text=params.prompt.filter(p=>p.type==="text").map(p=>p.text).join("\n");
    log({text,...values});
    if(text.includes("hold here")){held=id;return}
    send({method:"session/update",params:{sessionId,update:{sessionUpdate:"agent_message_chunk", content:{type:"text", text:"done"}}}});
    return reply({stopReason:"end_turn"});
  }
  if(method==="session/cancel" && held!==undefined){
    log({cancel:true});
    send({id:held,result:{stopReason:"cancelled"}});
    held=undefined;
    return;
  }
  if(id!==undefined)reply({});
});
`;

test("AUTO-01 isolates a selected model and stops it when the parent narrows permissions", async ({ launch }) => {
  const home = newHome(),
    repo = join(home, "repo"),
    script = join(home, "witness.cjs"),
    file = join(home, "seen.jsonl");
  const git = (cwd: string, ...args: string[]) => execFileSync("git", args, { cwd, encoding: "utf8" }).trim();
  mkdirSync(repo);
  git(repo, "init", "-b", "main");
  writeFileSync(join(repo, "agent.json"), JSON.stringify({ scripts: { setup: "echo ran > setup.out" } }));
  git(repo, "add", "agent.json");
  git(repo, "-c", "user.name=Ada", "-c", "user.email=ada@example.invalid", "commit", "-m", "fixture");
  writeFileSync(join(repo, "untracked"), "parent only");
  writeFileSync(script, witness);
  const seen = () =>
    readFileSync(file, "utf8")
      .trim()
      .split("\n")
      .map((line) => JSON.parse(line) as { text: string; cwd: string; cancel?: boolean });
  seedIndex(home, [{ id: "a", title: "Parent", cwd: repo, updated: 1, command: [process.execPath, script, file] }]);
  const providers = { custom: [{ name: "Wharf", command: [process.execPath, script, file, "wharf"] }] };
  writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ providers }));
  const { page, quit } = await launch(home);
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    const prompt = (id: string, text: string) => invoke(page, "send_prompt", { id, text, attachments: [] });
    await prompt("a", "first");
    await page.keyboard.press("ControlOrMeta+t");
    await page.getByRole("menuitem", { name: "Subagents", exact: true }).click();
    const panel = page.getByRole("region", { name: "Child sessions" });
    await panel.getByRole("button", { name: "New subagent" }).click();
    await panel.getByRole("combobox", { name: "Subagent model" }).selectOption("smart");
    await panel.getByRole("combobox", { name: "Provider", exact: true }).selectOption("custom:Wharf");
    const model = panel.getByRole("textbox", { name: "Subagent model" });
    await expect(model).toHaveValue("");
    await model.fill("smart");
    await panel.getByRole("combobox", { name: "Permissions" }).selectOption("ask");
    await panel.getByRole("checkbox", { name: "Create a worktree" }).check();
    await expect(panel.getByRole("button", { name: "Review changes in plan mode" })).toBeDisabled();
    await panel.getByRole("textbox", { name: "Subagent task" }).fill("hold here");
    await panel.getByRole("button", { name: "Start subagent" }).click();
    await expect.poll(() => seen().length, { timeout: 15000 }).toBe(2);
    const child = seen()[1];
    expect(child).toMatchObject({ text: "hold here", mode: "ask", model: "smart", provider: "wharf" });
    expect(child.cwd).not.toBe(realpathSync(repo));
    expect(git(child.cwd, "rev-parse", "HEAD")).toBe(git(repo, "rev-parse", "HEAD"));
    // In its files: only a pull request's agent starts outside them.
    expect(existsSync(join(child.cwd, "agent.json"))).toBe(true);
    for (const name of ["setup.out", "untracked"]) expect(existsSync(join(child.cwd, name))).toBe(false);
    const children = () => invoke(page, "child_sessions", { id: "a" }) as Promise<[string, string, boolean][]>;
    const [[id]] = await children();
    const mode = { id: "mode", name: "mode", category: "mode", current: "ask", choices: [], via_mode: false };
    const set = (session: string, value: string) =>
      invoke(page, "set_option", { id: session, option: mode, value, confirmed: true });
    await expect(set(id, "full-access")).rejects.toThrow(/limited/);
    await set("a", "plan");
    await expect.poll(() => seen().some((row) => row.cancel && row.cwd === child.cwd)).toBe(true);
    await expect.poll(async () => (await children())[0][2]).toBe(false);
    await expect(prompt(id, "should not reach the child")).rejects.toThrow(/broader/);
    const other = (await invoke(page, "start_child", {
      id: "a",
      mode: "plan",
      review: false,
      model: "unavailable",
    })) as string;
    await expect(prompt(other, "wrong model")).rejects.toThrow(/did not offer/);
    expect(seen().filter((row) => !!row.text)).toHaveLength(2);
    await panel.getByRole("button", { name: "Subagent", exact: true }).first().click();
    await expect(page.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true })).toBeVisible();
  } finally {
    await quit();
  }
});
