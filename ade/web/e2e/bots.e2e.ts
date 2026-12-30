// The bots' panel and pages in the built app, on a home of its own. The bots run on `fixtures/bot-agent.cjs`, an ACP
// agent that uses the bots' tools by a script in its prompt, so every order here goes the whole way: the page, Rust's
// engine, the agent's session, the tools' MCP server, and back. gh is a recorded one that keeps its calls.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { closeWindow, expect, invoke, launchAgain, readIndex, seesWindows, test, windowsOf } from "./app";
import { add, answer, botsHome, forge, FORGE, panelOf, PR, repo, shot, showBots, view } from "./bots";

test("two conversations of a bot are one profile's after a restart, and a clone has no credentials", async ({
  launch,
}) => {
  const { home, env } = botsHome();
  const first = await launch(home, env);
  let page = first.page;
  await showBots(page);
  await add(page, "New bot");
  const form = page.getByRole("region", { name: "New bot" });
  await form.getByLabel("Name", { exact: true }).fill("Ana");
  await form.getByLabel("Role").fill("Keeps the notes");
  await form.getByLabel("Instructions").fill("Write short sentences.");
  await form.getByText("More options").click();
  await form.getByLabel("Agent account").fill("someone");
  await shot(page, "bot-form");
  await form.getByRole("button", { name: "Make the bot" }).click();
  const ana = page.getByRole("region", { name: "Ana", exact: true });
  await expect(ana).toBeVisible();
  const { bots } = await view(page);
  const id = bots[0]!.id;
  await ana.getByRole("button", { name: "New conversation", exact: true }).first().click();
  await expect(page.getByTitle("Ana works here")).toBeVisible();
  await panelOf(page).getByRole("button", { name: /^Ana/ }).click();
  await ana.getByRole("button", { name: "New conversation", exact: true }).first().click();
  await expect.poll(async () => (await view(page)).sessions.filter((one) => one.bot === id).length).toBe(2);
  await first.quit();

  const again = await launch(home, env);
  page = again.page;
  await expect(panelOf(page)).toBeVisible();
  const after = await view(page);
  expect(after.sessions.map((one) => one.bot)).toEqual([id, id]);
  const own = readIndex(home).filter((record) => record.id === "a");
  expect(own.at(-1)?.bot ?? "", "the user's own thread has no bot").toBe("");
  const { made } = (await invoke(page, "bots_change", { change: { type: "clone", bot: id } })) as { made: string };
  expect((await view(page)).bots.find((bot) => bot.id === made)).toMatchObject({
    account: "",
    instructions: "Write short sentences.",
  });
  await invoke(page, "bots_change", { change: { type: "state", bot: id, state: "archived" } });
  expect((await view(page)).sessions, "archiving keeps its history").toHaveLength(2);
  await again.quit();
});

test("a merge needs one yes for the revision that was read, and none is given where merging is forbidden", async ({
  launch,
}) => {
  const { home, bin, env, said } = botsHome();
  const project = repo(home, "lighthouse");
  writeFileSync(
    join(home, ".agents", "app", "bots", "bots.json"),
    JSON.stringify({ bots: [{ id: "one", name: "Reviewer", access: "operate", project }] }),
  );
  const calls = forge(bin, FORGE);
  const { page, quit } = await launch(home, env);
  await showBots(page);
  const merge =
    '%%pull_request_read {"number":7}\n%%pull_request_act {"number":7,"action":{"type":"merge","method":"squash"}}';
  const start = (title: string, no_merge: boolean) =>
    invoke(page, "bots_change", { change: { type: "start", job: { bot: "one", title, prompt: merge, no_merge } } });
  const merges = () => calls().filter((call) => call.startsWith("pr merge"));

  await start("Forbidden", true);
  await expect.poll(async () => (await view(page)).jobs[0]?.state, { timeout: 30_000 }).toBe("done");
  expect((await view(page)).approvals, "nobody is asked where merging is forbidden").toEqual([]);
  expect(said().find((entry) => entry.tool === "pull_request_act")).toMatchObject({ failed: true });

  await start("Asks", false);
  await panelOf(page)
    .getByRole("button", { name: /^Inbox, [12]$/ })
    .click({ timeout: 30_000 });
  const inbox = page.getByRole("region", { name: "Inbox" });
  const ask = inbox.getByRole("article", { name: /^Approval/ });
  await expect(ask).toContainText("aaaaaaaaaa");
  await shot(page, "approval");
  expect(merges()).toEqual([]);
  // The branch moves on between the question and the yes.
  answer(bin, "pr view 7", PR("b".repeat(40)));
  await ask.getByRole("button", { name: "Approve the merge" }).click();
  await expect.poll(async () => (await view(page)).approvals[0]?.outcome).toMatch(/\S/);
  expect(merges(), "a yes for the old revision merges nothing new").toEqual([]);
  await quit();
});

test("bots go on once the window is closed, a second launch brings it back, and login can start it", async ({
  launch,
}) => {
  test.skip(!seesWindows, "asks macOS, or Windows in CI, for the windows on the screen");
  const { home, env } = botsHome({ bots: [{ id: "one", name: "Clerk" }] });
  const { page, process: app, quit } = await launch(home, env, { bundled: true });
  await showBots(page);
  const shown = () => windowsOf(app.pid!);
  await expect.poll(shown).toBe(1);
  const item = join(home, "Library", "LaunchAgents", "com.rokartur.agent.window.plist");
  await invoke(page, "background_set_stay", { enabled: true });
  expect(await invoke(page, "background_set_login", { enabled: true })).toMatchObject({
    stay: { enabled: true, at_login: true },
  });
  if (process.platform === "darwin") expect(readFileSync(item, "utf8")).toContain("--background");
  expect(await invoke(page, "background_set_login", { enabled: false })).toMatchObject({ stay: { at_login: false } });
  expect(existsSync(item)).toBe(false);

  await invoke(page, "bots_change", {
    change: { type: "start", job: { bot: "one", title: "Long", prompt: "%%wait 3000\n%%say It went on." } },
  });
  await closeWindow(page, app.pid!);
  await expect.poll(shown).toBe(0);
  await expect
    .poll(async () => (await view(page)).jobs[0], { timeout: 30_000 })
    .toMatchObject({ state: "done", report: "It went on." });
  expect(shown()).toBe(0);
  expect(await launchAgain(home, [])).toBe(0);
  await expect.poll(shown).toBe(1);
  await quit();

  const hidden = await launch(home, env, { args: ["--background"] });
  await invoke(hidden.page, "bots_change", {
    change: { type: "start", job: { bot: "one", title: "Unseen", prompt: "%%say Nobody looked." } },
  });
  await expect
    .poll(async () => (await view(hidden.page)).jobs.find((job) => job.title === "Unseen")?.state, { timeout: 30_000 })
    .toBe("done");
  expect(windowsOf(hidden.process.pid!)).toBe(0);
  await hidden.quit();
});
