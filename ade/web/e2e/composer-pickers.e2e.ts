// The composer's pickers after T3 Code's: the models in a popover with a rail of providers, and the reasoning and the
// permissions each in a button of their own, with the levels and the access the model has.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, newHome, seedIndex, seedSession, test, type Launch } from "./app";

// `plain` has two levels and nothing else; `deep` has all that ChatGPT's models can have.
const AGENT = String.raw`
const fs=require("node:fs");
const send=data=>console.log(JSON.stringify({jsonrpc:"2.0",...data}));
const now={mode:"ask",model:"deep",effort:"high",cyber_access:"standard",speed:"standard"};
const names={ask:"Ask",auto:"Auto","full-access":"Full access",deep:"Deep Thinker",plain:"Plain Talker",low:"Low",medium:"Medium",high:"High",ultra:"Ultra",persistent:"Persistent",standard:"Standard",fast:"Fast",ultrafast:"Ultra fast",daybreak_blue:"Daybreak Blue",daybreak_red:"Daybreak Red"};
const select=(id,name,category,values)=>({id,name,category,type:"select",currentValue:now[id],options:values.map(value=>({value,name:names[value]}))});
const pickers=()=>[
  select("mode","Mode","mode",["ask","auto","full-access"]),
  select("model","Model","model",["deep","plain"]),
  select("effort","Effort","thought_level",now.model==="deep"?["low","medium","high","ultra","persistent"]:["low","medium"]),
  ...(now.model==="deep"?[select("cyber_access","Cyber Access","other",["standard","daybreak_blue","daybreak_red"]),select("speed","Speed","speed",["standard","fast","ultrafast"])]:[]),
];
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params={}}=JSON.parse(line);
  if(method==="initialize")return send({id,result:{protocolVersion:params.protocolVersion,agentCapabilities:{}}});
  if(method==="session/new")return send({id,result:{sessionId:"pickers",configOptions:pickers()}});
  if(method==="session/set_config_option"){
    now[params.configId]=params.value;
    if(params.configId==="model")now.effort=params.value==="deep"?"high":"medium";
    fs.appendFileSync("chosen.jsonl",JSON.stringify([params.configId,params.value])+"\n");
    return send({id,result:{configOptions:pickers()}});
  }
  if(method==="session/prompt"){
    const text=params.prompt.at(-1).text;
    if(text.startsWith("{"))send({method:"session/update",params:{sessionId:"pickers",update:{sessionUpdate:"usage_update",used:1,size:20,_meta:{"_claude/rateLimit":{status:"allowed",unifiedWindows:JSON.parse(text)}}}}});
    return send({id,result:{stopReason:"end_turn"}});
  }
  if(id!=null)send({id,result:{}});
});
`;

const button = (page: Page, name: RegExp) => page.getByTestId("chat").getByRole("button", { name });
const model = (page: Page) => button(page, /^Model:/);
const effort = (page: Page) => button(page, /^Effort:/);
const mode = (page: Page) => button(page, /^Mode:/);
const tooltip = (page: Page) => page.getByRole("tooltip");

async function open(launch: Launch) {
  const home = newHome();
  const agent = join(home, "pickers.cjs");
  writeFileSync(agent, AGENT);
  seedIndex(home, [{ id: "s", title: "Pickers", command: [process.execPath, agent], cwd: home, updated: 1 }]);
  seedSession(home, "s", []);
  const app = await launch(home);
  await expect(model(app.page)).toHaveAccessibleName("Model: Deep Thinker");
  const chosen = () =>
    readFileSync(join(home, "chosen.jsonl"), "utf8")
      .trim()
      .split("\n")
      .map((line) => JSON.parse(line) as [string, string]);
  return { ...app, chosen };
}

test("each picker answers to the pointer by itself, and an open one shows no tooltip", async ({ launch }) => {
  const { page } = await open(launch);
  await effort(page).hover();
  await expect(tooltip(page)).toHaveCount(1);
  await expect(tooltip(page)).toContainText("Reasoning");
  await mode(page).hover();
  await expect(tooltip(page)).toHaveCount(1);
  await expect(tooltip(page)).toContainText("Mode");

  await effort(page).click();
  const levels = page.getByRole("menu");
  await expect(levels.getByRole("menuitemradio")).toHaveText(["Low", "Medium", "High", "Ultra", "Persistent"]);
  await expect(tooltip(page)).toHaveCount(0);
  await effort(page).hover({ force: true });
  await mode(page).hover({ force: true });
  await page.waitForTimeout(1200);
  await expect(tooltip(page)).toHaveCount(0);
  await expect(mode(page)).toHaveAttribute("aria-expanded", "false");
});

test("the reasoning shows the levels and the access of the model in use", async ({ launch }) => {
  const { page, chosen } = await open(launch);
  await effort(page).click();
  await page.getByRole("menuitemradio", { name: "Persistent" }).click();
  await expect(effort(page)).toHaveAccessibleName("Effort: Persistent");
  await effort(page).click();
  await page.getByRole("menuitem", { name: "Cyber Access: Standard" }).click();
  await expect(page.getByRole("menuitemradio", { name: /Standard|Daybreak/ })).toHaveText([
    "Standard",
    "Daybreak Blue",
    "Daybreak Red",
  ]);
  await page.getByRole("menuitemradio", { name: "Daybreak Red" }).click();
  await expect.poll(chosen).toEqual([
    ["effort", "persistent"],
    ["cyber_access", "daybreak_red"],
  ]);

  await model(page).click();
  const speeds = page.getByRole("radiogroup", { name: "Speed" });
  await expect(speeds.getByRole("radio")).toHaveCount(3);
  await speeds.getByRole("radio", { name: "Ultra fast" }).click();
  await expect(speeds.getByRole("radio", { name: "Ultra fast" })).toBeChecked();
  await page.getByRole("menuitemradio", { name: "Plain Talker" }).click();
  await expect(model(page)).toHaveAccessibleName("Model: Plain Talker");
  await expect(effort(page)).toHaveAccessibleName("Effort: Medium");
  await effort(page).click();
  await expect(page.getByRole("menuitemradio")).toHaveText(["Low", "Medium"]);
  await expect(page.getByRole("menuitem", { name: /Cyber Access/ })).toHaveCount(0);
  expect(chosen().slice(2)).toEqual([
    ["speed", "ultrafast"],
    ["model", "plain"],
  ]);
});

test("the permissions stay in the composer when it is narrow", async ({ launch }) => {
  const { page } = await open(launch);
  for (const width of [1100, 640, 420]) {
    await page.setViewportSize({ width, height: 700 });
    if (width === 420) {
      // The side panel lies over the chat here, and the empty composer is folded until it is written in.
      const dock = page.getByRole("dialog", { name: "Workspace panel", exact: true });
      await expect(dock).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(dock).toHaveCount(0);
      await page.getByRole("button", { name: "Expand composer" }).click();
    }
    for (const picker of [model(page), effort(page), mode(page)])
      await expect(picker, `${width} px`).toBeInViewport({ ratio: 1 });
  }
  await mode(page).click();
  await page.getByRole("menuitemradio", { name: "Auto" }).click();
  await expect(mode(page)).toHaveAccessibleName("Mode: Auto");
});

test("the models: search, star, Show more and the keys", async ({ launch }) => {
  const { page } = await open(launch);
  await model(page).click();
  const search = page.getByRole("textbox", { name: "Search models" });
  await expect(search).toBeFocused();
  await expect(page.getByRole("menuitemradio", { name: "Deep Thinker" })).toBeChecked();
  await page.getByRole("menuitemradio", { name: "Plain Talker" }).hover();
  await page.getByRole("button", { name: "Favorite Plain Talker" }).click();
  await expect(page.getByRole("button", { name: "Unfavorite Plain Talker" })).toBeVisible();
  await page.getByRole("toolbar", { name: "Model providers" }).getByRole("button", { name: "Favorites" }).click();
  await expect(page.getByRole("menuitemradio")).toHaveText([/Plain Talker/]);
  await search.fill("deep");
  await expect(page.getByRole("menuitemradio")).toHaveText([/Deep Thinker/]);
  await search.fill("");
  await page.keyboard.press("Enter");
  await expect(model(page)).toHaveAccessibleName("Model: Plain Talker");
});

test("the models tell what is left of the limit and when it resets", async ({ launch }) => {
  const { page } = await open(launch);
  const window = (used: number, minutes: number) => ({
    utilization: used / 100,
    resetsAt: Math.floor(Date.now() / 1000) + minutes * 60 + 30,
  });
  const told = { five_hour: window(38, 134), seven_day: window(60, 3000), seven_day_plain: window(100, 3240) };
  const message = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  await message.fill(JSON.stringify(told));
  await message.press("Enter");
  await expect(page.locator('[data-row="footer"]').last()).not.toHaveText(/^Working/);
  await model(page).click();
  const limit = page.getByRole("group", { name: /% left/ });
  await expect(limit).toHaveText(/5h\s*62% left\s*2h 14m/);
  // One of the models has a week of its own, and that has run out.
  await page.getByRole("menuitemradio", { name: "Plain Talker" }).hover();
  await expect(limit).toHaveText(/Week\s*0% left\s*2d 6h/);
  await page.getByRole("menuitemradio", { name: "Deep Thinker" }).hover();
  await expect(limit).toHaveText(/5h\s*62% left/);
  await limit.hover();
  await expect(tooltip(page)).toContainText("Week: 40% left · resets in 2d 2h");
});

test("a session without limits has no line of them", async ({ launch }) => {
  const { page } = await open(launch);
  await model(page).click();
  await expect(page.getByRole("radiogroup", { name: "Speed" })).toBeVisible();
  await expect(page.getByRole("group", { name: /% left/ })).toHaveCount(0);
});
