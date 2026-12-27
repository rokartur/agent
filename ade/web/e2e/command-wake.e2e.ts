import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import { toTop } from "./reading";

test.skip(process.platform === "win32", "The PTY fixture uses a POSIX script.");
for (const mode of ["react", "context", "context after restart", "ignore"]) {
  const reaction = mode.startsWith("context") ? "context" : mode;
  test("AUTO-12: an ACP command wakes only its owning session · " + mode, async ({ launch }) => {
    const home = newHome();
    const fixture = join(home, "wake.cjs");
    const script = join(home, "build.sh");
    const gate = join(home, "release");
    writeFileSync(
      script,
      `i=0
while test ! -f release;do sleep .1; i=$((i+1));test "$i" -lt 250 || exit 9;done
for n in $(seq 1 24);do echo "build-$n";echo;done
exit 3
`,
    );
    writeFileSync(
      fixture,
      String.raw`
const fs=require("node:fs"),name=process.argv[2],sessionId="shared";
const send=(msg)=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...msg})+"\n");
let first;
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params,result,error}=JSON.parse(line);
  if(method==="initialize")return send({id,result:{protocolVersion:1,agentCapabilities:{sessionCapabilities:{resume:{}}}}});
  if(method==="session/new" || method==="session/resume")return send({id,result:{sessionId}});
  if(method==="session/prompt"){
    fs.appendFileSync(name+".jsonl",JSON.stringify(params.prompt.map(b=>b.text))+"\n");
    if(params.prompt.at(-1).text!=="launch build")return send({id,result:{stopReason:"end_turn"}});
    first=id;
    return send({id:"create",method:"terminal/create",params:{sessionId,command:"/bin/sh",args:["build.sh"]}});
  }
  if(id==="create"){
    if(error)throw new Error(JSON.stringify(error));
    send({id:first,result:{stopReason:"end_turn"}});
    return send({id:"wait",method:"terminal/wait_for_exit",params:{sessionId,terminalId:result.terminalId}});
  }
  if(id==="wait")return fs.writeFileSync("exited",String(result.exitCode));
  if(method && id!==undefined)send({id,result:{}});
});
`,
    );
    seedIndex(
      home,
      ["owner", "neighbor"].map((id, i) => ({
        id,
        title: id,
        updated: 9 - i,
        cwd: home,
        command: [process.execPath, fixture, id],
      })),
    );
    writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ wake: { command: reaction } }));
    let { page, quit } = await launch(home);
    const prompts = (id: string) =>
      readFileSync(join(home, id + ".jsonl"), "utf8")
        .trim()
        .split("\n")
        .map((line) => JSON.parse(line) as string[]);
    const events = async (id: string) =>
      (
        (await invoke(page, "session_records", { id })) as {
          records: Array<{ event: { type: string; kind?: string; context?: boolean; text?: string } }>;
        }
      ).records.map((r) => r.event);
    const ended = async (id: string) => (await events(id)).filter((e) => e.type === "turn_end").length;
    const send = async (id: string, text: string) => invoke(page, "send_prompt", { id, text, attachments: [] });
    try {
      await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "owner");
      await send("owner", "launch build");
      await expect.poll(() => ended("owner")).toBe(1);
      // This second adapter has the very same ACP session id and directory.
      await send("neighbor", "other turn");
      await expect.poll(() => ended("neighbor")).toBe(1);
      await send("owner", "continue once");
      await expect.poll(() => ended("owner")).toBe(2);
      const input = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
      await input.fill("Keep my draft");
      writeFileSync(gate, "");
      await expect.poll(() => existsSync(join(home, "exited")) && readFileSync(join(home, "exited"), "utf8")).toBe("3");
      const text =
        "The background command `/bin/sh build.sh` exited with code 3. Its last lines:\n" +
        Array.from({ length: 20 }, (_, i) => "build-" + (i + 5)).join("\n");
      if (reaction === "react") {
        await expect.poll(() => ended("owner")).toBe(3);
        expect(prompts("owner").at(-1)).toEqual([text]);
        // The prompt that woke it stands at the top of the view, its notice right above.
        await toTop(page.getByTestId("chat"));
        await expect(page.getByText("Woke on command", { exact: true })).toBeVisible();
      } else if (reaction === "context") {
        await expect(page.getByText("Kept for the next prompt (command)", { exact: true })).toBeVisible();
      }
      await expect(input).toHaveValue("Keep my draft");
      if (mode === "context after restart") {
        await quit();
        ({ page, quit } = await launch(home));
        await expect(page.getByText("Kept for the next prompt (command)", { exact: true })).toBeVisible();
      }
      await send("owner", "next message");
      await expect.poll(() => ended("owner")).toBe(reaction === "react" ? 4 : 3);
      expect(prompts("owner").at(-1)).toEqual(
        reaction === "context" ? ["Since your last turn:\n" + text, "next message"] : ["next message"],
      );
      await send("owner", "another message");
      await expect.poll(() => ended("owner")).toBe(reaction === "react" ? 5 : 4);
      expect(prompts("owner").at(-1)).toEqual(["another message"]);
      expect((await events("owner")).filter((e) => e.type === "woke")).toEqual(
        reaction === "ignore"
          ? []
          : [expect.objectContaining({ kind: "command", text, ...(reaction === "context" ? { context: true } : {}) })],
      );
      expect(prompts("neighbor")).toEqual([["other turn"]]);
      expect((await events("neighbor")).filter((e) => e.type === "woke")).toEqual([]);
    } finally {
      writeFileSync(gate, "");
      await quit();
    }
  });
}
