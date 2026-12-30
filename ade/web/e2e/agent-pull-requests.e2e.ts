// FORGE-13 and CHAT-42: what an agent does with pull requests through Agent's own MCP server, against a fake gh and a
// bare repository to push to. The bridge the agent is given is the app itself, started as the agent would start it.
import { repository, session, SOON, trust, URL } from "./agent-bridge";
import { expect, invoke, test } from "./app";
import { chat, openSource, replies, submit } from "./serve-command-fixture";
import { test as serveTest } from "./serve-fixture";

const TITLE = "Run this repository's push hooks?";

const OPEN = { title: "Add API", body: "Why" };

test("CHAT-42 FORGE-13: an agent's push waits on a card that names the hooks, and pushes only after Allow", async ({
  launch,
}) => {
  const { app, page, start, request, call, calls, pushed, ran } = await session(launch, "default");
  const card = page.getByRole("group", { name: TITLE });
  try {
    const { tools } = (await request("tools/list", {})) as { tools: { name: string }[] };
    expect(tools.map(({ name }) => name)).toEqual(
      expect.arrayContaining(["pull_request_create", "pull_request_read", "pull_request_merge", "ci_logs", "ci_rerun"]),
    );

    const declined = call("pull_request_create", OPEN);
    const details = card.locator("[data-approval-detail='push-hooks']");
    await expect(details.locator("dt")).toHaveText(["Branch", "Hook file", "Configured hook"], SOON);
    await expect(details.locator("dd")).toHaveText(["topic", ".git/hooks/pre-push", /^audit\s*true$/]);
    await expect(card.getByRole("button", { name: /always/i })).toHaveCount(0);
    expect(calls()).not.toContain("pr create");
    await card.getByRole("button", { name: "Deny", exact: true }).click();
    const refusal = await declined;
    expect(refusal.isError).toBe(true);
    expect(refusal.content[0]!.text).toMatch(/declined/i);
    await expect(card).toHaveCount(0);
    expect([pushed(), ran(), calls().includes("pr create")]).toEqual(["", false, false]);

    // Stop takes the question along: nothing is pushed, and the tool does not say the person declined.
    const stopped = call("pull_request_create", OPEN);
    await expect(card).toBeVisible(SOON);
    await page.getByRole("button", { name: "Stop", exact: true }).click();
    const cancelled = await stopped;
    expect(cancelled.isError).toBe(true);
    expect(cancelled.content[0]!.text).not.toMatch(/declined/i);
    await expect(card).toHaveCount(0);
    expect([pushed(), ran()]).toEqual(["", false]);

    start();
    await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeVisible(SOON);
    const allowed = call("pull_request_create", OPEN);
    await card.getByRole("button", { name: "Allow", exact: true }).click(SOON);
    expect((await allowed).structuredContent).toMatchObject({
      number: 9,
      url: URL,
      created: true,
      headBranch: "topic",
    });
    expect([pushed(), ran()]).toEqual(["topic", true]);
    expect(await invoke(page, "forge_links", { id: "a" })).toEqual([
      expect.objectContaining({ kind: "pr", number: 9 }),
    ]);

    // Another thread and another repository stay out of reach, and a merge names the commit that was read.
    expect((await call("pull_request_read", { number: 9 })).structuredContent).toMatchObject({
      headSha: "oid9",
      checks: { failed: ["test"] },
    });
    for (const input of [
      { number: 9, threadId: "other" },
      { number: 9, repository: "me/other" },
    ])
      expect((await call("pull_request_read", input)).isError).toBe(true);
    const moved = await call("pull_request_merge", { number: 9, expectedHeadSha: "older" });
    expect(moved.content[0]!.text).toContain("Nothing was merged.");
    expect(calls()).not.toContain("pr merge");
    expect((await call("pull_request_merge", { number: 9, expectedHeadSha: "oid9" })).isError).toBeFalsy();
    expect(calls()).toContain("--match-head-commit=oid9");
  } finally {
    await app.quit();
  }
});

serveTest("CHAT-42: an Agent session has the tools, and its push waits on the same card", async ({ shared }) => {
  const { pushed, ran, calls } = repository(shared.home, "project");
  trust(shared.home, shared.cwd);
  const { page, server } = await openSource(shared);
  const { model } = shared;
  model.replies.push(
    { tool: { id: "open-pr", name: "mcp__ade-pull-requests__pull_request_create", input: OPEN } },
    { text: "Opened it." },
  );
  await submit(page, "Open a pull request.");
  // Agent asks about the tool by its own mode first; the push hooks are the app's question.
  const own = chat(page).getByRole("button", { name: "Allow once", exact: true });
  await expect(own).toBeVisible(SOON);
  expect(model.requests.at(-1)!.tools).toContainEqual(
    expect.objectContaining({ name: "mcp__ade-pull-requests__pull_request_create" }),
  );
  await own.click();
  const card = page.getByRole("group", { name: TITLE });
  await expect(card.locator("dd")).toHaveText(["topic", ".git/hooks/pre-push", /^audit\s*true$/], SOON);
  expect([pushed(), ran(), calls().includes("pr create")]).toEqual(["", false, false]);
  await card.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(replies(page).last()).toContainText("Opened it.", SOON);
  expect([pushed(), ran()]).toEqual(["topic", true]);
  expect(JSON.stringify(server.history())).toContain(URL);
});
