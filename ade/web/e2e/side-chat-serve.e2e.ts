// CMD-06, CHAT-69 and CHAT-70 on a session server. The server holds the conversation, so the copy is its own
// `/clone`, cut back with its `rewind` and moved with its `/worktree`; the window only marks which session the copy
// is of. An unsaved `--no-session` conversation is copied nowhere.
// Real CLI, real workspace and real permission checks; only the HTTP model is scripted (`serve-fixture.ts`).
// The same rules on a local agent are in `side-chat.e2e.ts`.
import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import type { Branch, BranchOptions, ForkArguments, ForkPlan, Mention, Relations } from "../src/side-chat-bindings";
import { invoke, readIndex } from "./app";
import { openSource, original, prompts, replies } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";

const NO_SUMMARY = "This agent cannot write a summary. Fork with the full history instead.";
const PLAN =
  "The session server copies the conversation and moves the fork to a worktree of its own, on the computer it runs on.";
const PRIVATE =
  "This session is private: no transcript is written, so there is nothing to copy. Ask a side question with /btw instead.";
/** `u32::MAX`: the whole conversation, with no position to check. */
const WHOLE = 4_294_967_295;

const call = <T>(page: Page, command: string, args: Record<string, unknown> = {}) =>
  invoke(page, command, args) as Promise<T>;
const fork = (page: Page, request: Partial<ForkArguments> & { source: string }) =>
  call<Branch>(page, "branch_fork", {
    request: { id: "asked", turns: WHOLE, expected: null, summary: false, quote: null, consent: null, ...request },
  });
const ask = (page: Page, id: string, text: string) => call<string>(page, "send_prompt", { id, text, attachments: [] });
const latest = (home: string, id: string) => readIndex(home).findLast((record) => record.id === id);
const windowLog = (home: string, id: string) => join(home, ".agents", "app", "sessions", `${id}.log`);
/** The messages of a session the server saved, as `serve-fixture.ts` reads those of the server it attached to. */
const saved = (home: string, session: string) =>
  readFileSync(join(home, ".agents", "sessions", `${session}.jsonl`), "utf8")
    .trimEnd()
    .split("\n")
    .map((line) => JSON.parse(line) as { type: string; message?: unknown })
    .filter((record) => record.type === "message")
    .map((record) => record.message);
/** The window's session records, by id. */
const sessions = (home: string) => [
  ...new Set(
    readIndex(home)
      .filter((record) => record.kind === undefined)
      .map((record) => String(record.id)),
  ),
];

// sandbox() created this repository and supplied a private Git configuration and an isolated HOME.
function repository({ cwd, env }: Shared) {
  const git = (...args: string[]) => execFileSync("git", args, { cwd, env, encoding: "utf8" }).trim();
  writeFileSync(join(cwd, "tracked.txt"), "Initial contents.\n");
  git("add", "--", "tracked.txt");
  git("-c", "user.name=Agent example", "-c", "user.email=example@invalid.test", "commit", "-qm", "Initial fixture");
  return git;
}

test("a session server copies the conversation for a side chat, and the source stays as it was", async ({ shared }) => {
  const { home, model } = shared;
  // A project without Git: the last step below is a fork the server has no worktree for.
  renameSync(join(shared.cwd, ".git"), join(home, "fixture-git"));
  const { page, id, server } = await openSource(shared);
  const before = server.history();
  const known = sessions(home);
  expect(known).toContain(id);
  await expect
    .poll(() => call<BranchOptions>(page, "branch_options", { id, started: true }))
    .toEqual({ kind: null, source: "", fork: "", side_chat: "", summary: NO_SUMMARY, served: true });
  expect(await call<ForkPlan>(page, "branch_fork_plan", { id })).toEqual({
    worktree: true,
    base: "",
    setup: null,
    note: PLAN,
  });
  // A session server writes no summary for a fork: nothing is copied for one.
  await expect(fork(page, { source: id, summary: true })).rejects.toThrow(NO_SUMMARY);
  expect(sessions(home)).toEqual(known);

  const quote = "> Original answer.\n\n";
  const side = await call<Branch>(page, "branch_side_chat", { source: id, id: "asked", quote });
  expect(side).toMatchObject({ kind: "side", source: id, served: true, worktree: false, turns: 1, note: "" });
  // The server names its own copy: the id that was asked for is not used.
  expect([id, "asked"]).not.toContain(side.id);
  // The copy is a saved session of the server's; a server starts for it when the window first talks to it.
  const copy = String(latest(home, side.id)?.agent_session ?? "");
  expect(copy).toMatch(/^[a-z0-9-]+$/);
  expect(copy).not.toBe(server.session);
  expect(latest(home, side.id)).toMatchObject({
    agent_session: copy,
    forked_from: id,
    side: true,
    title: "Side chat",
    draft: quote,
    branch: { records: 0, turns: 1, draft: quote },
  });
  // The window wrote nothing of the conversation, and nothing was asked of the model for the copy.
  expect(existsSync(windowLog(home, side.id))).toBe(false);
  expect(JSON.stringify(saved(home, copy))).toContain(original);
  expect(server.history()).toEqual(before);
  expect(model.requests).toHaveLength(1);

  // A question in the side chat is answered there, with the conversation it was opened from.
  model.replies.push({ text: "Side answer." });
  expect(await ask(page, side.id, "Only the side chat.")).toBe("end_turn");
  expect(model.requests).toHaveLength(2);
  const context = JSON.stringify(model.requests[1]!.messages);
  expect(context).toContain(original);
  expect(context).toContain("Only the side chat.");
  expect(server.history()).toEqual(before);
  expect(existsSync(windowLog(home, side.id))).toBe(false);

  // "Add to chat": the source's next message names the side chat, and the server's model gets its conversation.
  const mention = await call<Mention>(page, "branch_mention", { id: side.id });
  expect(mention).toMatchObject({ parent: id, link: `ade://session/${side.id}` });
  expect((await call<Relations>(page, "branch_relations", { id })).side_chats).toMatchObject([
    { id: side.id, kind: "side", used: true, prompted: true, missing: false },
  ]);
  expect((await call<Relations>(page, "branch_relations", { id: side.id })).context).toMatchObject({
    id,
    kind: "side",
    missing: false,
  });
  model.replies.push({ text: "Source answer." });
  expect(await ask(page, id, `Use what we found ${mention.link}`)).toBe("end_turn");
  expect(model.requests).toHaveLength(3);
  const told = JSON.stringify(model.requests[2]!.messages);
  expect(told).toContain("Only the side chat.");
  expect(told).toContain("Side answer.");
  // The thread shows the message as it was written, without what was handed over with it.
  await expect(prompts(page)).toHaveText([/Keep the original conversation\./, /Use what we found/]);
  await expect(prompts(page).last()).not.toContainText("Only the side chat.");
  await expect(replies(page)).toHaveText([/Original answer\./, /Source answer\./]);

  // Without Git the server cannot give the fork a worktree: it works beside its source and says why.
  const forked = await fork(page, { source: id });
  expect(forked).toMatchObject({ kind: "fork", source: id, served: true, worktree: false, turns: 2 });
  expect(forked.note).toContain("The fork works in its source's folder");
  expect(latest(home, forked.id)).toMatchObject({ forked_from: id, branch: { records: 0, turns: 2, draft: "" } });
  expect(latest(home, forked.id)?.side ?? false).toBe(false);
  expect(existsSync(windowLog(home, forked.id))).toBe(false);
});

test("a session server's fork is its copy cut at the reply, in a worktree of its own", async ({ shared }) => {
  const git = repository(shared);
  const { home, model, cwd } = shared;
  const { page, id, server } = await openSource(shared);
  model.replies.push({ text: "Second answer." });
  expect(await ask(page, id, "A second question.")).toBe("end_turn");
  await expect(prompts(page)).toHaveText([/Keep the original conversation\./, /A second question\./]);
  const before = server.history();
  const known = sessions(home);

  // The page chose a reply in rows older than the conversation: the server is not asked for a copy.
  await expect(fork(page, { source: id, turns: 1, expected: "A second question." })).rejects.toThrow(
    "The conversation changed. Select the reply again.",
  );
  expect(sessions(home)).toEqual(known);

  const made = await fork(page, { source: id, turns: 1, expected: original });
  expect(made).toMatchObject({ kind: "fork", source: id, served: true, worktree: true, turns: 1, note: "" });
  expect([id, "asked"]).not.toContain(made.id);
  const checkout = `${cwd}-fork-${made.id}`;
  await expect.poll(() => latest(home, made.id)?.cwd).toBe(checkout);
  expect(latest(home, made.id)).toMatchObject({ forked_from: id, branch: { records: 0, turns: 1, draft: "" } });
  expect(latest(home, made.id)?.side ?? false).toBe(false);
  expect(git("-C", checkout, "branch", "--show-current")).toBe(`fork-${made.id}`);
  expect(readFileSync(join(checkout, "tracked.txt"), "utf8")).toBe("Initial contents.\n");
  expect(existsSync(windowLog(home, made.id))).toBe(false);

  // What came after the reply does not reach the fork, and what the fork says does not reach its source.
  model.replies.push({ text: "Fork answer." });
  expect(await ask(page, made.id, "Only the fork.")).toBe("end_turn");
  const context = JSON.stringify(model.requests.at(-1)!.messages);
  expect(context).toContain(original);
  expect(context).toContain("Original answer.");
  expect(context).toContain("Only the fork.");
  expect(context).not.toContain("A second question.");
  expect(context).not.toContain("Second answer.");
  expect(server.history()).toEqual(before);
  expect(latest(home, id)?.cwd).toBe(cwd);
  expect(git("branch", "--show-current")).not.toBe(`fork-${made.id}`);
});

test("an unsaved --no-session conversation is copied nowhere", async ({ shared }) => {
  const { home, model } = shared;
  const { page, id } = await openSource(shared, { noSession: true });
  expect(await call<BranchOptions>(page, "branch_options", { id, started: true })).toMatchObject({
    fork: PRIVATE,
    side_chat: PRIVATE,
    summary: PRIVATE,
  });
  const servers = () => readdirSync(join(home, ".agents", "serve")).filter((file) => file.endsWith(".sock"));
  const running = servers();
  const known = sessions(home);

  await expect(fork(page, { source: id })).rejects.toThrow(PRIVATE);
  await expect(fork(page, { source: id, turns: 1, expected: original })).rejects.toThrow(PRIVATE);
  await expect(
    call(page, "branch_side_chat", { source: id, id: "asked", quote: "> Original answer.\n\n" }),
  ).rejects.toThrow(PRIVATE);

  // No copy on the server, no session in the window, and the conversation in no file of this home.
  expect(servers()).toEqual(running);
  expect(sessions(home)).toEqual(known);
  const root = join(home, ".agents");
  const inspect = (directory: string) => {
    for (const entry of readdirSync(directory, { withFileTypes: true })) {
      const path = join(directory, entry.name);
      if (entry.isDirectory()) inspect(path);
      if (!entry.isFile()) continue;
      const bytes = readFileSync(path);
      // The file's name only: never print what a private file holds.
      expect(
        [original, "Original answer."].some((text) => bytes.includes(text)),
        `The private conversation in ${relative(root, path)}`,
      ).toBe(false);
    }
  };
  inspect(root);
  const saved = join(root, "sessions");
  expect(existsSync(saved) ? readdirSync(saved).filter((file) => file.endsWith(".jsonl")) : []).toEqual([]);
  // The conversation goes on where it was.
  await expect(prompts(page)).toHaveText([/Keep the original conversation\./]);
  await expect(replies(page)).toHaveText([/Original answer\./]);
  expect(model.requests).toHaveLength(1);
});
