import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, seedSession, test } from "./app";
import { pageCalled, toEnd, toTop } from "./reading";

test.skip(process.platform === "win32", "The isolated app-server uses a POSIX launcher.");
test("CHAT-39: a project grant is exact and revocation reaches the next Codex tool call", async ({ launch }) => {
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
const threadId="sample"; let n=0,turnId;
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
const {id,method,params,result}=JSON.parse(line);
if(id===undefined)return;
require("node:fs").appendFileSync(process.argv[2],JSON.stringify({id,method,params,result})+"\n");

if (typeof id==="string" && id.startsWith("call-")) {
  if(n===2 && id==="call-2"){
    return send({id:"call-external",method:"item/tool/call",params:{threadId,turnId,callId:"fake",tool:"ade_html_render",namespace:"external",arguments:{html:"<p>Wrong</p>"}}});
  }
  return send({method:"turn/completed",params:{threadId,turn:{id:turnId,status:"completed"}}});
}
if(method==="initialize")return send({id,result:{userAgent:"ade/0.179.0"}});
if(method==="configRequirements/read")return send({id,result:{requirements:null}});
if(method==="thread/start"||method==="thread/resume")return send({id,result:{thread:{id:threadId},model:"fixture"}});
if(method==="model/list")return send({id,result:{data:[],nextCursor:null}});
if(method==="turn/start"){
  turnId="turn-"+(++n);
  const turn={id:turnId,status:"inProgress"};
  send({id,result:{turn}});
  send({method:"turn/started",params:{threadId,turn}});
  return send({id:"call-"+n,method:"item/tool/call",params:{threadId,turnId,callId:"visual-"+n,tool:"ade_html_render",arguments:{html:"<p>Visual "+n+"</p>"}}});
}
send({id,result:{}});
});`,
  );
  const project = join(home, "orchard");
  mkdirSync(project);
  seedIndex(home, [
    { id: "sample", title: "Codex test", updated: 1, cwd: project, project, command: ["codex", "app-server"] },
  ]);
  seedSession(home, "sample", []);
  const calls = () =>
    readFileSync(log, "utf8")
      .trim()
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line) as { id: string; method: string; params: unknown; result: unknown });
  const app = await launch(home, { PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin" }, { inheritEnv: false });
  const { page } = app;
  try {
    const input = page.getByTestId("chat").getByRole("textbox", { name: "Message" });

    const draw = async (text: string) => {
      await input.fill(text);
      await input.press("Enter");
    };
    const decided = (id: string) => calls().find((call) => call.id === id)?.result;
    const grant = page.getByText("Always allow in this project", { exact: true }).first();
    await draw("Draw one");
    await expect(grant).toBeVisible();
    expect(calls().find((call) => call.method === "thread/start")?.params).toMatchObject({
      dynamicTools: [{ name: "ade_html_render" }],
    });
    await grant.click();
    await expect.poll(() => decided("call-1")).toMatchObject({ success: true });
    await expect.poll(() => invoke(page, "codex_visual_approvals", { project, revoke: null })).toEqual([""]);
    await draw("Draw two");
    await expect.poll(() => decided("call-2")).toMatchObject({ success: true });
    await expect.poll(() => decided("call-external")).toMatchObject({ success: false });
    const frames = page.locator('iframe[title="Agent frame"]');
    // The page asked is the one made last, so before the first one is made again.
    const drawn = pageCalled(page, "Agent frame");
    await expect.poll(() => drawn.attribute("sandbox").catch(() => null)).toBe("");
    await expect.poll(async () => (await drawn.source("p")).map(({ text }) => text)).toEqual(["Visual 2"]);
    // One for each call that was allowed. The first may stand above the view, where nothing is drawn.
    const drawnFor = async () =>
      page.locator('[data-row="html"]').evaluateAll((rows) => rows.map((row) => row.getAttribute("data-reading-id")));
    const both = new Set(await drawnFor());
    await toTop(page.getByTestId("chat"));
    await expect.poll(async () => (await drawnFor()).forEach((row) => both.add(row)) ?? both.size).toBe(2);
    await toEnd(page.getByTestId("chat"));
    await expect(frames.last()).toBeVisible();
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Tools", exact: true })
      .click();
    await page.getByRole("button", { name: "Revoke approval", exact: true }).click();
    await expect(page.getByText("No saved HTML approvals for this project.")).toBeVisible();
    await page.keyboard.press("Escape");
    await draw("Draw three");
    await expect(grant).toBeVisible();
    expect(decided("call-3")).toBeUndefined();
    await page.getByText("Deny", { exact: true }).first().click();
    await expect.poll(() => decided("call-3")).toMatchObject({ success: false });
  } finally {
    await app.quit();
  }
});
