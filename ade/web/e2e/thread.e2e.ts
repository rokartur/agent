import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, readIndex, seedIndex, seedSession, test } from "./app";
import { toTop } from "./reading";
import type { Page } from "@playwright/test";

const session = (cwd: string, id: string, updated: number) => ({
  id,
  title: id.toUpperCase(),
  cwd,
  updated,
  command: [],
});
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * seq, event }));
const pairs = (count: number, reply = (n: number) => `reply ${n}`) =>
  Array.from({ length: count }, (_, n) => [
    { type: "user", text: `prompt ${n}`, attachments: [] },
    { type: "agent_text", text: reply(n) },
  ]).flat();

test("a prompt from the composer resumes the agent, streams its reply into the thread, and stays after a restart", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent(), agent_session: "fake-old" }]);
  seedSession(home, "t", records(pairs(1)));
  let app = await launch(home);
  let thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("hello");
  await composer.press("Enter");
  await expect(composer).toHaveValue("");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(thread.locator('[data-row="user"]').last()).toHaveText(/hello/);
  // session/resume keeps the id it was given, so the stored one was resumed rather than replaced. The turn ended while
  // shown, so it is not unread.
  await expect
    .poll(() => {
      const stored = readIndex(home).findLast((record) => record.id === "t")!;
      return [stored.agent_session, stored.working, stored.unread ?? false];
    })
    .toEqual(["fake-old", false, false]);
  await app.quit();

  app = await launch(home);
  thread = app.page.getByTestId("chat");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(thread.locator('[data-row="user"]')).toHaveText([/prompt 0/, /hello/]);
  await app.quit();
});

test("CHAT-19: Stop during cold launch holds the next prompt until Resume", async ({ launch }) => {
  const home = newHome();
  const ready = join(home, "start-agent");
  // Hold the fake agent before its handshake so Stop always happens during a cold launch.
  const gate = `
    const [ready, exe, ...args] = process.argv.slice(1);
    const timer = setInterval(() => {
      if (!require("node:fs").existsSync(ready)) return;
      clearInterval(timer);
      process.exit(require("node:child_process").spawnSync(exe, args, { stdio: "inherit" }).status ?? 1);
    }, 20);
  `;
  seedIndex(home, [{ ...session(home, "t", 1), command: [process.execPath, "-e", gate, ready, ...fakeAgent()] }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  // The fake agent holds a prompt of "hold" until it is cancelled.
  await composer.fill("hold");
  await composer.press("Enter");
  await expect(thread.getByRole("button", { name: "Stop" })).toBeVisible();
  await expect(app.page.locator('[data-session="t"]').getByRole("img", { name: "Working" })).toBeVisible();
  await composer.fill("next");
  await composer.press("Enter");
  await expect(thread.getByRole("list", { name: "Queued messages" })).toHaveText(/next/);
  await thread.getByRole("button", { name: "Stop" }).click();
  writeFileSync(ready, "");
  const resume = thread.getByRole("button", { name: "Resume thread", exact: true });
  await expect(resume).toBeVisible();
  await expect(thread.getByRole("list", { name: "Queued messages" })).toHaveText(/next/);
  await expect(thread.locator('[data-row="user"]')).toHaveText([/hold/]);
  await resume.click();
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(thread.getByRole("button", { name: "Send message" })).toBeVisible();
  await toTop(thread);
  await expect(thread.locator('[data-row="user"]')).toHaveText([/hold/, /next/]);
  await app.quit();
});

/** The built app as a fake ACP agent: 3 chunks per prompt, and a prompt of "hold" held until cancelled. */
const fakeAgent = () => [process.env.ADE_APP!, "--fake-agent"];

test("SESO-08 reopening a standalone Codex thread resumes its protocol and keeps history once", async ({ launch }) => {
  const home = newHome();
  const program = join(home, "adapter.cjs");
  const calls = join(home, "calls.jsonl");
  writeFileSync(
    program,
    String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  require("node:fs").appendFileSync(process.argv[2],line+"\n");
  const {id,method,params}=JSON.parse(line);
  if(id===undefined)return;
  const threadId="codex-history";
  if(method==="thread/resume")return send({id,result:{thread:{id:threadId},model:"fixture"}});
  if(method==="model/list")return send({id,result:{data:[],nextCursor:null}});
  if(method==="turn/start"){
    const turn={id:"t1",status:"completed"};
    send({id,result:{turn}});
    send({method:"item/agentMessage/delta",params:{threadId,turnId:turn.id,delta:"Reply after resuming."}});
    send({method:"turn/completed",params:{threadId,turn}});
    return;
  }
  send({id,result:{}});
});
`,
  );
  const command = [process.execPath, program, calls, "app-server"];
  seedIndex(home, [{ ...session(home, "t", 1), command, agent_session: "codex-history" }]);
  seedSession(home, "t", records(pairs(1)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("Continue the saved thread.");
  await composer.press("Enter");
  await expect(thread.getByText("Reply after resuming.")).toBeVisible();
  const messages = readFileSync(calls, "utf8")
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line));
  expect(messages.find((m) => m.method === "thread/resume")?.params).toMatchObject({
    threadId: "codex-history",
    excludeTurns: true,
  });
  expect(messages.some((m) => m.method === "thread/start")).toBe(false);
  expect(messages.find((m) => m.method === "turn/start")?.params.threadId).toBe("codex-history");
  await app.quit();
  const reopened = await launch(home);
  const restored = reopened.page.getByTestId("chat");
  await expect(restored.locator('[data-row="user"]')).toHaveText([/prompt 0/, /Continue the saved thread/]);
  await expect(restored.locator('[data-row="text"]')).toHaveText([/reply 0/, /Reply after resuming/]);
  expect(readIndex(home).findLast((record) => record.id === "t")).toMatchObject({
    command,
    agent_session: "codex-history",
  });
  await reopened.quit();
});

for (const reason of ["missing agent", "unconfirmed mode"] as const) {
  test("SES-15: cold launch preserves the draft on " + reason, async ({ launch }) => {
    const home = newHome();
    const settings =
      reason === "missing agent"
        ? { command: [join(home, "absent-agent")] }
        : { command: fakeAgent(), max_mode: "plan" };
    seedIndex(home, [{ ...session(home, "t", 1), ...settings }]);
    const app = await launch(home);
    const thread = app.page.getByTestId("chat");
    const composer = thread.getByRole("textbox", { name: "Message", exact: true });
    const text = "Keep this unsent draft";
    await composer.fill(text);
    await composer.press("Enter");
    await expect(thread.getByRole("alert").last()).toContainText(
      reason === "missing agent" ? /absent-agent|No such file/ : /plan permission limit/,
    );
    await expect(composer).toHaveValue(text);
    await expect(thread.locator('[data-row="user"]')).toHaveCount(0);
    await expect.poll(() => readIndex(home).findLast((record) => record.id === "t")?.draft).toBe(text);
    await app.quit();
  });
}

async function chatChoice(page: Page, name: string, option?: RegExp) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Chat", exact: true })
    .click();
  if (!option) {
    const toggle = settings.getByRole("switch", { name });
    await toggle.click();
    await expect(toggle).not.toBeChecked();
  } else {
    const field = settings.getByRole("combobox", { name });
    await field.click();
    await page.getByRole("option", { name: option }).click();
    await expect(field.getByText(option, { exact: true }).first()).toBeVisible();
  }
  await settings.getByRole("button", { name: "Done", exact: true }).click();
  await expect(settings).toHaveCount(0);
}

for (const shifted of [false, true]) {
  test(
    "CHAT-15: background send keeps the checkout and working source " +
      (shifted ? "with Shift" : "with default shortcut"),
    async ({ launch }) => {
      const home = newHome();
      const project = join(home, "project");
      const cwd = join(home, "other");
      execFileSync("git", ["init", "-q", "-b", "main", project]);
      execFileSync("git", [
        "-C",
        project,
        "-c",
        "user.name=A",
        "-c",
        "user.email=a@example.org",
        "commit",
        "-qm",
        "init",
        "--allow-empty",
      ]);
      execFileSync("git", ["-C", project, "worktree", "add", "-q", "-b", "pear", cwd]);
      seedIndex(home, [{ ...session(cwd, "t", 1), project, command: fakeAgent() }]);
      const app = await launch(home);
      const thread = app.page.getByTestId("chat");
      await expect(thread).toHaveAttribute("data-thread", "t");
      if (shifted) await chatChoice(app.page, "Send shortcut", /Enter always/);
      const field = thread.getByRole("textbox", { name: "Message" });
      await field.fill("hold");
      await field.press(shifted ? "ControlOrMeta+Shift+Enter" : "ControlOrMeta+Enter");
      await expect(thread).not.toHaveAttribute("data-thread", "t");
      await expect(field).toHaveValue("");
      const id = await thread.getAttribute("data-thread");
      await expect.poll(() => readIndex(home).findLast((record) => record.id === id)).toMatchObject({ cwd, project });
      expect(execFileSync("git", ["-C", cwd, "branch", "--show-current"], { encoding: "utf8" }).trim()).toBe("pear");
      const source = app.page.locator('[data-session="t"]');
      const working = app.page.getByRole("button", { name: /^Working\s*1$/, expanded: false });
      await expect(source.or(working).first()).toBeVisible();
      if (!(await source.isVisible())) await working.click();
      await source.click();
      await expect(thread.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
      await expect(thread.locator('[data-row="user"]')).toContainText("hold");
      await app.quit();
    },
  );
}

for (const git of [true, false]) {
  test("CHAT-07: context after first message " + (git ? "with Git" : "outside Git"), async ({ launch }) => {
    const home = newHome();
    const project = join(home, "project");
    mkdirSync(project);
    if (git) execFileSync("git", ["init", "-q", "-b", "pear", project]);
    seedIndex(home, [{ ...session(project, "t", 1), project, command: fakeAgent() }]);
    const app = await launch(home);
    const { page } = app;
    const thread = page.getByTestId("chat");
    const field = thread.getByRole("textbox", { name: "Message" });
    await field.fill("begin");
    await field.press("Enter");
    await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
    const workspace = thread.locator(".composer-meta").getByRole("button", { name: /^Choose workspace/ });
    if (git) await expect(workspace).toHaveAccessibleName("Choose workspace, pear");
    else await expect(workspace).toHaveCount(0);
    await page.keyboard.press("ControlOrMeta+Comma");
    const settings = page.getByRole("region", { name: "Settings" });
    await settings
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Appearance", exact: true })
      .click();
    await settings.getByRole("region", { name: "Layout and motion", exact: true }).locator("summary").click();
    await settings.getByRole("switch", { name: "Keep composer context visible in active threads" }).click();
    await settings.locator(".settings-close").click();
    await expect(workspace).toHaveCount(0);
    await expect(thread.getByRole("alert")).toHaveCount(0);
    await app.quit();
  });
}
