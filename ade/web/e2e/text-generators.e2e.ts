import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";
test.skip(process.platform === "win32", "Uses the platform curl and git tools from /usr/bin.");
// A process fixture captures the protocol choices without making an HTTP request.
test("AGT-33 hosted generator contracts use distinct API paths and keep credentials out of argv and settings", async ({
  launch,
}) => {
  const home = newHome();
  const fake = String.raw`
const fs=require("node:fs");
if(process.argv.some(v=>v.includes("fixture-memory")))process.exit(1);
const config=fs.readFileSync(0,"utf8");
const service=["https://api.openai.com/v1","https://api.anthropic.com/v1","https://openrouter.ai/api/v1"].find(s=>config.includes('url = "' + s + '/'));
if(!service)process.exit(2);
const anthropic=service.includes("anthropic");
if(!config.includes(anthropic?"x-api-key: fixture-memory":"Authorization: Bearer fixture-memory"))process.exit(3);
if(anthropic&&!config.includes("anthropic-version: 2023-06-01"))process.exit(4);
const list=config.includes(service+'/models"');
if(!list && !config.includes(service+(anthropic?'/messages"':'/chat/completions"')))process.exit(5);
console.log(JSON.stringify(list?{data:[{id:"fixture-alpha"},{id:"fixture-memory"}]}:anthropic?{content:[{type:"text",text:"OK"}]}:{choices:[{message:{content:"OK"}}]}));
`;
  writeFileSync(join(home, "curl"), "#!" + process.execPath + "\n" + fake, { mode: 0o755 });
  seedIndex(home, [{ id: "offline", title: "Offline", command: ["absent-agent"], cwd: home, updated: 1 }]);
  const app = await launch(home, { PATH: home, SHELL: "/bin/sh" }, { inheritEnv: false }),
    page = app.page;
  const request = (action: string, data = {}) => invoke(page, "text_generation", { request: { action, ...data } });
  try {
    for (const kind of ["Anthropic", "OpenAI", "OpenRouter"]) {
      const state = (await request("add", { kind, model: "fixture-alpha", key: "fixture-memory" })) as {
        items: { id: string }[];
      };
      const id = state.items.at(-1)!.id;
      expect(await request("test", { id })).toBe(true);
      expect(await request("models", { id })).toEqual(["fixture-alpha"]);
      expect(JSON.stringify(state).includes("fixture-memory")).toBe(false);
      await request("remove", { id });
    }
    await expect(
      request("add", { kind: "Custom", model: "offline", base: "http://example.invalid/v1" }),
    ).rejects.toThrow();
  } finally {
    await app.quit();
  }
});
