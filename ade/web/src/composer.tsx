import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import {
  PromptInput,
  PromptInputActions,
  PromptInputAttachments,
  PromptInputBody,
  PromptInputContextUsage,
  PromptInputFooter,
  PromptInputTools,
  UploadError,
  insertText,
  usePromptInput,
  type PromptFile,
  type PromptMessage,
} from "@rokartur/ui/prompt-input";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
  type Ref,
  type RefObject,
} from "react";
import { createPortal, flushSync } from "react-dom";
import { toolbar } from "virtual:icons";
import { MidTurn, PrimaryAction } from "./composer-actions";
import { ChipsRow } from "./composer-chips";
import { CitationsRow } from "./composer-citation-chips";
import { citations } from "./composer-citation-store";
import {
  CITATION_MAX_CHARS,
  commentPlace,
  insertQuote,
  quoteBlocks,
  quoteMarkdown,
  removeQuote,
  replyOpening,
  type CitedQuote,
} from "./composer-citations";
import { CollapsedComposer } from "./composer-collapsed";
import { ComposerControls } from "./composer-controls";
import { applyEdit } from "./composer-editor";
import { ComposerField, type SendIntent } from "./composer-field";
import { historySearch, type PromptHistory } from "./composer-history";
import { useComposerHotkeys } from "./composer-hotkeys";
import { NARROW_VIEW, collapsesComposer, compactFooter, showsContextRow } from "./composer-layout";
import { MAX_ATTACHMENTS, lengthProblem } from "./composer-limits";
import { useBotsToAsk } from "./bots-session";
import { withoutChip, type Chip, type KnownMentions } from "./composer-mentions";
import { ComposerMenu } from "./composer-menu";
import type { MentionSources } from "./composer-menu-items";
import { pullRequestDocument, pullRequestFileName, pullRequestOf } from "./composer-pull-request";
import { nextToSend, type QueueState, type QueuedEntry } from "./composer-queue";
import { QueueList } from "./composer-queue-list";
import { NO_SLOT, placeSlot, settleFocus, type QuestionSlot } from "./composer-question-slot";
import { dispatchQueue, nextQueueId, queueOf, useQueue } from "./composer-queue-store";
import {
  followUp,
  isLostAttachment,
  primaryAction,
  requiresModifier,
  sendShortcutOf,
  type FollowUp,
  type SendShortcut,
} from "./composer-send";
import { restoreInto, restoreProblem, stashKeyAction, type StashEntry } from "./composer-stash";
import { StashBadge, StashDrawer } from "./composer-stash-drawer";
import { stash, useStash } from "./composer-stash-store";
import { createAdmissions, type Admissions } from "./composer-uploads";
import { LinkedPromptInbox } from "./desktop-linked-prompt";
import { DictationControls, type DictationHandle } from "./dictation";
import { DraftBridge, upload } from "./draft-bridge";
import { useFreshStart } from "./fresh-start";
import { flushDrafts } from "./drafts";
import { FILE_MENTION_DRAG_TYPE, dataTransferHasFileMention, mentionSuffix } from "./file-explorer";
import { ToolbarGlyph } from "./icon";
import {
  agentsOnPath,
  answer,
  cancelTurn,
  forgeItem,
  openCliSession,
  sendPrompt,
  sessionAction,
  sessionFiles,
  sessions,
  setOption,
  switchAgent,
  warmSession,
  type Command,
  type ConfigOption,
  type SessionReply,
} from "./ipc";
import { openMemory } from "./memory-document";
import { recordPromptSent } from "./onboarding-star";
import { isCommand, requiresConfirmation, waitsForTurn } from "./prompt-routing";
import { providerAgents } from "./providers";
import { providersView } from "./providers-ipc";
import { ReadAloudBar } from "./read-aloud-bar";
import { useServeSideQuestion } from "./serve-side-question";
import { SessionReplyDialog } from "./session-reply";
import { RELATIONS_KEY } from "./side-chat-actions";
import { branchRelations } from "./side-chat-ipc";
import { MENTION, mentionChoices, withMention } from "./side-chat-model";
import type { openRequest } from "./thread";
import type { Citation } from "./transcript-model";
import { ComposerAddMenu } from "./window-snapshot";
import { WorkspaceCompletion } from "./workspace-completion";

// A question form loads with the first question an agent asks, not with the window.
const QuestionForm = lazy(async () => ({ default: (await import("./question-form")).QuestionForm }));

export type ComposerHandle = {
  editPrompt: (text: string) => void;
  /** Focuses the message field, not a field of an open question form, without scrolling the thread. */
  focus: () => void;
  /** Writes `@path` over the message field's selection, as the `@` menu does, or at its end before the field was used. */
  mentionFile: (path: string) => void;
  /** Names another session by its link (`ade://session/<id>`) once, on a line of its own after what is written. */
  appendMention: (link: string) => void;
  /** Puts `text` after what is written, set apart by an empty line. */
  append: (text: string) => void;
  /**
   * Quotes a reply in the draft: a block quote where the caret is, drawn as a chip that leads back to the reply.
   * `"reply"` quotes how the response starts, before the draft, in place of an earlier reply's quote. False when the
   * composer cannot take the quote: the caller then keeps its selection.
   */
  cite: (citation: Citation, as?: "quote" | "reply") => boolean;
  /**
   * Sends `prompt` again by the rules a typed message is sent by, without touching the draft. `attachments` are the
   * stored paths that went with it; one that is gone is asked about, never left out. Resolves with whether it went.
   */
  retry: (prompt: string, nth: number, attachments?: readonly string[]) => Promise<boolean>;
};

type Props = {
  ref?: Ref<ComposerHandle>;
  id: string;
  /** The stored draft: the text left in the composer, or the prompt a rewind took back. */
  draft: string;
  draftAttachments: string[];
  draftFresh?: boolean;
  served: boolean;
  /** Opens session `id` in this window. `fresh` marks one that `/clear` started, so the window keeps the earlier conversation above it. */
  onSession?: (id: string, fresh?: boolean) => void;
  workspaceControls?: ReactNode;
  cloneReason: string | null;
  missingAgent: boolean;
  providers?: () => void;
  retry: () => void;
  windowAction?: (command: string) => boolean | Promise<boolean>;
  working: boolean;
  enterSends: boolean;
  /** The agent's pickers: model, effort, permission mode and its own. */
  config: ConfigOption[];
  commands: Command[];
  /** The command line of the session's agent. */
  agent: string[];
  /** After the agent changed: the thread reads the session again. */
  onAgentSwitched: () => Promise<unknown>;
  /** The agent's context window, once it reported one. */
  usage: { used: number; size: number } | null;
  cost: number | null;
  /** The permission request or question the agent waits on. */
  request: ReturnType<typeof openRequest>;
  /** Whether Markdown is styled and edited as it is typed (T3 Code's `composerRichTextEnabled`). On unless said. */
  richText?: boolean;
  /** The key that sends (T3 Code's `sendShortcut`). Without it `enterSends` decides between Enter and mod+Enter. */
  sendShortcut?: SendShortcut;
  /** What a message sent during a turn does (T3 Code's `followUpBehavior`). Steers unless said. */
  followUp?: FollowUp;
  /** Whether the `/` menu lists the skills too (T3 Code's `showSkillsInSlashMenu`). It does unless said. */
  showSkillsInSlashMenu?: boolean;
  /** `Settings.hidden_skills`: left out of the `/`, `$` and `:` menus. */
  hiddenSkills?: readonly string[];
  /** Reads a skill's instructions for `:name`. Without it that trigger does nothing. */
  expandSkill?: (name: string) => Promise<string>;
  /** The prompt the agent expects next, shown as ghost text in an empty composer. */
  suggestion?: string | null;
  /** The suggestion was taken (Tab, ArrowRight, a click) or refused (Escape): either way it is not shown again. */
  onSuggestionDismiss?: (outcome: "accepted" | "dismissed") => void;
  /**
   * The session has no history yet (T3 Code's draft thread): its other send key sends in the background, and the row
   * under the composer shows.
   */
  pristine?: boolean;
  /** Keeps the row under the composer once the thread has started (T3 Code's `persistComposerContextStrip`). */
  persistContextRow?: boolean;
  /** After a message was taken with one of the keys that also move on: another draft, a new session, the next one. */
  onSendIntent?: (intent: "background" | "new" | "next") => void;
  /** What the window lists for the `@` menu and the chips. Sessions and projects are read here when left out. */
  mentions?: Omit<MentionSources, "files">;
  /** Opens what a chip of the draft names. Without it the chips are not buttons. */
  onOpenMention?: (chip: Chip) => void;
  /** Folds a resting composer to one row in a wide view too, as when the thread is scrolled up. */
  collapsed?: boolean;
  /** The prompts the window shows as sent, oldest first, for ArrowUp and ArrowDown. Without it the arrows only move the caret. */
  promptHistory?: () => PromptHistory;
  /**
   * Takes a prompt that is a side question (`/side`, `/btw`) to a chat of its own: false when the prompt is not one,
   * else a promise that settles when the side chat has it. Asked before the prompt is sent, queued or steered.
   */
  onSidePrompt?: (text: string, attachments: string[]) => false | Promise<true>;
  /**
   * Shows row `row` of this session's thread, where a quote of the draft was taken from; false when the thread does
   * not show it. Without it the chip of such a quote is not a button.
   */
  onRevealCitation?: (row: number) => boolean;
};

type Prompt = ReturnType<typeof usePromptInput>;
type Entry = QueuedEntry<PromptFile>;
/** The place a question's form lends the composer's controls, and the field of its answer. */
type AnswerSlot = QuestionSlot<HTMLElement, HTMLTextAreaElement | HTMLInputElement>;

const NO_SKILLS: readonly string[] = [];
const mac = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");
/** The type of a session row dragged from the sidebar (`SESSION_MIME` of `sidebar-list.tsx`): it carries the id. */
const SESSION_DRAG_TYPE = "application/x-ade-session";
const PLACEHOLDER = "Ask Agent…  @ files, / commands, $ skills";

/** A stored attachment as the form passes its own files around: only where it is and what it is called are known. */
function storedFile(path: string, at: number): PromptFile {
  const name = path.slice(Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1) || "attachment";
  return { id: `stored-${at}-${name}`, file: new File([], name), name, size: 0, type: "", state: "done", result: path };
}

function subscribeNarrow(changed: () => void) {
  const query = matchMedia(NARROW_VIEW);
  query.addEventListener("change", changed);
  return () => query.removeEventListener("change", changed);
}

/** Whether the view is as narrow as the one T3 Code collapses a resting composer in. */
function useNarrowView() {
  return useSyncExternalStore(
    subscribeNarrow,
    () => matchMedia(NARROW_VIEW).matches,
    () => false,
  );
}

/**
 * The prompt box under a thread. Enter sends by the send key in effect; a message sent while the agent works steers
 * the turn or waits in the queue; Stop holds the queue until Resume.
 */
export function Composer({
  ref,
  id,
  draft,
  draftAttachments,
  draftFresh = false,
  served,
  onSession,
  workspaceControls,
  providers,
  missingAgent,
  cloneReason,
  retry,
  windowAction,
  working,
  enterSends,
  config,
  commands,
  agent,
  onAgentSwitched,
  usage,
  cost,
  request,
  richText = true,
  sendShortcut,
  followUp: followUpSetting = "steer",
  showSkillsInSlashMenu = true,
  hiddenSkills = NO_SKILLS,
  expandSkill,
  suggestion = null,
  onSuggestionDismiss,
  pristine = false,
  persistContextRow = false,
  onSendIntent,
  mentions,
  onOpenMention,
  collapsed: forcedCollapse = false,
  promptHistory,
  onSidePrompt,
  onRevealCitation,
}: Props) {
  const client = useQueryClient();
  const { bots, ask: askBot } = useBotsToAsk(id, agent.includes("--no-session"));
  const menuSources = useMemo(() => (bots.length ? { ...mentions, bots } : mentions), [mentions, bots]);
  const active = useRef(true);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  const catalog = useQuery({
    queryKey: ["providers"],
    queryFn: providersView,
    select: providerAgents,
    staleTime: 30_000,
    retry: false,
  });
  // Old installations may only have discovery through PATH. A deliberately disabled provider stays hidden.
  const pathAgents = useQuery({
    queryKey: ["agents"],
    queryFn: agentsOnPath,
    enabled: catalog.isError,
    staleTime: 30_000,
  });
  const agents = catalog.isError ? pathAgents : catalog;
  const [problem, setProblem] = useState("");
  // What happened to a message that is no error: it was queued where it was meant to steer, a stash is full.
  const [notice, setNotice] = useState("");
  const [saveError, setSaveError] = useState("");
  const [dangerous, setDangerous] = useState<{ option: ConfigOption; value: string } | null>(null);
  const [panel, setPanel] = useState<{ command: string; reply: SessionReply } | null>(null);
  const [waiting, setWaiting] = useState(false);
  // The server can finish a choice after its dialog has closed. Only the latest
  // command may update this composer, including its error and waiting state.
  const commandRevision = useRef(0);
  const startCommand = () => {
    const revision = ++commandRevision.current;
    setWaiting(true);
    setProblem("");
    return () => active.current && commandRevision.current === revision;
  };
  const closePanel = () => {
    commandRevision.current++;
    setWaiting(false);
    setProblem("");
    setPanel(null);
  };
  const report = (error: unknown) => setProblem(String(error));
  useEffect(() => {
    if (!dangerous) return;
    const shown = dangerous.option;
    const current = config.find((option) => option.id === shown.id);
    if (
      current &&
      current.category === shown.category &&
      current.current === shown.current &&
      current.mode_revision === shown.mode_revision &&
      current.choices.some((choice) => choice.value === dangerous.value)
    )
      return;
    setDangerous(null);
    setProblem("The permission mode changed. Review it again before allowing full access.");
  }, [config, dangerous]);
  const select = async (option: ConfigOption, value: string, confirmed = false) => {
    setDangerous(null);
    setProblem("");
    try {
      await setOption(id, option, value, confirmed);
    } catch (error) {
      report(error);
    }
  };
  const pickAgent = async (value: string) => {
    const picked = agents.data?.find((choice) => choice.command.join(" ") === value);
    if (!picked) return;
    setProblem("");
    await flushDrafts();
    await switchAgent(id, picked.command);
    await onAgentSwitched();
    // The new agent starts now, so its pickers show before the next prompt.
    await warmSession(id);
  };
  const [text, setText] = useState(draft);
  const sideQuestion = useServeSideQuestion(id, setText, report);
  const dictation = useRef<DictationHandle>(null);
  // A question answered in writing lends a place in its footer to the pickers and voice input. The form calls this
  // from an effect that depends on it: it must stay the same function.
  const [slot, setSlot] = useState<AnswerSlot>(NO_SLOT);
  const controlsSlot = useCallback(
    (host: AnswerSlot["host"], field: AnswerSlot["field"]) => setSlot((now) => placeSlot(now, host, field)),
    [],
  );
  const root = useRef<HTMLDivElement>(null);
  // What the form's own parts share: the files, the menu that has the keys, `submit`. Set while the form renders.
  const prompt = useRef<Prompt | null>(null);
  // A field nobody has put the caret in reports a selection at its start: a mention then belongs at its end.
  const usedField = useRef(false);
  // A question form above the prompt has fields of its own: the message field is the one named `message`.
  const messageField = () => root.current?.querySelector<HTMLTextAreaElement>("textarea[name=message]") ?? null;

  // The focus is in the composer or in a menu it opened: a composer folded to one row is open while it is.
  const [focusedWithin, setFocusedWithin] = useState(false);
  const leaving = useRef<number | null>(null);
  useEffect(
    () => () => {
      if (leaving.current !== null) cancelAnimationFrame(leaving.current);
    },
    [],
  );
  /** Runs `then` with the message field once it can take the focus: a folded composer opens first. */
  const withField = (then: (field: HTMLTextAreaElement) => void) => {
    const field = messageField();
    if (!field) return;
    if (field.offsetParent !== null) {
      then(field);
      return;
    }
    setFocusedWithin(true);
    requestAnimationFrame(() => {
      const shown = messageField();
      if (shown) then(shown);
    });
  };
  const fresh = useFreshStart(id, draftFresh, onSession, () => withField((field) => field.focus()), report);
  // What the handle does with what is defined further down, as it is on the latest render.
  const acts = useRef<Pick<ComposerHandle, "cite" | "retry">>({ cite: () => false, retry: async () => false });
  useImperativeHandle(
    ref,
    () => ({
      cite: (citation, as) => acts.current.cite(citation, as),
      retry: (again, nth, attachments) => acts.current.retry(again, nth, attachments),
      editPrompt(prompt) {
        setText(prompt);
        withField((field) => field.focus());
      },
      focus() {
        withField((field) => field.focus({ preventScroll: true }));
      },
      mentionFile(path) {
        const field = messageField();
        // The path goes in as it is, spaces included: the agent reads the mention up to the space after it.
        const mention = (before: string) => (before && !/\s$/u.test(before) ? " " : "") + "@" + path + " ";
        if (!field) {
          setText((current) => current + mention(current));
          return;
        }
        const start = usedField.current ? field.selectionStart : field.value.length;
        const end = usedField.current ? field.selectionEnd : field.value.length;
        // A folded composer opens, so the mention is seen where it went.
        if (field.offsetParent === null) setFocusedWithin(true);
        insertText(field, mention(field.value.slice(0, start)), start, end);
      },
      append(text) {
        const after = (draft: string) => (draft.trim() ? `${draft.trimEnd()}\n\n${text}\n\n` : `${text}\n\n`);
        if (!messageField()) return setText(after);
        withField((field) => {
          const next = after(field.value);
          applyEdit(field, { text: next, start: next.length, end: next.length });
        });
      },
      appendMention(link) {
        if (!messageField()) {
          setText((current) => withMention(current, link));
          return;
        }
        withField((field) => {
          const next = withMention(field.value, link);
          if (next === field.value) field.focus({ preventScroll: true });
          else applyEdit(field, { text: next, start: next.length, end: next.length });
        });
      },
    }),
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- the methods read refs and call setters, which never change
    [],
  );
  // A file dragged from the tree carries its mention under a type of its own, and a session dragged from the sidebar
  // its id. Only those drags are taken here: files and text go on to the attachment drop and to the field.
  const claimMention = (event: React.DragEvent) => {
    const types = Array.from(event.dataTransfer.types);
    if (!dataTransferHasFileMention(types) && !types.includes(SESSION_DRAG_TYPE)) return false;
    event.preventDefault();
    event.stopPropagation();
    return true;
  };
  const dropMention = (payload: string) => {
    const field = messageField();
    if (!field) {
      setText((current) => current + (mentionSuffix(current, payload) ?? ""));
      return;
    }
    const suffix = mentionSuffix(field.value, payload);
    if (suffix === null) return;
    if (field.offsetParent === null) setFocusedWithin(true);
    // After the whole draft, as T3 Code does: a selection in it is kept, not written over.
    insertText(field, suffix, field.value.length, field.value.length);
  };
  const dropSession = (session: string) => {
    // A session is not mentioned in itself, and its id is one word of the mention.
    if (session === id || !/^[\w.-]+$/u.test(session)) return;
    const field = messageField();
    const mention = (before: string) => (before && !/\s$/u.test(before) ? " " : "") + "@thread:" + session + " ";
    if (!field) {
      setText((current) => current + mention(current));
      return;
    }
    if (field.offsetParent === null) setFocusedWithin(true);
    insertText(field, mention(field.value), field.value.length, field.value.length);
  };
  const [sending, setSending] = useState(false);
  const busy = working || sending;
  // Listed once the prompt has an `@`, and again after a minute.
  const files = useQuery({
    queryKey: ["files", id],
    queryFn: () => sessionFiles(id),
    enabled: text.includes("@"),
    staleTime: 60_000,
  });
  // The titles of the sessions a draft mentions, when the window does not list them itself.
  const listedSessions = useQuery({
    queryKey: ["sessions"],
    queryFn: sessions,
    enabled: !mentions?.sessions && /@thread:|:\/\/(?:threads|session)\//u.test(text),
    staleTime: 30_000,
  });
  // The session's side chats, for the titles of the ones a draft names by their link.
  const relations = useQuery({
    queryKey: [RELATIONS_KEY, id],
    queryFn: () => branchRelations(id),
    enabled: !mentions?.sideChats && text.includes(MENTION),
  });
  const known = useMemo<KnownMentions>(() => {
    const titled = mentions?.sessions ?? listedSessions.data;
    const sides = mentions?.sideChats ?? mentionChoices(relations.data);
    return {
      files: files.data ? new Set(files.data) : undefined,
      skills: new Set(
        commands.flatMap((command) => (command.name.startsWith("skill:") ? [command.name.slice("skill:".length)] : [])),
      ),
      sessions:
        titled || sides.length > 0
          ? new Map([
              ...(titled ?? []).map((session) => [session.id, session.title] as const),
              ...sides.map((side) => [side.id, side.label] as const),
            ])
          : undefined,
      models: mentions?.models ? new Map(mentions.models.map((model) => [model.id, model.label])) : undefined,
      environments: mentions?.environments
        ? new Map(mentions.environments.map((machine) => [machine.id, machine.label]))
        : undefined,
    };
  }, [files.data, commands, mentions, listedSessions.data, relations.data]);

  const [destination, setDestination] = useState<{ host: string | null; session: string; fresh?: boolean } | null>(
    null,
  );
  const visit = async (target: { host: string | null; session: string }, current = startCommand(), fresh = false) => {
    try {
      if (!onSession) throw new Error("Open this conversation in the main window to switch sessions.");
      await flushDrafts();
      if (!current()) return;
      const next = await openCliSession(
        target.host === "local" ? null : target.host,
        target.session,
        fresh ? id : null,
      );
      await Promise.all(
        ["sidebar", "sessions", "activity", "cli-sessions"].map((key) => client.invalidateQueries({ queryKey: [key] })),
      );
      if (current()) {
        setDestination(null);
        setPanel(null);
        onSession(next, fresh);
      }
    } catch (error) {
      if (!current()) return;
      // Keep the new id for retry. A second confirmation could create a second fork.
      setPanel(null);
      // A retry opens the same session the same way.
      setDestination({ host: target.host, session: target.session, fresh });
      report(error);
    } finally {
      if (current()) setWaiting(false);
    }
  };
  const runCommand = async (command: string) => {
    const current = startCommand();
    try {
      if (sideQuestion.handle(command)) {
        setPanel(null);
        return;
      }
      if (command.trim() === "/voice") {
        const answer = await dictation.current?.start({ enter: "stop" });
        if (!current()) return;
        if (!answer?.started) throw new Error(answer?.message ?? "Voice input is not available on this device.");
        setPanel(null);
        return;
      }
      const handled = await windowAction?.(command.trim());
      if (!current()) return;
      if (handled) {
        setPanel(null);
        return;
      }
      const attach = /^\/(?:attach|resume)\s+([a-z0-9-]+)$/i.exec(command.trim());
      if (attach) {
        const at = agent.indexOf("--on");
        await visit({ host: at >= 0 ? (agent[at + 1] ?? null) : null, session: attach[1] }, current);
        return;
      }
      const reply = await sessionAction(id, "command", command);
      if (!current()) return;
      if (!panel && fresh.arm(command, reply)) {
        setPanel(null);
        return;
      }
      const requested = command.trim();
      // Only a command submitted by this composer may change this window's clipboard.
      // In particular a command offered as a choice by another panel never copies automatically.
      if (
        !panel &&
        (requested === "/copy" || requested === "/copy-session-path") &&
        typeof reply.copy === "string" &&
        !reply.panel &&
        !reply.document &&
        !reply.session &&
        !reply.started &&
        reply.draft === null &&
        reply.choices.length === 0
      ) {
        let localCopy: "copied" | "failed";
        try {
          await navigator.clipboard.writeText(reply.copy);
          localCopy = "copied";
        } catch {
          localCopy = "failed";
        }
        const result = { ...reply, localCopy };
        if (current()) setPanel({ command: requested, reply: result });
        return;
      }
      if (reply.document) {
        openMemory(id, reply.document);
        setPanel(null);
        return;
      }
      if (reply.session) {
        await visit({ host: reply.host, session: reply.session }, current, /^\/clear confirm \d+$/.test(requested));
        return;
      }
      if (reply.draft !== null) {
        setText(reply.draft);
        requestAnimationFrame(() => {
          if (current()) withField((field) => field.focus());
        });
      }
      setPanel(reply.started || reply.draft !== null ? null : { command, reply });
    } catch (error) {
      if (current()) throw error;
    } finally {
      if (current()) setWaiting(false);
    }
  };

  // The limits of one message (`media.ts`) for every file that is uploaded: see `composer-uploads.ts`.
  const [admissions] = useState(() => createAdmissions<File>());
  const uploadWithinLimits = (file: File) => {
    const refused = admissions.admit(file, { name: file.name || "This file", size: file.size, type: file.type });
    // Refused, it stays in the message with why, and the message waits: nothing is left out without a word. Room can
    // be made and the upload tried again, so a draft restored over the limits loses none of its files.
    if (refused) return Promise.reject(new UploadError(refused, { retryable: true }));
    return upload(id, file);
  };

  // The window's queue of this session: messages that wait for the agent, kept while another session is shown.
  const [queue, dispatch] = useQueue<PromptFile>(id);
  const enqueue = (message: string, attached: PromptFile[]) =>
    dispatch({ type: "enqueue", entry: { id: nextQueueId(), text: message, files: attached } });
  /** A command that waits for the turn: once in the queue, however often it is asked for. */
  const waitForTurn = (command: string) => {
    const waits = queueOf<PromptFile>(id).entries.some((entry) => entry.text === command && entry.files.length === 0);
    if (!waits) enqueue(command, []);
  };

  /** Sends one message now: a command of the served session runs, anything else starts a turn. */
  const sendNow = async (message: string, attached: readonly PromptFile[]) => {
    setSending(true);
    try {
      if (cloneReason) throw new Error(cloneReason + ". Your draft is still here.");
      if (missingAgent && !isCommand(message)) {
        throw new Error(
          "Agent CLI is unavailable. Your draft is still here. Choose an installed agent or open provider settings, then retry.",
        );
      }
      if (served && isCommand(message) && attached.length === 0) {
        await fresh.track(message, runCommand);
      } else {
        await sendPrompt(
          id,
          message,
          attached.map((file) => file.result as string),
        );
        // Only a prompt the user sent counts, and a private session (`--no-session`) leaves no trace of it.
        if (!agent.includes("--no-session")) void recordPromptSent().catch(() => undefined);
      }
    } finally {
      if (active.current) setSending(false);
    }
  };

  /** Work for a bot leaves this session alone, busy or not; its answer shows over the composer. False for the rest. */
  const leavesForBot = (message: string, attached: readonly PromptFile[]) =>
    askBot(
      message,
      attached.map((file) => file.result as string),
    );

  /** A side question leaves for a chat of its own, whatever this session does. Resolves with whether it was one. */
  const leavesAsSide = async (message: string, attached: readonly PromptFile[]) => {
    // While the project is cloned nothing is sent: `sendNow` says why.
    if (cloneReason) return false;
    const side = onSidePrompt?.(
      message,
      attached.map((file) => file.result as string),
    );
    if (!side) return false;
    await side;
    return true;
  };

  // How the message being submitted was sent, read by `deliver` in the same task.
  const sendIntent = useRef<SendIntent | null>(null);
  // What the window does once the message is taken: the turn has started, or the send has resolved.
  const afterSend = useRef<"background" | "new" | "next" | null>(null);
  const latest = useRef({ onSendIntent });
  latest.current = { onSendIntent };
  const moveOn = () => {
    const intent = afterSend.current;
    afterSend.current = null;
    if (intent) latest.current.onSendIntent?.(intent);
  };
  useEffect(() => {
    if (working) moveOn();
  }, [working]);

  /**
   * Takes a message by the composer's rules, whether the form submitted it or the thread asks for it again: a side
   * question leaves, a fresh start begins, an idle session starts a turn, a running one is steered or the message
   * waits. Rejects with why it was not taken.
   */
  const route = async (message: string, attached: PromptFile[], intent: SendIntent | null) => {
    const asked = leavesForBot(message, attached);
    if (asked) return void (await asked);
    // Before anything else has the message: a side question is never queued behind a turn or steered into it.
    if (await leavesAsSide(message, attached)) return;
    const command = served && isCommand(message) && attached.length === 0;
    if (
      !command &&
      (fresh.pending() ||
        queueOf<PromptFile>(id).entries.some((entry) => entry.text.trim() === "/clear" && !entry.files.length))
    ) {
      throw new Error("Wait for /clear to finish before sending. Your draft is still here.");
    }
    if (!command && fresh.armed) {
      if (cloneReason) throw new Error(cloneReason + ". Your draft is still here.");
      await fresh.send(
        message,
        attached.map((file) => file.result as string),
      );
      void recordPromptSent().catch(() => undefined);
      return;
    }
    const after = intent === "background" || intent === "new" || intent === "next" ? intent : null;
    if (!busy) {
      // The messages that wait go first: a new one continues a held queue, behind them. A command is no message.
      if (queueOf<PromptFile>(id).entries.length > 0 && !command) {
        enqueue(message, attached);
        return;
      }
      afterSend.current = after;
      try {
        await sendNow(message, attached);
      } catch (error) {
        afterSend.current = null;
        throw error;
      }
      moveOn();
      return;
    }
    // A slash command is a private control: it waits for the turn and is never steered into it.
    if (command) {
      enqueue(message, attached);
      return;
    }
    const plan = followUp({
      setting: followUpSetting,
      alternate: intent === "alternate",
      served,
      files: attached.length,
    });
    if (plan.where === "server") {
      await sessionAction(id, plan.action, message);
      if (after) latest.current.onSendIntent?.(after);
      return;
    }
    enqueue(message, attached);
    if (plan.notice) setNotice(plan.notice);
  };

  // A prompt asked for again whose attachments are gone. It goes as text alone only on the user's word.
  const [lostRetry, setLostRetry] = useState<{ prompt: string; nth: number } | null>(null);

  /** What the form does with a submitted message. A rejection puts the message and its uploads back in the field. */
  const deliver = async ({ text: message, files: attached }: PromptMessage) => {
    const intent = sendIntent.current;
    sendIntent.current = null;
    setProblem("");
    setNotice("");
    setLostRetry(null);
    try {
      if (queueOf<PromptFile>(id).editing)
        throw new Error("A queued message is open in the composer. Update or cancel it first.");
      const over = lengthProblem(message);
      if (over) throw new Error(over);
      await route(message, attached, intent);
    } catch (error) {
      report(error);
      // PromptInput restores rejected messages and their uploads. A completed turn never rejects here.
      throw error;
    }
  };

  const retrying = useRef(false);
  /** Sends a prompt of the thread again. The field, the draft and its attachments stay as they are. */
  const retryPrompt = async (message: string, nth: number, paths: readonly string[] = []) => {
    // One at a time: a second click while the first is on its way would send the prompt twice.
    if (retrying.current) return false;
    retrying.current = true;
    setProblem("");
    setNotice("");
    setLostRetry(null);
    try {
      const over = lengthProblem(message);
      if (over) throw new Error(over);
      await route(message, paths.map(storedFile), null);
      return true;
    } catch (error) {
      if (!active.current) return false;
      if (paths.length > 0 && isLostAttachment(error)) setLostRetry({ prompt: message, nth });
      else report(error);
      return false;
    } finally {
      retrying.current = false;
    }
  };

  /** Quotes a reply in the draft: a citation where the caret is, a reply's quote before the draft, one at a time. */
  const cite = (citation: Citation, as: "quote" | "reply" = "quote") => {
    if (!messageField() || prompt.current?.disabled) return false;
    // Only "Reply to this response" hands over more than a selection may hold: it is answered by how it starts.
    const reply = as === "reply" || citation.text.length > CITATION_MAX_CHARS;
    const markdown = reply ? quoteMarkdown(replyOpening(citation.text)) : citation.markdown;
    if (!markdown.replace(/[>\s]/gu, "")) return false;
    // A private session leaves no trace: its quote is known while the window is open.
    citations.remember(
      markdown,
      { session: citation.session, row: citation.row, turns: citation.turns, ...(reply ? { reply } : {}) },
      !agent.includes("--no-session"),
    );
    setProblem("");
    setNotice("");
    withField((field) => {
      let draft = field.value;
      let caret: number;
      const same = quoteBlocks(draft).find((block) => block.markdown === markdown);
      if (same) {
        // Quoted already: the caret goes to what is typed about it.
        const place = commentPlace(draft, same);
        draft = place.text;
        caret = reply ? draft.length : place.end;
      } else if (reply) {
        // One response is replied to at a time: the quote of an earlier reply gives way.
        const earlier = quoteBlocks(draft).find((block) => citations.sourceOf(block.markdown)?.reply);
        const next = insertQuote(earlier ? removeQuote(draft, earlier).text : draft, 0, markdown, "start");
        draft = next.text;
        caret = next.caret;
      } else {
        const next = insertQuote(draft, usedField.current ? field.selectionEnd : draft.length, markdown);
        draft = next.text;
        caret = next.caret;
      }
      applyEdit(field, { text: draft, start: caret, end: caret });
      field.focus({ preventScroll: true });
    });
    return true;
  };
  acts.current = { cite, retry: retryPrompt };

  const canOpenCitation = (quote: CitedQuote) =>
    quote.source.session === id ? onRevealCitation !== undefined : onOpenMention !== undefined;
  /** A quote's chip leads back: to its row in this thread, or to the session it was taken from. */
  const openCitation = (quote: CitedQuote) => {
    setNotice("");
    const { session, row } = quote.source;
    if (session !== id) {
      onOpenMention?.({ kind: "thread", label: known.sessions?.get(session) || "Session", value: session });
      return;
    }
    if (onRevealCitation?.(row) === false) setNotice("The quoted response is no longer shown in this thread.");
  };

  // The queue goes one message at a time while the agent is idle and nothing holds it.
  const inFlight = useRef(false);
  const [tick, kick] = useState(0);
  const pump = useRef({ sendNow, leavesForBot, leavesAsSide, report });
  pump.current = { sendNow, leavesForBot, leavesAsSide, report };
  useEffect(() => {
    if (inFlight.current) return;
    const entry = nextToSend(queue, !busy);
    if (!entry) return;
    inFlight.current = true;
    dispatchQueue<PromptFile>(id, { type: "take", id: entry.id });
    void (async () => {
      try {
        // A queued message edited into work for a bot or a side question leaves as one.
        const asked = pump.current.leavesForBot(entry.text, entry.files);
        if (asked) await asked;
        else if (!(await pump.current.leavesAsSide(entry.text, entry.files)))
          await pump.current.sendNow(entry.text, entry.files);
      } catch (error) {
        // Back to the front with the reason, and the queue holds: nothing is lost, nothing is retried by itself.
        dispatchQueue<PromptFile>(id, { type: "restore", entry, error: String(error) });
        if (active.current) pump.current.report(error);
      } finally {
        inFlight.current = false;
        if (active.current) kick((count) => count + 1);
      }
    })();
  }, [id, queue, busy, tick]);

  /** thread.stop: the turn ends, and the messages that wait stay until Resume. */
  const stopTurn = () => {
    dispatch({ type: "pause" });
    void cancelTurn(id).catch(report);
  };
  const steerable = (entry: Entry) => served && entry.files.length === 0 && !isCommand(entry.text);
  const sendNowTitle = (entry: Entry) =>
    !busy
      ? "Start a turn with this message"
      : steerable(entry)
        ? "Send into the current turn"
        : "Stop the turn and send this message";
  const steering = useRef(new Set<string>());
  const sendEntryNow = (entry: Entry) => {
    setProblem("");
    if (queue.editing?.id === entry.id || steering.current.has(entry.id)) return;
    const asked = leavesForBot(entry.text, entry.files);
    if (asked) {
      dispatchQueue<PromptFile>(id, { type: "take", id: entry.id });
      void asked.catch((error: unknown) => {
        dispatchQueue<PromptFile>(id, { type: "restore", entry, error: String(error) });
        if (active.current) report(error);
      });
      return;
    }
    if (busy && steerable(entry)) {
      steering.current.add(entry.id);
      void sessionAction(id, "steer", entry.text)
        .then(() => dispatchQueue<PromptFile>(id, { type: "remove", id: entry.id }), report)
        .finally(() => steering.current.delete(entry.id));
      return;
    }
    dispatch({ type: "front", id: entry.id });
    dispatch({ type: "resume" });
    // An agent that cannot be steered ends its turn for this message; the rest of the queue follows it.
    if (busy) void cancelTurn(id).catch(report);
  };
  const steerQueued = () => {
    const first = queue.entries[0];
    if (first) sendEntryNow(first);
  };
  const editEntry = (entry: Entry) => {
    if (queue.editing) return;
    dispatch({ type: "edit", id: entry.id, held: { text, files: [] } });
    // The field shows the message at once, so the caret can go to its end.
    flushSync(() => setText(entry.text));
    withField((field) => {
      field.focus();
      field.setSelectionRange(field.value.length, field.value.length);
    });
  };
  const saveEdit = () => {
    const editing = queue.editing;
    if (!editing) return;
    const value = (messageField()?.value ?? text).trim();
    const over = lengthProblem(value);
    if (over) {
      report(over);
      return;
    }
    const entry = queue.entries.find((item) => item.id === editing.id);
    dispatch({ type: "save", text: value, files: entry?.files ?? [] });
    setProblem("");
    setText(editing.held.text);
    withField((field) => field.focus());
  };
  const cancelEdit = () => {
    const editing = queue.editing;
    if (!editing) return;
    dispatch({ type: "cancel" });
    setText(editing.held.text);
  };
  const removeEntry = (entry: string) => {
    // The message open in the composer leaves with its edit: the draft it displaced comes back.
    if (queue.editing?.id === entry) setText(queue.editing.held.text);
    dispatch({ type: "remove", id: entry });
  };

  const send = (intent: SendIntent) => {
    const input = prompt.current;
    if (!input) return;
    if (queue.editing) {
      saveEdit();
      return;
    }
    const over = lengthProblem(input.text);
    if (over) {
      input.announce(over);
      return;
    }
    sendIntent.current = intent === "send" ? null : intent;
    input.submit();
    // `submit` has called `deliver` by now, or has refused an empty or unfinished message.
    sendIntent.current = null;
  };
  /** A click on the round button, before the form submits: the command key asks for the other follow-up. */
  const armIntent = (alternate: boolean) => {
    sendIntent.current = alternate ? "alternate" : null;
    // A recording or a command may take the submit instead: the intent does not outlive this click.
    if (alternate) setTimeout(() => (sendIntent.current = null), 0);
  };

  // composer.stash: drafts set aside, in this window's list.
  const stashed = useStash();
  const [stashOpen, setStashOpen] = useState(false);
  const restoreStash = (entry: StashEntry) => {
    const input = prompt.current;
    if (!input) return;
    // Its files join the ones the composer holds, in one message: when they do not fit, both stay where they are.
    const misfit = restoreProblem(
      input.files.filter((file) => file.state !== "error"),
      stash.hasFiles(entry.id) ? entry.files : [],
    );
    if (misfit) {
      setNotice(misfit);
      return;
    }
    const taken = stash.take(entry.id);
    if (!taken) return;
    setStashOpen(false);
    setNotice("");
    const next = restoreInto(input.text, taken.entry.text);
    flushSync(() => setText(next));
    withField((field) => {
      field.focus();
      field.setSelectionRange(next.length, next.length);
    });
    if (taken.files === null) {
      const names = taken.entry.files.map((file) => file.name).join(", ");
      setNotice(`The stashed prompt is back without its attachments, which a restart does not keep: ${names}.`);
    } else if (taken.files.length > 0) {
      // As new files: they upload again, into this session.
      input.addFiles(
        taken.files.map((file) => new File([file], file.name, { type: file.type, lastModified: file.lastModified })),
      );
    }
  };
  const stashKey = () => {
    const input = prompt.current;
    if (!input) return;
    const action = stashKeyAction(input.text.trim() === "" && input.files.length === 0, stashed.length);
    if (action === "none") return;
    if (action === "menu") {
      setStashOpen(true);
      return;
    }
    if (action === "restore") {
      const only = stashed[0];
      if (only) restoreStash(only);
      return;
    }
    if (queue.editing) {
      setNotice("Update or cancel the queued message before stashing.");
      return;
    }
    const refused = stash.add({
      text: input.text,
      files: input.files.map((file) => file.file),
      session: id,
      private: agent.includes("--no-session"),
    });
    if (refused) {
      setNotice(refused);
      return;
    }
    setNotice("");
    for (const file of input.files) input.removeFile(file.id);
    input.setText("");
    input.announce("Prompt stashed.");
  };

  /** A pull request picked from the `#` menu: its title, description and diff join the message as a file. */
  const attachPullRequest = (number: number) => {
    const name = pullRequestFileName(number);
    if (prompt.current?.files.some((file) => file.name === name)) return;
    void forgeItem(id, "pull_requests", number).then((item) => {
      const input = prompt.current;
      if (!active.current || !input || input.files.some((file) => file.name === name)) return;
      const document = pullRequestDocument(pullRequestOf(number, item.item, item.patch, item.state));
      input.addFiles([new File([document], name, { type: "text/markdown" })]);
    }, report);
  };

  useComposerHotkeys({
    root,
    working: busy,
    queued: queue.entries.length,
    mac,
    onStop: stopTurn,
    onSteerQueued: steerQueued,
  });

  // The pickers fold into one menu in a narrow composer. It measures itself: a narrow pane of a wide window folds too.
  const [compact, setCompact] = useState(false);
  useLayoutEffect(() => {
    const element = root.current;
    if (!element) return;
    const measure = () => setCompact(compactFooter(element.getBoundingClientRect().width));
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  const narrow = useNarrowView();
  const expand = () => {
    flushSync(() => setFocusedWithin(true));
    const field = messageField();
    if (!field) return;
    field.focus();
    field.setSelectionRange(field.value.length, field.value.length);
  };

  const shortcut = sendShortcutOf(sendShortcut, enterSends);
  const over = lengthProblem(text);

  return (
    <div
      ref={root}
      onFocusCapture={(event) => {
        if ((event.target as Element).matches("textarea[name=message]")) usedField.current = true;
        if (leaving.current !== null) cancelAnimationFrame(leaving.current);
        leaving.current = null;
        setFocusedWithin(true);
      }}
      onBlurCapture={() => {
        // The focus may be on its way to another part of the composer, or to a menu it opened: wait for where it lands.
        if (leaving.current !== null) cancelAnimationFrame(leaving.current);
        leaving.current = requestAnimationFrame(() => {
          leaving.current = null;
          setFocusedWithin(false);
        });
      }}
      onDragEnterCapture={claimMention}
      onDragOverCapture={(event) => {
        if (claimMention(event)) event.dataTransfer.dropEffect = "move";
      }}
      onDropCapture={(event) => {
        if (!claimMention(event)) return;
        const mention = event.dataTransfer.getData(FILE_MENTION_DRAG_TYPE);
        if (mention) dropMention(mention);
        else dropSession(event.dataTransfer.getData(SESSION_DRAG_TYPE));
      }}
      className="composer-wrap mx-auto flex w-full flex-none flex-col gap-2"
      style={
        {
          "--attach-icon": 'url("' + toolbar.paperclip + '")',
          ...(request ? { maxHeight: "85%", overflowY: "auto", overscrollBehavior: "contain" } : {}),
        } as React.CSSProperties
      }
    >
      <ReadAloudBar />
      {destination && (
        <div role="status" className="flex items-center gap-2 text-sm">
          Session {destination.session} is saved.
          <Button
            size="sm"
            disabled={waiting}
            onClick={() => void visit(destination, startCommand(), destination.fresh ?? false)}
          >
            Retry opening
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setDestination(null)}>
            Dismiss
          </Button>
        </div>
      )}
      {problem && !panel && (
        <p role="alert" className="text-sm break-words text-danger">
          {problem}
        </p>
      )}
      {lostRetry && (
        <div role="alert" data-composer-retry-lost="" className="flex flex-wrap items-center gap-2 text-sm">
          <span className="min-w-0 flex-1 break-words text-danger">
            The attachments of that prompt are no longer available, so it was not sent again. Your draft is unchanged.
          </span>
          <Button size="sm" variant="secondary" onClick={() => void retryPrompt(lostRetry.prompt, lostRetry.nth)}>
            Send without attachments
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setLostRetry(null)}>
            Dismiss
          </Button>
        </div>
      )}
      {notice && (
        <p role="status" data-composer-notice="" className="text-sm break-words text-secondary">
          {notice}
        </p>
      )}
      {saveError && (
        <p role="alert" className="text-sm break-words text-danger">
          {saveError}
          <Button
            size="sm"
            variant="ghost"
            onClick={() => void flushDrafts().catch((error: unknown) => setSaveError(String(error)))}
          >
            Retry saving
          </Button>
        </p>
      )}
      {request && (
        <Request
          key={JSON.stringify(request.request)}
          id={id}
          request={request}
          enterSends={enterSends}
          onStop={stopTurn}
          controlsSlot={controlsSlot}
        />
      )}
      {sideQuestion.dialog}
      {panel && (
        <SessionReplyDialog
          key={panel.command}
          session={id}
          command={panel.command}
          reply={panel.reply}
          run={(command) => void runCommand(command).catch(report)}
          close={closePanel}
          pending={waiting}
          error={problem}
        />
      )}
      {dangerous && (
        <Dialog
          open
          onOpenChange={(shown) => {
            if (!shown) setDangerous(null);
          }}
        >
          <DialogPopup>
            <DialogHeader
              title="Allow full access?"
              description="The agent may change files and run commands without asking you first."
            />
            <DialogBody>
              <div className="flex justify-end gap-2">
                <Button variant="secondary" onClick={() => setDangerous(null)}>
                  Cancel
                </Button>
                <Button variant="primary" onClick={() => void select(dangerous.option, dangerous.value, true)}>
                  Allow full access
                </Button>
              </div>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
      <QueueList
        state={queue}
        sendNowTitle={sendNowTitle}
        shortcut={mac ? "ctrl+enter" : "ctrl+shift+enter"}
        onSendNow={sendEntryNow}
        onEdit={editEntry}
        onCancelEdit={cancelEdit}
        onRemove={removeEntry}
        onMove={(entry, by) => dispatch({ type: "move", id: entry, by })}
        onResume={() => dispatch({ type: "resume" })}
      />
      {fresh.banner}
      {stashed.length > 0 && (
        <div data-slot="composer-dock" className="composer-dock">
          <StashBadge count={stashed.length} open={stashOpen} onToggle={() => setStashOpen((open) => !open)} />
        </div>
      )}
      <PromptInput
        aria-label="Composer"
        disabled={!!fresh.held}
        value={text}
        onValueChange={setText}
        onSubmit={deliver}
        // The composer queues and steers itself, by adapter: the form always delivers at once.
        status="ready"
        submitOn={requiresModifier(shortcut, text) ? "mod+enter" : "enter"}
        maxFiles={MAX_ATTACHMENTS}
        // A large paste becomes an attachment by the rule of `composer-limits.ts`, in the field.
        pasteLimit={false}
        upload={uploadWithinLimits}
        onReject={(_, reason) => setProblem(reason)}
        globalDrop
        onSubmitCapture={(event) => {
          // A queued message open in the field is updated, not sent, and a prompt over the limit stays where it is.
          if (!queue.editing && !over) return;
          event.preventDefault();
          event.stopPropagation();
          if (queue.editing) saveEdit();
          else prompt.current?.announce(over ?? "");
        }}
      >
        <UploadLimits admissions={admissions} />
        <DraftBridge
          id={id}
          initial={{ text: draft, paths: draftAttachments, fresh: draftFresh }}
          fresh={fresh.armed}
          held={fresh.held}
          onError={setSaveError}
        />
        <LinkedPromptInbox
          id={id}
          agent={agent}
          agents={agents.data ?? []}
          config={config}
          stored={draftAttachments.length}
        />
        {served && <WorkspaceCompletion session={id} />}
        {served && (
          <CommandInput
            commands={commands}
            busy={waiting}
            run={runCommand}
            wait={waitForTurn}
            report={report}
            working={working}
            occupied={busy}
            queued={queue.entries.length}
          />
        )}
        <ComposerMenu
          session={id}
          commands={commands}
          showSkills={showSkillsInSlashMenu}
          hiddenSkills={hiddenSkills}
          expandSkill={expandSkill}
          sources={menuSources}
          // `/workspace add` and `/workspace remove` complete folders with a menu of their own.
          suspended={served && /^\/workspace (?:add|remove) /u.test(text)}
          onPullRequest={attachPullRequest}
          report={report}
        />
        <Surface
          handle={prompt}
          scope={root}
          dictation={dictation}
          id={id}
          served={served}
          working={working}
          busy={busy}
          cloneReason={cloneReason}
          missingAgent={missingAgent}
          providers={providers}
          retry={retry}
          // The window says "no request" with undefined (`openRequest`), not with null.
          request={!!request}
          rich={richText}
          known={known}
          shortcut={shortcut}
          followUp={followUpSetting}
          pristine={pristine}
          queue={queue}
          stashed={stashed}
          stashOpen={stashOpen}
          compact={compact}
          slot={slot}
          narrow={narrow}
          forcedCollapse={forcedCollapse}
          focusedWithin={focusedWithin}
          over={over}
          suggestion={suggestion}
          onSuggestion={onSuggestionDismiss}
          history={promptHistory}
          agents={agents.data ?? []}
          agent={agent}
          config={config}
          usage={usage}
          cost={cost}
          onAgent={(value) => void pickAgent(value).catch(report)}
          onOption={(option, value) => {
            if (requiresConfirmation(option.category, value)) setDangerous({ option, value });
            else void select(option, value);
          }}
          onOpenMention={onOpenMention}
          canOpenCitation={canOpenCitation}
          onOpenCitation={openCitation}
          onSend={send}
          onArm={armIntent}
          onStop={stopTurn}
          onResume={() => dispatch({ type: "resume" })}
          onUpdate={saveEdit}
          onSteerQueued={steerQueued}
          onEditQueued={() => {
            const last = queue.entries.at(-1);
            if (last) editEntry(last);
          }}
          onStash={stashKey}
          onCloseStash={() => setStashOpen(false)}
          onRestoreStash={restoreStash}
          onExpand={expand}
          report={report}
        />
      </PromptInput>
      {showsContextRow({
        content: !!workspaceControls || (missingAgent && !!providers),
        pristine,
        persist: persistContextRow,
      }) && (
        <div className="composer-meta flex-wrap gap-1">
          {workspaceControls}
          {missingAgent && providers && (
            <button type="button" onClick={providers} title="Configure an agent before selecting permissions">
              <ToolbarGlyph name="shield" className="size-3" />
              Permissions
            </button>
          )}
        </div>
      )}
    </div>
  );
}

type SurfaceProps = {
  /** Where the composer reads the form's shared state from, outside the form. */
  handle: RefObject<Prompt | null>;
  /** The composer: the stash drawer takes its keys from it. */
  scope: RefObject<HTMLDivElement | null>;
  dictation: RefObject<DictationHandle | null>;
  id: string;
  served: boolean;
  /** A turn runs. */
  working: boolean;
  /** A turn runs, or a message is on its way. */
  busy: boolean;
  cloneReason: string | null;
  missingAgent: boolean;
  providers?: () => void;
  retry: () => void;
  request: boolean;
  rich: boolean;
  known: KnownMentions;
  shortcut: SendShortcut;
  followUp: FollowUp;
  pristine: boolean;
  queue: QueueState<PromptFile>;
  stashed: readonly StashEntry[];
  stashOpen: boolean;
  compact: boolean;
  /** Where an open question shows the pickers and voice input in place of the footer. */
  slot: AnswerSlot;
  narrow: boolean;
  forcedCollapse: boolean;
  focusedWithin: boolean;
  /** Why the prompt is too long to send, or null. */
  over: string | null;
  suggestion: string | null;
  onSuggestion?: (outcome: "accepted" | "dismissed") => void;
  history?: () => PromptHistory;
  agents: readonly { name: string; command: readonly string[] }[];
  agent: readonly string[];
  config: readonly ConfigOption[];
  usage: { used: number; size: number } | null;
  cost: number | null;
  onAgent: (command: string) => void;
  onOption: (option: ConfigOption, value: string) => void;
  onOpenMention?: (chip: Chip) => void;
  /** Whether the window can show where a quote of the draft came from. */
  canOpenCitation: (quote: CitedQuote) => boolean;
  onOpenCitation: (quote: CitedQuote) => void;
  onSend: (intent: SendIntent) => void;
  onArm: (alternate: boolean) => void;
  onStop: () => void;
  onResume: () => void;
  onUpdate: () => void;
  onSteerQueued: () => void;
  onEditQueued: () => void;
  onStash: () => void;
  onCloseStash: () => void;
  onRestoreStash: (entry: StashEntry) => void;
  onExpand: () => void;
  report: (error: unknown) => void;
};

/** What the form shows: the field with its chips, the footer with the pickers and the buttons, or the folded row. */
function Surface({
  handle,
  scope,
  dictation,
  id,
  served,
  working,
  busy,
  cloneReason,
  missingAgent,
  providers,
  retry,
  request,
  rich,
  known,
  shortcut,
  followUp: followUpSetting,
  pristine,
  queue,
  stashed,
  stashOpen,
  compact,
  slot,
  narrow,
  forcedCollapse,
  focusedWithin,
  over,
  suggestion,
  onSuggestion,
  history,
  agents,
  agent,
  config,
  usage,
  cost,
  onAgent,
  onOption,
  onOpenMention,
  canOpenCitation,
  onOpenCitation,
  onSend,
  onArm,
  onStop,
  onResume,
  onUpdate,
  onSteerQueued,
  onEditQueued,
  onStash,
  onCloseStash,
  onRestoreStash,
  onExpand,
  report,
}: SurfaceProps) {
  const prompt = usePromptInput("Composer");
  handle.current = prompt;
  const { text, files, textareaRef } = prompt;
  const editing = queue.editing !== null;
  const queued = queue.entries.length;
  const command = isCommand(text);
  const action = primaryAction({
    cloneReason,
    missingAgent,
    command,
    served,
    content: text.trim() !== "" || files.length > 0,
    files: files.length,
    editing,
    working: busy,
    paused: queue.paused,
    queued,
    followUp: followUpSetting,
  });
  const collapsed = collapsesComposer({
    narrow,
    forced: forcedCollapse,
    focused: focusedWithin,
    text,
    wrapped: prompt.expanded,
    files: files.length,
    request,
    dictating: dictation.current?.recording() ?? false,
    editing,
  });
  const placeholder = missingAgent ? "Enable a provider in Settings to send a message" : PLACEHOLDER;
  const modifier = mac ? "⌘" : "Ctrl";
  // Only a served session takes a message into a running turn: there the command key sends the other way.
  const bothWays = served && files.length === 0;
  const hint =
    action.kind === "steer"
      ? `Click to steer, ${modifier}-click to queue`
      : action.kind === "queue" && bothWays
        ? `Click to queue, ${modifier}-click to steer`
        : undefined;
  const sendKey = requiresModifier(shortcut, text) ? (mac ? "mod+enter" : "ctrl+enter") : "enter";
  const primary = (
    <PrimaryAction
      action={action}
      working={busy}
      hint={hint}
      shortcut={sendKey}
      onSend={onArm}
      onStop={onStop}
      onResume={onResume}
      onUpdate={onUpdate}
      onRetry={retry}
    />
  );
  // While a question is answered in writing its form shows these in its own footer, by the same fold.
  const answering = slot.host !== null;
  const pickers = (
    <ComposerControls
      compact={compact}
      agents={agents}
      agent={agent}
      config={config}
      onAgent={onAgent}
      onOption={onOption}
    />
  );
  const answerFocus = () => {
    if (slot.field) settleFocus(slot.field);
  };
  const removeChip = (chip: Chip) => {
    const field = textareaRef.current;
    if (!field) return;
    const next = withoutChip(field.value, chip, known);
    if (next === field.value) return;
    const caret = Math.min(field.selectionStart, next.length);
    applyEdit(field, { text: next, start: caret, end: caret });
  };
  /** The field, while it still holds the quote a chip was drawn from: a draft that changed since has none there. */
  const fieldWith = (quote: CitedQuote) => {
    const field = textareaRef.current;
    return field && field.value.slice(quote.start, quote.end) === quote.markdown ? field : null;
  };
  const removeCitation = (quote: CitedQuote) => {
    const field = fieldWith(quote);
    if (!field) return;
    const next = removeQuote(field.value, quote);
    applyEdit(field, { text: next.text, start: next.caret, end: next.caret });
  };
  /** The comment on a quote is what is typed under it: the caret goes to its end. */
  const commentCitation = (quote: CitedQuote) => {
    const field = fieldWith(quote);
    if (!field) return;
    const place = commentPlace(field.value, quote);
    applyEdit(field, { text: place.text, start: place.end, end: place.end });
    field.focus({ preventScroll: true });
  };
  const form = textareaRef.current?.form ?? null;
  return (
    <>
      {collapsed && (
        <CollapsedComposer
          text={text}
          placeholder={suggestion ?? placeholder}
          known={known}
          action={primary}
          onExpand={onExpand}
        />
      )}
      <PromptInputAttachments />
      <PromptInputBody hidden={collapsed}>
        <CitationsRow
          text={text}
          sourceOf={citations.sourceOf}
          canOpen={canOpenCitation}
          onOpen={onOpenCitation}
          onComment={commentCitation}
          onRemove={removeCitation}
        />
        <ChipsRow text={text} known={known} onOpen={onOpenMention} onRemove={removeChip} />
        <ComposerField
          rich={rich}
          known={known}
          placeholder={placeholder}
          shortcut={shortcut}
          mac={mac}
          working={busy}
          pristine={pristine}
          queued={queued}
          editing={editing}
          request={request}
          suggestion={suggestion}
          onSuggestion={onSuggestion}
          history={history}
          onSend={onSend}
          onSteerQueued={onSteerQueued}
          onEditQueued={onEditQueued}
          onStash={onStash}
          onStop={onStop}
          report={report}
        />
      </PromptInputBody>
      {over && (
        <p
          role="alert"
          data-chat-composer-validation="prompt-length"
          className="px-3 pt-1 text-xs break-words text-danger"
        >
          {over}
        </p>
      )}
      <PromptInputFooter hidden={collapsed} data-compact={compact ? "" : undefined}>
        <PromptInputTools className="flex-wrap">
          <ComposerAddMenu sessionId={id} />
          {!answering && pickers}
        </PromptInputTools>
        <PromptInputActions>
          {usage && usage.size > 0 && (
            <PromptInputContextUsage used={usage.used} limit={usage.size} cost={cost ?? undefined} />
          )}
          {working && served && <MidTurn id={id} report={report} />}
          {missingAgent && providers && (
            <button className="provider-settings" type="button" onClick={providers}>
              <ToolbarGlyph name="circle-alert" className="size-4" />
              Open provider settings
            </button>
          )}
          {!answering && <DictationControls ref={dictation} />}
          {!collapsed && primary}
        </PromptInputActions>
      </PromptInputFooter>
      {/* Moved, not drawn twice: the pickers' keys and the recording have one owner. */}
      {slot.host &&
        createPortal(
          <span
            className="contents"
            onClick={answerFocus}
            onKeyDown={(event) => {
              if (event.key === "Escape" || event.key === "Enter" || event.key === " ") answerFocus();
            }}
          >
            {pickers}
            {/* A recording belongs to one placement: the next question's field never gets its words. */}
            <DictationControls key={slot.placement} ref={dictation} target={slot.field} />
          </span>,
          slot.host,
        )}
      {/* The drawer gives way to the menu of a trigger: one list over the field at a time. */}
      {stashOpen && form && scope.current && !prompt.menu && (
        <StashDrawer
          anchor={form}
          scope={scope.current}
          entries={stashed}
          session={id}
          lost={(entry) => entry.files.length > 0 && !stash.hasFiles(entry.id)}
          shortcut={mac ? "mod+s" : "ctrl+s"}
          onRestore={onRestoreStash}
          onDelete={(entry) => stash.remove(entry.id)}
          onClose={onCloseStash}
        />
      )}
    </>
  );
}

/** Puts the count of the message's files right after each render: a new upload is weighed against what is drawn. */
function UploadLimits({ admissions }: { admissions: Admissions<File> }) {
  const { files } = usePromptInput("UploadLimits");
  // In the commit, not after it: no upload can start between a render and this.
  useLayoutEffect(() => admissions.sync(files), [admissions, files]);
  return null;
}

/** The agent's open permission request or question, answered with one of its options. */
function Request({
  id,
  request,
  enterSends,
  onStop,
  controlsSlot,
}: {
  id: string;
  request: NonNullable<Props["request"]>;
  enterSends: boolean;
  onStop: () => void;
  /** Told where a question answered in writing shows the composer's controls, and which field the answer is. */
  controlsSlot: (host: AnswerSlot["host"], field: AnswerSlot["field"]) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const reply = (value: unknown) => answer(id, request.request, value);
  if (request.kind === "question")
    return (
      <Suspense fallback={<p role="status">Loading the question…</p>}>
        <QuestionForm
          owner={id}
          requestKey={JSON.stringify(request.request)}
          message={request.message}
          schema={request.schema}
          onReply={reply}
          enterSends={enterSends}
          onStop={onStop}
          controlsSlot={controlsSlot}
        />
      </Suspense>
    );
  const choose = async (optionId: string) => {
    if (busy) return;
    setError("");
    setBusy(true);
    try {
      await reply({ outcome: { outcome: "selected", optionId } });
    } catch (error) {
      setError(String(error));
      setBusy(false);
    }
  };
  return (
    <div role="group" aria-label={request.title} className="flex shrink-0 flex-wrap items-center gap-2 text-sm">
      <span className="min-w-0 flex-1 break-words">{request.title}</span>
      {request.options.map((option) => (
        <Button
          key={option.id}
          size="sm"
          disabled={busy}
          variant={option.kind.startsWith("allow") ? "primary" : "secondary"}
          onClick={() => void choose(option.id)}
        >
          {option.name || option.id}
        </Button>
      ))}
      {error && (
        <p role="alert" className="w-full text-danger">
          {error}
        </p>
      )}
    </div>
  );
}

// A slash command is a private control, even when a model is streaming. Do not put
// it into the prompt queue or turn it into steering text for the model.
function CommandInput({
  commands,
  run,
  wait,
  report,
  working,
  occupied,
  busy,
  queued,
}: {
  commands: Command[];
  run: (text: string) => Promise<void>;
  /** Puts a command behind the running turn, in the window's queue. */
  wait: (command: string) => void;
  report: (error: unknown) => void;
  /** A turn runs. */
  working: boolean;
  /** A turn runs, or a message is on its way. */
  occupied: boolean;
  /** A command is in flight. */
  busy: boolean;
  /** Messages waiting in the window's queue of this session. */
  queued: number;
}) {
  const prompt = usePromptInput();
  const handling = useRef(false);
  // Ctrl+R is the CLI's key for `/history`. Only a server that offers the command has it.
  const searchable = commands.some((command) => command.name === "history");
  const latest = useRef({ commands, prompt, run, wait, report, working, occupied, busy, queued, searchable });
  latest.current = { commands, prompt, run, wait, report, working, occupied, busy, queued, searchable };
  useEffect(() => {
    const field = prompt.textareaRef.current;
    if (!field || !searchable) return;
    // The window's reload key (Ctrl+R off macOS) stays away from a field that carries this mark: see `keys.ts`.
    field.dataset.cliHistory = "true";
    return () => {
      delete field.dataset.cliHistory;
    };
  }, [prompt.textareaRef, searchable]);
  useEffect(() => {
    const field = prompt.textareaRef.current;
    const form = field?.form;
    if (!field || !form) return;
    const deliver = (event: Event) => {
      const { commands, prompt, working, occupied, busy, run, wait, report, queued, searchable } = latest.current;
      const search =
        event instanceof KeyboardEvent
          ? historySearch(event, {
              offered: searchable,
              occupied,
              waits: waitsForTurn("/history", commands),
              blocked: handling.current || busy || prompt.disabled,
            })
          : null;
      if (search) {
        event.preventDefault();
        event.stopPropagation();
        // A search is a control. Only the subsequent selection can replace a draft.
        if (search === "wait") wait("/history");
        else if (search === "run") {
          handling.current = true;
          void run("/history")
            .catch(report)
            .finally(() => {
              handling.current = false;
            });
        }
        return;
      }
      const text = field.value;
      const direct = text.trim() === "/detach" || text.trim() === "/voice";
      if (!isCommand(text) || prompt.files.length || (!working && !direct) || waitsForTurn(text, commands)) return;
      if (event instanceof KeyboardEvent) {
        if (event.isComposing || event.key !== "Enter" || event.shiftKey || event.altKey) return;
        if (
          !event.metaKey &&
          !event.ctrlKey &&
          (prompt.submitOn !== "enter" || matchMedia("(pointer: coarse)").matches)
        )
          return;
        if (prompt.menu && !text.includes(" ") && !direct) return;
      }
      event.preventDefault();
      event.stopPropagation();
      if (handling.current || busy || prompt.disabled) return;
      if (text.trim() === "/detach" && queued) {
        report("There are messages still queued in this window. Send or remove them before detaching.");
        return;
      }
      handling.current = true;
      flushSync(() => prompt.setText(""));
      void run(text)
        .catch((error) => {
          if (!field.value) prompt.setText(text);
          report(error);
        })
        .finally(() => {
          handling.current = false;
        });
    };
    field.addEventListener("keydown", deliver, true);
    form.addEventListener("submit", deliver, true);
    return () => {
      field.removeEventListener("keydown", deliver, true);
      form.removeEventListener("submit", deliver, true);
    };
  }, [prompt.textareaRef]);
  return null;
}
