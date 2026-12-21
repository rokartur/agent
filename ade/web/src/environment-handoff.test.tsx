// The move dialog's and the moved thread's banner's views, rendered to a string per step: what the owner reads and
// which controls each step offers or withholds. The steps come from environment-handoff-model.ts; the container
// that drives them is exercised by e2e/environment-handoff.e2e.ts. Rows: plans/ade-t3-evidence/handoff-window.md.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { HandoffNotice, HandoffPanel, type HandoffActions } from "./environment-handoff";
import type { HandoffDestination, HandoffStep } from "./environment-handoff-model";

const noop = () => {};
const act: HandoffActions = {
  choose: noop,
  move: noop,
  accept: noop,
  decline: noop,
  addProject: noop,
  useCheckout: noop,
  check: noop,
  retry: noop,
  normal: noop,
  back: noop,
  close: noop,
};
const decode = (markup: string) =>
  markup
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x27;/g, "'")
    .replace(/&amp;/g, "&");
/** What the owner reads: the markup without tags, its whitespace folded. */
const text = (markup: string) =>
  decode(markup.replace(/<[^>]+>/g, " "))
    .replace(/\s+/g, " ")
    .trim();
/** The buttons by their visible label, with whether each can be pressed. */
const buttons = (markup: string) =>
  [...markup.matchAll(/<button([^>]*)>([\s\S]*?)<\/button>/g)].map(([, attributes, inner]) => ({
    label: text(inner!),
    enabled: !/\sdisabled=""/.test(attributes!),
  }));

type PanelProps = Partial<Parameters<typeof HandoffPanel>[0]>;
const panel = (step: HandoffStep, over: PanelProps = {}) =>
  renderToStaticMarkup(<HandoffPanel step={step} scratch={false} source="local" owner capable act={act} {...over} />);
type NoticeProps = Partial<Parameters<typeof HandoffNotice>[0]>;
const notice = (step: HandoffStep, over: NoticeProps = {}) =>
  renderToStaticMarkup(<HandoffNotice step={step} owner capable act={act} {...over} />);

const destination: HandoffDestination = {
  host: "studio",
  session: "a1b2c3d4",
  cwd: "/Users/me/.agents/app/worktrees/agent/a1b2c3d4",
  project: "/Users/me/agent",
  scratch: false,
};
const machines = [
  { name: "studio", label: "Mac Studio", icon: "desktop" },
  { name: "mini", label: "Mac mini", icon: "server" },
];
const QUESTION =
  "Move the conversation and the Git checkout and uncommitted changes on studio? This copy will remain here as read-only. Private credentials and ignored files must stay here.";
const confirm: HandoffStep = {
  kind: "confirm",
  host: "studio",
  normal: false,
  question: QUESTION,
  accept: { label: "Move thread", command: "/move confirm 7" },
  cancel: { label: "Cancel", command: "/move cancel 7" },
};

describe("the dialog (E-01…E-11)", () => {
  test("E-01: while the session answers, it says it is asking", () => {
    const markup = panel({ kind: "listing" });
    expect(text(markup)).toContain("Asking your computers…");
    expect(markup).toContain('role="status"');
    expect(buttons(markup)).toEqual([
      { label: "Cancel", enabled: true },
      { label: "Move thread", enabled: false },
    ]);
  });

  test("E-01: the computers are radios named by this device, the first chosen, and the button names it", () => {
    const markup = panel(
      { kind: "pick", text: "Choose the destination computer.", targets: ["studio", "mini", "vps"], chosen: "studio" },
      { machines },
    );
    expect(markup).toMatch(
      /role="radiogroup"[^>]*aria-label="Machine to continue on"|aria-label="Machine to continue on"[^>]*role="radiogroup"/,
    );
    const radios = [...markup.matchAll(/<input[^>]*type="radio"[^>]*>/g)].map(([input]) => input);
    expect(radios).toHaveLength(3);
    expect(radios.map((input) => /\schecked=""/.test(input))).toEqual([true, false, false]);
    expect(text(markup)).toContain("Mac Studio");
    expect(text(markup)).toContain("Mac mini");
    // A computer this device has no name for keeps the session's.
    expect(text(markup)).toContain("vps");
    expect(buttons(markup)).toEqual([
      { label: "Cancel", enabled: true },
      { label: "Move to Mac Studio", enabled: true },
    ]);
  });

  test("E-02: with no other computer, it says how to add one and offers no move", () => {
    const empty: HandoffStep = {
      kind: "pick",
      text: "No other computer is available. Configure one with /env first.",
      targets: [],
      chosen: null,
    };
    const withLink = panel(empty, { manage: noop });
    expect(text(withLink)).toContain("No other computer is available.");
    expect(text(withLink)).toContain("Tailscale");
    expect(text(withLink)).toContain("agent service install");
    expect(buttons(withLink)).toEqual([
      { label: "Add one in Settings", enabled: true },
      { label: "Cancel", enabled: true },
      { label: "Move thread", enabled: false },
    ]);
    expect(buttons(panel(empty)).map((button) => button.label)).not.toContain("Add one in Settings");
  });

  test("E-03: the owner reads the server's question and answers with its buttons", () => {
    const markup = panel(confirm);
    expect(text(markup)).toContain(QUESTION);
    expect(buttons(markup)).toEqual([
      { label: "Cancel", enabled: true },
      { label: "Move thread", enabled: true },
    ]);
    const adding = panel({ ...confirm, accept: { label: "Add project and move", command: "/move confirm 8" } });
    expect(buttons(adding).at(-1)).toEqual({ label: "Add project and move", enabled: true });
  });

  test("E-03: while the question is prepared, nothing can be pressed twice", () => {
    const markup = panel({ kind: "asking", host: "studio", normal: false }, { machines });
    expect(text(markup)).toContain("Preparing the move to Mac Studio…");
    expect(buttons(markup).every((button) => !button.enabled || button.label === "Cancel")).toBe(true);
  });

  test("E-04: while the thread moves, the dialog says so and offers nothing", () => {
    const markup = panel({ kind: "moving", host: "studio", normal: false }, { machines });
    expect(text(markup)).toContain("Moving to Mac Studio…");
    expect(markup).toContain('role="status"');
    expect(buttons(markup).filter((button) => button.enabled)).toEqual([]);
  });

  test("E-06: a moved thread says where it continues, with what the destination did", () => {
    const step: HandoffStep = {
      kind: "moved",
      text: "Moved the conversation to studio. This copy is now read-only.",
      destination: {
        ...destination,
        detached: true,
        branches: ["t3code/moved/sa-1", "t3code/moved/sa-2"],
        maxMode: "ask",
      },
    };
    const opened = text(panel(step, { machines, open: noop }));
    expect(opened).toContain("Moved the conversation to studio. This copy is now read-only.");
    expect(opened).toContain("Continues in /Users/me/.agents/app/worktrees/agent/a1b2c3d4 on Mac Studio.");
    expect(opened).toContain("so the new worktree starts without a branch, on the thread's commit");
    expect(opened).toContain("t3code/moved/sa-1, t3code/moved/sa-2");
    expect(opened).toContain("It runs at most in Ask mode there until you make it a normal thread on Mac Studio.");
    expect(buttons(panel(step, { machines, open: noop }))).toEqual([
      { label: "Done", enabled: true },
      { label: "Open on Mac Studio", enabled: true },
    ]);
    // Without a way to open it here, the terminal command does.
    const closed = panel({ ...step, destination }, { machines });
    expect(text(closed)).toContain("agent --on studio --resume a1b2c3d4");
    expect(text(closed)).not.toContain("without a branch");
    expect(text(closed)).not.toContain("t3code/moved/");
    expect(text(closed)).not.toContain("at most in");
    expect(buttons(closed)).toEqual([{ label: "Done", enabled: true }]);
    expect(text(panel({ ...step, destination: { ...destination, scratch: true } }))).toContain(
      "It has its own folder under No project there.",
    );
  });

  test("E-07: a missing project asks for a folder there, to add the project or use a checkout", () => {
    const missing: HandoffStep = {
      kind: "missing",
      host: "studio",
      text: "Project missing on studio. Choose Add project and move, or select an existing checkout.",
      problem: "",
    };
    const markup = panel(missing, { machines });
    expect(text(markup)).toContain("Project missing on studio.");
    expect(markup).toContain('role="alert"');
    expect(text(markup)).toContain("Project folder on Mac Studio");
    expect(markup).toMatch(/<input[^>]*type="text"/);
    // An empty folder can only be added (at the same place as here); a checkout needs its path.
    expect(buttons(markup)).toEqual([
      { label: "Back", enabled: true },
      { label: "Use this checkout", enabled: false },
      { label: "Add project and move", enabled: true },
    ]);
    const wrong = text(
      panel({ ...missing, problem: "Select an absolute project path without credentials or parent components." }),
    );
    expect(wrong).toContain("Select an absolute project path without credentials or parent components.");
  });

  test("E-08: a pending transfer offers a check that sends nothing again", () => {
    const step: HandoffStep = {
      kind: "pending",
      host: "studio",
      text: "Transfer pending on studio. Reconnect and use /move studio to check the receipt before continuing. Nothing will be sent again.",
    };
    const markup = panel(step, { machines });
    expect(text(markup)).toContain("Nothing will be sent again.");
    expect(buttons(markup)).toEqual([
      { label: "Close", enabled: true },
      { label: "Check transfer", enabled: true },
    ]);
    // Opened on a thread whose receipt is pending, before any answer, it says the same in its own words.
    expect(text(panel({ ...step, text: "" }, { machines }))).toContain("The move to Mac Studio is not confirmed yet.");
    expect(buttons(panel(step, { owner: false })).map((button) => button.label)).toEqual(["Close"]);
  });

  test("E-09: a refusal says what happened and that nothing changed", () => {
    const refusal = "Finish terminal drafts, background tasks and subagents before moving the conversation.";
    const markup = panel({ kind: "failed", host: "studio", text: refusal });
    expect(text(markup)).toContain(refusal);
    expect(text(markup)).toContain("Nothing changed. The thread stays here.");
    expect(markup).toContain('role="alert"');
    expect(buttons(markup)).toEqual([
      { label: "Close", enabled: true },
      { label: "Try again", enabled: true },
    ]);
    const unfinished = panel({
      kind: "done",
      text: "The transfer did not complete. You can continue here or start a new move.",
    });
    expect(text(unfinished)).toContain("The transfer did not complete.");
    expect(buttons(unfinished)).toEqual([
      { label: "Close", enabled: true },
      { label: "Try again", enabled: true },
    ]);
  });

  test("E-10: a window that cannot move the thread says why and offers nothing", () => {
    const owner = panel({ kind: "owner" });
    expect(text(owner)).toContain("Only the window that controls this session can move it.");
    expect(buttons(owner)).toEqual([{ label: "Close", enabled: true }]);
    expect(text(panel({ kind: "update" }))).toContain("Update Agent on this computer to move this thread.");
    expect(text(panel({ kind: "update" }, { source: "studio" }))).toContain(
      "Update Agent on studio to move this thread.",
    );
  });

  test("E-11: a moved, unreadable or limited thread opens on that state", () => {
    const continues = panel({ kind: "continues", destination }, { machines, open: noop });
    expect(text(continues)).toContain("This thread continues on Mac Studio. This copy is read-only.");
    expect(buttons(continues)).toEqual([
      { label: "Done", enabled: true },
      { label: "Open on Mac Studio", enabled: true },
    ]);
    const unreadable = text(panel({ kind: "unreadable" }));
    expect(unreadable).toContain(
      "This thread's transfer state is unreadable. Check the original session before continuing.",
    );
    const limited = panel({ kind: "limited", mode: "ask" });
    expect(text(limited)).toContain("Make this a normal thread on its host before moving it again.");
    expect(buttons(limited)).toEqual([
      { label: "Close", enabled: true },
      { label: "Make it a normal thread", enabled: true },
    ]);
    expect(buttons(panel({ kind: "limited", mode: "ask" }, { capable: false })).map((button) => button.label)).toEqual([
      "Close",
    ]);
  });
});

describe("the banner (B-01…B-05)", () => {
  test("B-02: a moved copy is read-only and opens where it continues", () => {
    const markup = notice({ kind: "continues", destination }, { open: noop });
    expect(text(markup)).toContain("This thread continues on studio");
    expect(text(markup)).toContain("This copy is read-only.");
    expect(buttons(markup)).toEqual([{ label: "Open on studio", enabled: true }]);
    expect(markup).toContain('role="status"');
    expect(text(notice({ kind: "continues", destination }))).toContain("agent --on studio --resume a1b2c3d4");
  });

  test("B-03: a pending transfer can be checked, by the owner only", () => {
    const markup = notice({ kind: "pending", host: "studio", text: "" });
    expect(text(markup)).toContain("Transfer to studio not confirmed");
    expect(text(markup)).toContain("nothing is sent again");
    expect(buttons(markup)).toEqual([{ label: "Check transfer", enabled: true }]);
    expect(buttons(notice({ kind: "pending", host: "studio", text: "" }, { owner: false }))).toEqual([]);
    expect(buttons(notice({ kind: "pending", host: "studio", text: "" }, { capable: false }))).toEqual([]);
    const still = notice({
      kind: "pending",
      host: "studio",
      text: "Transfer pending on studio. Reconnect and use /move studio to check the receipt before continuing. Nothing will be sent again.",
    });
    expect(still).toContain('role="alert"');
  });

  test("B-04: an unreadable state says to check the original", () => {
    const markup = notice({ kind: "unreadable" });
    expect(text(markup)).toContain("This thread's transfer state is unreadable");
    expect(text(markup)).toContain("Check the original session before continuing.");
    expect(buttons(markup)).toEqual([]);
  });

  test("B-05: a limited thread offers to make it normal, and the server's question decides", () => {
    const markup = notice({ kind: "limited", mode: "accept-edits" });
    expect(text(markup)).toContain("This thread was moved here with limited access");
    expect(text(markup)).toContain("at most in Accept edits mode");
    expect(buttons(markup)).toEqual([{ label: "Make it a normal thread", enabled: true }]);
    expect(buttons(notice({ kind: "limited", mode: "ask" }, { owner: false }))).toEqual([]);
    const question =
      "Make this a normal thread? It will be able to use this computer's links and access its other sessions. Its current permission mode will stay the same.";
    const asked = notice({
      kind: "confirm",
      host: "normal",
      normal: true,
      question,
      accept: { label: "Make it a normal thread", command: "/move confirm 9" },
      cancel: { label: "Cancel", command: "/move cancel 9" },
    });
    expect(text(asked)).toContain(question);
    expect(buttons(asked)).toEqual([
      { label: "Cancel", enabled: true },
      { label: "Make it a normal thread", enabled: true },
    ]);
    const refused = notice({
      kind: "failed",
      host: "normal",
      text: "Only an unrestricted window in this trusted project can make the thread normal.",
    });
    expect(text(refused)).toContain("Only an unrestricted window in this trusted project can make the thread normal.");
    expect(refused).toContain('role="alert"');
    expect(buttons(refused)).toEqual([{ label: "Back", enabled: true }]);
    expect(
      text(notice({ kind: "done", text: "This is now a normal thread. Its current permission mode is unchanged." })),
    ).toContain("This is now a normal thread.");
  });
});
