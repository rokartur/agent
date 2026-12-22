import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, seedSession, test } from "./app";
import { seedSettings } from "./sidebar-helpers";

const settings = (home: string) => JSON.parse(readFileSync(join(home, ".agents", "app", "settings.json"), "utf8"));

// Each model lists efforts of its own, as real agents do: "large" has one that "small" lacks.
const adapter = String.raw`
const fs=require("node:fs");
const levels={small:["low","high"],large:["low","high","max"],plain:[]};
let model="small",effort="low";
const sessionId="pair-"+process.pid;
const send=data=>console.log(JSON.stringify({jsonrpc:"2.0",...data}));
const pick=(id,category,currentValue,values)=>({id,name:id,category,type:"select",currentValue,options:values.map(value=>({value,name:value}))});
const options=()=>[pick("model","model",model,Object.keys(levels)),...(levels[model].length?[pick("effort","thought_level",effort,levels[model])]:[])];
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params={}}=JSON.parse(line);
  const ok=result=>send({id,result});
  if(method==="initialize")return ok({protocolVersion:params.protocolVersion,agentCapabilities:{}});
  if(method==="session/new")return ok({sessionId,configOptions:options()});
  if(method==="session/set_config_option"){
    fs.appendFileSync("picks.log",params.configId+"="+params.value+"\n");
    if(params.configId==="model"){model=params.value;effort="low"}else effort=params.value;
    return ok({configOptions:options()});
  }
  if(method==="session/prompt")return ok({stopReason:"end_turn"});
  if(id!=null)return ok({});
});
`;

test("one click picks a model with its effort, and the picked models lead the Favorites tab", async ({ launch }) => {
  const home = newHome();
  writeFileSync(join(home, "pair.cjs"), adapter);
  const command = [process.execPath, join(home, "pair.cjs")];
  seedIndex(home, [{ id: "home", title: "Welcome", command: ["absent"], cwd: home, updated: 1 }]);
  const app = await launch(home);
  const { page } = app;
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 2200,
    height: 840,
    deviceScaleFactor: 2,
    mobile: false,
  });
  const picks = () => readFileSync(join(home, "picks.log"), "utf8").trim().split("\n");
  await invoke(page, "provider_change", { change: { type: "add_custom", name: "Pair", command } });
  const id = (await invoke(page, "start_session", { command, cwd: home })) as string;
  // The sidebar lists a thread once it has a message.
  await invoke(page, "send_prompt", { id, text: "Hello", attachments: [] });
  await page.locator(`[data-session="${id}"]`).click();
  const model = (name: string) => page.getByRole("button", { name: "model: " + name, exact: true });

  await model("small").click();
  const row = page.locator("[data-model-picker-row]").filter({ hasText: "large" });
  await row.hover();
  await page.screenshot({ path: test.info().outputPath("effort-on-rows.png") });
  await row.getByRole("button", { name: "Use large with high effort" }).click();
  await expect(model("large")).toBeVisible();
  await expect.poll(picks).toEqual(["model=large", "effort=high"]);
  await expect(page.locator("[data-model-picker-content]")).toHaveCount(0);

  // A model without efforts is still picked, and nothing else is asked of the agent.
  await model("large").click();
  await page.locator("[data-model-picker-row]").filter({ hasText: "plain" }).hover();
  await page.getByRole("button", { name: "Use plain with max effort" }).click();
  await expect(model("plain")).toBeVisible();
  expect(picks()).toEqual(["model=large", "effort=high", "model=plain"]);

  await model("plain").click();
  await page.getByRole("button", { name: "Favorites", exact: true }).click();
  await expect(page.locator("[data-model-picker-content]")).toContainText("Recent");
  await expect(page.locator("[data-model-picker-row]")).toHaveText([/plain/, /large/]);
  await app.quit();
});

test("a scope saved as a space narrows the sidebar in one click and survives a restart; limits and speed show once turned on", async ({
  launch,
}) => {
  const home = newHome();
  const command = [process.env.ADE_APP!, "--fake-agent"];
  const now = Date.now();
  const project = (name: string) => join(home, name);
  for (const name of ["alpha", "beta"]) mkdirSync(project(name));
  seedIndex(
    home,
    ["alpha", "beta"].map((name, i) => ({
      id: name,
      title: name + " thread",
      cwd: project(name),
      updated: now - i,
      command,
    })),
  );
  seedSettings(home, { thread_details: true, sidebar: { projectScope: [project("alpha")] } });
  const reset = Math.floor(now / 1000) + 3600;
  const windows = [
    { window: "5h", used: 42, resets_at: reset },
    { window: "7d", used: 80, resets_at: reset },
  ];
  seedSession(
    home,
    "alpha",
    [
      { type: "user", text: "Question", attachments: [] },
      { type: "turn_start" },
      { type: "limits", limits: { windows, credits: "", reached: false } },
      { type: "turn_end", stop_reason: "end_turn", tokens: { input: 100, output: 500, cached: 800, total: 1500 } },
    ].map((event, seq) => ({ seq, at: now - 60_000 + seq * 5000, event })),
  );
  const app = await launch(home);
  const { page } = app;
  const sidebar = page.getByRole("complementary", { name: "Sessions" });
  const thread = (name: string) => sidebar.locator(`[data-session="${name}"]`);
  await expect(thread("alpha")).toBeVisible();
  await expect(thread("beta")).toHaveCount(0);

  await sidebar.getByRole("button", { name: /^Project scope/ }).click();
  await page.getByRole("textbox", { name: "Space name" }).fill("Work");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("button", { name: "Delete space" })).toBeVisible();
  await page.screenshot({ path: test.info().outputPath("space-form.png") });
  await page.keyboard.press("Escape");
  const spaces = sidebar.getByRole("group", { name: "Spaces" });
  await expect(spaces.getByRole("button", { name: "Work" })).toHaveAttribute("aria-pressed", "true");
  await spaces.getByRole("button", { name: "All" }).click();
  await expect(thread("beta")).toBeVisible();
  await expect
    .poll(() => settings(home).sidebar.projectSpaces)
    .toEqual([{ name: "Work", projects: [project("alpha")] }]);

  await thread("alpha").click();
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 2200,
    height: 840,
    deviceScaleFactor: 2,
    mobile: false,
  });
  const card = page.getByRole("region", { name: "Thread details", exact: true });
  const usage = card.getByRole("region", { name: "Usage limits" });
  const pace = card.getByRole("region", { name: "Speed and cache" });
  await expect(card).toBeVisible();
  await expect(usage).toHaveCount(0);
  await expect(pace).toHaveCount(0);
  await card.getByRole("button", { name: "Customize thread details" }).click();
  await page.getByRole("checkbox", { name: "Usage limits", exact: true }).click();
  await page.getByRole("checkbox", { name: "Speed and cache", exact: true }).click();
  await page.keyboard.press("Escape");
  const group = usage.getByRole("button", { expanded: false });
  await expect(group).toContainText("Weekly");
  await expect(group).toContainText("20%");
  await group.click();
  await expect(usage.getByRole("button", { name: /^Session: 58% left/ })).toBeVisible();
  await expect(usage.getByRole("button", { name: /^Weekly: 20% left/ })).toBeVisible();
  await expect(pace).toContainText("50 tok/s");
  await expect(pace).toContainText("80%");
  await page.screenshot({ path: test.info().outputPath("limits-in-card.png") });
  await app.quit();

  const next = await launch(home);
  await next.page.getByRole("group", { name: "Spaces" }).getByRole("button", { name: "Work" }).click();
  await expect(next.page.locator('[data-session="beta"]')).toHaveCount(0);
  await next.quit();
});
