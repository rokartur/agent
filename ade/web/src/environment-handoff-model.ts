// Moving a thread to another of the user's computers, as the window drives it over the session's own `/move`
// (`window_move` in cli/src/tui/controls/sessions.rs, ADR 0006). No React and no IPC here: the view hands in the one
// session call, `HandoffControl`, and every move is the CLI's, after a question the CLI asks and the owner answers.
//
// The types are structural, so `SessionReply`, `ThreadTransfer` and `MoveDestination` of `bindings.ts` fit them in
// both their serialized and deserialized forms.
import { msg, translate } from "./internationalization";

/** What `/move <host>` may carry; `window_move` refuses any other field. */
export type HandoffOptions = { scratch?: boolean; project?: string; addProject?: boolean };
export type HandoffChoice = { label: string; command: string };
/** The session's answer to a `/move` command. */
export type HandoffReply = {
  text?: string | null;
  choices?: ReadonlyArray<HandoffChoice> | null;
  session?: string | null;
  cwd?: string | null;
  host?: string | null;
  moved?: boolean | null;
  project?: string | null;
  scratch?: boolean | null;
  maxMode?: string | null;
  detached?: boolean | null;
  branches?: ReadonlyArray<string> | null;
};
/** Where a moved thread continues: its session there, the folder and the project on that computer. */
export type HandoffDestination = {
  host: string;
  session: string;
  cwd: string;
  project: string;
  scratch: boolean;
  maxMode?: string | null;
  detached?: boolean | null;
  branches?: ReadonlyArray<string> | null;
};
/** A session's transfer receipt as the session server reports it (`moved`, `movePending`, `maxMode`). */
export type HandoffTransfer = {
  moved?: HandoffDestination | null;
  movePending?: string | null;
  maxMode?: string | null;
};
/** The one call the view makes: `/move …` to the session, which rejects with the server's error text. */
export type HandoffControl = (text: string, handoff?: HandoffOptions) => Promise<HandoffReply>;
/** This device's name and icon for a computer the session lists. */
export type HandoffMachine = { name: string; label: string; icon: string };

export const PATH_PROBLEM = msg("Select an absolute project path without credentials or parent components.");
export const NOTHING_CHANGED = msg("Nothing changed. The thread stays here.");
/** `movePending` of a receipt the session cannot read (`move_thread::public_state`), not a computer. */
const UNREADABLE = "unavailable";
const NO_CONFIRMATION = msg("The thread answered without a confirmation, so nothing was moved. Try again.");

// A computer's name as `window_move` takes it; `local`, `auto` and the subcommands are not computers.
const NAME = /^[A-Za-z0-9._-]+$/;
const NOT_COMPUTERS = new Set(["local", "auto", "confirm", "cancel", "normal"]);
const ANSWER = /^\/move (confirm|cancel) ([A-Za-z0-9]+)$/;
/** `PENDING` of cli/src/move_thread/handoff.rs: "Transfer pending on <host>. Reconnect and use /move <host> …". */
const PENDING = /^Transfer pending on ([A-Za-z0-9._-]+)\.(?:\s|$)/;

/** The computers the session offers, from its `/move <name>` choices, in its order and once each. */
export function moveTargets(reply: HandoffReply): string[] {
  const names: string[] = [];
  for (const choice of reply.choices ?? []) {
    const name = /^\/move (\S+)$/.exec(choice.command)?.[1];
    if (!name || !NAME.test(name) || name.startsWith("-") || NOT_COMPUTERS.has(name) || names.includes(name)) continue;
    names.push(name);
  }
  return names;
}

/** The server's question with its own confirm and cancel commands for one ticket, or null for any other answer. */
export function confirmationOf(reply: HandoffReply) {
  const choices = reply.choices ?? [];
  const question = reply.text ?? "";
  const answers = choices.map((choice) => ANSWER.exec(choice.command));
  const accept = choices.find((_, index) => answers[index]?.[1] === "confirm");
  const cancel = choices.find((_, index) => answers[index]?.[1] === "cancel");
  const tickets = new Set(answers.map((answer) => answer?.[2]));
  if (!question || choices.length !== 2 || !accept || !cancel || tickets.size !== 1 || tickets.has(undefined))
    return null;
  return {
    question,
    accept: { label: accept.label, command: accept.command },
    cancel: { label: cancel.label, command: cancel.command },
  };
}

/** Where a finished move left the thread, or null when the answer is not a finished move. */
export function destinationOf(reply: HandoffReply): HandoffDestination | null {
  const { host, session, cwd } = reply;
  if (reply.moved !== true || !host || !session || !cwd) return null;
  const destination: HandoffDestination = {
    host,
    session,
    cwd,
    project: reply.project ?? "",
    scratch: reply.scratch === true,
  };
  if (reply.maxMode) destination.maxMode = reply.maxMode;
  if (reply.detached) destination.detached = true;
  if (reply.branches?.length) destination.branches = [...reply.branches];
  return destination;
}

/** Why `path` cannot name a project folder on the other computer, or null. The CLI checks it again there. */
export function projectProblem(path: string): string | null {
  const value = path.replace(/^ +| +$/g, "");
  const absolute = value.startsWith("/") || /^[A-Za-z]:[\\/]/.test(value);
  if (
    !absolute ||
    value.startsWith("//") ||
    value.split(/[\\/]/).includes(".") ||
    // oxlint-disable-next-line no-control-regex -- a path with control characters is refused, as the CLI does
    /[\u0000-\u001f\u007f]/.test(path) ||
    value.includes("://") ||
    value.split(/[\\/]/).includes("..")
  )
    return PATH_PROBLEM;
  return null;
}

const MODES: Record<string, string> = {
  plan: msg("Plan"),
  ask: msg("Ask"),
  "accept-edits": msg("Accept edits"),
  auto: msg("Auto"),
  "full-access": msg("Full access"),
};
/** A permission mode as the mode picker names it. */
export const modeLabel = (mode: string) => MODES[mode] ?? mode;

/** The terminal command that opens the moved thread where it continues. */
export const resumeCommand = (destination: HandoffDestination) =>
  `agent --on ${destination.host} --resume ${destination.session}`;

/** The dialog's title and what moving takes along. */
export function dialogHeader(scratch: boolean) {
  return {
    title: msg("Continue on another machine"),
    description: scratch
      ? msg("The thread moves with its conversation and its No project folder. This copy becomes read-only.")
      : msg(
          "The thread moves with its conversation and its code, including commits you have not pushed and uncommitted changes. This copy becomes read-only.",
        ),
  };
}

export type TransferState =
  | { kind: "moved"; destination: HandoffDestination }
  | { kind: "pending"; host: string }
  | { kind: "unreadable" }
  | { kind: "limited"; mode: string };

/** What a thread's transfer receipt means for this copy, or null for an ordinary thread. */
export function transferState(transfer?: HandoffTransfer | null): TransferState | null {
  if (transfer?.moved) return { kind: "moved", destination: transfer.moved };
  if (transfer?.movePending === UNREADABLE) return { kind: "unreadable" };
  if (transfer?.movePending) return { kind: "pending", host: transfer.movePending };
  if (transfer?.maxMode) return { kind: "limited", mode: transfer.maxMode };
  return null;
}

/** Why the composer is closed while the thread has moved or is moving away, or null while it is open. */
export function handoffSendBlock(transfer?: HandoffTransfer | null): string | null {
  const state = transferState(transfer);
  if (state?.kind === "moved") return translate("Continues on {name}", { name: state.destination.host });
  if (state?.kind === "pending") return translate("Moving to {name}", { name: state.host });
  if (state?.kind === "unreadable") return translate("Transfer state unreadable");
  return null;
}

export type HandoffStep =
  /** This window does not control the session. */
  | { kind: "owner" }
  /** The session server does not offer `thread_handoff`. */
  | { kind: "update" }
  | { kind: "listing" }
  | { kind: "pick"; text: string; targets: string[]; chosen: string | null }
  /** `/move <host>` or `/move normal` is out; the server's question comes next. */
  | { kind: "asking"; host: string; normal: boolean }
  | { kind: "confirm"; host: string; normal: boolean; question: string; accept: HandoffChoice; cancel: HandoffChoice }
  | { kind: "moving"; host: string; normal: boolean }
  | { kind: "moved"; text: string; destination: HandoffDestination }
  | { kind: "missing"; host: string; text: string; problem: string }
  | { kind: "pending"; host: string; text: string }
  | { kind: "failed"; host: string | null; text: string }
  /** An answer with only words: a move that did not complete, or a thread made normal. */
  | { kind: "done"; text: string }
  | { kind: "continues"; destination: HandoffDestination }
  | { kind: "unreadable" }
  | { kind: "limited"; mode: string }
  | { kind: "closed" };

export type FlowProps = {
  control: HandoffControl;
  /** A No project thread: its folder moves, `handoff.scratch`. */
  scratch: boolean;
  /** The session server accepted `thread_handoff` and `session_controls` from this window. */
  capable: boolean;
  /** This window controls the session; a read-only view of it cannot move it. */
  owner: boolean;
  transfer?: HandoffTransfer | null;
  /** The dialog closes after Cancel; the banner goes back to the thread's state. */
  surface: "dialog" | "banner";
};

/** Where the dialog or the banner starts: the thread's transfer state first, then whether this window may move it. */
export function initialStep({ owner, capable, transfer }: FlowProps): HandoffStep {
  const state = transferState(transfer);
  if (state?.kind === "moved") return { kind: "continues", destination: state.destination };
  if (state?.kind === "unreadable") return { kind: "unreadable" };
  if (state?.kind === "pending") return { kind: "pending", host: state.host, text: "" };
  if (state?.kind === "limited") return { kind: "limited", mode: state.mode };
  if (!owner) return { kind: "owner" };
  if (!capable) return { kind: "update" };
  return { kind: "listing" };
}

export type HandoffFlow = {
  step(): HandoffStep;
  /** Asks the session for its computers, once, from `listing`. */
  start(): Promise<void>;
  choose(host: string): void;
  /** Asks to move to the chosen computer; the server answers with its question. */
  move(): Promise<void>;
  /** Sends the server's own confirm command. */
  accept(): Promise<void>;
  /** Sends the server's own cancel command. */
  decline(): Promise<void>;
  /**
   * Whether the dialog may close now: not while the thread moves. At the question it sends the server's cancel
   * command, and a question still on its way is cancelled when it arrives.
   */
  dismiss(): boolean;
  addProject(path: string): Promise<void>;
  useCheckout(path: string): Promise<void>;
  /** Asks the destination for the receipt of a pending transfer; nothing is sent again. */
  check(): Promise<void>;
  retry(): Promise<void>;
  /** Asks to lift a limited thread's ceiling; the server asks first. */
  normal(): Promise<void>;
  back(): Promise<void>;
};

const failureText = (error: unknown) =>
  error instanceof Error ? error.message : typeof error === "string" ? error : String(error);

/**
 * The move as a sequence of `/move` commands. Every command carries a `handoff` object, at least `{}`: its presence
 * routes it to `window_move` in the CLI (`control_action`), so a server without `thread_handoff` refuses instead of
 * falling back to the older "Transfer a copy". Only one command is out at a time; a press while one is out does
 * nothing. Nothing is confirmed without the owner, and no step widens access by itself.
 */
export function handoffFlow(props: FlowProps, publish: (step: HandoffStep) => void): HandoffFlow {
  const home = initialStep(props);
  let step = home;
  let list: { text: string; targets: string[]; chosen: string | null } | null = null;
  /** Where Try again returns after a refusal of `/move normal` or of a check, which changes nothing. */
  let unchanged: HandoffStep | null = null;
  let busy = false;
  /** The dialog closed: a question still on its way is cancelled, and nothing else goes out. */
  let gone = false;
  const allowed = props.owner && props.capable;
  const set = (next: HandoffStep) => {
    step = next;
    publish(next);
  };

  /** What a refusal means: a project missing there, a receipt not yet confirmed, or nothing changed. */
  const failure = (host: string, text: string): HandoffStep => {
    if (text.startsWith(`Project missing on ${host}.`)) return { kind: "missing", host, text, problem: "" };
    // The receipt may wait on another computer than the one asked; it is checked there.
    const pending = PENDING.exec(text)?.[1];
    if (pending && !pending.startsWith("-") && !NOT_COMPUTERS.has(pending))
      return { kind: "pending", host: pending, text };
    return { kind: "failed", host, text };
  };

  /** Releases a ticket; an expired one has nothing left to cancel, so its refusal changes nothing. */
  const release = async (command: string) => {
    busy = true;
    try {
      await props.control(command, {});
    } catch {
      // The ticket is gone either way.
    }
    busy = false;
  };

  const call = async (
    text: string,
    handoff: HandoffOptions,
    during: HandoffStep | null,
    then: (reply: HandoffReply) => HandoffStep,
    refused: (text: string) => HandoffStep,
  ) => {
    if (busy || gone || !allowed) return;
    busy = true;
    if (during) set(during);
    let next: HandoffStep;
    try {
      next = then(await props.control(text, handoff));
    } catch (error) {
      next = refused(failureText(error));
    }
    busy = false;
    if (gone && next.kind === "confirm") {
      await release(next.cancel.command);
      next = { kind: "closed" };
    }
    set(next);
  };

  const ask = (host: string, handoff: HandoffOptions, normal: boolean) =>
    call(
      normal ? "/move normal" : `/move ${host}`,
      handoff,
      { kind: "asking", host, normal },
      (reply) => {
        const confirmation = confirmationOf(reply);
        return confirmation
          ? { kind: "confirm", host, normal, ...confirmation }
          : { kind: "failed", host, text: NO_CONFIRMATION };
      },
      (text) => failure(host, text),
    );

  const finished =
    (host: string, normal: boolean) =>
    (reply: HandoffReply): HandoffStep => {
      const destination = destinationOf(reply);
      if (destination) return { kind: "moved", text: reply.text ?? "", destination };
      const again = confirmationOf(reply);
      if (again) return { kind: "confirm", host, normal, ...again };
      return { kind: "done", text: reply.text ?? "" };
    };

  const start = async () => {
    if (step.kind !== "listing") return;
    unchanged = null;
    await call(
      "/move",
      {},
      null,
      (reply) => {
        const targets = moveTargets(reply);
        list = { text: reply.text ?? "", targets, chosen: targets[0] ?? null };
        return { kind: "pick", ...list };
      },
      (text) => ({ kind: "failed", host: null, text }),
    );
  };

  const projectStep = (path: string) => {
    if (step.kind !== "missing" || busy) return null;
    const value = path.replace(/^ +| +$/g, "");
    if (projectProblem(path)) {
      set({ ...step, problem: PATH_PROBLEM });
      return null;
    }
    return { host: step.host, value };
  };

  return {
    step: () => step,
    start,
    choose(host) {
      if (step.kind !== "pick" || busy || !step.targets.includes(host)) return;
      list = { text: step.text, targets: step.targets, chosen: host };
      set({ kind: "pick", ...list });
    },
    async move() {
      if (step.kind !== "pick" || !step.chosen) return;
      unchanged = null;
      await ask(step.chosen, props.scratch ? { scratch: true } : {}, false);
    },
    async accept() {
      if (step.kind !== "confirm") return;
      const { host, normal, accept } = step;
      await call(accept.command, {}, { kind: "moving", host, normal }, finished(host, normal), (text) =>
        failure(host, text),
      );
    },
    async decline() {
      if (step.kind !== "confirm" || busy) return;
      await release(step.cancel.command);
      set(props.surface === "dialog" ? { kind: "closed" } : (unchanged ?? home));
    },
    dismiss() {
      if (step.kind === "moving") return false;
      const first = !gone;
      gone = true;
      if (first && step.kind === "confirm" && !busy) void release(step.cancel.command);
      return true;
    },
    async addProject(path) {
      const target = projectStep(path);
      if (target) await ask(target.host, { addProject: true, project: target.value }, false);
    },
    async useCheckout(path) {
      const target = projectStep(path);
      if (target) await ask(target.host, { project: target.value }, false);
    },
    async check() {
      if (step.kind !== "pending" || busy) return;
      const { host } = step;
      unchanged = step;
      await call(`/move ${host}`, {}, { kind: "moving", host, normal: false }, finished(host, false), (text) =>
        failure(host, text),
      );
    },
    async retry() {
      if ((step.kind !== "failed" && step.kind !== "done") || busy || gone) return;
      // A refused check or `/move normal` left the thread as it was; the banner only ever shows that state.
      if (props.surface === "banner" || (step.kind === "failed" && unchanged)) return set(unchanged ?? home);
      // Otherwise the dialog starts the move over: nothing moved, or the thread can move now.
      list = null;
      set({ kind: "listing" });
      await start();
    },
    async normal() {
      if (step.kind !== "limited" || busy) return;
      unchanged = step;
      await ask("normal", {}, true);
    },
    async back() {
      if ((step.kind !== "missing" && step.kind !== "confirm") || busy) return;
      if (step.kind === "confirm") await release(step.cancel.command);
      set(list ? { kind: "pick", ...list } : (unchanged ?? home));
    },
  };
}
