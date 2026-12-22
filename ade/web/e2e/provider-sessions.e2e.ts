import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

// A local ACP adapter. A second page repeats the first id, and session/load also emits a different thread's row.
const adapter = String.raw`
const {appendFileSync,existsSync,writeFileSync}=require("node:fs");
const [log,root]=process.argv.slice(2);
const send=m=>console.log(JSON.stringify({jsonrpc:"2.0",...m}));
const update=(sessionId,sessionUpdate,text)=>send({method:"session/update",params:{sessionId,update:{sessionUpdate,content:{type:"text",text}}}});
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params={}}=JSON.parse(line);
  if(id==null)return;
  appendFileSync(log,JSON.stringify([method,params.sessionId,params.cursor])+"\n");
  const reply=result=>send({id,result});
  if(method==="initialize")return reply({protocolVersion:1,agentCapabilities:{loadSession:true,sessionCapabilities:{list:{},delete:{},resume:{},close:{}}}});
  if(method==="session/delete"){
    if(params.sessionId!=="remote-c")return send({id,error:{code:-1,message:"unavailable"}});
    writeFileSync(log+".deleted","yes");return reply({});
  }
  if(method==="session/list"){
    const selected={sessionId:"remote-a",cwd:root,title:"Stored conversation"};
    if(params.cwd!==root)return reply({sessions:[]});
    if(!params.cursor)return reply({sessions:[selected,{sessionId:"remote-b",cwd:root+"/other",title:"Other project"}],nextCursor:"second"});
    return reply({sessions:existsSync(log+".deleted")?[selected]:[selected,{sessionId:"remote-c",cwd:root,title:"Disposable conversation"}]});
  }
  if(method==="session/load"){
    update("remote-b","agent_message_chunk","Unrelated history");
    update(params.sessionId,"user_message_chunk","Original request");
    update(params.sessionId,"agent_message_chunk","Original answer");
  }
  if(method==="session/prompt"){
    update(params.sessionId,"agent_message_chunk","Continued on "+params.sessionId);
    return reply({stopReason:"end_turn"});
  }
  if(method==="session/new")return reply({sessionId:"wrong-session"});
  reply({});
});
`;

test("ACP-02: list a project's native sessions, import once and resume the original id from Settings", async ({
  launch,
}) => {
  const home = newHome();
  const script = join(home, "history.cjs");
  const log = join(home, "messages.log");
  writeFileSync(script, adapter);
  seedIndex(home, [
    { id: "initial", cwd: home, title: "Local chat", updated: 1, command: [process.execPath, script, log, home] },
  ]);
  const providers = { custom: [{ name: "History", command: [process.execPath, script, log, home] }] };
  writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ providers }));
  const calls = () =>
    existsSync(log)
      ? readFileSync(log, "utf8")
          .trim()
          .split("\n")
          .map((line) => JSON.parse(line) as string[])
      : [];
  const app = await launch(home);
  const { page } = app;
  const panel = page.getByRole("region", { name: "Native sessions" });
  const visit = async () => {
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="custom:History"]').click();
    await panel.getByRole("button", { name: "List sessions" }).click();
    await expect(panel.getByText("Stored conversation")).toHaveCount(1);
    await expect(panel).not.toContainText("Other project");
  };
  await visit();
  expect(calls().filter(([m]) => m === "session/load")).toHaveLength(0);
  expect(calls()).toContainEqual(["session/list", null, "second"]);
  const request = { provider: "custom:History", account: "", cwd: home };
  await expect(invoke(page, "provider_sessions", { ...request, selection: "remote-b" })).rejects.toThrow(
    "Unknown session remote-b",
  );
  await expect(invoke(page, "provider_sessions", { ...request, selection: "remote-b", remove: true })).rejects.toThrow(
    "Unknown session remote-b",
  );
  const remove = panel.getByRole("button", { name: "Delete Disposable conversation" });
  await remove.click();
  await panel.getByRole("button", { name: "Cancel" }).click();
  expect(calls().filter(([m]) => m === "session/delete")).toHaveLength(0);
  await remove.click();
  await panel.getByRole("button", { name: "Permanently delete" }).click();
  await expect(panel.getByText("Disposable conversation")).toHaveCount(0);
  expect(calls().filter(([m]) => m === "session/delete")).toEqual([["session/delete", "remote-c", null]]);
  await panel.getByRole("button", { name: "Import and resume" }).click();
  const chat = page.getByTestId("chat");
  await expect(chat).toContainText("Original request");
  await expect(chat).toContainText("Original answer");
  await expect(chat).not.toContainText("Unrelated history");
  const field = chat.getByRole("textbox", { name: "Message" });
  await field.fill("Continue");
  await field.press("Enter");
  await expect(chat).toContainText("Continued on remote-a");
  expect(calls()).toContainEqual(["session/resume", "remote-a", null]);
  await visit();
  await expect(panel.getByText("Disposable conversation")).toHaveCount(0);
  await expect(panel.getByRole("button", { name: "Delete Stored conversation" })).toHaveCount(0);
  await expect(invoke(page, "provider_sessions", { ...request, selection: "remote-a", remove: true })).rejects.toThrow(
    /linked to an ADE thread/,
  );
  expect(calls().filter(([m]) => m === "session/delete")).toHaveLength(1);
  await panel.getByRole("button", { name: "Resume", exact: true }).click();
  await expect(chat).toContainText("Continued on remote-a");
  expect(calls().filter(([m]) => m === "session/load")).toEqual([["session/load", "remote-a", null]]);
  await app.quit();
});
