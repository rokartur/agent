// The steps of a fork and of a side chat against a stand-in for the window: the order of the commands, what the
// user is asked, and what is left behind when a step fails (CMD-06, CHAT-66, CHAT-69, CHAT-70).
import { describe, expect, it } from "vitest";
import type { Branch, BranchSetup, ForkPlan, Inherited } from "./side-chat-bindings";
import { forkFlow, sideAsk, sideChatFlow, type Desk, type Notice } from "./side-chat-flow";
import { TEXT, WHOLE } from "./side-chat-model";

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

/** Lets every step that is ready run. */
const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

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
  it("keeps the prompts up to the reply and names the last one the page shows", async () => {
    const win = desk();
    const started = await forkFlow(win.desk, { source: "s", rows: ROWS, turns: 1, summary: false });
    await started?.settled;
    expect(win.calls).toEqual([
      ["plan", "s"],
      ["fork", { source: "s", id: "b-1", turns: 1, expected: "first", summary: false, quote: null, consent: null }],
      ["changed", "s"],
      ["open", "b-1", "main"],
      ["inherit", "b-1"],
    ]);
    expect(win.notices).toEqual([]);
  });

  it("forks the whole thread without a position to check", async () => {
    const win = desk();
    await forkFlow(win.desk, { source: "s", rows: ROWS, turns: WHOLE, summary: true });
    expect(win.calls[1]).toEqual([
      "fork",
      { source: "s", id: "b-1", turns: WHOLE, expected: null, summary: true, quote: null, consent: null },
    ]);
  });

  const setup = { script: "bun install", file: "agent.json" };
  const plan = { worktree: true, base: "abc", setup, note: "" };

  it("shows a setup script first and passes on exactly the text that was approved", async () => {
    const win = desk({ plan });
    await forkFlow(win.desk, { source: "s", rows: ROWS, turns: 2, summary: false });
    expect(win.names().slice(0, 3)).toEqual(["plan", "approve", "fork"]);
    expect(win.calls[2][1]).toMatchObject({ consent: "bun install", expected: "second" });
  });

  it("makes the worktree without the script when the user skips it", async () => {
    const win = desk({ plan, approve: async () => null });
    await forkFlow(win.desk, { source: "s", rows: ROWS, turns: 2, summary: false });
    expect(win.calls[2][1]).toMatchObject({ consent: null });
  });

  it("makes nothing when the user stops at the script", async () => {
    const win = desk({ plan, approve: async () => undefined });
    expect(await forkFlow(win.desk, { source: "s", rows: ROWS, turns: 2, summary: false })).toBeNull();
    expect(win.names()).toEqual(["plan", "approve"]);
  });

  it("opens nothing when the fork is refused, says why to the caller, and has the reasons read again", async () => {
    const win = desk({ fork: async () => Promise.reject("Wait for the current turn to finish, then fork again.") });
    await expect(forkFlow(win.desk, { source: "s", rows: ROWS, turns: 1, summary: false })).rejects.toBe(
      "Wait for the current turn to finish, then fork again.",
    );
    // The thread offered a fork the store does not allow: what it went by is read again, and nothing opens.
    expect(win.calls.slice(1).map((call) => call[0])).toEqual(["fork", "changed"]);
    expect(win.calls.at(-1)).toEqual(["changed", "s"]);
    expect(win.notices).toEqual([]);
  });

  it("asks nothing and makes nothing when the store refuses to say where the fork would work", async () => {
    const win = desk({ forkPlan: async () => Promise.reject("The source session was closed.") });
    await expect(forkFlow(win.desk, { source: "s", rows: ROWS, turns: 1, summary: false })).rejects.toBe(
      "The source session was closed.",
    );
    expect(win.calls).toEqual([
      ["plan", "s"],
      ["changed", "s"],
    ]);
  });

  it("tells what the fork could not do like its source, and stays quiet when its worktree is not ready", async () => {
    const note = "The fork starts from the last commit. Uncommitted changes stay in the original folder.";
    const win = desk({
      fork: async (args) => branch({ id: args.id, kind: "fork", title: "Source fork", note }),
      inherit: async () => ({ set: [], left: ["Model"] }),
    });
    await (
      await forkFlow(win.desk, { source: "s", rows: ROWS, turns: 1, summary: false })
    )?.settled;
    expect(win.notices).toEqual([
      { type: "info", title: "Source fork", description: note },
      {
        type: "info",
        title: "Source fork",
        description: "The fork kept its own Model: the agent did not offer the original's.",
      },
    ]);
    const failing = desk({ inherit: async () => Promise.reject("Setup failed.") });
    await (
      await forkFlow(failing.desk, { source: "s", rows: ROWS, turns: 1, summary: false })
    )?.settled;
    expect(failing.notices).toEqual([]);
  });

  it("leaves a session server's copy with the pickers the server gave it", async () => {
    const win = desk({ fork: async (args) => branch({ id: `${args.id}-on-server`, kind: "fork", served: true }) });
    await (
      await forkFlow(win.desk, { source: "s", rows: ROWS, turns: 1, summary: false })
    )?.settled;
    // The server names its own copy: that one opens, not the id that was asked for.
    expect(win.calls.slice(2)).toEqual([
      ["changed", "s"],
      ["open", "b-1-on-server", "main"],
    ]);
  });
});

describe("a side chat (CHAT-66, CHAT-70)", () => {
  it("opens with the quote as its draft and sends nothing", async () => {
    const win = desk();
    const started = await sideChatFlow(win.desk, { source: "s", quote: "two\nlines", target: "panel" });
    await started.settled;
    expect(win.calls).toEqual([
      ["side", "s", "b-1", "> two\n> lines\n\n"],
      ["changed", "s"],
      ["open", "b-1", "panel"],
      ["inherit", "b-1"],
    ]);
  });

  it("sends the question of /btw once the pickers are set, and resolves before the answer", async () => {
    let pickers: (inherited: Inherited) => void = () => {};
    let answer = () => {};
    const win = desk({
      inherit: () => new Promise<Inherited>((resolve) => (pickers = resolve)),
      send: () => new Promise<void>((resolve) => (answer = resolve)),
    });
    const started = await sideChatFlow(win.desk, {
      source: "s",
      question: " why two? ",
      attachments: ["/blobs/a.png"],
      target: "main",
    });
    // The side chat exists and is open while its agent is still starting: nothing was sent yet.
    expect(win.names()).toEqual(["side", "changed", "open", "inherit"]);
    pickers({ set: ["Model"], left: [] });
    await tick();
    expect(win.calls.at(-1)).toEqual(["send", "b-1", "why two?", ["/blobs/a.png"]]);
    answer();
    await started.settled;
    expect(win.notices).toEqual([]);
  });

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

  it("sends the question even when the pickers could not be set, and says so", async () => {
    const win = desk({ inherit: async () => Promise.reject("The agent did not start.") });
    await (
      await sideChatFlow(win.desk, { source: "s", question: "why?", target: "panel" })
    ).settled;
    expect(win.names()).toEqual(["side", "changed", "open", "inherit", "send"]);
    expect(win.notices).toEqual([{ type: "error", title: TEXT.modeFailed, description: "The agent did not start." }]);
  });

  it("makes and opens nothing when the side chat is refused, and has the reasons read again", async () => {
    const win = desk({ sideChat: async () => Promise.reject(new Error("Side chats cannot start side chats.")) });
    await expect(sideChatFlow(win.desk, { source: "s", question: "why?", target: "panel" })).rejects.toThrow(
      "Side chats cannot start side chats.",
    );
    // Nothing was sent, kept or opened; the offer that was refused is read again.
    expect(win.names()).toEqual(["side", "changed"]);
    expect(win.calls.at(-1)).toEqual(["changed", "s"]);
    expect(win.notices).toEqual([]);
  });
});

describe("/btw and /side (CHAT-70)", () => {
  it("reads the question, and an empty one for the bare command", () => {
    expect(sideAsk("/btw why two?", false)).toBe("why two?");
    expect(sideAsk("/side", false)).toBe("");
    expect(sideAsk("/side  look\nhere ", true)).toBe("look\nhere");
  });

  it("leaves a session server's /btw to the server, and any other text to the thread", () => {
    expect(sideAsk("/btw why two?", true)).toBeNull();
    expect(sideAsk("/btwx", false)).toBeNull();
    expect(sideAsk(" /btw escaped", false)).toBeNull();
    expect(sideAsk("tell me /side", false)).toBeNull();
  });
});
