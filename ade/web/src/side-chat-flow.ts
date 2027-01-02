// The steps of a fork and of a side chat, with the window's commands passed in, so their order and their edges are
// tested without a window: what is asked first, what a refusal leaves behind, where a question goes when it could
// not be sent. `side-chat-actions.tsx` gives them the real commands.
import { translate } from "./internationalization";
import type { Branch, BranchSetup, ForkPlan, Inherited } from "./side-chat-bindings";
import type { ForkArguments } from "./side-chat-ipc";
import {
  TEXT,
  WHOLE,
  branchNotice,
  expectedPrompt,
  quoteDraft,
  sideCommand,
  sideQuestion,
  type SideThreadOpenTarget,
} from "./side-chat-model";

export type Notice = { type: "info" | "error"; title: string; description?: string };

/** What a flow needs from the window. */
export type Desk = {
  forkPlan: (id: string) => Promise<ForkPlan>;
  fork: (args: ForkArguments) => Promise<Branch>;
  sideChat: (source: string, id: string, quote: string | null) => Promise<Branch>;
  inherit: (id: string) => Promise<Inherited>;
  /** Sends a prompt; settles when its turn ends. */
  send: (id: string, text: string, attachments: string[]) => Promise<unknown>;
  /** Keeps `text` as session `id`'s unsent draft. */
  keep: (id: string, text: string, attachments: string[]) => Promise<unknown>;
  /** Asks about a setup script: the script the user approved, null to make the worktree without it, undefined to stop. */
  approve: (setup: BranchSetup) => Promise<string | null | undefined>;
  open: (id: string, target: SideThreadOpenTarget) => void;
  notify: (notice: Notice) => void;
  /** Something was made from `source`, or refused: the lists that show it, and its reasons, read again. */
  changed: (source: string) => void;
  newId: () => string;
};

/** A command's refusal is its sentence; anything else is said as it is. */
export const reasonOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

/**
 * A refusal says that what the thread went by is old: it offered what the store no longer allows. The reasons are
 * read again, so the offer goes, and the refusal stands.
 */
const refused = (desk: Desk, source: string) => (error: unknown) => {
  desk.changed(source);
  throw error;
};

/** A made branch, and `settled`: when its pickers are set and its question was handed over or kept. */
export type Started = { branch: Branch; settled: Promise<void> };

/** The new session takes its source's model, effort and mode. A session server's copy already has them. */
async function inherit(desk: Desk, branch: Branch) {
  if (branch.served) return;
  try {
    const { left } = await desk.inherit(branch.id);
    const notice = branchNotice(branch.kind, "", left);
    if (notice) desk.notify({ type: "info", title: branch.title, description: notice });
  } catch (error) {
    // A fork says in its own thread why its worktree is not ready.
    if (branch.kind === "side")
      desk.notify({ type: "error", title: translate(TEXT.modeFailed), description: reasonOf(error) });
  }
}

function made(desk: Desk, source: string, branch: Branch, target: SideThreadOpenTarget) {
  desk.changed(source);
  desk.open(branch.id, target);
  const notice = branchNotice(branch.kind, branch.note);
  if (notice) desk.notify({ type: "info", title: branch.title, description: notice });
}

export type ForkAsk = {
  source: string;
  /** The source's rows as the thread shows them: the position is checked by the last prompt kept. */
  rows: readonly { kind: string; id: number; text?: string }[];
  /** The prompts to keep; `WHOLE` for all of them. */
  turns: number;
  summary: boolean;
};

/**
 * Forks `source` and opens the fork in the main view. A setup script is shown first, and the worktree runs exactly
 * the text that was approved. Null when the user stopped there: nothing was made. A refusal rejects.
 */
export async function forkFlow(desk: Desk, ask: ForkAsk): Promise<Started | null> {
  const plan = await desk.forkPlan(ask.source).catch(refused(desk, ask.source));
  let consent: string | null = null;
  if (plan.setup) {
    const answer = await desk.approve(plan.setup);
    if (answer === undefined) return null;
    consent = answer;
  }
  const whole = ask.turns >= WHOLE;
  const branch = await desk
    .fork({
      source: ask.source,
      id: desk.newId(),
      turns: whole ? WHOLE : ask.turns,
      expected: whole ? null : expectedPrompt(ask.rows, ask.turns),
      summary: ask.summary,
      quote: null,
      consent,
    })
    .catch(refused(desk, ask.source));
  made(desk, ask.source, branch, "main");
  return { branch, settled: inherit(desk, branch) };
}

export type SideAsk = {
  source: string;
  /** "Ask in side chat": the selection, or a citation that carries its quote. It opens as the draft, unsent. */
  quote?: string | { markdown: string };
  /** `/btw` and `/side` with words after them: the side chat's first message. */
  question?: string;
  attachments?: string[];
  target: SideThreadOpenTarget;
};

/**
 * Opens a side chat of `source`. Its question is sent once its pickers are set, without waiting for the answer; a
 * question that could not be sent stays in the side chat's draft. A refusal rejects, and nothing was made.
 */
export async function sideChatFlow(desk: Desk, ask: SideAsk): Promise<Started> {
  const branch = await desk.sideChat(ask.source, desk.newId(), quoteDraft(ask.quote)).catch(refused(desk, ask.source));
  made(desk, ask.source, branch, ask.target);
  const question = ask.question?.trim() ?? "";
  const attachments = ask.attachments ?? [];
  const settled = (async () => {
    await inherit(desk, branch);
    if (!question) return;
    try {
      await desk.send(branch.id, question, attachments);
    } catch (error) {
      const kept = await desk.keep(branch.id, question, attachments).then(
        () => true,
        () => false,
      );
      desk.notify({
        type: "error",
        title: translate(TEXT.sendFailed),
        description: `${reasonOf(error)} ${kept ? translate("Your question is in the side chat's draft.") : translate("Your question was: {question}", { question })}`,
      });
    }
  })();
  return { branch, settled };
}

/**
 * The question of a `/btw` or `/side` prompt this window answers with a side chat, empty for the bare command. Null
 * for any other text, and for a session server's `/btw`: the server answers that one in its own window.
 */
export function sideAsk(text: string, served: boolean): string | null {
  const command = sideCommand(text);
  if (command === null || (served && command === "btw")) return null;
  return sideQuestion(text) ?? "";
}
