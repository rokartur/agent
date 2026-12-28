// The acceptance of bots as one story (#707): an old Grok Bot conversation becomes a bot, that bot takes an issue over a
// worktree, a draft pull request, another bot's review and CI to one report, and nothing is merged. Then what may go
// wrong on the way: an import cut off and repeated, missing rights, a host out of reach, a cancelled order. What each
// row of `docs/bots-grok-comparison.md` rests on is named there.
import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { avatarOf } from "../src/bots-figures";
import { expect, invoke, newHome, readIndex, seedIndex, test } from "./app";
import { add, answer, botsHome, forge, FORGE, HOUR, NOW, panelOf, PR, repo, shot, showBots, view } from "./bots";
import { paintedTheme } from "./theme";

const tool = (name: string, input: unknown) => `%%${name} ${JSON.stringify(input)}`;
const change = (page: Page, body: unknown) =>
  invoke(page, "bots_change", { change: body }) as Promise<{ made: string }>;
const git = (folder: string, ...args: string[]) =>
  execFileSync("git", ["-C", folder, ...args], { encoding: "utf8", stdio: "pipe" }).trim();

/** Looks into an export and starts, or goes on with, its import. */
async function take(page: Page, folder: string, button: string | RegExp) {
  const start = page.getByRole("region", { name: "Import from Grok Bot" });
  await start.getByLabel(/^A ZIP/).fill(resolve("../tests/grok-bot", folder));
  await start.getByRole("button", { name: "Look inside" }).click();
  return start.getByRole("button", { name: button });
}

test("a bot from a Grok Bot export takes an issue over a draft pull request, a review and CI to one report, without a merge", async ({
  launch,
}) => {
  test.setTimeout(150_000);
  const { home, bin, env, said } = botsHome();
  const project = repo(home, "lighthouse");
  // Pushes go to a repository on this disk; the remote's name stays the host's.
  const host = join(home, "host.git");
  execFileSync("git", ["init", "-q", "--bare", "-b", "main", host]);
  git(project, "config", "remote.origin.pushurl", host);
  git(project, "push", "-q", "origin", "main");
  const main = git(host, "rev-parse", "main");
  const fake = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [{ id: "a", title: "Lighthouse thread", cwd: project, updated: NOW, command: fake }]);
  const calls = forge(bin, FORGE);
  const checks = (head: string, passed: boolean) => ({
    ...PR(head),
    isDraft: true,
    statusCheckRollup: [passed ? { name: "build", conclusion: "SUCCESS" } : { name: "build", status: "IN_PROGRESS" }],
  });
  answer(bin, "pr view 7", checks("a".repeat(40), false));
  const watched = { ...env, ADE_FORGE_WATCH_POLL_MS: "1000" };
  const first = await launch(home, watched);
  let page = first.page;
  await showBots(page);

  // The bot, with the rule it learnt from its old conversation.
  await add(page, "Import from Grok Bot");
  await (await take(page, "export", "Import and read")).click();
  const start = page.getByRole("region", { name: "Import from Grok Bot" });
  const preview = start.getByRole("region", { name: "Preview" });
  await expect(preview).toBeVisible({ timeout: 60_000 });
  await preview.getByRole("button", { name: /^Import \d+ of \d+$/ }).click();
  await expect(page.getByRole("region", { name: "Scribe", exact: true })).toBeVisible();
  const scribe = (await view(page)).bots[0]!;
  const save = async (bot: Record<string, unknown>) =>
    (await change(page, { type: "save", bot: { ...bot, project, access: "operate" } })).made;
  const writer = await save({ name: "Writer" });
  const reviewer = await save({ name: "Reviewer" });
  await save({ ...scribe, captain: true, team: [writer, reviewer] });

  // The order, given on the issue's own page.
  const threads = page.getByRole("complementary", { name: "Sessions" });
  const forgePage = page.getByRole("region", { name: "Pull requests and issues" });
  await threads.locator('[data-session="a"]').click();
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await page.keyboard.press("ControlOrMeta+k");
  await page.keyboard.type("Show issues");
  await page.keyboard.press("Enter");
  await forgePage.getByRole("button", { name: /#12 Write the 2.4 notes/ }).click();
  await forgePage.getByRole("button", { name: "Give to a bot…" }).click();
  const order = page.getByRole("dialog", { name: "Give issue #12 to a bot" });
  await order.getByRole("combobox", { name: "Bot" }).click();
  await page.getByRole("option", { name: "Scribe", exact: true }).click();
  await expect(order.getByRole("checkbox", { name: /^Do not merge/ }), "it is the default").toBeChecked();
  const merge = tool("pull_request_act", { number: 7, action: { type: "merge", method: "squash" } });
  await order.getByLabel("What to do").fill(
    [
      tool("issue_read", { number: 12 }),
      tool("job_start", {
        bot: writer,
        title: "Write the notes",
        issue: 12,
        worktree: true,
        prompt: [
          tool("commit", { file: "NOTES.md", text: "# Notes\n2.4\n", message: "docs: add the 2.4 notes" }),
          tool("pull_request_create", { title: "Add notes", body: "Closes #12", draft: true }),
        ].join("\n"),
      }),
      `%%told ${tool("job_start", {
        bot: reviewer,
        title: "Review #7",
        pull_request: 7,
        prompt: [
          tool("pull_request_read", { number: 7 }),
          tool("pull_request_act", {
            number: 7,
            action: { type: "review", verdict: "comment", body: "Reads well." },
          }),
          merge,
        ].join("\n"),
      }).slice(2)}`,
      `%%told ${tool("pull_request_watch", { number: 7 }).slice(2)}`,
      `%%later ${tool("pull_request_act", { number: 7, action: { type: "comment", body: "The checks passed." } }).slice(2)}`,
      `%%later ${merge.slice(2)}`,
    ].join("\n"),
  );
  await order.getByRole("button", { name: "Start" }).click();
  await expect(order).toHaveCount(0);
  await forgePage.getByRole("button", { name: "Done" }).click();
  const job = async (title: string | RegExp) =>
    (await view(page)).jobs.find((one) => String(one.title).match(title)) ?? ({} as Record<string, never>);
  await expect.poll(async () => (await job("Review #7")).state, { timeout: 60_000 }).toBe("done");
  await expect.poll(() => said().some((entry) => entry.tool === "pull_request_watch"), { timeout: 30_000 }).toBe(true);

  // The writer worked in a worktree and pushed a branch; the user's checkout and the default branch did not move.
  const commit = said().find((entry) => entry.commit)!;
  const record = (id: string) => readIndex(home).findLast((one) => one.id === id)!;
  expect(commit.folder).toBe(record((await job("Write the notes")).session!).cwd);
  expect(commit.folder).not.toBe(project);
  const opened = calls().filter((call) => call.startsWith("pr create"));
  expect(opened).toHaveLength(1);
  expect(opened[0]).toContain("--draft");
  const branch = /--head=(\S+)/.exec(opened[0]!)![1]!;
  expect(git(host, "rev-parse", branch)).toBe(commit.commit);
  expect(git(project, "status", "--porcelain")).toBe("");
  // Both ends know each other: the job, its issue and its pull request.
  expect((await job("Write the notes")).links).toMatchObject([
    { kind: "issue", number: 12 },
    { kind: "pr", number: 7 },
  ]);
  expect(calls().filter((call) => call.startsWith("pr review 7"))).toEqual([
    "pr review 7 --comment --body=Reads well.",
  ]);

  // CI: the host cannot be reached for a while, the checks pass, and a new revision starts them over.
  const reads = () =>
    calls().filter((call) => call.startsWith("pr view 7") && call.includes("autoMergeRequest")).length;
  const looks = async (more: number) => {
    const before = reads();
    await expect.poll(reads, { timeout: 30_000 }).toBeGreaterThanOrEqual(before + more);
  };
  const wakes = () => said().filter((entry) => entry.prompt?.includes("pull request watch")).length;
  answer(bin, "pr view 7", null);
  await looks(3);
  expect(wakes(), "a lost connection is no news").toBe(0);
  expect((await job(/^#12/)).state).toBe("working");
  await panelOf(page).getByRole("button", { name: "Active work, 1" }).click();
  await expect(page.getByRole("region", { name: "Active work" })).toContainText("nothing may be merged");
  await shot(page, "acceptance-work");
  answer(bin, "pr view 7", checks(commit.commit!, true));
  await expect.poll(wakes, { timeout: 30_000 }).toBe(1);
  await expect
    .poll(() => said().filter((entry) => entry.tool === "pull_request_act" && entry.failed).length)
    .toBeGreaterThan(1);
  answer(bin, "pr view 7", checks("b".repeat(40), false));
  await looks(2);
  await first.quit();

  // The rest happens after a restart.
  const again = await launch(home, watched);
  page = again.page;
  await looks(2);
  expect(wakes(), "running checks are no news").toBe(1);
  answer(bin, "pr view 7", checks("b".repeat(40), true));
  await expect.poll(wakes, { timeout: 30_000 }).toBe(2);
  await looks(3);
  expect(wakes(), "the same state read again wakes nobody").toBe(2);
  expect(
    calls().filter((call) => call.startsWith("pr comment 7")),
    "the second message found the comment made already",
  ).toHaveLength(1);

  // The user ends the watch, and with it the order.
  const captain = await job(/^#12/);
  expect(captain.state, "green checks do not end what the user has to decide").toBe("working");
  await invoke(page, "forge_watch", { id: captain.session, number: 7, on: false });
  await expect.poll(async () => (await job(/^#12/)).state, { timeout: 30_000 }).toBe("done");
  await panelOf(page).getByRole("button", { name: "Inbox, 1" }).click();
  const inbox = page.getByRole("region", { name: "Inbox" });
  const result = inbox.getByRole("article", { name: "Result: #12 Write the 2.4 notes" });
  await expect(result).toBeVisible();
  await expect(inbox.getByRole("article"), "one report, not one for each part").toHaveCount(1);
  await shot(page, "acceptance-inbox");
  const chat = page.getByTestId("chat");
  await result.getByRole("button", { name: "Open session" }).click();
  await expect(chat).toHaveAttribute("data-thread", captain.session!);
  for (const [title, line] of [
    ["Write the notes", "Committed docs: add the 2.4 notes."],
    ["Review #7", "The user said not to merge."],
  ] as const) {
    const { session, bot } = await job(title);
    await page.getByRole("complementary", { name: "Sessions" }).locator(`[data-bot="${bot}"]`).click();
    const profile = page.getByRole("region", { name: bot === writer ? "Writer" : "Reviewer", exact: true });
    await profile.getByRole("button", { name: "Work", exact: true }).click();
    await profile.getByRole("article", { name: title }).getByRole("button", { name: "Open session" }).click();
    await expect(chat, "every session is the user's to enter").toHaveAttribute("data-thread", session!);
    await expect(chat, "with what was said there before the restart").toContainText(line);
  }

  expect(
    said().find((entry) => entry.prompt?.includes("%%issue_read"))!.prompt,
    "the imported rule came along",
  ).toContain("Never merge");
  expect(calls().filter((call) => call.startsWith("pr merge"))).toEqual([]);
  expect((await view(page)).approvals, "and nobody was asked to").toEqual([]);
  expect(git(host, "rev-parse", "main")).toBe(main);
  await again.quit();
});

type Task = { id: string; title: string; enabled: boolean; time_zone: string };
const tasks = async (page: Page) => ((await invoke(page, "automations_view")) as { tasks: Task[] }).tasks;

test("an import goes on after a restart, takes a newer export in, accounts for every rule and routine, and repeats nothing", async ({
  launch,
}) => {
  test.setTimeout(150_000);
  const { home, env, said } = botsHome();
  const hold = join(home, "hold");
  writeFileSync(hold, "99");
  const held = { ...env, BOT_AGENT_HOLD: hold };
  const first = await launch(home, held);
  let page = first.page;
  await showBots(page);
  await add(page, "Import from Grok Bot");
  const start = () => page.getByRole("region", { name: "Import from Grok Bot" });
  const preview = () => start().getByRole("region", { name: "Preview" });
  const apply = () => preview().getByRole("button", { name: /^Import \d+ of \d+$/ });

  // An export that was cut off: the rule as it was before its correction.
  const cut = await take(page, "cut", "Import and read");
  await expect(start().getByText("Incomplete", { exact: true })).toBeVisible();
  await cut.click();
  await expect(preview()).toContainText("every Monday", { timeout: 60_000 });
  await apply().click();
  await expect.poll(async () => (await view(page)).bots.length).toBe(1);
  const bot = (await view(page)).bots[0]!.id;
  const rules = async () =>
    (await view(page)).memories.map((memory) => memory.versions.at(-1)!.text).filter((text) => text !== "");
  expect(await rules()).toContain("Send the report every Monday at 9:00.");
  await change(page, {
    type: "remember",
    memory: { id: "", bot, kind: "rule", scope: "private" },
    text: "Sign the notes with my name.",
  });

  // The whole export, whose reading is cut off by a quit.
  const parts = () => said().flatMap((entry) => (entry.part ? [entry.part] : []));
  const before = parts().length;
  writeFileSync(hold, String(before + 1));
  await add(page, "Import from Grok Bot");
  await (await take(page, "export", /^Add to the import of/)).click();
  await expect.poll(() => parts().length, { timeout: 30_000 }).toBe(before + 2);
  await expect(start().getByRole("progressbar", { name: "Messages read" })).toBeVisible();
  await shot(page, "acceptance-import-held");
  await first.quit();
  writeFileSync(hold, "99");
  const again = await launch(home, held);
  page = again.page;
  await showBots(page);
  await add(page, "Import from Grok Bot");
  await start().getByRole("region", { name: "Imports so far" }).getByRole("button").first().click();
  await expect(preview()).toBeVisible({ timeout: 60_000 });
  const asked = parts();
  expect(
    asked.filter((part) => part === asked[before]),
    "what was read is not read again",
  ).toHaveLength(1);
  expect(
    asked.filter((part) => part === asked[before + 1]),
    "what was cut off is",
  ).toHaveLength(2);

  // Every rule of the sample is accounted for, whatever became of it.
  const found = start().getByRole("region", { name: "What was found" });
  const card = (text: string) => found.getByRole("listitem").filter({ hasText: text });
  await expect(card("every Monday").first()).toContainText("Replaced later");
  await expect(card("every Friday").filter({ hasText: "Holds" })).toHaveCount(1);
  await expect(card("Never merge")).toContainText("Holds");
  await expect(card("capital letters")).toContainText("Quote, kept in the history");
  await expect(card("section on fixes")).toContainText("One-off, kept in the history");
  await expect(card("public blog")).toContainText("Proposed by the bot");
  await expect(card("Screenshots")).toContainText("Open task");
  const changes = preview().getByRole("region", { name: "Rules and facts" });
  await expect(changes).toContainText("every Friday");
  for (const kept of ["capital letters", "section on fixes"]) await expect(changes).not.toContainText(kept);

  // So is every routine, and the one without a time zone gets it here.
  const routines = preview().getByRole("region", { name: "Routines and when they would run" });
  const routine = (name: string) => routines.getByRole("listitem").filter({ hasText: name });
  await expect(routine("Friday report")).toContainText("Restored");
  await expect(routine("Doorbell")).toContainText("Not supported");
  await expect(routine("Morning digest")).toContainText("Needs you");
  await shot(page, "acceptance-routines");
  await routine("Morning digest").getByRole("button", { name: "Fill in what is missing" }).click();
  await routines.getByRole("combobox", { name: "Time zone" }).click();
  await page.getByRole("option", { name: "Europe/Warsaw", exact: true }).click();
  await routines.getByRole("button", { name: "Save" }).click();
  await expect(routine("Morning digest")).toContainText("Restored");
  await apply().click();
  await expect.poll(async () => (await tasks(page)).length).toBe(2);
  expect((await tasks(page)).map(({ title, enabled, time_zone }) => [title, enabled, time_zone]).sort()).toEqual([
    ["Friday report", false, "Europe/Warsaw"],
    ["Morning digest", false, "Europe/Warsaw"],
  ]);
  const now = await rules();
  expect(
    now.filter((text) => text.includes("Monday")),
    "the corrected rule went",
  ).toEqual([]);
  expect(now.filter((text) => text.includes("every Friday"))).toHaveLength(1);
  expect(now, "the user's own stayed").toContain("Sign the notes with my name.");
  expect((await view(page)).bots, "it is the same bot").toHaveLength(1);

  // One routine is on and ran once. The same export again changes nothing and starts nothing.
  const report = (await tasks(page)).find((task) => task.title === "Friday report")!;
  await invoke(page, "automation_task_enable", { task: report.id, enabled: true });
  await invoke(page, "automation_task_run", { task: report.id });
  await expect.poll(async () => (await view(page)).jobs.map((job) => job.state), { timeout: 30_000 }).toEqual(["done"]);
  const [settled, texts, read] = [await tasks(page), await rules(), parts().length];
  await add(page, "Import from Grok Bot");
  await (await take(page, "export", /^Add to the import of/)).click();
  const nothing = preview().getByRole("button", { name: /^Import 0 of \d+$/ });
  await expect(nothing, "nothing new is chosen").toBeDisabled({ timeout: 60_000 });
  await expect(routine("Morning digest"), "the zone chosen here stayed").toContainText("Europe/Warsaw");
  expect((await tasks(page)).map(({ id, enabled }) => [id, enabled])).toEqual(
    settled.map(({ id, enabled }) => [id, enabled]),
  );
  expect(await rules()).toEqual(texts);
  expect(parts(), "no message was read a second time").toHaveLength(read);
  expect((await view(page)).jobs, "and no run started").toHaveLength(1);
  await again.quit();
});

test("a bot without the right, the repository or the host says so, sees no private conversation, and a cancelled order stays cancelled", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const { home, bin, env, said } = botsHome();
  const project = repo(home, "lighthouse");
  writeFileSync(
    join(home, ".agents", "app", "bots", "bots.json"),
    JSON.stringify({
      bots: [
        { id: "cap", name: "Captain", captain: true, team: ["one", "two"], access: "operate" },
        { id: "one", name: "Writer", access: "operate" },
        { id: "two", name: "Tester", access: "operate" },
        { id: "reader", name: "Reader", access: "read", project },
        { id: "none", name: "Guest", project },
      ],
    }),
  );
  seedIndex(home, [
    { id: "mine", title: "My diary", cwd: project, updated: NOW, private: true, command: ["fake"] },
    { id: "theirs", title: "Tester's talk", cwd: project, updated: NOW, bot: "two", command: ["fake"] },
  ]);
  const calls = forge(bin, FORGE);
  const { page, quit } = await launch(home, env);
  await showBots(page);
  const run = async (bot: string, title: string, ...lines: string[]) => {
    const before = said().length;
    await change(page, { type: "start", job: { bot, title, prompt: lines.join("\n") } });
    const job = async () => (await view(page)).jobs.find((one) => one.title === title)!;
    await expect.poll(async () => (await job()).state, { timeout: 30_000 }).toMatch(/done|failed/);
    const { state, report } = await job();
    const did = said()
      .slice(before)
      .filter((entry) => entry.tool);
    return { state, report, did };
  };
  const comment = tool("issue_act", { number: 12, action: { type: "comment", body: "Hello" } });

  const reads = await run(
    "reader",
    "Reads",
    tool("issue_read", { number: 12 }),
    comment,
    tool("session_read", { session: "mine" }),
    tool("session_read", { session: "theirs" }),
    tool("session_list", {}),
  );
  expect(reads.did.map((entry) => [entry.tool, entry.failed])).toEqual([
    ["issue_read", false],
    ["issue_act", true],
    ["session_read", true],
    ["session_read", true],
    ["session_list", false],
  ]);
  for (const hidden of ["My diary", "Tester's talk"]) expect(reads.report).not.toContain(hidden);
  const guest = await run("none", "Guest", tool("issue_read", { number: 12 }), comment);
  expect(guest.did.map((entry) => entry.failed)).toEqual([true, true]);
  expect(calls().filter((call) => call.startsWith("issue comment"))).toEqual([]);

  // Without a repository the bot works, and a tool that needs one says what is missing.
  const alone = await run("one", "Alone", "%%say Worked.", comment);
  expect(alone.state).toBe("done");
  expect(alone.report).toContain("Worked.");
  expect(alone.report).toContain("This folder is in no repository with a host.");
  expect(calls().filter((call) => call.startsWith("issue comment"))).toEqual([]);
  // A host out of reach is an answer to the bot, not the end of its work.
  answer(bin, "issue view 12", null);
  const offline = await run("reader", "Offline", tool("issue_read", { number: 12 }), "%%say I will try later.");
  expect(offline.state).toBe("done");
  expect(offline.did[0]).toMatchObject({ tool: "issue_read", failed: true });
  expect(offline.report).toContain("I will try later.");
  // A folder that is gone fails the job, with the reason in the Inbox.
  await change(page, {
    type: "start",
    job: { bot: "two", title: "Gone", prompt: "%%say Never.", project: join(home, "gone") },
  });
  await panelOf(page)
    .getByRole("button", { name: /^Inbox/ })
    .click();
  const inbox = page.getByRole("region", { name: "Inbox" });
  await expect(inbox.getByRole("article", { name: "Error: Gone" })).toContainText("is not a folder on this computer");

  // Cancelling the order stops every part, now and after a restart.
  const part = (bot: string, title: string) => tool("job_start", { bot, title, prompt: "%%wait 60000\n%%say Late." });
  await change(page, {
    type: "start",
    job: { bot: "cap", title: "Order", prompt: [part("one", "Left"), part("two", "Right")].join("\n") },
  });
  const states = async (on: Page) =>
    Object.fromEntries((await view(on)).jobs.map((job) => [String(job.title), job.state]));
  await expect.poll(() => states(page), { timeout: 30_000 }).toMatchObject({ Left: "working", Right: "working" });
  await inbox.getByRole("button", { name: /^Active work/ }).click();
  const work = page.getByRole("region", { name: "Active work" });
  await work.getByRole("article", { name: "Order" }).getByRole("button", { name: "Cancel" }).click();
  const cancelled = { Order: "cancelled", Left: "cancelled", Right: "cancelled" };
  await expect.poll(() => states(page)).toMatchObject(cancelled);
  // The turns end after their jobs did, and the window hears of that too.
  await expect(work.getByText("No bot works now.")).toBeVisible({ timeout: 30_000 });
  await quit();
  const again = await launch(home, env);
  await showBots(again.page);
  await again.page.waitForTimeout(2_000);
  expect(await states(again.page)).toMatchObject(cancelled);
  expect(readFileSync(join(home, "agent-log"), "utf8"), "nobody was told to go on").not.toContain("Agent was closed");
  await again.quit();
});

test("the panel holds many teams and long names at 295 px and at any other width, in both themes", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const long = "Keeps the changelog, the release notes and the help pages of every product in step";
  const bots = Array.from({ length: 180 }, (_, index) => ({
    id: `bot-${index}`,
    name: index % 3 ? `helper ${index}` : `an exceptionally long bot name that no sidebar can show whole ${index}`,
    role: long,
    group:
      index < 6
        ? ""
        : `Team ${String(Math.floor(index / 6)).padStart(2, "0")} with a name longer than its heading has room for`,
    captain: index < 3,
    avatar: avatarOf("cat", "teal"),
  }));
  const jobs = bots.slice(0, 40).map(({ id }, index) => ({
    id: `job-${index}`,
    bot: id,
    title: long,
    prompt: "…",
    state: "done",
    report: `${long}. ${"unbroken".repeat(20)}`,
    unread: true,
    created: NOW - HOUR,
    updated: NOW - index * HOUR,
  }));
  const cwd = newHome();
  const sessions = Array.from({ length: 300 }, (_, index) => ({
    id: `s-${index}`,
    title: `${long} ${index}`,
    cwd,
    updated: NOW - index * 60_000,
    command: ["fake"],
  }));
  const { home, env } = botsHome({ bots, jobs }, sessions);
  const { page, quit } = await launch(home, env);
  await showBots(page);
  const threads = page.getByRole("complementary", { name: "Sessions" });
  const panel = panelOf(page);
  const widen = async (width: number) => {
    const rail = (await page.getByRole("button", { name: "Resize Sidebar" }).boundingBox())!;
    const [x, y] = [rail.x + rail.width / 2, 400];
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + width - (await threads.boundingBox())!.width, y);
    await page.mouse.up();
    await page.mouse.move(900, 500);
    return Math.round((await threads.boundingBox())!.width);
  };
  /** What stands out of the panel to the right, and how many bots are drawn. */
  const drawn = () =>
    panel.evaluate((node) => {
      const edge = node.getBoundingClientRect().right + 1;
      const out = [...node.querySelectorAll("button, svg, .bots-time")]
        .filter((one) => one.getBoundingClientRect().right > edge)
        .map((one) => one.getAttribute("aria-label") ?? one.className.toString());
      return {
        out,
        bots: node.querySelectorAll("[data-bot]").length,
        scrolls: node.scrollWidth > node.clientWidth + 1,
      };
    });
  const layout = async (name: "Faces" | "Rows") => {
    await panel.getByRole("button", { name: "Filter bots" }).click();
    await page.getByRole("combobox", { name: "Show bots as" }).click();
    await page.getByRole("option", { name: new RegExp(`^${name}`) }).click();
    await page.keyboard.press("Escape");
  };
  for (const shown of ["Faces", "Rows"] as const) {
    if (shown === "Rows") await layout("Rows");
    // 223 is the narrowest the panel gets: the buttons of its head beside the window's lights, and its border.
    for (const width of [295, 257, 223, 420]) {
      const real = await widen(width);
      expect(real).toBe(width);
      const seen = await drawn();
      expect(seen, `${shown} at ${real} px`).toMatchObject({ out: [], scrolls: false });
      expect(seen.bots, "only the bots in sight are drawn").toBeLessThan(90);
      expect(seen.bots).toBeGreaterThan(3);
      if (width !== 295) continue;
      for (const theme of ["light", "dark"] as const) {
        await paintedTheme(page, theme);
        await shot(page, `acceptance-many-${shown.toLowerCase()}-${theme}`);
      }
    }
    // The keys reach the last of them, which was not drawn before.
    await widen(295);
    await panel.locator('[data-bot="bot-0"]').focus();
    await page.keyboard.press("End");
    await expect(panel.locator('[data-bot="bot-179"]')).toBeFocused();
    await page.keyboard.press("Home");
    await expect(panel.locator(":focus")).toHaveCount(1);
  }
  await quit();
});
