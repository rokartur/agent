import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

const adapter = String.raw`
const fs=require("node:fs");
let model="original";
const sessionId="models-"+process.pid;
const send=data=>console.log(JSON.stringify({jsonrpc:"2.0",...data}));
const pickers=()=>[{id:"model",name:"Model",category:"model",type:"select",currentValue:model,options:["original","smart"].map(value=>({value,name:value}))}];
const record=value=>fs.appendFileSync("requests.jsonl",JSON.stringify(value)+"\n");
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params={}}=JSON.parse(line);
  const ok=result=>send({id,result});
  if(method==="initialize")return ok({protocolVersion:params.protocolVersion,agentCapabilities:{}});
  if(method==="session/new")return ok({sessionId,configOptions:pickers()});
  if(method==="session/set_config_option"){
    model=params.value;record({select:model});
    return ok({configOptions:pickers()});
  }
  if(method==="session/prompt"){
    const text=params.prompt.at(-1).text;
    record({prompt:text,model});
    if(text==="limited")send({method:"session/update",params:{sessionId,update:{sessionUpdate:"usage_update",used:1,size:20,_meta:{"_claude/rateLimit":{status:"rejected",unifiedWindows:{five_hour:{utilization:1}}}}}}});
    return ok({stopReason:"end_turn"});
  }
  if(id!=null)return ok({});
});
`;
test("AGT-29 aliases keep native IDs, fresh prompts confirm defaults, limits switch to custom models", async ({
  launch,
}) => {
  const home = newHome(),
    file = join(home, "models.cjs"),
    command = [process.execPath, file];
  writeFileSync(file, adapter);
  seedIndex(home, [{ id: "home", title: "Welcome", command: ["absent"], cwd: home, updated: 1 }]);
  const app = await launch(home, { PATH: home, SHELL: "/bin/sh" }, { inheritEnv: false }),
    page = app.page;
  try {
    await invoke(page, "provider_change", { change: { type: "add_custom", name: "Fixture", command } });
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="custom:Fixture"]').click();
    await page.getByText("Model preferences", { exact: true }).click();
    await page.getByLabel("Default model ID", { exact: true }).fill("smart");
    await page.getByLabel("Fallback model ID", { exact: true }).fill("local-backup");
    await page.getByLabel("Custom model IDs", { exact: true }).fill("local-backup");
    await page.getByLabel("Model display names", { exact: true }).fill("smart = Preferred\nlocal-backup = Economy");
    const save = async () => {
      await page.getByRole("button", { name: "Save model preferences" }).click();
      await expect(page.getByText("Model preferences saved.", { exact: true })).toBeVisible();
    };
    await save();
    const id = (await invoke(page, "start_session", { command, cwd: home })) as string;
    const calls = () =>
      readFileSync(join(home, "requests.jsonl"), "utf8")
        .trim()
        .split("\n")
        .map((row) => JSON.parse(row));
    const send = (text: string) => invoke(page, "send_prompt", { id, text, attachments: [] });
    const limits = () =>
      invoke(page, "session_limits", { id }) as Promise<{ seq: number; suggestion: { type: string; model: string } }>;
    const policy = (mode: string) =>
      invoke(page, "provider_change", {
        change: { type: "failover", policy: { mode, resume: false, when_all_limited: "stop", fallback: "" } },
      });
    await policy("off");
    expect(await send("limited")).toBe("end_turn");
    expect(calls()).toEqual([{ select: "smart" }, { prompt: "limited", model: "smart" }]);
    const records = JSON.stringify(await invoke(page, "session_records", { id }));
    expect(records).toContain("Preferred");
    expect(records).toContain("Economy");
    expect((await limits()).suggestion.type).toBe("none");
    await policy("ask");
    const { seq, suggestion } = await limits();
    expect(suggestion).toEqual({ type: "switch_model", model: "local-backup" });
    await expect(invoke(page, "session_failover", { id, seq, requestedModel: "other" })).rejects.toThrow(
      "suggested model changed",
    );
    await policy("auto");
    const switched = (await invoke(page, "session_failover", { id, seq })) as { done: { type: string } };
    expect(switched.done).toEqual({ type: "switched_model", model: "local-backup" });
    expect(await send("next")).toBe("end_turn");
    expect(calls().slice(-2)).toEqual([{ select: "local-backup" }, { prompt: "next", model: "local-backup" }]);
    await page.getByLabel("Custom model IDs", { exact: true }).fill("");
    await save();
    await expect(page.getByLabel("Fallback model ID", { exact: true })).toHaveValue("smart");
    await policy("ask");
    expect(await send("limited")).toBe("end_turn");
    const after = await limits();
    expect(after.suggestion).toEqual({ type: "switch_model", model: "smart" });
    await invoke(page, "session_failover", { id, seq: after.seq, requestedModel: "smart" });
    expect(calls().at(-1)).toEqual({ select: "smart" });
  } finally {
    await app.quit();
  }
});
