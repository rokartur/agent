import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, readSession, seedIndex, test } from "./app";

test.skip(process.platform === "win32", "The isolated ACP fixture uses a POSIX launcher.");
const OFF = " without agent browser access";
for (const choice of ["detect", "--no-chrome", "--chrome", "policy", "detect" + OFF, "--chrome" + OFF]) {
  // WEB-11: a detected Chrome is not the agent's without the shared browser. The user's own --chrome still counts.
  const access = !choice.endsWith(OFF);
  const kind = choice.replace(OFF, "");
  test("AGT-09: task progress, restricted modes and Claude in Chrome · " + choice, async ({ launch }) => {
    const home = newHome(),
      bin = join(home, "bin"),
      program = join(home, "bridge.cjs"),
      log = join(home, "launch.json");
    mkdirSync(bin);
    writeFileSync(join(bin, "claude-agent-acp"), `#!/bin/sh\nexec "${process.execPath}" "${program}" "${log}" "$@"\n`, {
      mode: 0o755,
    });
    writeFileSync(
      program,
      String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
if(process.argv.includes("--version")){console.log("fixture 0.165.0");process.exit(0);}
const sessionId="test-session";
let running,started,refuse;
const update=payload=>send({method:"session/update",params:{sessionId,update:payload}});
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params}=JSON.parse(line);
 if(id===undefined)return;
 if(method==="initialize")return send({id,result:{protocolVersion:1,agentCapabilities:{},_meta:{steering:{supported:true}}}});
 if(method==="session/new"){
    require("node:fs").writeFileSync(process.argv[2],JSON.stringify({args:process.argv.slice(3),todo:process.env.CLAUDE_CODE_ENABLE_TODO_TOOLS,options:params._meta?.claudeCode?.options}));
    return send({id,result:{sessionId,modes:{availableModes:[{id:"default",name:"Default"},{id:"auto",name:"Auto"}],currentModeId:"default"}}});
 }
 if(method==="_session/steering"){
    require("node:fs").writeFileSync(process.argv[2]+".steer",JSON.stringify({params,elapsed:Date.now()-started}));
    if(refuse){
      send({id,result:{outcome:"promptRequired"}});
      update({sessionUpdate:"tool_call_update",toolCallId:"long",status:"completed"});
      return send({id:running,result:{stopReason:"end_turn"}});
    }
    send({id,result:{outcome:"injected"}});
    setTimeout(()=>{
      update({sessionUpdate:"tool_call_update",toolCallId:"long",status:"completed"});
      update({sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Steer complete"}});
      send({id:running,result:{stopReason:"end_turn"}});
    },100);
    return;
 }
 if(method==="session/prompt"){
    const toolName=params.prompt[0]?.text;
    if(toolName==="Queue this"){
      require("node:fs").appendFileSync(process.argv[2]+".queued","q");
      update({sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Queued follow-up finished"}});
      return send({id,result:{stopReason:"end_turn"}});
    }
    if(["Bash","Agent","Refuse"].includes(toolName)){
      refuse=toolName==="Refuse";
      running=id;started=Date.now();
      update({sessionUpdate:"tool_call",toolCallId:"long",title:"Long operation",kind:"execute",status:"in_progress",_meta:{claudeCode:{toolName:refuse?"Bash":toolName}}});
      update({sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Tool running"}});
      return;
    }
    if(process.env.CLAUDE_CODE_ENABLE_TODO_TOOLS==="1")send({method:"session/update",params:{sessionId,update:{sessionUpdate:"plan",entries:[{content:"Collect fixture notes",priority:"medium",status:"in_progress"}]}}});
    send({method:"session/update",params:{sessionId,update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Fixture complete"}}}});
    return send({id,result:{stopReason:"end_turn"}});
 }
 send({id,result:{}});
});`,
    );
    seedIndex(home, [{ id: "sample", title: "Claude test", updated: 1, cwd: home, command: ["claude-agent-acp"] }]);
    mkdirSync(join(home, ".claude"));
    writeFileSync(
      join(home, ".claude", "settings.local.json"),
      JSON.stringify({ permissions: { disableAutoMode: "disable" }, env: { CLAUDE_CODE_ENABLE_CFC: "1" } }),
    );
    if (kind === "policy")
      writeFileSync(
        join(home, ".claude", "remote-settings.json"),
        JSON.stringify({ env: { CLAUDE_CODE_ENABLE_CFC: "0" } }),
      );
    if (kind !== "--chrome")
      mkdirSync(
        join(
          home,
          process.platform === "darwin" ? "Library/Application Support/Google/Chrome" : ".config/google-chrome",
          "Profile 2/Extensions/fcoeoabgfenejglbffodgkkbkcdhcgfn",
        ),
        { recursive: true },
      );
    writeFileSync(
      join(home, ".agents", "app", "settings.json"),
      JSON.stringify({
        promptSuggestionsEnabled: false,
        ...(!access && { enableAgentBrowserAccess: false }),
        disabledSkills: ["notes"],
        disabledAgentMcpServers: ["maps"],
        agents: { "Claude Code": { env: { CLAUDE_CODE_ENABLE_TODO_TOOLS: "1" } } },
        providers: {
          profiles: {
            claudeAgent: { "account:": { detectChrome: true, launchArgs: kind.startsWith("--") ? [kind] : [] } },
          },
        },
      }),
    );
    const app = await launch(
      home,
      { PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin", XDG_CONFIG_HOME: join(home, ".config") },
      { inheritEnv: false },
    );
    const { page } = app;
    try {
      const input = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
      await input.fill("Plan");
      await input.press("Enter");
      await expect(page.getByText("Fixture complete")).toBeVisible();
      expect(JSON.parse(readFileSync(log, "utf8"))).toEqual({
        args: [],
        todo: "1",
        options: {
          settings: {
            idleCompaction: false,
            precomputeCompactionEnabled: false,
            skillOverrides: { notes: "off" },
            deniedMcpServers: [{ serverName: "maps" }],
          },
          // Without the shared browser nothing is said for a found Chrome: Claude's own settings decide.
          ...((access || kind !== "detect") && {
            extraArgs: { [kind === "policy" || kind === "--no-chrome" ? "no-chrome" : "chrome"]: null },
          }),
        },
      });
      const events = readSession(home, "sample").map(
        (record) => record.event as { type: string; options?: { choices: { value: string }[] }[] },
      );
      expect(events.find((event) => event.type === "config")?.options?.[0]?.choices.map((c) => c.value)).toEqual([
        "default",
      ]);
      expect(events.find((event) => event.type === "plan")).toMatchObject({
        entries: [{ content: "Collect fixture notes", status: "in_progress" }],
      });
      if (choice === "policy") {
        await input.fill("Refuse");
        await input.press("Enter");
        await expect(page.getByText("Tool running")).toBeVisible();
        await input.fill("Queue this");
        await input.press("Enter");
        await expect(page.getByText("Queued follow-up finished")).toBeVisible({ timeout: 8000 });
        expect(readFileSync(log + ".queued", "utf8")).toBe("q");
      }
      if (choice === "detect" || choice === "--chrome") {
        await input.fill(choice === "detect" ? "Bash" : "Agent");
        await input.press("Enter");
        await expect(page.getByText("Tool running")).toBeVisible();
        await input.fill("Follow-up");
        await input.press("Enter");
        await expect(page.getByText(/Steer complete/)).toBeVisible({ timeout: 8000 });
        const receipt = JSON.parse(readFileSync(log + ".steer", "utf8"));
        expect(receipt.elapsed).toBeGreaterThanOrEqual(2999);
        expect(receipt.params).toEqual({
          sessionId: "test-session",
          prompt: [{ type: "text", text: "Follow-up" }],
          _meta: { steering: { idleBehavior: "promptRequired" } },
        });
        expect(
          readSession(home, "sample").filter((row) => (row.event as { text?: string }).text === "Follow-up"),
        ).toHaveLength(1);
      }
    } finally {
      await app.quit();
    }
  });
}
