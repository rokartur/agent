// The move of a thread to another computer, as the window drives it: what it reads from the session's answers and
// which `/move` commands it sends in which order. The session is a script here; e2e/environment-handoff.e2e.ts
// drives the real CLI. Expected results: plans/ade-t3-evidence/handoff-window.md (E-, B- and S- rows).
import { describe, expect, test } from "vitest";
import {
  NOTHING_CHANGED,
  PATH_PROBLEM,
  confirmationOf,
  destinationOf,
  dialogHeader,
  handoffFlow,
  handoffSendBlock,
  initialStep,
  modeLabel,
  moveTargets,
  projectProblem,
  resumeCommand,
  transferState,
  type FlowProps,
  type HandoffOptions,
  type HandoffReply,
  type HandoffStep,
} from "./environment-handoff-model";

type Answer = HandoffReply | string | Error | Promise<HandoffReply>;

/** A session that answers each command from `script` (a string or an Error is a refusal) and records every call. */
function session(script: Record<string, Answer | ((handoff?: HandoffOptions) => Answer)>) {
  const calls: [string, HandoffOptions | undefined][] = [];
  const control = async (text: string, handoff?: HandoffOptions) => {
    calls.push([text, handoff]);
    const entry = script[text];
    const answer = typeof entry === "function" ? entry(handoff) : entry;
    if (answer === undefined) throw new Error(`The script has no answer to ${text}`);
    if (typeof answer === "string" || answer instanceof Error) throw answer;
    return answer;
  };
  return { control, calls };
}

/** A reply the test releases when it wants, to look at the step while the call is out. */
function later() {
  let release: (reply: HandoffReply) => void = () => {};
  let refuse: (error: unknown) => void = () => {};
  const promise = new Promise<HandoffReply>((resolve, reject) => {
    release = resolve;
    refuse = reject;
  });
  return { promise, release, refuse };
}

function drive(props: Partial<FlowProps> & Pick<FlowProps, "control">) {
  const steps: HandoffStep[] = [];
  const flow = handoffFlow({ scratch: false, capable: true, owner: true, surface: "dialog", ...props }, (step) =>
    steps.push(step),
  );
  return { flow, steps, now: () => flow.step() };
}

const LIST: HandoffReply = {
  text: "Choose the destination computer.",
  choices: [
    { label: "studio", command: "/move studio" },
    { label: "mini", command: "/move mini" },
  ],
};
const QUESTION =
  "Move the conversation and the Git checkout and uncommitted changes on studio? This copy will remain here as read-only. Private credentials and ignored files must stay here.";
const ask = (label = "Move thread", ticket = "7"): HandoffReply => ({
  text: QUESTION,
  choices: [
    { label, command: `/move confirm ${ticket}` },
    { label: "Cancel", command: `/move cancel ${ticket}` },
  ],
});
const MOVED: HandoffReply = {
  text: "Moved the conversation to studio. This copy is now read-only.",
  moved: true,
  session: "a1b2c3d4",
  cwd: "/Users/me/.agents/app/worktrees/agent/a1b2c3d4",
  host: "studio",
  project: "/Users/me/agent",
  scratch: false,
};
const MISSING = "Project missing on studio. Choose Add project and move, or select an existing checkout.";
const PENDING =
  "Transfer pending on studio. Reconnect and use /move studio to check the receipt before continuing. Nothing will be sent again.";

describe("what the window reads from the session", () => {
  test("the computers are the `/move <name>` choices, in the session's order, once each", () => {
    expect(moveTargets(LIST)).toEqual(["studio", "mini"]);
    expect(
      moveTargets({
        text: "",
        choices: [
          { label: "studio", command: "/move studio" },
          { label: "studio", command: "/move studio" },
          { label: "Env", command: "/env" },
          { label: "confirm", command: "/move confirm 7" },
          { label: "local", command: "/move local" },
          { label: "auto", command: "/move auto" },
          { label: "normal", command: "/move normal" },
          { label: "-x", command: "/move -x" },
          { label: "a b", command: "/move a b" },
          { label: "x.example_1-2", command: "/move x.example_1-2" },
        ],
      }),
    ).toEqual(["studio", "x.example_1-2"]);
    expect(
      moveTargets({ text: "No other computer is available. Configure one with /env first.", choices: [] }),
    ).toEqual([]);
    expect(moveTargets({})).toEqual([]);
  });

  test("a confirmation is the server's question with its own confirm and cancel commands for one ticket", () => {
    expect(confirmationOf(ask())).toEqual({
      question: QUESTION,
      accept: { label: "Move thread", command: "/move confirm 7" },
      cancel: { label: "Cancel", command: "/move cancel 7" },
    });
    expect(confirmationOf(ask("Add project and move", "12"))?.accept).toEqual({
      label: "Add project and move",
      command: "/move confirm 12",
    });
    // Anything else is not a confirmation the window may answer.
    const mixed = (choices: { label: string; command: string }[]) => confirmationOf({ text: QUESTION, choices });
    expect(mixed([{ label: "Move thread", command: "/move confirm 7" }])).toBeNull();
    expect(
      mixed([
        { label: "Move thread", command: "/move confirm 7" },
        { label: "Cancel", command: "/move cancel 8" },
      ]),
    ).toBeNull();
    expect(
      mixed([
        { label: "Move thread", command: "/move confirm 7" },
        { label: "Cancel", command: "/move cancel 7" },
        { label: "Trust", command: "/trust" },
      ]),
    ).toBeNull();
    expect(
      mixed([
        { label: "Move thread", command: "/clear confirm 7" },
        { label: "Cancel", command: "/clear cancel 7" },
      ]),
    ).toBeNull();
    expect(confirmationOf(MOVED)).toBeNull();
  });

  test("a finished move names where the thread continues; anything less is not one", () => {
    expect(destinationOf(MOVED)).toEqual({
      host: "studio",
      session: "a1b2c3d4",
      cwd: "/Users/me/.agents/app/worktrees/agent/a1b2c3d4",
      project: "/Users/me/agent",
      scratch: false,
    });
    expect(
      destinationOf({ ...MOVED, detached: true, branches: ["t3code/moved/sa-1"], maxMode: "ask", scratch: null }),
    ).toEqual({
      host: "studio",
      session: "a1b2c3d4",
      cwd: "/Users/me/.agents/app/worktrees/agent/a1b2c3d4",
      project: "/Users/me/agent",
      scratch: false,
      detached: true,
      branches: ["t3code/moved/sa-1"],
      maxMode: "ask",
    });
    expect(destinationOf({ ...MOVED, moved: false })).toBeNull();
    expect(destinationOf({ ...MOVED, session: null })).toBeNull();
    expect(destinationOf({ ...MOVED, host: "" })).toBeNull();
    expect(
      destinationOf({ text: "The transfer did not complete. You can continue here or start a new move." }),
    ).toBeNull();
  });

  test("a project path is an absolute path on the other computer, without parent parts, controls or a URL", () => {
    for (const good of ["/Users/me/agent", "C:\\Users\\me\\agent", "D:/work/agent"])
      expect(projectProblem(good)).toBeNull();
    for (const bad of [
      "",
      "   ",
      "agent",
      "~/agent",
      "./agent",
      "/a/../b",
      "/srv/a/./b",
      "//host/project",
      "..",
      "/a/b\n",
      "/a\u0007b",
      "https://x.example/y",
    ])
      expect(projectProblem(bad)).toBe(PATH_PROBLEM);
    expect(PATH_PROBLEM).toBe("Select an absolute project path without credentials or parent components.");
  });

  test("permission modes read as the mode picker names them", () => {
    expect(["plan", "ask", "accept-edits", "auto", "full-access", "custom"].map(modeLabel)).toEqual([
      "Plan",
      "Ask",
      "Accept edits",
      "Auto",
      "Full access",
      "custom",
    ]);
  });

  test("the command that opens the moved thread from a terminal", () => {
    expect(resumeCommand(destinationOf(MOVED)!)).toBe("agent --on studio --resume a1b2c3d4");
  });

  test("the dialog says what moves: the code of a Git thread, the folder of a No project one", () => {
    expect(dialogHeader(false)).toEqual({
      title: "Continue on another machine",
      description:
        "The thread moves with its conversation and its code, including commits you have not pushed and uncommitted changes. This copy becomes read-only.",
    });
    expect(dialogHeader(true).description).toBe(
      "The thread moves with its conversation and its No project folder. This copy becomes read-only.",
    );
  });
});

describe("a thread's transfer state (S-01, B-01…B-05)", () => {
  const moved = destinationOf(MOVED)!;

  test("what the state is", () => {
    expect(transferState(undefined)).toBeNull();
    expect(transferState({})).toBeNull();
    expect(transferState({ moved: null, movePending: null, maxMode: null })).toBeNull();
    expect(transferState({ moved })).toEqual({ kind: "moved", destination: moved });
    expect(transferState({ movePending: "studio" })).toEqual({ kind: "pending", host: "studio" });
    // The CLI marks a receipt it cannot read with this word (move_thread::public_state).
    expect(transferState({ movePending: "unavailable" })).toEqual({ kind: "unreadable" });
    expect(transferState({ maxMode: "ask" })).toEqual({ kind: "limited", mode: "ask" });
    // A moved copy is read-only whatever else it carries.
    expect(transferState({ moved, maxMode: "ask" })).toEqual({ kind: "moved", destination: moved });
  });

  test("why the composer is closed", () => {
    expect(handoffSendBlock(undefined)).toBeNull();
    expect(handoffSendBlock({})).toBeNull();
    expect(handoffSendBlock({ maxMode: "ask" })).toBeNull();
    expect(handoffSendBlock({ moved })).toBe("Continues on studio");
    expect(handoffSendBlock({ movePending: "studio" })).toBe("Moving to studio");
    expect(handoffSendBlock({ movePending: "unavailable" })).toBe("Transfer state unreadable");
  });
});

describe("where the dialog starts (E-10, E-11)", () => {
  const props = (over: Partial<FlowProps> = {}): FlowProps => ({
    control: async () => ({}),
    scratch: false,
    capable: true,
    owner: true,
    surface: "dialog",
    ...over,
  });

  test("an ordinary thread asks the session for computers", () => {
    expect(initialStep(props())).toEqual({ kind: "listing" });
  });

  test("a window that does not control the session, or a server without safe moves, gets an explanation", () => {
    expect(initialStep(props({ owner: false }))).toEqual({ kind: "owner" });
    expect(initialStep(props({ capable: false }))).toEqual({ kind: "update" });
    expect(initialStep(props({ owner: false, capable: false }))).toEqual({ kind: "owner" });
  });

  test("a moved, pending, unreadable or limited thread opens on that state", () => {
    const moved = destinationOf(MOVED)!;
    expect(initialStep(props({ transfer: { moved } }))).toEqual({ kind: "continues", destination: moved });
    expect(initialStep(props({ transfer: { moved }, owner: false }))).toEqual({
      kind: "continues",
      destination: moved,
    });
    expect(initialStep(props({ transfer: { movePending: "studio" } }))).toEqual({
      kind: "pending",
      host: "studio",
      text: "",
    });
    expect(initialStep(props({ transfer: { movePending: "unavailable" } }))).toEqual({ kind: "unreadable" });
    expect(initialStep(props({ transfer: { maxMode: "auto" } }))).toEqual({ kind: "limited", mode: "auto" });
  });

  test("none of them calls the session", async () => {
    for (const over of [
      { owner: false },
      { capable: false },
      { transfer: { moved: destinationOf(MOVED)! } },
      { transfer: { movePending: "unavailable" } },
      { transfer: { maxMode: "ask" } },
    ] satisfies Partial<FlowProps>[]) {
      const { control, calls } = session({});
      const { flow } = drive({ control, ...over });
      await flow.start();
      await flow.move();
      await flow.accept();
      await flow.check();
      expect(calls).toEqual([]);
    }
  });
});

describe("moving a thread from the dialog", () => {
  test("E-01: one `/move` lists the computers and the first is chosen", async () => {
    const { control, calls } = session({ "/move": LIST });
    const { flow, steps } = drive({ control });
    expect(flow.step()).toEqual({ kind: "listing" });
    await flow.start();
    expect(calls).toEqual([["/move", {}]]);
    expect(steps.at(-1)).toEqual({
      kind: "pick",
      text: "Choose the destination computer.",
      targets: ["studio", "mini"],
      chosen: "studio",
    });
    flow.choose("mini");
    expect(flow.step()).toMatchObject({ kind: "pick", chosen: "mini" });
    // Only a listed computer can be chosen.
    flow.choose("elsewhere");
    expect(flow.step()).toMatchObject({ kind: "pick", chosen: "mini" });
  });

  test("E-02: no other computer leaves nothing to move to", async () => {
    const none = { text: "No other computer is available. Configure one with /env first.", choices: [] };
    const { control, calls } = session({ "/move": none });
    const { flow } = drive({ control });
    await flow.start();
    expect(flow.step()).toEqual({ kind: "pick", text: none.text, targets: [], chosen: null });
    await flow.move();
    expect(calls).toEqual([["/move", {}]]);
  });

  test("E-03: a Git thread asks to move its checkout, a No project thread its folder, then the owner decides", async () => {
    for (const [scratch, options] of [
      [false, {}],
      [true, { scratch: true }],
    ] as const) {
      const { control, calls } = session({ "/move": LIST, "/move studio": ask() });
      const { flow } = drive({ control, scratch });
      await flow.start();
      await flow.move();
      expect(calls).toEqual([
        ["/move", {}],
        ["/move studio", options],
      ]);
      expect(flow.step()).toEqual({
        kind: "confirm",
        host: "studio",
        normal: false,
        question: QUESTION,
        accept: { label: "Move thread", command: "/move confirm 7" },
        cancel: { label: "Cancel", command: "/move cancel 7" },
      });
    }
  });

  test("E-03: an answer without the server's confirmation is refused and nothing more is sent", async () => {
    const { control, calls } = session({
      "/move": LIST,
      "/move studio": { text: QUESTION, choices: [{ label: "Move thread", command: "/move confirm 7" }] },
    });
    const { flow } = drive({ control });
    await flow.start();
    await flow.move();
    expect(flow.step()).toMatchObject({ kind: "failed", host: "studio" });
    expect((flow.step() as { text: string }).text).toContain("without a confirmation");
    await flow.accept();
    expect(calls).toHaveLength(2);
  });

  test("E-04: the owner's confirmation sends the server's own command once, and the dialog waits for it", async () => {
    const reply = later();
    const { control, calls } = session({ "/move": LIST, "/move studio": ask(), "/move confirm 7": reply.promise });
    const { flow } = drive({ control });
    await flow.start();
    await flow.move();
    const first = flow.accept();
    const second = flow.accept();
    expect(flow.step()).toEqual({ kind: "moving", host: "studio", normal: false });
    expect(await flow.dismiss()).toBe(false);
    reply.release(MOVED);
    await Promise.all([first, second]);
    expect(calls).toEqual([
      ["/move", {}],
      ["/move studio", {}],
      ["/move confirm 7", {}],
    ]);
  });

  test("E-05: Cancel sends the server's cancel command; closing at the question does the same, once", async () => {
    const declined = session({
      "/move": LIST,
      "/move studio": ask(),
      "/move cancel 7": { text: "Kept the conversation here." },
    });
    const one = drive({ control: declined.control });
    await one.flow.start();
    await one.flow.move();
    await one.flow.decline();
    expect(one.flow.step()).toEqual({ kind: "closed" });
    expect(declined.calls.at(-1)).toEqual(["/move cancel 7", {}]);

    const dismissed = session({
      "/move": LIST,
      "/move studio": ask(),
      "/move cancel 7": { text: "Kept the conversation here." },
    });
    const two = drive({ control: dismissed.control });
    await two.flow.start();
    await two.flow.move();
    expect(await Promise.all([two.flow.dismiss(), two.flow.dismiss()])).toEqual([true, true]);
    expect(dismissed.calls.filter(([text]) => text.startsWith("/move cancel"))).toEqual([["/move cancel 7", {}]]);

    // A refused cancel (an expired ticket) still closes: nothing waits for the answer any more.
    const expired = session({ "/move": LIST, "/move studio": ask(), "/move cancel 7": "That confirmation expired." });
    const three = drive({ control: expired.control });
    await three.flow.start();
    await three.flow.move();
    await three.flow.decline();
    expect(three.flow.step()).toEqual({ kind: "closed" });
  });

  test("E-05a: closing while the question is prepared cancels the question when it arrives", async () => {
    const question = later();
    const { control, calls } = session({
      "/move": LIST,
      "/move studio": question.promise,
      "/move cancel 7": { text: "Kept the conversation here." },
    });
    const { flow } = drive({ control });
    await flow.start();
    const moving = flow.move();
    expect(flow.step()).toEqual({ kind: "asking", host: "studio", normal: false });
    expect(await flow.dismiss()).toBe(true);
    question.release(ask());
    await moving;
    expect(calls).toEqual([
      ["/move", {}],
      ["/move studio", {}],
      ["/move cancel 7", {}],
    ]);
    expect(flow.step()).toEqual({ kind: "closed" });
    await flow.accept();
    expect(calls).toHaveLength(3);
  });

  test("E-05: closing before a move was asked sends nothing", async () => {
    const { control, calls } = session({ "/move": LIST });
    const { flow } = drive({ control });
    await flow.start();
    expect(await flow.dismiss()).toBe(true);
    expect(calls).toEqual([["/move", {}]]);
  });

  test("E-06: a finished move shows where the thread continues", async () => {
    const reply = { ...MOVED, detached: true, branches: ["t3code/moved/sa-1"], maxMode: "ask" };
    const { control } = session({ "/move": LIST, "/move studio": ask(), "/move confirm 7": reply });
    const { flow } = drive({ control });
    await flow.start();
    await flow.move();
    await flow.accept();
    expect(flow.step()).toEqual({ kind: "moved", text: MOVED.text, destination: destinationOf(reply) });
  });

  test("E-07: a project missing there offers to add it or to name a checkout there, each confirmed again", async () => {
    const asked: (HandoffOptions | undefined)[] = [];
    const { control, calls } = session({
      "/move": LIST,
      "/move studio": (handoff) => {
        asked.push(handoff);
        return ask(handoff?.addProject ? "Add project and move" : "Move thread", String(asked.length));
      },
      "/move confirm 1": MISSING,
    });
    const { flow } = drive({ control });
    await flow.start();
    await flow.move();
    await flow.accept();
    expect(flow.step()).toEqual({ kind: "missing", host: "studio", text: MISSING, problem: "" });

    // A checkout needs a path, and a valid one; neither mistake reaches the session.
    await flow.useCheckout("");
    expect(flow.step()).toMatchObject({ kind: "missing", problem: PATH_PROBLEM });
    await flow.useCheckout("../agent");
    expect(flow.step()).toMatchObject({ kind: "missing", problem: PATH_PROBLEM });
    await flow.addProject("relative/agent");
    expect(flow.step()).toMatchObject({ kind: "missing", problem: PATH_PROBLEM });
    expect(calls).toHaveLength(3);

    await flow.addProject("");
    expect(flow.step()).toMatchObject({ kind: "missing", problem: PATH_PROBLEM });
    expect(calls).toHaveLength(3);
    await flow.addProject("/work/agent");
    expect(flow.step()).toMatchObject({
      kind: "confirm",
      accept: { label: "Add project and move", command: "/move confirm 2" },
    });
    await flow.back();
    expect(flow.step()).toMatchObject({ kind: "pick", chosen: "studio" });
    expect(asked).toEqual([{}, { addProject: true, project: "/work/agent" }]);

    const second = session({ "/move": LIST, "/move studio": ask(), "/move confirm 7": MISSING });
    const again = drive({ control: second.control });
    await again.flow.start();
    await again.flow.move();
    await again.flow.accept();
    await again.flow.addProject(" /srv/agent ");
    expect(second.calls.at(-1)).toEqual(["/move studio", { addProject: true, project: "/srv/agent" }]);

    const third = session({ "/move": LIST, "/move studio": ask(), "/move confirm 7": MISSING });
    const checkout = drive({ control: third.control });
    await checkout.flow.start();
    await checkout.flow.move();
    await checkout.flow.accept();
    await checkout.flow.useCheckout("/srv/agent");
    expect(third.calls.at(-1)).toEqual(["/move studio", { project: "/srv/agent" }]);
    expect(checkout.flow.step()).toMatchObject({ kind: "confirm", host: "studio" });
  });

  test("E-08: a lost receipt is checked with `/move <host>` alone, without a new question", async () => {
    const { control, calls } = session({
      "/move": LIST,
      "/move studio": (handoff) => (Object.keys(handoff ?? {}).length === 0 && calls.length > 3 ? MOVED : ask()),
      "/move confirm 7": PENDING,
    });
    const { flow } = drive({ control });
    await flow.start();
    await flow.move();
    await flow.accept();
    expect(flow.step()).toEqual({ kind: "pending", host: "studio", text: PENDING });
    await flow.check();
    expect(calls.slice(3)).toEqual([["/move studio", {}]]);
    expect(flow.step()).toMatchObject({ kind: "moved", destination: { host: "studio", session: "a1b2c3d4" } });
  });

  test("E-08: a check that is still pending stays pending, one that did not complete says so", async () => {
    const still = session({ "/move studio": PENDING });
    const one = drive({ control: still.control, transfer: { movePending: "studio" } });
    await one.flow.check();
    expect(one.flow.step()).toEqual({ kind: "pending", host: "studio", text: PENDING });
    expect(still.calls).toEqual([["/move studio", {}]]);

    const text = "The transfer did not complete. You can continue here or start a new move.";
    const lost = session({ "/move studio": { text } });
    const two = drive({ control: lost.control, transfer: { movePending: "studio" } });
    await two.flow.check();
    expect(two.flow.step()).toEqual({ kind: "done", text });
  });

  test("E-08a: a transfer pending on another computer is checked on that computer", async () => {
    const elsewhere =
      "Transfer pending on mini. Reconnect and use /move mini to check the receipt before continuing. Nothing will be sent again.";
    const { control, calls } = session({ "/move": LIST, "/move studio": elsewhere, "/move mini": elsewhere });
    const { flow } = drive({ control });
    await flow.start();
    await flow.move();
    expect(flow.step()).toEqual({ kind: "pending", host: "mini", text: elsewhere });
    await flow.check();
    expect(calls.at(-1)).toEqual(["/move mini", {}]);
  });

  test("E-09a: Try again after a refused check returns to the pending transfer, after a lost one lists the computers", async () => {
    const busy = "The session is busy. Wait for the turn to finish, steer it or queue your message.";
    const refused = session({ "/move studio": busy });
    const one = drive({ control: refused.control, transfer: { movePending: "studio" } });
    await one.flow.check();
    expect(one.flow.step()).toEqual({ kind: "failed", host: "studio", text: busy });
    await one.flow.retry();
    expect(one.flow.step()).toEqual({ kind: "pending", host: "studio", text: "" });
    expect(refused.calls).toEqual([["/move studio", {}]]);

    const text = "The transfer did not complete. You can continue here or start a new move.";
    const lost = session({ "/move studio": { text }, "/move": LIST });
    const two = drive({ control: lost.control, transfer: { movePending: "studio" } });
    await two.flow.check();
    await two.flow.retry();
    expect(lost.calls).toEqual([
      ["/move studio", {}],
      ["/move", {}],
    ]);
    expect(two.flow.step()).toMatchObject({ kind: "pick", chosen: "studio" });
  });

  test("E-09: any other refusal says nothing changed, and Try again lists the computers again", async () => {
    const busy = "Finish terminal drafts, background tasks and subagents before moving the conversation.";
    const { control, calls } = session({ "/move": LIST, "/move studio": busy });
    const { flow } = drive({ control });
    await flow.start();
    await flow.move();
    expect(flow.step()).toEqual({ kind: "failed", host: "studio", text: busy });
    await flow.retry();
    expect(calls).toEqual([
      ["/move", {}],
      ["/move studio", {}],
      ["/move", {}],
    ]);
    expect(flow.step()).toMatchObject({ kind: "pick", chosen: "studio" });
    expect(NOTHING_CHANGED).toBe("Nothing changed. The thread stays here.");
  });

  test("E-09: an Error's message is what the owner reads; a listing that fails can be tried again", async () => {
    const { control } = session({
      "/move": new Error("The session is busy. Wait for the turn to finish, steer it or queue your message."),
    });
    const { flow } = drive({ control });
    await flow.start();
    expect(flow.step()).toEqual({
      kind: "failed",
      host: null,
      text: "The session is busy. Wait for the turn to finish, steer it or queue your message.",
    });
  });

  test("E-09: a confirmed move the other computer did not finish shows the session's words", async () => {
    const text = "The transfer did not complete. You can continue here or start a new move.";
    const { control } = session({ "/move": LIST, "/move studio": ask(), "/move confirm 7": { text } });
    const { flow } = drive({ control });
    await flow.start();
    await flow.move();
    await flow.accept();
    expect(flow.step()).toEqual({ kind: "done", text });
  });

  test("no step widens access by itself: `/move normal` is sent only from a limited thread", async () => {
    const { control, calls } = session({ "/move": LIST });
    const { flow } = drive({ control });
    await flow.normal();
    await flow.start();
    await flow.normal();
    expect(calls).toEqual([["/move", {}]]);
  });
});

describe("making a limited thread normal (B-05)", () => {
  const NORMAL_QUESTION =
    "Make this a normal thread? It will be able to use this computer's links and access its other sessions. Its current permission mode will stay the same.";
  const normalAsk: HandoffReply = {
    text: NORMAL_QUESTION,
    choices: [
      { label: "Make it a normal thread", command: "/move confirm 9" },
      { label: "Cancel", command: "/move cancel 9" },
    ],
  };
  const DONE = "This is now a normal thread. Its current permission mode is unchanged.";

  test("the owner reads the server's question and confirms it", async () => {
    const { control, calls } = session({ "/move normal": normalAsk, "/move confirm 9": { text: DONE } });
    const { flow } = drive({ control, transfer: { maxMode: "ask" }, surface: "banner" });
    expect(flow.step()).toEqual({ kind: "limited", mode: "ask" });
    await flow.normal();
    expect(flow.step()).toEqual({
      kind: "confirm",
      host: "normal",
      normal: true,
      question: NORMAL_QUESTION,
      accept: { label: "Make it a normal thread", command: "/move confirm 9" },
      cancel: { label: "Cancel", command: "/move cancel 9" },
    });
    await flow.accept();
    expect(calls).toEqual([
      ["/move normal", {}],
      ["/move confirm 9", {}],
    ]);
    expect(flow.step()).toEqual({ kind: "done", text: DONE });
  });

  test("Cancel in the banner goes back to the limited thread; a refusal changes nothing", async () => {
    const { control, calls } = session({
      "/move normal": normalAsk,
      "/move cancel 9": { text: "Kept the conversation here." },
    });
    const { flow } = drive({ control, transfer: { maxMode: "ask" }, surface: "banner" });
    await flow.normal();
    await flow.decline();
    expect(calls.at(-1)).toEqual(["/move cancel 9", {}]);
    expect(flow.step()).toEqual({ kind: "limited", mode: "ask" });

    const refusal = "Only an unrestricted window in this trusted project can make the thread normal.";
    const refused = session({ "/move normal": refusal });
    const other = drive({ control: refused.control, transfer: { maxMode: "ask" }, surface: "banner" });
    await other.flow.normal();
    expect(other.flow.step()).toEqual({ kind: "failed", host: "normal", text: refusal });
    await other.flow.retry();
    expect(other.flow.step()).toEqual({ kind: "limited", mode: "ask" });
    expect(refused.calls).toEqual([["/move normal", {}]]);
  });

  test("B-05a: in the dialog, Try again after a refusal returns to the limited thread, after success lists the computers", async () => {
    const refusal = "Only an unrestricted window in this trusted project can make the thread normal.";
    const refused = session({ "/move normal": refusal });
    const one = drive({ control: refused.control, transfer: { maxMode: "ask" } });
    await one.flow.normal();
    await one.flow.retry();
    expect(one.flow.step()).toEqual({ kind: "limited", mode: "ask" });

    const { control, calls } = session({ "/move normal": normalAsk, "/move confirm 9": { text: DONE }, "/move": LIST });
    const two = drive({ control, transfer: { maxMode: "ask" } });
    await two.flow.normal();
    await two.flow.accept();
    expect(two.flow.step()).toEqual({ kind: "done", text: DONE });
    await two.flow.retry();
    expect(calls.at(-1)).toEqual(["/move", {}]);
    expect(two.flow.step()).toMatchObject({ kind: "pick", chosen: "studio" });
  });

  test("a window that does not control the session cannot start it", async () => {
    const { control, calls } = session({ "/move normal": normalAsk });
    const { flow } = drive({ control, transfer: { maxMode: "ask" }, surface: "banner", owner: false });
    await flow.normal();
    const limited = drive({ control, transfer: { maxMode: "ask" }, surface: "banner", capable: false });
    await limited.flow.normal();
    expect(calls).toEqual([]);
  });
});
