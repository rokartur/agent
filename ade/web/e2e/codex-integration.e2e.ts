import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, seedSession, test } from "./app";

test.skip(process.platform === "win32", "The isolated app-server uses a POSIX launcher.");
test("CHAT-89 AGT-05: supervised resume, scoped app access, inline image and confirmed feedback", async ({
  launch,
}) => {
  const home = newHome(),
    bin = join(home, "bin"),
    program = join(home, "driver.cjs"),
    log = join(home, "calls.jsonl");
  mkdirSync(bin);
  writeFileSync(join(bin, "codex"), `#!/bin/sh\nexec "${process.execPath}" "${program}" "${log}" "$@"\n`, {
    mode: 0o755,
  });
  writeFileSync(log, "");
  writeFileSync(
    program,
    String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
if(process.argv.includes("--version")){console.log("codex 0.179.0");process.exit(0);}
const threadId="history",turnId="t1";
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
const {id,method,params,result}=JSON.parse(line);
if(id===undefined)return;
require("node:fs").appendFileSync(process.argv[2],JSON.stringify({id,method,params,result})+"\n");
if(id==="external"){
 send({method:"item/completed",params:{threadId,turnId,item:{type:"imageGeneration",status:"completed",id:"generated",result:"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="}}});
 return send({method:"turn/completed",params:{threadId,turn:{id:turnId,status:"completed"}}});
}
if(method==="initialize")return send({id,result:{userAgent:"ade/0.179.0"}});
if(method==="configRequirements/read")return send({id,result:{requirements:{allowedSandboxModes:["read-only","workspace-write"]}}});
if(method==="thread/start"||method==="thread/resume")return send({id,result:{thread:{id:threadId},model:"fixture"}});
if(method==="model/list")return send({id,result:{data:[
  {model:"fixture",displayName:"Fixture",supportedReasoningEfforts:[{reasoningEffort:"low"},{reasoningEffort:"persistent"}],defaultReasoningEffort:"low",serviceTiers:[{id:"fast",name:"Fast"}],availableAccessPrograms:{cyber:["standard","daybreakBlue"]}},
  {model:"basic",displayName:"Basic",supportedReasoningEfforts:[]}
],nextCursor:null}});
if(method==="feedback/upload")return send({id,result:{threadId:"receipt-1"}});
if(method==="turn/start"){
 send({id,result:{turn:{id:turnId,status:"inProgress"}}});
 return send({id:"external",method:"mcpServer/elicitation/request",params:{threadId,turnId,mode:"form",serverName:"fixture",message:"Use Calendar?",_meta:{app_name:"Calendar",persist:["session","always"]},requestedSchema:{type:"object",properties:{approval:{type:"string",enum:["once","session","always"]}},required:["approval"]}}});
}
send({id,result:{}});
});`,
  );
  mkdirSync(join(home, ".codex"), { recursive: true });
  writeFileSync(join(home, ".codex", "config.toml"), '[mcp_servers.maps]\ncommand = "example"\n');
  seedIndex(home, [
    {
      id: "sample",
      title: "Codex test",
      updated: 1,
      cwd: home,
      command: ["codex", "app-server"],
      agent_session: "history",
    },
  ]);
  seedSession(home, "sample", [{ seq: 0, at: 1, event: { type: "user", text: "Earlier message", attachments: [] } }]);
  writeFileSync(
    join(home, ".agents", "app", "settings.json"),
    JSON.stringify({
      promptSuggestionsEnabled: false,
      disabledSkills: ["notes"],
      disabledAgentMcpServers: ["maps", "unknown"],
    }),
  );
  const calls = () =>
    readFileSync(log, "utf8")
      .trim()
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line) as { id: string; method: string; params: unknown; result: unknown });
  const app = await launch(home, { PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin" }, { inheritEnv: false });
  const { page } = app;
  page.setDefaultTimeout(7500);
  try {
    const input = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
    await input.fill("Draw");
    await input.press("Enter");
    await expect(page.getByText(/Use Calendar/).first()).toBeVisible();
    expect(calls().find((call) => call.method === "thread/resume")?.params).toMatchObject({
      sandbox: "read-only",
      config: { skills: { config: [{ name: "notes", enabled: false }] }, mcp_servers: { maps: { enabled: false } } },
      approvalPolicy: "on-request",
    });
    expect(calls().find((call) => call.method === "thread/resume")?.params).not.toHaveProperty([
      "config",
      "mcp_servers",
      "unknown",
    ]);
    await page.getByText("Allow for this session", { exact: true }).first().click();
    await expect
      .poll(() => calls().find((call) => call.id === "external")?.result)
      .toMatchObject({ action: "accept", _meta: { persist: "session" }, content: { approval: "session" } });
    await expect(page.locator('img[src^="data:image/png;base64,"]').first()).toBeVisible();
    await expect(
      invoke(page, "codex_upload_feedback", { id: "sample", reason: "example", confirmed: false }),
    ).rejects.toThrow(/Confirm/);
    for (const button of ["Cancel", "Send to OpenAI"]) {
      await input.fill("/feedback Broken icon");
      await input.press("Enter");
      const dialog = page.getByRole("dialog", { name: "Send feedback to OpenAI?" });
      await expect(dialog.getByText("Broken icon")).toBeVisible();
      expect(calls().some((call) => call.method === "feedback/upload")).toBe(false);
      await dialog.getByRole("button", { name: button, exact: true }).click();
      await expect(dialog).toBeHidden();
    }
    await expect(page.getByText(/Feedback sent to OpenAI · receipt-1/)).toBeVisible();
    expect(
      calls()
        .filter((call) => call.method === "feedback/upload")
        .map((call) => call.params),
    ).toEqual([{ classification: "bug", includeLogs: true, threadId: "history", reason: "Broken icon" }]);
    expect(calls().filter((call) => call.method === "turn/start")).toHaveLength(1);
    const chat = page.getByTestId("chat");
    for (const [label, value] of [
      ["Effort", "Persistent"],
      ["Service Tier", "Fast"],
      ["Cyber Access", "Daybreak Blue"],
    ]) {
      const picker = chat.getByRole("button", { name: new RegExp("^" + label + ": ") });
      const compact = chat.getByRole("button", { name: "More composer controls" });
      const narrow = await compact.isVisible();
      if (narrow) await compact.click();
      else await picker.click();
      await expect(page.getByText("Daybreak Red", { exact: true })).toHaveCount(0);
      await page.getByText(value, { exact: true }).filter({ visible: true }).last().click();
      if (!narrow) await expect(picker).toHaveAccessibleName(label + ": " + value);
    }
    await input.fill("Draw again");
    await input.press("Enter");
    await expect
      .poll(
        () =>
          calls()
            .filter((call) => call.method === "turn/start")
            .at(1)?.params,
      )
      .toMatchObject({
        effort: "persistent",
        serviceTier: "fast",
        cyberAccessProgram: "daybreakBlue",
      });
  } finally {
    await app.quit();
  }
});
