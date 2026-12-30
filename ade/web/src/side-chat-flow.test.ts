// The steps of a fork and of a side chat against a stand-in for the window: the order of the commands, what the
// user is asked, and what is left behind when a step fails (CMD-06, CHAT-66, CHAT-69, CHAT-70).
import { describe, expect, it } from "vitest";
import type { Branch, BranchSetup, ForkPlan, Inherited } from "./side-chat-bindings";
import { forkFlow, sideChatFlow, type Desk, type Notice } from "./side-chat-flow";
import { TEXT } from "./side-chat-model";

const ROWS = [
  { kind: "user", id: 0, text: "first" },
  { kind: "text", id: 1, text: "one" },
  { kind: "user", id: 2, text: "second" },
  { kind: "text", id: 3, text: "two" },
];

const branch = (over: Partial<Branch> = {}): Branch => ({
  id: "made",
  kind: "side",
  source: "s",
  title: "Side chat",
  cwd: "/repo",
  worktree: false,
  turns: 2,
  served: false,
  note: "",
  ...over,
});

type Script = {
  plan?: ForkPlan;
  /** The store's answer about the fork's folder, when it is not `plan`: a refusal. */
  forkPlan?: () => Promise<ForkPlan>;
  fork?: (args: Parameters<Desk["fork"]>[0]) => Promise<Branch>;
  sideChat?: (source: string, id: string, quote: string | null) => Promise<Branch>;
  inherit?: () => Promise<Inherited>;
  send?: () => Promise<unknown>;
  keep?: () => Promise<unknown>;
  approve?: (setup: BranchSetup) => Promise<string | null | undefined>;
};

/** A window that writes down what it was asked, in order. */
function desk(script: Script = {}) {
  const calls: unknown[][] = [];
  const notices: Notice[] = [];
  let ids = 0;
  const made: Desk = {
    forkPlan: async (id) => {
      calls.push(["plan", id]);
      if (script.forkPlan) return script.forkPlan();
      return script.plan ?? { worktree: true, base: "abc", setup: null, note: "" };
    },
    fork: async (args) => {
      calls.push(["fork", args]);
      return script.fork
        ? script.fork(args)
        : branch({ id: args.id, kind: "fork", title: "Source fork", worktree: true });
    },
    sideChat: async (source, id, quote) => {
      calls.push(["side", source, id, quote]);
      return script.sideChat ? script.sideChat(source, id, quote) : branch({ id });
    },
    inherit: async (id) => {
      calls.push(["inherit", id]);
      return script.inherit ? script.inherit() : { set: ["Model"], left: [] };
    },
    send: async (id, text, attachments) => {
      calls.push(["send", id, text, attachments]);
      return script.send?.();
    },
    keep: async (id, text, attachments) => {
      calls.push(["keep", id, text, attachments]);
      return script.keep?.();
    },
    approve: async (setup) => {
      calls.push(["approve", setup.file]);
      return script.approve ? script.approve(setup) : setup.script;
    },
    open: (id, target) => void calls.push(["open", id, target]),
    notify: (notice) => void notices.push(notice),
    changed: (source) => void calls.push(["changed", source]),
    newId: () => `b-${++ids}`,
  };
  return { desk: made, calls, notices, names: () => calls.map((call) => call[0]) };
}

describe("a fork from a reply (CHAT-69, CMD-06)", () => {
  const setup = { script: "bun install", file: "agent.json" };
  const plan = { worktree: true, base: "abc", setup, note: "" };

  it("shows a setup script first and passes on exactly the text that was approved", async () => {
    const win = desk({ plan });
    await forkFlow(win.desk, { source: "s", rows: ROWS, turns: 2, summary: false });
    expect(win.names().slice(0, 3)).toEqual(["plan", "approve", "fork"]);
    expect(win.calls[2][1]).toMatchObject({ consent: "bun install", expected: "second" });
  });
});

describe("a side chat (CHAT-66, CHAT-70)", () => {
  it("keeps a question that could not be sent in the side chat's draft", async () => {
    const win = desk({ send: async () => Promise.reject("A turn is running. Your draft is unchanged.") });
    await (
      await sideChatFlow(win.desk, { source: "s", question: "why?", target: "panel" })
    ).settled;
    expect(win.calls.at(-1)).toEqual(["keep", "b-1", "why?", []]);
    expect(win.notices).toEqual([
      {
        type: "error",
        title: TEXT.sendFailed,
        description: "A turn is running. Your draft is unchanged. Your question is in the side chat's draft.",
      },
    ]);
    const lost = desk({ send: async () => Promise.reject("No agent."), keep: async () => Promise.reject("full") });
    await (
      await sideChatFlow(lost.desk, { source: "s", question: "why?", target: "panel" })
    ).settled;
    expect(lost.notices[0].description).toBe("No agent. Your question was: why?");
  });
});
