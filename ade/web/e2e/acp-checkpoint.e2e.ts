import { mkdirSync, writeFileSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test, type Launch } from "./app";

test.skip(process.platform === "win32", "The terminal fixture requires a POSIX PTY.");
async function setup(launch: Launch) {
  const home = newHome(),
    bin = join(home, "bin"),
    dsh = join(bin, "dsh"),
    log = join(home, "calls.jsonl"),
    file = join(home, "work.txt");
  mkdirSync(bin, { recursive: true });
  writeFileSync(file, "before");
  writeFileSync(
    dsh,
    "#!" +
      process.execPath +
      "\n" +
      String.raw`
const fs=require('node:fs'),path=require('node:path');
const record=value=>fs.appendFileSync('calls.jsonl',JSON.stringify(value)+'\n');
const sessionId="devin-"+process.pid;
const send=message=>console.log(JSON.stringify({jsonrpc:'2.0',...message}));
let prompt,terminalId;
const request=(id,method,more)=>send({id,method,params:{sessionId,terminalId,...more}});
const done=()=>send({id:prompt,result:{stopReason:"end_turn"}});
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params,result,error}=JSON.parse(line);
  if(error)throw new Error(JSON.stringify(error));
  if(method==="initialize")return send({id,result:{protocolVersion:params.protocolVersion,agentCapabilities:{sessionCapabilities:{resume:{}}}}});
  if(method==="session/new"||method==="session/resume"){
    record({start:method,pid:process.pid});
    return send({id,result:{sessionId}});
  }
  if(method==="session/prompt"){
    prompt=id;
    record({prompt:params.prompt.map(b=>b.text)});
    const text=params.prompt.at(-1).text;
    if(text==="run terminal")return request("create","terminal/create",{command:"/usr/bin/tty",args:[]});
    if(text==="discard this")return request("edit","fs/write_text_file",{path:path.resolve("work.txt"),content:"after"});
    return done();
  }
  if(id==="create"){terminalId=result.terminalId;return request("wait","terminal/wait_for_exit");}
  if(id==="wait"){record({exit:result.exitCode});return request("output","terminal/output");}
  if(id==="output"){record({output:result.output});return request("release","terminal/release");}
  if(id==="release"||id==="edit")return done();
  if(id!==undefined)return send({id,result:{}});
});
`,
    { mode: 0o755 },
  );
  const command = [dsh, "acp"];
  seedIndex(home, [{ id: "owner", title: "Devin", cwd: home, command, updated: 1 }]);
  const app = await launch(home);
  await invoke(app.page, "provider_change", { change: { type: "add_custom", name: "Devin", command } });
  const send = (text: string) => invoke(app.page, "send_prompt", { id: "owner", text, attachments: [] });
  const calls = () =>
    readFileSync(log, "utf8")
      .trim()
      .split("\n")
      .map((line) => JSON.parse(line));
  return { app, file, send, calls };
}
test("AGT-27 Devin ACP uses the app PTY and observes status and terminal output", async ({ launch }) => {
  const { app, send, calls } = await setup(launch);
  try {
    expect(await send("run terminal")).toBe("end_turn");
    expect(calls()).toContainEqual({ exit: 0 });
    expect(
      calls()
        .find((c) => c.output)
        .output.trim(),
    ).toMatch(/^\/dev\/\S+/);
  } finally {
    await app.quit();
  }
});
test("AGT-27 ACP checkpoint refuses later edits and starts fresh with only the kept history", async ({ launch }) => {
  const { app, file, send, calls } = await setup(launch);
  try {
    expect(await send("keep this")).toBe("end_turn");
    expect(await send("discard this")).toBe("end_turn");
    expect(readFileSync(file, "utf8")).toBe("after");
    const rewind = () =>
      invoke(app.page, "rewind_session", { id: "owner", nth: 1, expected: "discard this", scope: "both" });
    writeFileSync(file, "external change");
    await expect(rewind()).rejects.toThrow("A file changed");
    expect(readFileSync(file, "utf8")).toBe("external change");
    writeFileSync(file, "after");
    expect(await rewind()).toBe("Rewound the conversation");
    expect(readFileSync(file, "utf8")).toBe("before");
    expect(await send("continue")).toBe("end_turn");
    const starts = calls().filter((c) => c.start);
    expect(starts.map((c) => c.start)).toEqual(["session/new", "session/new"]);
    expect(starts[0].pid).not.toBe(starts[1].pid);
    const latest = calls()
      .filter((c) => c.prompt)
      .at(-1)
      .prompt.join("\n");
    expect(latest).toContain("keep this");
    expect(latest).not.toContain("discard this");
    expect(latest).toContain("continue");
  } finally {
    await app.quit();
  }
});
