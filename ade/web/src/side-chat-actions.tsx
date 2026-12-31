// What a thread's window does for forks and side chats: "Fork from this response", "Fork thread", "Ask in side
// chat", `+ → Side chat`, `/btw`, `/side` and `/fork`, why each is not offered, and the question about a worktree's
// setup script. `side-chat-flow.ts` has the steps and `ade/host/src/branches.rs` decides what is written. T3 Code's
// `useSideChat.ts` and `useThreadActions.ts`.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { notify } from "./add-project-toasts";
import { flushDrafts } from "./drafts";
import { useTranslation } from "./internationalization";
import { saveDraft, sendPrompt } from "./ipc";
import { VIEWS_KEY } from "./sidebar-prefs";
import type { Branch, BranchSetup } from "./side-chat-bindings";
import { forkFlow, reasonOf, sideAsk, sideChatFlow, type Desk, type Notice, type SideAsk } from "./side-chat-flow";
import { branchClose, branchFork, branchForkPlan, branchInherit, branchOptions, branchSideChat } from "./side-chat-ipc";
import {
  TEXT,
  WHOLE,
  hasPrompt,
  newBranchId,
  openIntentOf,
  resolveOpenTarget,
  turnsToLastReply,
  type SideThreadOpenTarget,
} from "./side-chat-model";
import { sideChatPrefs } from "./side-chat-prefs";
import type { ForkRequest } from "./transcript-model";

const mac = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");

export const OPTIONS_KEY = "branch-options";
export const RELATIONS_KEY = "branch-relations";
export const MENTION_KEY = "branch-mention";

/**
 * The key of a session's reasons: all the thread knows that the store's answer depends on. A change of any asks
 * again, and nothing else would: no event says that a worktree's setup ended. What changes a session from outside
 * its thread, as the sidebar's Archive does, has every key under `OPTIONS_KEY` read again.
 */
export const optionsKey = (session: string, started: boolean, working: boolean, setup?: string | null) =>
  [OPTIONS_KEY, session, started, working, setup ?? ""] as const;

/** A fork, a side chat or a deletion changed what the lists show. */
export function branchesChanged(client: QueryClient) {
  for (const queryKey of [["sessions"], ["sidebar"], VIEWS_KEY, [RELATIONS_KEY], [OPTIONS_KEY], [MENTION_KEY]])
    void client.invalidateQueries({ queryKey });
}

/**
 * The tab or pane of side chat `id` closed: one nobody wrote in is deleted. Resolves with whether it was. The store
 * goes by the draft it holds, so what was typed a moment ago is saved first; when that cannot be saved the side chat
 * stays, as closing a pane must never be what loses a question.
 */
export async function closeSideChat(
  client: QueryClient,
  id: string,
  store: { flush: () => Promise<unknown>; close: (id: string) => Promise<boolean> } = {
    flush: flushDrafts,
    close: branchClose,
  },
): Promise<boolean> {
  const gone = await store
    .flush()
    .then(() => store.close(id))
    .catch(() => false);
  if (gone) branchesChanged(client);
  return gone;
}

/**
 * Keeps a question that could not be sent as side chat `id`'s draft. `save_draft` says nothing about a session that
 * is gone, as a side chat closed before its question left is, so the store is asked whether it is still there: the
 * notice then shows the question instead of pointing at a draft nobody can open.
 */
export async function keepQuestion(
  id: string,
  text: string,
  attachments: string[],
  store: {
    save: (id: string, text: string, attachments: string[]) => Promise<unknown>;
    exists: (id: string) => Promise<unknown>;
  } = { save: saveDraft, exists: (session) => branchOptions(session, true) },
) {
  await store.save(id, text, attachments);
  await store.exists(id);
}

/** The click or key press an action came from: it says whether to open in the other place. */
export type Opener = { button?: number; metaKey?: boolean; ctrlKey?: boolean };

/**
 * Where a session opens for this click. A side chat goes by the device's choice as it is now; a fork and a source
 * are threads of their own, so pass "main" for them. Cmd or Ctrl with the click, or the middle button, asks for the
 * other place.
 */
export function openTargetFor(
  at: Opener | undefined,
  panelAvailable: boolean,
  preference: SideThreadOpenTarget = sideChatPrefs.get(),
): SideThreadOpenTarget {
  return resolveOpenTarget({ preference, intent: openIntentOf(at, mac), panelAvailable });
}

export type SideChatOptions = {
  /** The session the thread shows. */
  session: string;
  /** Its rows, as the thread view draws them. */
  rows: readonly { kind: string; id: number; text?: string }[];
  /** Only the last turns are there: a fork counts its place from the first. */
  partial?: boolean;
  /** A session server's: its `/btw` is the server's own, and the server makes the copies. */
  served: boolean;
  /** A turn runs in it. A fork waits for it; a side chat does not. */
  working?: boolean;
  /**
   * How its worktree's setup stands, as the thread last read it (`setup_status` of its records). A fork and a side
   * chat wait for the setup, and only the thread sees it end.
   */
  setup?: string | null;
  /** This window can show a session beside the thread. */
  panelAvailable: boolean;
  /** Shows session `id` beside the thread or in its place. */
  openSession: (id: string, target: SideThreadOpenTarget) => void;
  /** Where notices go; the window's toasts when left out. */
  notify?: (notice: Notice) => void;
};

type Question = { session: string; setup: BranchSetup };

/**
 * The fork and side chat actions of the thread that shows `session`. Each reason is empty while its action can be
 * taken; the store checks again when it is. Render `dialog` once beside the thread.
 */
export function useSideChat({
  session,
  rows,
  partial,
  served,
  working = false,
  setup,
  panelAvailable,
  openSession,
  notify: tell = notify,
}: SideChatOptions) {
  const t = useTranslation();
  const client = useQueryClient();
  const started = hasPrompt(rows);
  const options = useQuery({
    queryKey: optionsKey(session, started, working, setup),
    queryFn: () => branchOptions(session, started),
  });
  const [asked, setAsked] = useState<Question | null>(null);
  const answerTo = useRef<((consent: string | null | undefined) => void) | null>(null);
  const forking = useRef(false);
  const answer = (consent: string | null | undefined) => {
    answerTo.current?.(consent);
    answerTo.current = null;
    setAsked(null);
  };
  useEffect(
    () => () => {
      // The thread shows another session: nobody is left to answer a question about this one.
      answerTo.current?.(undefined);
      answerTo.current = null;
    },
    [session],
  );

  const desk: Desk = {
    forkPlan: branchForkPlan,
    fork: branchFork,
    sideChat: branchSideChat,
    inherit: branchInherit,
    send: sendPrompt,
    keep: keepQuestion,
    approve: (setup) =>
      new Promise((resolve) => {
        answerTo.current?.(undefined);
        answerTo.current = resolve;
        setAsked({ session, setup });
      }),
    open: openSession,
    notify: tell,
    changed: () => branchesChanged(client),
    newId: newBranchId,
  };

  /** "Fork from this response": the conversation up to that reply, in a worktree of its own. */
  const fork = async (request: ForkRequest | number): Promise<Branch | null> => {
    // One fork at a time: a second click while the first is being made would make a second fork.
    if (forking.current) return null;
    forking.current = true;
    const { turns, summary } = typeof request === "number" ? { turns: request, summary: false } : request;
    try {
      return (await forkFlow(desk, { source: session, rows, turns, summary }))?.branch ?? null;
    } catch (error) {
      tell({ type: "error", title: t(TEXT.forkFailed), description: reasonOf(error) });
      return null;
    } finally {
      forking.current = false;
    }
  };

  const start = (what: Pick<SideAsk, "quote" | "question" | "attachments">, at?: Opener) =>
    sideChatFlow(desk, { source: session, target: openTargetFor(at, panelAvailable), ...what });

  /** "Ask in side chat" with a selection, and `+ → Side chat` without one. Nothing is sent. */
  const sideChat = async (quote?: string | { markdown: string }, at?: Opener): Promise<Branch | null> => {
    try {
      return (await start({ quote }, at)).branch;
    } catch (error) {
      tell({ type: "error", title: t(TEXT.startFailed), description: reasonOf(error) });
      return null;
    }
  };

  /** The composer's `/fork`. The store refuses while a turn runs, so the last reply is a finished one. */
  const forkLastReply = async (attachments: string[]): Promise<true> => {
    if (partial) throw new Error(t(TEXT.earlierLoading));
    const turns = turnsToLastReply(rows);
    if (!turns) throw new Error(t(TEXT.nothingToFork));
    if (attachments.length) throw new Error(t(TEXT.forkAlone));
    await fork(turns);
    return true;
  };

  /**
   * The composer's `/btw`, `/side` and `/fork`. False for any other prompt, which the thread sends as usual.
   * Otherwise it resolves once the side chat is open, with its question on the way, and rejects with the reason when
   * none could be made: the composer then keeps the prompt.
   */
  const handle = (text: string, attachments: string[] = []): false | Promise<true> => {
    if (/^\/fork\s*$/u.test(text)) return forkLastReply(attachments);
    const question = sideAsk(text, served);
    if (question === null) return false;
    return start({ question, attachments }).then(
      () => true as const,
      (error: unknown) => {
        throw new Error(`${t(TEXT.startFailed)} ${reasonOf(error)}`);
      },
    );
  };

  const reasons = options.data;
  return {
    /** What the session is and can branch into, once the store has said. */
    options: reasons,
    forkReason: reasons?.fork ?? "",
    summaryReason: reasons?.summary ?? "",
    sideChatReason: reasons?.side_chat ?? "",
    fork,
    /** The sidebar's and the menu's "Fork thread": the whole conversation. */
    forkThread: () => fork(WHOLE),
    sideChat,
    handle,
    dialog: asked?.session === session && <SetupQuestion setup={asked.setup} answer={answer} />,
  };
}

/** The setup script a fork's worktree would run, shown before anything is made: the sidebar's question. */
export function SetupQuestion({
  setup,
  answer,
}: {
  setup: BranchSetup;
  /** The approved script, null to make the worktree without it, undefined to make nothing. */
  answer: (consent: string | null | undefined) => void;
}) {
  const t = useTranslation();
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) answer(undefined);
      }}
    >
      <DialogPopup>
        <DialogHeader title={t(SETUP_TITLE)} description={setup.file} />
        <DialogBody>
          <SetupChoices setup={setup} answer={answer} />
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

export const SETUP_TITLE = "Run the worktree setup script?";

/** The script as it would run, and the three answers. The text shown is the text that is approved. */
export function SetupChoices({
  setup,
  answer,
}: {
  setup: BranchSetup;
  answer: (consent: string | null | undefined) => void;
}) {
  const t = useTranslation();
  return (
    <>
      <pre className="max-h-64 overflow-auto whitespace-pre-wrap">{setup.script}</pre>
      <div className="mt-4 flex justify-end gap-2">
        <Button variant="ghost" onClick={() => answer(undefined)}>
          {t("Cancel")}
        </Button>
        <Button variant="secondary" onClick={() => answer(null)}>
          {t("Skip setup")}
        </Button>
        <Button onClick={() => answer(setup.script)}>{t("Run setup")}</Button>
      </div>
    </>
  );
}
