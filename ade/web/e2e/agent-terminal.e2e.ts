import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readIndex, seedIndex, test } from "./app";

test.skip(process.platform === "win32", "The fake PTY executables use POSIX shebangs.");
const tui = String.raw`
const fs=require("node:fs");
const name=require("node:path").basename(process.argv[1]);
const args=process.argv.slice(2);
if(!process.stdin.isTTY || !process.stdout.isTTY)process.exit(2);
if(name==="claude"){
  fs.mkdirSync(".claude/projects/fixture",{recursive:true});
  fs.writeFileSync(".claude/projects/fixture/"+args.at(-1)+".jsonl","{}\n");
}
fs.appendFileSync(name+".log",JSON.stringify(args)+"\n");
process.stdout.write("Ready\r\n");
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  if(line==="exit")process.exit();
  if(line==="work"){
    process.stdout.write("\x1b]0;⠋ busy\x07");
    const tick=setInterval(()=>{
      if(fs.existsSync("finish")){
        clearInterval(tick);
        process.stdout.write("\x1b]0;done\x07");
      }
    },80);
  }
  fs.writeFileSync(name+".input",line);
});
`;
const chat = String.raw`
const send=m=>console.log(JSON.stringify({jsonrpc:"2.0",...m}));
const update=(sessionId,sessionUpdate,text)=>send({method:"session/update",params:{sessionId,update:{sessionUpdate,content:{type:"text",text}}}});
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params={}}=JSON.parse(line);
  if(id==null)return;
  const reply=result=>send({id,result});
  if(method==="initialize")return reply({protocolVersion:1,agentCapabilities:{loadSession:true}});
  if(method==="session/load"){
    require("node:fs").writeFileSync("replayed",params.sessionId);
    update(params.sessionId,"user_message_chunk","Original request");
    update(params.sessionId,"agent_message_chunk","Original answer");
  }
  reply({});
});
`;
test("AGT-38/39 terminal agents share no PTY, finish in background and replay only Claude", async ({ launch }) => {
  const home = newHome();
  for (const name of ["claude", "codex", "claude-agent-acp"])
    writeFileSync(join(home, name), "#!" + process.execPath + "\n" + (name === "claude-agent-acp" ? chat : tui), {
      mode: 0o755,
    });
  seedIndex(
    home,
    ["claude", "codex"].map((id, i) => ({
      id,
      title: "Test " + id,
      command: ["terminal", id],
      cwd: home,
      updated: 20 - i,
    })),
  );
  const text = (file: string) => (existsSync(join(home, file)) ? readFileSync(join(home, file), "utf8") : "");
  const calls = (name: string) =>
    text(name + ".log")
      .trim()
      .split("\n")
      .filter(Boolean)
      .map((s) => JSON.parse(s) as string[]);
  const app = await launch(home, { PATH: home, SHELL: "/bin/sh" }, { inheritEnv: false }),
    page = app.page;
  try {
    const type = async (name: string, line: string) => {
      const host = page.locator('[data-agent-terminal="' + name + '"]');
      await host.locator(".xterm-helper-textarea").focus({ timeout: 5000 });
      await page.keyboard.type(line);
      await page.keyboard.press("Enter");
    };
    const restart = page.getByRole("button", { name: "Restart", exact: true });
    const resume = page.getByRole("button", { name: "Resume in chat", exact: true });
    await expect.poll(() => calls("claude")).toHaveLength(1);
    const session = calls("claude")[0]![1]!;
    expect(calls("claude")[0]).toEqual(["--session-id", expect.any(String)]);
    await expect(invoke(page, "restart_provider", { id: "claude", terminal: "restart" })).rejects.toThrow();
    await type("claude", "work");
    await expect.poll(() => text("claude.input")).toBe("work");
    await page.locator('[data-session="codex"]').first().click();
    await expect.poll(() => calls("codex")).toEqual([[]]);
    writeFileSync(join(home, "finish"), "");
    await expect
      .poll(
        () =>
          readIndex(home)
            .filter((r) => r.id === "claude")
            .at(-1)?.unread,
      )
      .toBe(true);
    await type("codex", "exit");
    await expect(restart).toBeVisible();
    await expect(resume).toHaveCount(0);
    await expect(invoke(page, "restart_provider", { id: "codex", terminal: "chat" })).rejects.toThrow();
    await restart.click();
    await expect.poll(() => calls("codex")).toEqual([[], []]);
    await page.locator('[data-session="claude"]').first().click();
    await type("claude", "exit");
    await expect(resume).toBeVisible();
    expect(calls("claude")).toHaveLength(1);
    await restart.click();
    await expect.poll(() => calls("claude")[1]).toEqual(["--resume", session]);
    await type("claude", "exit");
    await resume.click();
    await expect.poll(() => text("replayed")).toBe(session);
    await expect(page.getByText("Original answer", { exact: true }).first()).toBeVisible();
    expect(calls("claude")).toHaveLength(2);
  } finally {
    await app.quit();
  }
});
