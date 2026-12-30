// The acceptance of bots as one story (#707): an old Grok Bot conversation becomes a bot, that bot takes an issue over a
// worktree, a draft pull request, another bot's review and CI to one report, and nothing is merged. Then what may go
// wrong on the way: an import cut off and repeated, missing rights, a host out of reach, a cancelled order. What each
// row of `docs/bots-grok-comparison.md` rests on is named there.
import type { Page } from "@playwright/test";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, seedIndex, test } from "./app";
import { answer, botsHome, forge, FORGE, NOW, panelOf, repo, showBots, view } from "./bots";

const tool = (name: string, input: unknown) => `%%${name} ${JSON.stringify(input)}`;
const change = (page: Page, body: unknown) =>
  invoke(page, "bots_change", { change: body }) as Promise<{ made: string }>;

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
