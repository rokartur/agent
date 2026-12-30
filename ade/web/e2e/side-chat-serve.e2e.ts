// CMD-06, CHAT-69 and CHAT-70 on a session server. The server holds the conversation, so the copy is its own
// `/clone`, cut back with its `rewind` and moved with its `/worktree`; the window only marks which session the copy
// is of. An unsaved `--no-session` conversation is copied nowhere.
// Real CLI, real workspace and real permission checks; only the HTTP model is scripted (`serve-fixture.ts`).
// The same rules on a local agent are in `side-chat.e2e.ts`.
import type { Page } from "@playwright/test";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import type { Branch, BranchOptions, ForkArguments } from "../src/side-chat-bindings";
import { invoke, readIndex } from "./app";
import { openSource, original, prompts, replies } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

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
/** The window's session records, by id. */
const sessions = (home: string) => [
  ...new Set(
    readIndex(home)
      .filter((record) => record.kind === undefined)
      .map((record) => String(record.id)),
  ),
];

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
