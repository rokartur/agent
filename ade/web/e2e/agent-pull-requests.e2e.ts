// FORGE-13 and CHAT-42: what an agent does with pull requests through Agent's own MCP server, against a fake gh and a
// bare repository to push to. The bridge the agent is given is the app itself, started as the agent would start it.
import { mkdirSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import { repository, session, SOON, trust, URL } from "./agent-bridge";
import { expect, invoke, seedIndex, seedSession, test } from "./app";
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

test("CHAT-42: full access runs the hooks without a card", async ({ launch }) => {
  const { app, page, call, pushed, ran } = await session(launch, "bypassPermissions");
  try {
    expect((await call("pull_request_create", OPEN)).structuredContent).toMatchObject({ number: 9, created: true });
    await expect(page.getByRole("group", { name: TITLE })).toHaveCount(0);
    expect([pushed(), ran()]).toEqual(["topic", true]);
  } finally {
    await app.quit();
  }
});

test("CHAT-42: Plan asks before the hooks too, and pushes nothing until Allow", async ({ launch }) => {
  const { app, page, call, calls, pushed, ran } = await session(launch, "plan");
  const card = page.getByRole("group", { name: TITLE });
  try {
    const waiting = call("pull_request_create", OPEN);
    await expect(card.locator("dd")).toHaveText(["topic", ".git/hooks/pre-push", /^audit\s*true$/], SOON);
    await expect(card.getByRole("button", { name: /always/i })).toHaveCount(0);
    expect([pushed(), ran(), calls().includes("pr create")]).toEqual(["", false, false]);
    await card.getByRole("button", { name: "Allow", exact: true }).click();
    expect((await waiting).structuredContent).toMatchObject({ number: 9, created: true });
    expect([pushed(), ran()]).toEqual(["topic", true]);
  } finally {
    await app.quit();
  }
});

test("CHAT-42: with no turn to ask in, the push runs no hook and the agent is told", async ({ launch }) => {
  const { app, page, call, pushed, ran } = await session(launch, "default");
  try {
    // The agent goes on by itself after its turn, as with a command in the background.
    const stop = page.getByRole("button", { name: "Stop", exact: true });
    await stop.click();
    await expect(stop).toHaveCount(0);
    const opened = await call("pull_request_create", OPEN);
    expect(opened.structuredContent).toMatchObject({ number: 9, created: true, headBranch: "topic" });
    expect(opened.structuredContent!.note).toContain("push hooks were not run");
    expect(JSON.stringify(opened.content)).toContain("push hooks were not run");
    await expect(page.getByRole("group", { name: TITLE })).toHaveCount(0);
    expect([pushed(), ran()]).toEqual(["topic", false]);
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

// An installed Codex calls the same tool; only the model is a script, so no account is used:
// ADE_REAL_CODEX=/opt/homebrew/bin/codex bun run e2e e2e/agent-pull-requests.e2e.ts
type Asked = { input: { type: string; output?: unknown }[]; tools?: { name?: string; tools?: { name: string }[] }[] };

async function model(tool: string, input: unknown) {
  const requests: Asked[] = [];
  const server = createServer((request, response) => {
    let body = "";
    request.on("data", (chunk) => (body += chunk));
    request.on("end", () => {
      if (request.method !== "POST" || !request.url?.endsWith("/responses"))
        return void response.writeHead(404).end("{}");
      const asked = JSON.parse(body) as Asked;
      requests.push(asked);
      const space = asked.tools?.find((each) => each.tools?.some(({ name }) => name === tool));
      const plain = asked.tools?.find((each) => each.name?.endsWith("__" + tool));
      const called = asked.input.some((item) => item.type === "function_call_output");
      const item =
        !called && (space || plain)
          ? {
              type: "function_call",
              id: "fc1",
              call_id: "c1",
              arguments: JSON.stringify(input),
              name: plain?.name ?? tool,
              namespace: space?.name,
            }
          : { type: "message", id: "m1", role: "assistant", content: [{ type: "output_text", text: "Done." }] };
      const usage = { input_tokens: 1, output_tokens: 1, total_tokens: 2 };
      response.writeHead(200, { "content-type": "text/event-stream" });
      for (const event of [
        { type: "response.created", response: { id: "r1" } },
        { type: "response.output_item.done", output_index: 0, item },
        { type: "response.completed", response: { id: "r1", usage } },
      ])
        response.write(`event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`);
      response.end();
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  return { requests, port: (server.address() as AddressInfo).port, close: () => server.close() };
}

test("FORGE-13: an installed Codex opens a pull request through Agent's server", async ({ launch }) => {
  const codex = process.env.ADE_REAL_CODEX;
  test.skip(!codex, "ADE_REAL_CODEX names no installed Codex.");
  const { home, bin, repo, pushed, ran } = repository();
  const fake = await model("pull_request_create", OPEN);
  mkdirSync(join(home, ".codex"));
  writeFileSync(
    join(home, ".codex", "config.toml"),
    `model = "fixture"
model_provider = "fixture"
[model_providers.fixture]
name = "Fixture"
base_url = "http://127.0.0.1:${fake.port}/v1"
wire_api = "responses"
[features]
plugins = false
`,
  );
  seedIndex(home, [{ id: "a", title: "A", updated: 1, cwd: repo, command: [codex!, "app-server"] }]);
  seedSession(home, "a", [{ seq: 0, at: 1, event: { type: "user", text: "Earlier", attachments: [] } }]);
  writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify({ trusted_projects: [repo] }));
  writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ promptSuggestionsEnabled: false }));
  const app = await launch(home, { PATH: `${bin}:${process.env.PATH}` });
  try {
    const { page } = app;
    const input = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
    await input.fill("Open a pull request");
    await input.press("Enter");
    // Codex asks about the tool by its own rules first; the push hooks are Agent's question.
    const own = page.getByRole("region", { name: "Question from the agent" });
    await expect(own).toContainText('run tool "pull_request_create"', { timeout: 40_000 });
    expect(pushed()).toBe("");
    await own.getByRole("button", { name: "Accept", exact: true }).click();
    const card = page.getByRole("group", { name: TITLE });
    await expect(card).toContainText(".git/hooks/pre-push", SOON);
    await card.getByRole("button", { name: "Allow", exact: true }).click();
    await expect
      .poll(() => JSON.stringify(fake.requests.at(-1)?.input.find(({ type }) => type === "function_call_output")), SOON)
      .toContain(URL);
    expect([pushed(), ran()]).toEqual(["topic", true]);
  } finally {
    await app.quit();
    fake.close();
  }
});
