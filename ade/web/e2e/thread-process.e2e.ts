import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readIndex, readSession, seedIndex, seedSession, test } from "./app";
import { chat, input, submit } from "./serve-command-fixture";

const session = (cwd: string, command: string[]) => ({ id: "t", title: "Pears", updated: 1, cwd, command });
const fake = () => [process.env.ADE_APP!, "--fake-agent"];
const header = "Thread actions for Pears";

test("CHAT-20: Escape respects draft, search and menu, and the Stop button also ends a turn", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, fake())]);
  const app = await launch(home);
  const { page } = app;
  const stop = chat(page).getByRole("button", { name: "Stop", exact: true });
  await submit(page, "hold");
  await expect(stop).toBeVisible();
  await page.getByRole("button", { name: header }).click();
  await expect(page.getByRole("menuitem", { name: "Rename thread" })).toBeVisible();
  await page.getByRole("menu").evaluate(async (menu) => {
    await new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
    await Promise.allSettled(menu.getAnimations().map((animation) => animation.finished));
  });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menuitem", { name: "Rename thread" })).toHaveCount(0);
  await expect(stop).toBeVisible();
  await chat(page).getByRole("log").click();
  await page.keyboard.press("ControlOrMeta+f");
  const find = chat(page).getByRole("textbox", { name: "Find in thread" });
  await expect(find).toBeFocused();
  await find.press("Escape");
  await expect(find).toHaveCount(0);
  await expect(stop).toBeVisible();
  await input(page).fill("a draft");
  await input(page).press("Escape");
  await expect(input(page)).toHaveValue("a draft");
  await expect(stop).toBeVisible();
  await input(page).fill("");
  await input(page).press("Escape");
  await expect(stop).toHaveCount(0);
  await submit(page, "hold");
  await expect(stop).toBeVisible();
  await stop.click();
  await expect(stop).toHaveCount(0);
  await expect
    .poll(() =>
      readSession(home, "t")
        .map((row) => row.event)
        .filter((e) => (e as { type: string }).type === "turn_end"),
    )
    .toEqual(Array(2).fill(expect.objectContaining({ stop_reason: "cancelled" })));
  await app.quit();
});

// The process deliberately ignores cancellation and SIGTERM. Test both recovery and the recorded history.
const script = String.raw`
const fs=require("node:fs");
const log=process.argv[2];
globalThis.ballast=Buffer.alloc(Number(process.argv[3]??0),1);
process.on("SIGTERM",()=>{});
const send=m=>console.log(JSON.stringify({jsonrpc:"2.0",...m}));
let model="pear-1";
const config=()=>[{id:"model",name:"Model",category:"model",type:"select",currentValue:model,options:["pear-1","pear-2"].map(value=>({value,name:value}))}];
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params={}}=JSON.parse(line);
  const reply=result=>send({id,result});
  if(method==="initialize")return reply({protocolVersion:1,agentCapabilities:{sessionCapabilities:{resume:{},close:{}}}});
  if(method==="session/new")return reply({sessionId:"orchard",configOptions:config()});
  if(method==="session/set_config_option"){model=params.value;return reply({configOptions:config()});}
  if(method==="session/cancel")return fs.writeFileSync(log+".cancel","yes");
  if(method==="session/prompt"){
    const {sessionId,prompt}=params;
    fs.appendFileSync(log,JSON.stringify({pid:process.pid,model,prompt})+"\n");
    const hold=prompt.at(-1).text==="Block.";
    send({method:"session/update",params:{sessionId,update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text:hold?"Partial reply.":"Completed."}}}});
    if(hold)return;
    return reply({stopReason:"end_turn"});
  }
  if(id!=null)reply({});
});
`;
function adapter(home: string, ballast = 0) {
  const src = join(home, "orchard.cjs"),
    log = join(home, "sent.jsonl");
  writeFileSync(src, script);
  const command = [process.execPath, src, log, String(ballast)];
  const sent = () =>
    readFileSync(log, "utf8")
      .trim()
      .split("\n")
      .map(
        (line) =>
          JSON.parse(line) as {
            pid: number;
            model: string;
            prompt: { text: string; _meta?: { adeContext: boolean } }[];
          },
      );
  return { command, sent, log };
}
test("CHAT-21: force stop a hung adapter, pause the queue and preserve the partial reply", async ({ launch }) => {
  const home = newHome(),
    { command, sent, log } = adapter(home);
  seedIndex(home, [session(home, command)]);
  const app = await launch(home);
  const { page } = app;
  await submit(page, "Block.");
  await expect(chat(page)).toContainText("Partial reply.");
  const pid = sent()[0].pid;
  await submit(page, "Queued.");
  const stop = chat(page).getByRole("button", { name: "Stop", exact: true });
  await stop.click();
  await expect.poll(() => existsSync(log + ".cancel")).toBe(true);
  await expect(stop).toBeVisible();
  const open = async () => {
    await page.getByRole("button", { name: header }).click();
    await page.getByRole("menuitem", { name: "Force stop agent" }).click();
    await expect(page.getByRole("alertdialog", { name: /Force stop/ })).toBeVisible();
  };
  await open();
  await page.keyboard.press("Escape");
  await expect(stop).toBeVisible();
  await expect(invoke(page, "force_stop_turn", { id: "t", expected: "earlier" })).rejects.toThrow(/turn changed/);
  await open();
  await page.getByRole("button", { name: "Force stop", exact: true }).click();
  await expect(stop).toHaveCount(0);
  await expect
    .poll(() => {
      try {
        process.kill(pid, 0);
        return false;
      } catch (error) {
        return (error as NodeJS.ErrnoException).code === "ESRCH";
      }
    })
    .toBe(true);
  const resume = chat(page).getByRole("button", { name: "Resume thread", exact: true });
  await expect(resume).toBeVisible();
  expect(sent()).toHaveLength(1);
  await resume.click();
  await expect(chat(page)).toContainText("Completed.");
  expect(sent()[1].pid).not.toBe(pid);
  await app.quit();
  const history = readSession(home, "t").map((row) => row.event);
  expect(history).toContainEqual(expect.objectContaining({ type: "agent_text", text: "Partial reply." }));
  expect(history).toContainEqual(expect.objectContaining({ type: "turn_end", stop_reason: "cancelled" }));
  const reopened = await launch(home);
  await expect(chat(reopened.page)).toContainText("Partial reply.");
  await expect(chat(reopened.page)).toContainText("Completed.");
  await reopened.quit();
});
for (const prompted of [false, true])
  test("CHAT-88: choose another provider and model, prior prompt=" + prompted, async ({ launch }) => {
    test.skip(process.platform === "win32", "OpenCode test wrapper uses a POSIX shell");
    const home = newHome(),
      { command, sent } = adapter(home);
    const bin = join(home, "bin");
    mkdirSync(bin);
    writeFileSync(
      join(bin, "opencode"),
      "#!/bin/sh\nexec " + command.map((arg) => "'" + arg.replaceAll("'", "'\\''") + "'").join(" ") + "\n",
      { mode: 0o755 },
    );
    seedIndex(home, [session(home, fake())]);
    if (prompted)
      seedSession(
        home,
        "t",
        [
          { type: "user", text: "First pear.", attachments: [] },
          { type: "turn_start" },
          { type: "thought", text: "Private notes." },
          { type: "agent_text", text: "First reply." },
          { type: "turn_end", stop_reason: "end_turn" },
        ].map((event, seq) => ({ event, seq, at: seq + 1 })),
      );
    const app = await launch(home, { PATH: bin + ":" + process.env.PATH });
    const { page } = app;
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Emulation.setDeviceMetricsOverride", {
      width: 1640,
      height: 920,
      deviceScaleFactor: 1,
      mobile: false,
      dontSetVisibleSize: true,
    });
    await invoke(page, "switch_agent", { id: "t", command: ["opencode", "acp"] });
    await page.reload();
    await invoke(page, "warm_session", { id: "t" });
    await chat(page).getByRole("button", { name: "Model: pear-1" }).click();
    await page.getByRole("menuitemradio", { name: "pear-2" }).click();
    await expect(chat(page).getByRole("button", { name: "Model: pear-2" })).toBeVisible();
    expect(readIndex(home).findLast((record) => record.id === "t")?.handoff ?? false).toBe(prompted);
    await submit(page, "Next pear.");
    await expect(chat(page)).toContainText("Completed.");
    const first = sent()[0];
    expect(first.model).toBe("pear-2");
    expect(first.prompt.at(-1)?.text).toBe("Next pear.");
    expect(first.prompt).toHaveLength(prompted ? 2 : 1);
    if (prompted) {
      expect(first.prompt[0]._meta?.adeContext).toBe(true);
      expect(first.prompt[0].text).toContain("First pear.");
      expect(first.prompt[0].text).toContain("First reply.");
      expect(first.prompt[0].text).not.toContain("Private notes.");
    }
    const enabled = (enabled: boolean) =>
      invoke(page, "provider_change", { change: { type: "enable", id: "opencode", enabled } });
    await enabled(false);
    await submit(page, "Preserved.");
    await expect(chat(page)).toContainText("OpenCode is disabled.");
    await expect(input(page)).toHaveValue("Preserved.");
    expect(sent()).toHaveLength(1);
    await enabled(true);
    await input(page).press("Enter");
    await expect.poll(() => sent().length).toBe(2);
    expect(sent()[1].prompt).toEqual([{ type: "text", text: "Preserved." }]);
    await app.quit();
  });

test("BAR-69: stopping a sampled turn leaves the other process running", async ({ launch }) => {
  const home = newHome(),
    peer = join(home, "peer");
  mkdirSync(peer);
  const a = adapter(home),
    b = adapter(peer);
  seedIndex(home, [session(home, a.command), { ...session(home, b.command), id: "u", title: "Other", updated: 0 }]);
  const app = await launch(home);
  const { page } = app;
  await expect(invoke(page, "host_pressure", { link: null })).resolves.toMatchObject({
    notices: expect.any(Array),
    agents: expect.any(Array),
  });
  await expect(invoke(page, "host_pressure", { link: "not-a-real-peer" })).rejects.toBeDefined();
  await submit(page, "Block.");
  await expect(chat(page)).toContainText("Partial reply.");
  const running = invoke(page, "send_prompt", { id: "u", text: "Block.", attachments: [] }).catch(() => {});
  await expect.poll(() => existsSync(b.log)).toBe(true);
  const pid = a.sent()[0].pid,
    other = b.sent()[0].pid;
  const turn = await invoke(page, "force_stop_turn", { id: "t", expected: null });
  const otherTurn = await invoke(page, "force_stop_turn", { id: "u", expected: null });
  await expect(invoke(page, "force_stop_turn", { id: "t", expected: otherTurn })).rejects.toThrow(/turn changed/);
  await invoke(page, "force_stop_turn", { id: "t", expected: turn });
  await expect
    .poll(() => {
      try {
        process.kill(pid, 0);
        return false;
      } catch (error) {
        return (error as NodeJS.ErrnoException).code === "ESRCH";
      }
    })
    .toBe(true);
  expect(process.kill(other, 0)).toBe(true);
  await expect(invoke(page, "force_stop_turn", { id: "u", expected: null })).resolves.toBe(otherTurn);
  await invoke(page, "force_stop_turn", { id: "u", expected: otherTurn });
  await running;
  await app.quit();
});

// The kernel's own pressure cannot be raised without starving the machine. Run it in a container with
// `--cgroupns host` and a writable folder over /sys/fs/cgroup; the processes and their memory are real.
const cgroup = process.env.ADE_TEST_PSI && readFileSync("/proc/self/cgroup", "utf8").match(/^0::\/(.+)$/m)?.[1];
test("BAR-69: the pressure notice names the heaviest agents and stops only the chosen one", async ({
  launch,
}, info) => {
  test.skip(!cgroup, "Needs ADE_TEST_PSI on Linux.");
  const folder = join("/sys/fs/cgroup", cgroup || "");
  mkdirSync(folder, { recursive: true });
  const press = (full: number) =>
    writeFileSync(
      join(folder, "memory.pressure"),
      `some avg10=${full}.00 avg60=0.00 avg300=0.00 total=0\nfull avg10=${full}.00 avg60=0.00 avg300=0.00 total=0\n`,
    );
  press(0);
  const home = newHome(),
    peer = join(home, "peer");
  mkdirSync(peer);
  const a = adapter(home),
    b = adapter(peer, 256 << 20);
  seedIndex(home, [session(home, a.command), { ...session(home, b.command), id: "u", title: "Plums", updated: 0 }]);
  const app = await launch(home);
  const { page } = app;
  await submit(page, "Block.");
  await expect(chat(page)).toContainText("Partial reply.");
  const running = invoke(page, "send_prompt", { id: "u", text: "Block.", attachments: [] }).catch(() => {});
  await expect.poll(() => existsSync(b.log)).toBe(true);
  const light = a.sent()[0].pid,
    heavy = b.sent()[0].pid;
  const notice = page.locator("[data-host-pressure]");
  const marks = page.getByRole("img", { name: "High resource use" });
  await expect(notice).toHaveCount(0);
  await expect(marks).toHaveCount(0);
  // Folded, the shelf shows the open session only.
  await page.getByRole("button", { name: /^Working/ }).click();
  await expect(page.locator("[data-session]")).toHaveCount(2);

  press(25);
  await expect(notice).toBeVisible({ timeout: 15_000 });
  await expect(notice).toHaveAttribute("aria-label", "This computer · Low on memory");
  await expect(marks).toHaveCount(2);
  await notice.click();
  const report = page.getByRole("region", { name: "This computer" });
  const stops = report.getByRole("button", { name: "Force stop" });
  await expect(stops).toHaveCount(2);
  // The heaviest comes first, with the memory of its whole process tree.
  await expect(report).toContainText(/Plums\s*(2[5-9]\d|[3-9]\d\d) MiB.*Pears/s);
  await page.screenshot({ path: info.outputPath("pressure.png") });
  await stops.first().click();
  const confirm = page.getByRole("alertdialog", { name: "Force stop the agent in “Plums”?" });
  await expect(confirm).toBeVisible();
  expect(process.kill(heavy, 0)).toBe(true);
  await confirm.getByRole("button", { name: "Force stop", exact: true }).click();
  await expect
    .poll(() => {
      try {
        return process.kill(heavy, 0);
      } catch (error) {
        return (error as NodeJS.ErrnoException).code;
      }
    })
    .toBe("ESRCH");
  await running;
  expect(process.kill(light, 0)).toBe(true);
  await expect(chat(page).getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  await expect(marks).toHaveCount(1, { timeout: 15_000 });

  press(0);
  await expect(notice).toHaveCount(0, { timeout: 15_000 });
  await expect(marks).toHaveCount(0);
  await invoke(page, "force_stop_turn", {
    id: "t",
    expected: await invoke(page, "force_stop_turn", { id: "t", expected: null }),
  });
  await app.quit();
});
