import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import { input, openSource, prompts, replies, submit } from "./serve-command-fixture";
import { test as serve } from "./serve-fixture";

/** The key that takes a suggestion, which shows as long as there is one. */
const offered = (page: Page) => page.getByRole("button", { name: "Use suggested prompt" });

// Both adapters use real stdio transports to isolated peers. Record only methods and sample metadata.
function prepare(driver: "claude" | "codex", version = "0.165.0") {
  const home = newHome(),
    program = join(home, driver === "claude" ? "claude-agent-acp.cjs" : "codex.cjs"),
    log = join(home, "methods.jsonl");
  writeFileSync(
    program,
    String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
const threadId="sample",sessionId="sample";
let turn=0, capable=false;
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params}=JSON.parse(line);
 if(id===undefined)return;
 if(method==="initialize")capable=Boolean(params.clientCapabilities?.session?.promptSuggestions);
 require("node:fs").appendFileSync(process.argv[2],JSON.stringify({method,capable,params:method==="thread/sample"?params:undefined})+"\n");
 if(method==="initialize")return send({id,result:{userAgent:"ade/"+process.argv[3],protocolVersion:1,agentCapabilities:{}}});
 if(method==="thread/start")return send({id,result:{thread:{id:threadId},model:"fixture"}});
 if(method==="model/list")return send({id,result:{data:[],nextCursor:null}});
 if(method==="turn/start"){
  const item={id:"t"+(++turn),status:"completed"};
  send({id,result:{turn:item}});
  send({method:"item/agentMessage/delta",params:{threadId,turnId:item.id,delta:"Reply "+turn}});
  return send({method:"turn/completed",params:{threadId,turn:item}});
 }
 if(method==="thread/sample")return send({id,result:{text:turn===4?"/clear":"Check orchard "+turn}});
 if(method==="session/new")return send({id,result:{sessionId}});
 if(method==="session/prompt"){
  turn++;
  send({method:"session/update",params:{sessionId,update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Reply "+turn}}}});
  send({id,result:{stopReason:"end_turn"}});
  if(capable)setTimeout(()=>send({method:"session/update",params:{sessionId,update:{sessionUpdate:"prompt_suggestions_update",suggestions:[{prompt:[{type:"text",text:"Check orchard "+turn}]}]}}}),120);
  return;
 }
 send({id,result:{}});
});`,
  );
  const command = [process.execPath, program, log, version, ...(driver === "codex" ? ["app-server"] : [])];
  seedIndex(home, [{ id: "sample", title: "Prediction", cwd: home, command, updated: 1 }]);
  return {
    home,
    calls: () =>
      readFileSync(log, "utf8")
        .trim()
        .split("\n")
        .map((line) => JSON.parse(line) as { method: string; capable: boolean; params?: unknown }),
  };
}
for (const driver of ["codex", "claude"] as const) {
  test("CHAT-08: " + driver + " predicts without sending or executing the draft", async ({ launch }) => {
    const { home, calls } = prepare(driver);
    const app = await launch(home);
    const { page } = app;
    try {
      const chat = page.getByTestId("chat"),
        field = chat.getByRole("textbox", { name: "Message", exact: true });
      const submit = async (n: number) => {
        await field.fill("Read fruit list " + n);
        await field.press("Enter");
        await expect(chat.getByText("Reply " + n, { exact: true })).toBeVisible();
      };
      for (const [index, key] of ["Tab", "ArrowRight", "Escape"].entries()) {
        const n = index + 1;
        await submit(n);
        await expect(field).toHaveAttribute("placeholder", "Check orchard " + n);
        await expect(offered(page)).toHaveCount(1);
        await expect(field).toHaveValue("");
        await field.press(key);
        await expect(offered(page)).toHaveCount(0);
        await expect(field).toHaveValue(key === "Escape" ? "" : "Check orchard " + n);
        expect(calls().filter((call) => ["turn/start", "session/prompt"].includes(call.method))).toHaveLength(n);
      }
      if (driver === "codex") {
        await submit(4);
        await expect.poll(() => calls().filter((call) => call.method === "thread/sample").length).toBe(4);
        expect(calls().find((call) => call.method === "thread/sample")?.params).toMatchObject({
          threadId: "sample",
          expectedTurnId: "t1",
          turnTrigger: "automation",
          effort: "low",
        });
        await expect(offered(page)).toHaveCount(0);
      } else expect(calls().find((call) => call.method === "initialize")?.capable).toBe(true);
      const options = (await invoke(page, "settings_view", { project: null })) as {
        pages: { title: string; fields: { path: string[] }[] }[];
      };
      expect(
        options.pages.find((p) => p.title === "Sessions")?.fields.some((f) => f.path[0] === "promptSuggestionsEnabled"),
      ).toBe(true);
      await page.keyboard.press("ControlOrMeta+Comma");
      const settings = page.getByRole("region", { name: "Settings", exact: true });
      await settings.getByRole("tab", { name: "This device" }).click({ timeout: 4000 });
      await settings
        .getByRole("navigation", { name: "Settings pages" })
        .getByRole("button", { name: "Sessions", exact: true })
        .click({ timeout: 4000 });
      const toggle = settings.getByRole("switch", { name: "Prompt suggestions" });
      await expect(toggle).toBeChecked();
      await toggle.click();
      await expect(toggle).not.toBeChecked();
      await settings.getByRole("button", { name: "Done" }).click();
      await submit(driver === "codex" ? 5 : 4);
      await expect(field).toBeEnabled();
      expect(await invoke(page, "prompt_suggestion", { id: "sample" })).toBeNull();
      await expect(offered(page)).toHaveCount(0);
      expect(calls().filter((call) => call.method === "initialize")).toHaveLength(1);
      expect(calls().filter((call) => call.method === "thread/sample")).toHaveLength(driver === "codex" ? 4 : 0);
      expect(calls().filter((call) => /tool|execute|shell/.test(call.method))).toEqual([]);
    } finally {
      await app.quit();
    }
  });
}
for (const driver of ["codex", "claude"] as const) {
  test("CHAT-08: " + driver + " skips unsupported or disabled predictions", async ({ launch }) => {
    const { home, calls } = prepare(driver, "0.164.9");
    if (driver === "claude")
      writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ promptSuggestionsEnabled: false }));
    const app = await launch(home);
    const { page } = app;
    try {
      const chat = page.getByTestId("chat"),
        field = chat.getByRole("textbox", { name: "Message", exact: true });
      await field.fill("Read fruit list");
      await field.press("Enter");
      await expect(chat.getByText("Reply 1", { exact: true })).toBeVisible();
      expect(await invoke(page, "prompt_suggestion", { id: "sample" })).toBeNull();
      await expect(offered(page)).toHaveCount(0);
      expect(calls().find((call) => call.method === "initialize")?.capable).toBe(false);
      expect(calls().some((call) => call.method === "thread/sample")).toBe(false);
    } finally {
      await app.quit();
    }
  });
}

serve(
  "SET-56 an Agent session's own small model suggests the next prompt; Tab takes it and Esc refuses it",
  async ({ shared }) => {
    const { page, server } = await openSource(shared);
    const field = input(page);
    // The first turn was typed in the terminal, which asks for its own line.
    const asked = shared.model.suggestionRequests;
    await expect.poll(() => asked.length).toBe(1);
    shared.model.replies.push({ text: "Sorted the pears." }, { text: "Weighed the pears." });
    shared.model.suggestionReplies.push({ text: '"Weigh the sorted pears"\nor not' }, { text: "Pack the pears" });
    await submit(page, "Sort the pears.");
    await expect(replies(page).last()).toContainText("Sorted the pears.");
    await expect(field).toHaveAttribute("placeholder", "Weigh the sorted pears");
    await expect(field).toHaveValue("");
    await field.press("Tab");
    await expect(field).toHaveValue("Weigh the sorted pears");
    // Taking it sends nothing.
    await expect(prompts(page)).toHaveCount(2);
    await field.press("Enter");
    await expect(replies(page).last()).toContainText("Weighed the pears.");
    await expect(field).toHaveAttribute("placeholder", "Pack the pears");
    await field.press("Escape");
    await expect(offered(page)).toHaveCount(0);
    await expect(field).toHaveValue("");
    expect(asked).toHaveLength(3);
    expect(JSON.stringify(asked[1]?.messages)).toContain("Sorted the pears.");
    expect(JSON.stringify(server.history())).not.toContain("Pack the pears");
  },
);

serve("SET-56 prompt_suggestions off in Agent's settings asks no model for a suggestion", async ({ shared }) => {
  const file = join(shared.home, ".agents", "settings.json");
  writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), prompt_suggestions: false }));
  const { page, id } = await openSource(shared);
  shared.model.replies.push({ text: "Sorted the pears." });
  await submit(page, "Sort the pears.");
  await expect(replies(page).last()).toContainText("Sorted the pears.");
  await expect(input(page)).toBeEnabled();
  expect(await invoke(page, "prompt_suggestion", { id })).toBeNull();
  await expect(offered(page)).toHaveCount(0);
  expect(shared.model.suggestionRequests).toHaveLength(0);
});
