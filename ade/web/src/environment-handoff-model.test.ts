// The move of a thread to another computer, as the window drives it: what it reads from the session's answers and
// which `/move` commands it sends in which order. The session is a script here; e2e/environment-handoff.e2e.ts
// drives the real CLI. Expected results: plans/ade-t3-evidence/handoff-window.md (E-, B- and S- rows).
import { describe, expect, test } from "vitest";
import {
  PATH_PROBLEM,
  handoffFlow,
  projectProblem,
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
const PENDING =
  "Transfer pending on studio. Reconnect and use /move studio to check the receipt before continuing. Nothing will be sent again.";

describe("what the window reads from the session", () => {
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
});

describe("moving a thread from the dialog", () => {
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

  test("a window that does not control the session cannot start it", async () => {
    const { control, calls } = session({ "/move normal": normalAsk });
    const { flow } = drive({ control, transfer: { maxMode: "ask" }, surface: "banner", owner: false });
    await flow.normal();
    const limited = drive({ control, transfer: { maxMode: "ask" }, surface: "banner", capable: false });
    await limited.flow.normal();
    expect(calls).toEqual([]);
  });
});
