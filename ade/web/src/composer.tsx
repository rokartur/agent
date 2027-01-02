import { invoke } from "@tauri-apps/api/core";
import { ReviewChips } from "./file-review";
import { usePastedKeys } from "./pasted-key-dialog";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import {
  MenuItem,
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
  type UploadOptions,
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
import { TerminalContextInlineChip } from "./terminal-context";
import { attachmentMention, linkedAttachments, mentionableAttachments } from "./composer-attachment-mentions";
import { useFieldHeight } from "./field-height";
import { usePromptSuggestion } from "./composer-suggestion";
import { useMentionSources } from "./composer-sources";
import { ChipsRow } from "./composer-chips";
import { CitationComment, type CommentEnd } from "./citation-comment";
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
  withComment,
  type CitedQuote,
  type OpenComment,
  type QuoteBlock,
} from "./composer-citations";
import { BannerButton, ComposerBanner, ComposerBanners } from "./composer-banner";
import { useChatSize } from "./chat-size";
import { useSettled } from "./coming";
import { CollapsedComposer, usePillMotion } from "./composer-collapsed";
import { ParallelSummary, useParallelModels, type Parallel } from "./parallel-models";
import { useChatGptPlan } from "./chatgpt-plan";
import { ComposerControls, effortChoice, harnessChoices, openEffort } from "./composer-controls";
import { applyEdit } from "./composer-editor";
import { ComposerBackground, backgroundRows, type BackgroundTarget } from "./composer-background";
import { useFileDrops } from "./composer-drop";
import { ComposerField, type SendIntent } from "./composer-field";
import { historySearch, type PromptHistory } from "./composer-history";
import { isOptionKey } from "./composer-line-keys";
import { indentLines } from "./composer-markdown";
import { runModelCommand } from "./model-picker";
import { matchesKeyboardEvent } from "@tanstack/react-hotkeys";
import { useComposerHotkeys } from "./composer-hotkeys";
import { dropPastes, expandPastes, foldPastes, pastesOf, type Pastes } from "./composer-pastes";
import { NARROW_VIEW, collapsesComposer, compactFooter, showsContextRow } from "./composer-layout";
import { sendAllWaiting } from "./composer-send-now";
import { MAX_ATTACHMENTS, lengthProblem } from "./composer-limits";
import { useBotsToAsk } from "./bots-session";
import { withoutChip, type Chip, type KnownMentions } from "./composer-mentions";
import { goalAdapter, goalMenu, parseGoal } from "./provider-goals";
import { ComposerMenu } from "./composer-menu";
import type { MentionSources } from "./composer-menu-items";
import { branchMenu } from "./side-chat-model";
import { notify } from "./add-project-toasts";
import { mentionRanges } from "./composer-tokens";
import { pullRequestDocument, pullRequestFileName, pullRequestOf } from "./composer-pull-request";
import { nextToSend, type QueueState, type QueuedEntry } from "./composer-queue";
import { useShellReview } from "./composer-shell";
import { QueueList } from "./composer-queue-list";
import { nextThreadAfter } from "./sidebar-commands";
import { NO_SLOT, placeSlot, settleFocus, type QuestionSlot } from "./composer-question-slot";
import { registerRestart } from "./session-restart";
import { dispatchQueue, nextQueueId, queueOf, useQueue } from "./composer-queue-store";
import {
  followUp,
  isBusyRefusal,
  isLostAttachment,
  primaryAction,
  requiresModifier,
  sendFollowUp,
  sendShortcutOf,
  steeredAgent,
  type FollowUp,
  type SendShortcut,
} from "./composer-send";
import { checkAttachments, largeAttachmentsAllowed } from "./media";
import { canRestoreStash, restoreInto, restoreProblem, stashKeyAction, type StashEntry } from "./composer-stash";
import { StashBadge, StashDrawer } from "./composer-stash-drawer";
import { stash, useStash } from "./composer-stash-store";
import { createAdmissions, type Admissions } from "./composer-uploads";
import { LinkedPromptInbox } from "./desktop-linked-prompt";
import { DictationControls, type DictationHandle } from "./dictation";
import { DraftBridge, upload } from "./draft-bridge";
import { useFreshStart } from "./fresh-start";
import { flushDrafts } from "./drafts";
import { FILE_MENTION_DRAG_TYPE, dataTransferHasFileMention, mentionSuffix } from "./file-explorer";
import { HostQueue } from "./host-queue";
import { PeerQueue } from "./peer-queue";
import { Icon, ToolbarGlyph } from "./icon";
import {
  agentsOnPath,
  answer,
  cancelTurn,
  forgeItem,
  openCliSession,
  restartProvider,
  sendPrompt,
  sessionAction,
  sessionFiles,
  sessions,
  setOption,
  switchAgent,
  warmSession,
  type Command,
  type SessionAction,
  type ConfigOption,
} from "./ipc";
import { openMemory } from "./memory-document";
import { recordPromptSent } from "./onboarding-star";
import { canonicalCommand, isCommand, requiresConfirmation, waitsForTurn } from "./prompt-routing";
import { providerAgents } from "./providers";
import { providersView } from "./providers-ipc";
import { ReadAloudBar } from "./read-aloud-bar";
import { useServeSideQuestion } from "./serve-side-question";
import { FilePreviews } from "./composer-image-preview";
import { declineWith, useDeclinePlaceholder } from "./permission-feedback";
import { secretRequest } from "./secret-request";
import { pluginField } from "./session-plugin-setting";
import { SessionReplyDialog } from "./session-reply";
import { RELATIONS_KEY } from "./side-chat-actions";
import { branchRelations } from "./side-chat-ipc";
import { MENTION, mentionChoices, withMention } from "./side-chat-model";
import { createPressGuard, useComposerMouse } from "./composer-mouse";
import { ChildApprovals } from "./child-approvals";
import { msg, useTranslation } from "./internationalization";
import type { openRequest, Row, Thread } from "./thread";
import { DropOverlay } from "./thread-alert";
import type { Citation } from "./transcript-model";
import { useAddSecret } from "./add-secret-dialog";
import { namesForgottenSecret, sendSecrets, sentSecrets } from "./unsent-secrets";
import { ComposerAddMenu } from "./window-snapshot";
import { WorkspaceCompletion } from "./workspace-completion";

// A question form loads with the first question an agent asks, not with the window.
const QuestionForm = lazy(async () => ({ default: (await import("./question-form")).QuestionForm }));

export type ComposerHandle = {
  /** Whether Stop shows: from the send on, before the session reports its turn. */
  busy: () => boolean;
  effort: (direction: -1 | 0 | 1) => void;
  editPrompt: (text: string) => void;
  /** Focuses the message field, not a field of an open question form, without scrolling the thread. */
  focus: () => void;
  /** Writes `@path` over the message field's selection, as the `@` menu does, or at its end before the field was used. */
  mentionFile: (path: string) => void;
  /** Names another session by its link (`ade://session/<id>`) once, on a line of its own after what is written. */
  appendTerminal: (markdown: string) => void;
  appendMention: (link: string) => void;
  /** Puts `text` after what is written, set apart by an empty line. */
  append: (text: string) => void;
  /**
   * Quotes a reply in the draft: a block quote where the caret is, drawn as a chip that leads back to the reply.
   * `"reply"` quotes how the response starts, before the draft, in place of an earlier reply's quote. False when the
   * composer cannot take the quote: the caller then keeps its selection. With `cited`, the text a quote was taken
   * from, a panel beside that text asks for a comment.
   */
  cite: (citation: Citation, as?: "quote" | "reply", cited?: Range) => boolean;
  /**
   * Sends `prompt` again by the rules a typed message is sent by, without touching the draft. `attachments` are the
   * stored paths that went with it; one that is gone is asked about, never left out. Resolves with whether it went.
   */
  retry: (prompt: string, nth: number, attachments?: readonly string[]) => Promise<boolean>;
};

type Props = {
  project?: string;
  ref?: Ref<ComposerHandle>;
  id: string;
  /** The stored draft: the text left in the composer, or the prompt a rewind took back. */
  draft: string;
  draftAttachments: string[];
  stashEnvironment?: string;
  privateSession?: boolean;
  hostPreferences?: Thread["transcript"];
  draftFresh?: boolean;
  served: boolean;
  /** Opens session `id` in this window. `fresh` marks one that `/clear` started, so the window keeps the earlier conversation above it. */
  onSession?: (id: string, fresh?: boolean) => void;
  workspaceControls?: ReactNode;
  preparing?: "clone" | "worktree";
  offline?: boolean;
  cloneReason: string | null;
  missingAgent: boolean;
  providers?: () => void;
  retry: () => void;
  onStopSession?: () => Promise<void>;
  windowAction?: (command: string) => boolean | Promise<boolean>;
  working: boolean;
  enterSends: boolean;
  /** The agent's pickers: model, effort, permission mode and its own. */
  config: ConfigOption[];
  commands: Command[];
  agentVersion?: string;
  /** The command line of the session's agent. */
  agent: string[];
  /** After the agent changed: the thread reads the session again. */
  onAgentSwitched: () => Promise<unknown>;
  /** The agent's context window, once it reported one. */
  usage: { used: number; size: number } | null;
  cost: number | null;
  /** The permission request or question the agent waits on. A question is asked here, a permission at its row. */
  request: ReturnType<typeof openRequest>;
  /** Where the messages that wait show: the end of the thread. Without it they are over the field. */
  queueHost?: HTMLElement | null;
  /** The window's own banners over the field. */
  banners?: ReactNode;
  /** The user pressed Stop. */
  onStopping?: () => void;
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
  onCommandText?: (command: string, text: string) => void;
  onSendIntent?: (intent: "background" | "new" | "next", nextId?: string) => void;
  /** What the window lists for the `@` menu and the chips. Sessions and projects are read here when left out. */
  mentions?: Omit<MentionSources, "files">;
  /** Opens what a chip of the draft names. Without it the chips are not buttons. */
  onOpenMention?: (chip: Chip) => void;
  /** Folds a resting composer to one row in a wide view too, as when the thread is scrolled up. */
  collapsed?: boolean;
  /** The prompts the window shows as sent, oldest first, for ArrowUp and ArrowDown. Without it the arrows only move the caret. */
  promptHistory?: () => PromptHistory;
  turnRows?: readonly Row[];
  /**
   * Takes a side question (`/side`, `/btw`) to a chat of its own and `/fork` to a fork: false for any other prompt,
   * else a promise that settles when it is open. Asked before the prompt is sent, queued or steered.
   */
  onSidePrompt?: (text: string, attachments: string[]) => false | Promise<true>;
  /**
   * Shows row `row` of this session's thread, where a quote of the draft was taken from; false when the thread does
   * not show it. Without it the chip of such a quote is not a button.
   */
  onRevealCitation?: (row: number) => boolean;
};

type Prompt = ReturnType<typeof usePromptInput>;

// A turn's footer moves before its rows on completion. CLI notices on either side are not an answer.
function unansweredTurn(rows: readonly Row[] | undefined, text: string) {
  if (!rows) return;
  let footer: Extract<Row, { kind: "footer" }> | undefined;
  for (let i = rows.length - 1; i >= 0; i--) {
    const row = rows[i];
    if (row.kind === "note") continue;
    if (row.kind === "footer" && !footer) {
      footer = row;
      continue;
    }
    return row.kind === "user" && row.text === text ? footer : undefined;
  }
}

type Entry = QueuedEntry<PromptFile>;
/** The place a question's form lends the composer's controls, and the field of its answer. */
type AnswerSlot = QuestionSlot<HTMLElement, HTMLTextAreaElement | HTMLInputElement>;

const NO_SKILLS: readonly string[] = [];
const mac = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");
/** The type of a session row dragged from the sidebar (`SESSION_MIME` of `sidebar-list.tsx`): it carries the id. */
const SESSION_DRAG_TYPE = "application/x-ade-session";
const PLACEHOLDER = msg("Ask Agent…  @ files, / commands, $ skills");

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
  stashEnvironment = "local",
  privateSession = false,
  hostPreferences,
  draftFresh = false,
  served,
  onSession,
  workspaceControls,
  providers,
  missingAgent,
  preparing,
  offline = false,
  cloneReason,
  retry,
  windowAction,
  onStopSession,
  working,
  enterSends,
  config,
  commands: availableCommands,
  agentVersion,
  agent,
  onAgentSwitched,
  usage,
  cost,
  request,
  queueHost,
  banners,
  onStopping,
  richText = true,
  sendShortcut,
  followUp: followUpOverride,
  showSkillsInSlashMenu = true,
  hiddenSkills = NO_SKILLS,
  expandSkill,
  suggestion = null,
  onSuggestionDismiss,
  project,
  pristine = false,
  persistContextRow = false,
  onCommandText,
  onSendIntent,
  mentions: providedMentions,
  onOpenMention,
  collapsed: forcedCollapse = false,
  promptHistory,
  turnRows,
  onSidePrompt,
  onRevealCitation,
}: Props) {
  const t = useTranslation();
  const client = useQueryClient();
  const goals = goalAdapter(agent, served, agentVersion, availableCommands);
  const commands = useMemo(() => goalMenu(goals, availableCommands), [goals, availableCommands]);
  const branches = !!onSidePrompt;
  const menuCommands = useMemo(
    () => (branches ? branchMenu(commands, served) : commands),
    [branches, commands, served],
  );
  const followUpSetting = followUpOverride ?? "steer";
  const steers = served ? null : steeredAgent(agent);
  const { bots, ask: askBot } = useBotsToAsk(id, agent.includes("--no-session"));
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
    select: (view) => providerAgents(view, project),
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
  const [lostStash, setLostStash] = useState<string | null>(null);
  const [notice, setNotice] = useState("");
  const [saveError, setSaveError] = useState("");
  const [feedback, setFeedback] = useState<string | null>(null);
  const [posting, setPosting] = useState(false);
  const [feedbackFailure, setFeedbackFailure] = useState("");
  const submitFeedback = async () => {
    if (feedback === null || posting) return;
    setPosting(true);
    setFeedbackFailure("");
    try {
      const receipt = await invoke<string>("codex_upload_feedback", { id, reason: feedback, confirmed: true });
      setFeedback(null);
      setNotice(t("Feedback sent to OpenAI · {receipt}", { receipt }));
    } catch (cause) {
      setFeedbackFailure(String(cause));
    } finally {
      setPosting(false);
    }
  };
  const [dangerous, setDangerous] = useState<{ option: ConfigOption; value: string } | null>(null);
  const [panel, setPanel] = useState<BackgroundTarget | null>(null);
  const [background, setBackground] = useState<Awaited<ReturnType<typeof backgroundRows>>>([]);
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
  const report = (error: unknown) => setProblem(error instanceof Error ? error.message : String(error));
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
      return true;
    } catch (error) {
      report(error);
      return false;
    }
  };
  const pickAgent = async (value: string) => {
    const picked = harnessChoices(agents.data ?? [], agent).find((choice) => choice.command.join(" ") === value);
    if (!picked || value === agent.join(" ")) return;
    setProblem("");
    await flushDrafts();
    await switchAgent(id, [...picked.command]);
    await onAgentSwitched();
    // The new agent starts now, so its pickers show before the next prompt.
    await warmSession(id);
  };
  const pastes = pastesOf(id);
  const [text, setText] = useState(() => foldPastes(draft, pastes));
  const prediction = usePromptSuggestion(id, text, working);
  const sideQuestion = useServeSideQuestion(id, setText, report);
  const dictation = useRef<DictationHandle>(null);
  // A question answered in writing lends a place in its footer to voice input. The form calls this from an effect that
  // depends on it: it must stay the same function.
  const [slot, setSlot] = useState<AnswerSlot>(NO_SLOT);
  const controlsSlot = useCallback(
    (host: AnswerSlot["host"], field: AnswerSlot["field"]) => setSlot((now) => placeSlot(now, host, field)),
    [],
  );
  const root = useRef<HTMLDivElement>(null);
  useComposerMouse(root, hostPreferences);
  const [dropping, setDropping] = useState(false);
  useFileDrops(root, id, setDropping);
  const [presses] = useState(createPressGuard);
  const requestKey = request ? JSON.stringify(request.request) : null;
  const declinePlaceholder = useDeclinePlaceholder(id, request);
  // What the form's own parts share: the files, the menu that has the keys, `submit`. Set while the form renders.
  const prompt = useRef<Prompt | null>(null);
  // A field nobody has put the caret in reports a selection at its start: a mention then belongs at its end.
  const usedField = useRef(false);
  // A question form above the prompt has fields of its own: the message field is the one named `message`.
  const messageField = () => root.current?.querySelector<HTMLTextAreaElement>("textarea[name=message]") ?? null;

  const showBackground = async () => {
    const field = messageField();
    if (!field || waiting || panel || offline || preparing) return;
    const revision = commandRevision.current;
    // Loading the footer must never move focus back after a newer keystroke or a switch to another window.
    const controller = new AbortController();
    const cancel = () => controller.abort();
    window.addEventListener("blur", cancel, { signal: controller.signal });
    for (const event of ["keydown", "input", "blur"])
      field.addEventListener(event, cancel, { signal: controller.signal });
    try {
      const rows = await backgroundRows(id);
      if (
        rows.length &&
        !controller.signal.aborted &&
        active.current &&
        commandRevision.current === revision &&
        field === document.activeElement &&
        !field.value &&
        !prompt.current?.files.length
      )
        setBackground(rows);
    } catch (error) {
      if (!controller.signal.aborted && active.current && commandRevision.current === revision) report(error);
    } finally {
      cancel();
    }
  };
  const closeBackground = (restore: boolean) => {
    setBackground([]);
    if (restore) messageField()?.focus();
  };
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
  const pastedKeys = usePastedKeys(id, (value) =>
    withField((field) => {
      const start = field.selectionStart;
      const prefix = start && !/\s/.test(field.value[start - 1]!) ? "\n" : "";
      insertText(field, prefix + value, start, field.selectionEnd);
    }),
  );
  const secrets = useAddSecret(id, messageField, withField, report);
  const addSecret = stashEnvironment === "local" ? secrets.add : undefined;
  const fresh = useFreshStart(id, draftFresh, onSession, () => withField((field) => field.focus()), report);
  // What the handle does with what is defined further down, as it is on the latest render.
  const acts = useRef<Pick<ComposerHandle, "busy" | "cite" | "retry" | "effort">>({
    busy: () => false,
    cite: () => false,
    retry: async () => false,
    effort: () => {},
  });
  useImperativeHandle(
    ref,
    () => ({
      busy: () => acts.current.busy(),
      effort: (direction) => acts.current.effort(direction),
      cite: (citation, as, cited) => acts.current.cite(citation, as, cited),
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
      appendTerminal(markdown) {
        if (!messageField()) {
          setText((current) => insertQuote(current, current.length, markdown).text);
          return;
        }
        withField((field) => {
          const next = insertQuote(field.value, field.value.length, markdown);
          applyEdit(field, { text: next.text, start: next.caret, end: next.caret });
          field.focus({ preventScroll: true });
        });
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
  // The shell acknowledgement precedes the renderer's turn events. Even a very short
  // command may finish between renders. Wait for its footer before draining the queue.
  const [shellAfter, setShellAfter] = useState<number | null>(null);
  const shellFooter = shellAfter === null ? undefined : turnRows?.findLast((row) => row.kind === "footer");
  const shellPending =
    shellAfter !== null && !offline && (!shellFooter || shellFooter.id === shellAfter || !shellFooter.ended);
  useEffect(() => {
    if (shellAfter !== null && !shellPending) setShellAfter(null);
  }, [shellAfter, shellPending]);
  const busy = working || sending || shellPending;
  // Listed once the prompt has an `@`, and again after a minute.
  const mentions = useMentionSources(text, config, agent[0] ?? "", providedMentions);
  const menuSources = useMemo(() => (bots.length ? { ...mentions, bots } : mentions), [mentions, bots]);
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
      projects: mentions.projects ? new Map(mentions.projects.map((item) => [item.path, item.name])) : undefined,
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
      if (!onSession) throw new Error("Open this conversation in the main window to switch threads.");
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
      // `<computer>:<session>` is a session another computer runs, as `/tasks` lists one that was started there.
      const attach = /^\/(?:attach|resume)\s+(?:([a-z0-9][a-z0-9.-]*):)?([a-z0-9-]+)$/i.exec(command.trim());
      if (attach) {
        const at = agent.indexOf("--on");
        await visit({ host: attach[1] ?? (at >= 0 ? (agent[at + 1] ?? null) : null), session: attach[2] }, current);
        return;
      }
      const reply = await sessionAction(id, "command", command);
      if (!current()) return;
      if (!panel && fresh.arm(command, reply)) {
        setPanel(null);
        return;
      }
      const requested = command.trim();
      // Never mirror history, credentials, plugin panels or clipboard replies.
      if ((requested === "/help" || requested === "/hotkeys") && reply.text && !reply.panel) {
        onCommandText?.(requested, reply.text);
      }
      if (/^\/goal\s/.test(requested)) void client.invalidateQueries({ queryKey: ["thread-goal", id] });
      if (requested.startsWith("/tasks stop ")) void client.invalidateQueries({ queryKey: ["sidebar"] });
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
      if (!reply.panel && pluginField(requested, reply.draft)) {
        setPanel({ command: requested, reply });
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
  const [admissions] = useState(() => createAdmissions<File>(largeAttachmentsAllowed()));
  const readingImage = useRef(false);
  const pasteImage = async (field: HTMLTextAreaElement) => {
    if (readingImage.current || field.readOnly || field.disabled) return;
    readingImage.current = true;
    const { value, selectionStart: start, selectionEnd: end } = field;
    try {
      const items = await navigator.clipboard.read();
      const item = items.find((item) => item.types.some((type) => type.startsWith("image/")));
      const type = item?.types.find((type) => type.startsWith("image/"));
      const blob = item && type ? await item.getType(type) : null;
      const input = prompt.current;
      if (
        !input ||
        input.disabled ||
        !active.current ||
        field !== document.activeElement ||
        field.value !== value ||
        field.selectionStart !== start ||
        field.selectionEnd !== end
      )
        return;
      if (!blob || !type) return setNotice("No image in the clipboard");
      const number = input.files.filter((file) => file.type.startsWith("image/")).length + 1;
      const image = new File([blob], "clipboard-" + number + "." + type.slice(6), { type });
      const refused = checkAttachments([...input.files], [image], false, t).rejected[0];
      if (refused) return setNotice(refused.reason);
      const tag = "[Image #" + number + "] ";
      setNotice("");
      input.addFiles([image]);
      flushSync(() => setText(value.slice(0, start) + tag + value.slice(end)));
      field.setSelectionRange(start + tag.length, start + tag.length);
    } catch {
      if (active.current) setNotice("Could not paste the image. Check clipboard access and try again.");
    } finally {
      readingImage.current = false;
    }
  };
  const uploadWithinLimits = (file: File, options: UploadOptions) => {
    const refused = admissions.admit(file, { name: file.name || t("This file"), size: file.size, type: file.type }, t);
    // Refused, it stays in the message with why, and the message waits: nothing is left out without a word. Room can
    // be made and the upload tried again, so a draft restored over the limits loses none of its files.
    if (refused) return Promise.reject(new UploadError(refused, { retryable: true }));
    return upload(id, file, (prepared) => admissions.admit(file, prepared, t), options);
  };

  // The window's queue of this session: messages that wait for the agent, kept while another session is shown.
  const [queue, dispatch] = useQueue<PromptFile>(id);
  const shell = useShellReview(id);
  const explicitShell = useRef<string | null>(null);
  const armShell = () => {
    if (!served || !text.startsWith("!")) return;
    explicitShell.current = expandPastes(text, pastes);
    window.setTimeout(() => {
      explicitShell.current = null;
    });
  };
  const enqueue = (message: string, attached: PromptFile[]) =>
    dispatch({ type: "enqueue", entry: { id: nextQueueId(), text: message, files: attached } });
  /** A command that waits for the turn: once in the queue, however often it is asked for. */
  const waitForTurn = (command: string) => {
    const waits = queueOf<PromptFile>(id).entries.some((entry) => entry.text === command && entry.files.length === 0);
    if (!waits) enqueue(command, []);
  };

  useLayoutEffect(() => {
    if (served ? !commands.some(({ name }) => name === "reload") : privateSession || agent[0] === "terminal") return;
    return registerRestart(id, () => {
      if (waiting || busy || panel || fresh.pending()) {
        report(msg("Wait for the current command to finish before restarting."));
        return;
      }
      if (queueOf<PromptFile>(id).entries.length) {
        report(msg("Wait for queued messages to run or remove them before restarting."));
        return;
      }
      if (served) void runCommand("/reload").catch(report);
      else
        void flushDrafts()
          .then(() => restartProvider(id))
          .then(() => onAgentSwitched())
          .then(() => warmSession(id))
          .catch(report);
    });
  });

  // Keep the original uploads only for our own running prompt. The terminal or another
  // window can also start a turn, and cancelling one of those must not import its draft.
  const submitted = useRef<{ text: string; files: File[]; cancelled?: number } | null>(null);
  useEffect(() => {
    if (working) return;
    const sent = submitted.current;
    submitted.current = null;
    const footer = sent && unansweredTurn(turnRows, sent.text);
    const input = prompt.current;
    if (
      sent?.cancelled === undefined ||
      footer?.kind !== "footer" ||
      sent.cancelled !== footer.id ||
      footer.ended?.reason !== "cancelled" ||
      !input ||
      input.text ||
      input.files.length ||
      input.disabled ||
      messageField()?.value
    )
      return;
    setText(sent.text);
    if (sent.files.length) input.addFiles(sent.files);
    withField((field) => field.focus({ preventScroll: true }));
  }, [working]);

  const providerGoal = (message: string, files: number) => {
    if (!goals || files) return null;
    const goal = parseGoal(message);
    if (goal && goal.action !== "set" && agent[0] === "agy" && agent[1] === "acp")
      throw new Error(
        "Antigravity needs a goal objective. Use Stop to interrupt, then ask it to stop pursuing the goal.",
      );
    if (goal && goals === "unsupported")
      throw new Error("This adapter does not advertise goals. OpenCode requires version 2.2.5 or later.");
    return goal;
  };
  const codexGoal = (action: string, objective: string) => invoke<string>("codex_goal", { id, action, objective });

  /** Sends one message now: a command of the served session runs, anything else starts a turn. */
  const sendNow = async (message: string, attached: readonly PromptFile[]) => {
    setSending(true);
    try {
      if (cloneReason) throw new Error(t("{reason}. Your draft is still here.", { reason: t(cloneReason) }));
      if (served && message.trimStart().startsWith("!"))
        throw new Error("Enter shell commands directly in the composer without attachments.");
      if (missingAgent && !isCommand(message)) {
        throw new Error(
          msg(
            "Agent is unavailable. Your draft is still here. Choose an installed agent or open provider settings, then retry.",
          ),
        );
      }
      const goal = providerGoal(message, attached.length);
      if (goal && goals === "codex") {
        const reply = await codexGoal(goal.action, goal.objective);
        if (active.current && goal.action !== "resume" && goal.action !== "set") setNotice(reply);
        return;
      }
      if (served && isCommand(message) && attached.length === 0) {
        await fresh.track(message, runCommand);
      } else {
        if (served) submitted.current = { text: message, files: attached.map((file) => file.file) };
        const predict = prediction.start();
        const reason = await sendPrompt(
          id,
          message,
          attached.map((file) => file.result as string),
        );
        if (!privateSession && reason === "end_turn" && active.current) predict(message);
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

  /** A side question or `/fork` leaves for a thread of its own. Resolves with whether the message was one. */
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
  const afterSend = useRef<(() => void) | null>(null);
  const latest = useRef({ onSendIntent });
  latest.current = { onSendIntent };
  const moveOn = () => {
    const intent = afterSend.current;
    afterSend.current = null;
    intent?.();
  };
  useEffect(() => {
    if (working) moveOn();
  }, [working]);

  const toSession = (action: SessionAction, text: string) => sessionAction(id, action, text);
  /**
   * Takes a message by the composer's rules, whether the form submitted it or the thread asks for it again: a side
   * question leaves, a fresh start begins, an idle session starts a turn, a running one is steered or the message
   * waits. Rejects with why it was not taken.
   */
  const route = async (message: string, attached: PromptFile[], intent: SendIntent | null, typed = false) => {
    if (served && message.trimStart().startsWith("!"))
      throw new Error("Enter shell commands directly in the composer without attachments.");
    if (served && /^\s*\/usagefleet\s+\S/i.test(message))
      throw new Error("Use /usagefleet without arguments to update the token privately.");
    // A held prompt joins the existing session queue, including its uploaded files.
    if (preparing && !cloneReason) {
      enqueue(message, attached);
      return;
    }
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
      if (cloneReason) throw new Error(t("{reason}. Your draft is still here.", { reason: t(cloneReason) }));
      await fresh.send(
        message,
        attached.map((file) => file.result as string),
      );
      void recordPromptSent().catch(() => undefined);
      return;
    }
    const goal = providerGoal(message, attached.length);
    if (goal) {
      const start = goal.action === "set" || goal.action === "resume";
      if (!start && goals === "codex") {
        const reply = await codexGoal(goal.action, goal.objective);
        if (active.current) setNotice(reply);
        return;
      }
      if (busy) {
        const previous = turnRows?.findLast((row) => row.kind === "user");
        const prior = previous?.kind === "user" ? parseGoal(previous.text) : null;
        const interrupt =
          start || (goal.action !== "status" && (prior?.action === "set" || prior?.action === "resume"));
        const queued =
          queueOf<PromptFile>(id).entries.length > 0 || (followUpSetting === "queue") !== (intent === "alternate");
        if (interrupt && !queued && !request) {
          if (goals === "codex") await codexGoal("check_" + goal.action, goal.objective);
          if (!active.current) throw new Error("The thread changed before the goal could start.");
          await cancelTurn(id, true);
        }
        enqueue(message, attached);
        return;
      }
    }
    const after = intent === "background" || intent === "new" || intent === "next" ? intent : null;
    // What is typed while a permission request is open declines it. A prompt sent again or a crew's answer does not.
    const declines =
      typed && request?.kind === "permission" && intent !== "alternate" && !message.trimStart().startsWith("/");
    if (declines && (await declineWith(id, request, message, attached.length))) {
      if (after) latest.current.onSendIntent?.(after);
      return;
    }
    if (!busy) {
      // The messages that wait go first: a new one continues a held queue, behind them. A command is no message.
      if (queueOf<PromptFile>(id).entries.length > 0 && !command) {
        enqueue(message, attached);
        return;
      }
      const nextId = after === "next" ? nextThreadAfter(id) : undefined;
      afterSend.current = after ? () => latest.current.onSendIntent?.(after, nextId) : null;
      try {
        await sendNow(message, attached);
      } catch (error) {
        afterSend.current = null;
        throw error;
      }
      moveOn();
      return;
    }
    if (intent === "now" && (await sendAllNow(message, attached))) return;
    // A slash command is a private control: it waits for the turn and is never steered into it.
    if (command || (served && (message.trimStart().startsWith("!") || queueOf<PromptFile>(id).entries.length > 0))) {
      enqueue(message, attached);
      return;
    }
    if (
      (!request || declines) &&
      !attached.length &&
      !message.trimStart().startsWith("/") &&
      !queueOf<PromptFile>(id).entries.length &&
      steers &&
      (followUpSetting === "steer") !== (intent === "alternate")
    ) {
      if (await invoke<boolean>("claude_steer", { id, text: message })) {
        if (after) latest.current.onSendIntent?.(after);
        return;
      }
    }
    const plan = followUp({
      setting: followUpSetting,
      alternate: intent === "alternate",
      served,
      files: attached.length,
    });
    if (plan.where === "server") {
      const action = followUpOverride ? plan.action : intent === "alternate" ? "alternate_follow_up" : "follow_up";
      await sendFollowUp(action, {
        server: (action) => toSession(action, message),
        wait: () => enqueue(message, attached),
        taken: () => after && latest.current.onSendIntent?.(after),
      });
      return;
    }
    enqueue(message, attached);
    if (plan.notice) setNotice(plan.notice);
  };

  // A prompt asked for again whose attachments are gone. It goes as text alone only on the user's word.
  const [lostRetry, setLostRetry] = useState<{ prompt: string; nth: number } | null>(null);

  const parallel = useParallelModels(
    id,
    config,
    pristine && !privateSession && stashEnvironment === "local" && !busy && !preparing && !cloneReason && !request,
    select,
    setNotice,
  );
  /** What the form does with a submitted message. A rejection puts the message and its uploads back in the field. */
  const deliver = async ({ text: shown, files: attached }: PromptMessage) => {
    const full = expandPastes(shown, pastes);
    const message = served && !attached.length ? canonicalCommand(full) : full;
    const intent = sendIntent.current;
    sendIntent.current = null;
    setProblem("");
    setNotice("");
    setLostRetry(null);
    setLostStash(null);
    try {
      if (addSecret && message.trim() === "/secret" && !attached.length) {
        addSecret();
        return;
      }
      if (queueOf<PromptFile>(id).editing)
        throw new Error("A queued message is open in the composer. Update or cancel it first.");
      if (namesForgottenSecret(message)) throw new Error("A secret of this message was removed. Add it again.");
      const over = lengthProblem(message);
      if (over) throw new Error(over);
      if (parallel.values.length) {
        if (intent || message.trimStart().startsWith("!") || isCommand(message) || fresh.armed || fresh.pending())
          throw new Error("Send a regular message to multiple models or clear the selection.");
        await parallel.submit(
          message,
          attached.map((file) => file.result as string),
        );
        return;
      }
      if (!served && agent.includes("app-server") && /^\/feedback(?:\s|$)/.test(message.trimStart())) {
        if (
          privateSession ||
          busy ||
          attached.length ||
          fresh.armed ||
          fresh.pending() ||
          preparing ||
          cloneReason ||
          feedback !== null
        )
          throw new Error("Send feedback from an idle, non-private Codex thread without attachments.");
        setFeedbackFailure("");
        setFeedback(message.trimStart().slice("/feedback".length).trim());
        return;
      }
      if (!served && agent.includes("app-server") && message.trim() === "/clear") {
        if (privateSession || busy || attached.length || preparing || cloneReason || queueOf(id).entries.length)
          throw new Error("Use /clear in an idle, non-private Codex thread without attachments or queued messages.");
        await restartProvider(id, true);
        await onAgentSwitched();
        await warmSession(id);
        return;
      }
      if (served && message.startsWith("!")) {
        if (!message.replace(/^!+/, "").trim() && !attached.length) return;
        if (attached.length || explicitShell.current?.trim() !== message.trim())
          throw new Error("Submit the command directly in the composer without attachments.");
        if (
          preparing ||
          cloneReason ||
          fresh.armed ||
          fresh.pending() ||
          queueOf<PromptFile>(id).entries.some((entry) => entry.text.trim() === "/clear")
        )
          throw new Error("Wait for the thread to finish switching before running a command.");
        sentSecrets(message);
        dispatch({ type: "enqueue", entry: { id: nextQueueId(), text: message, files: [], shell: true } });
        return;
      }
      await sendSecrets(message, () => route(message, attached, intent, true));
      // A turn may have run meanwhile, and a new draft may hold the same paste, put back from the kill ring.
      dropPastes(shown, pastes, [messageField()?.value, queueOf(id).editing?.held.text].join("\n"));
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

  const [comment, setComment] = useState<OpenComment | null>(null);
  const endComment = (how: CommentEnd, text: string | null) => {
    if (!comment) return;
    setComment(null);
    if (how === "beside" && text === null) return;
    withField((field) => {
      // The draft may have changed while the panel was open: the quote is the nearest one with its lines.
      const away = (block: QuoteBlock) => Math.abs(block.start - comment.quote.start);
      const [quote] = quoteBlocks(field.value)
        .filter((block) => block.markdown === comment.quote.markdown)
        .sort((a, b) => away(a) - away(b));
      if (quote && text !== null) {
        const next = withComment(field.value, quote, text, comment.was !== null);
        applyEdit(field, { text: next.text, start: next.caret, end: next.caret });
      }
      if (how === "beside") return;
      field.focus({ preventScroll: true });
      // The form sends the text of its last render.
      if (how === "send") setTimeout(() => prompt.current?.submit(), 0);
    });
  };

  /** Quotes a reply in the draft: a citation where the caret is, a reply's quote before the draft, one at a time. */
  const cite = (citation: Citation, as: "quote" | "reply" = "quote", cited?: Range) => {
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
    const rect = cited?.getBoundingClientRect();
    withField((field) => {
      let draft = field.value;
      let caret: number;
      const same = quoteBlocks(draft).find((block) => block.markdown === markdown);
      if (same && !reply && rect) {
        const place = commentPlace(draft, same);
        setComment({ quote: same, was: place.text.slice(place.start, place.end), rect, cited });
        return;
      }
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
      const made = quoteBlocks(draft).findLast((block) => block.markdown === markdown && block.end <= caret);
      if (made && !reply && rect) setComment({ quote: made, was: null, rect, cited });
    });
    return true;
  };
  acts.current = {
    busy: () => busy,
    cite,
    retry: retryPrompt,
    async effort(direction) {
      const option = config.find((item) => item.category === "thought_level");
      if (
        !option ||
        request ||
        queue.editing ||
        waiting ||
        panel ||
        offline ||
        preparing ||
        !prompt.current ||
        prompt.current.disabled
      )
        return;
      if (!direction) {
        withField(() => {
          if (root.current) openEffort(root.current);
        });
        return;
      }
      const next = effortChoice(option, direction);
      if (next && (await select(option, next.value)))
        notify({ id: "effort", type: "info", title: `${option.name}: ${next.name || next.value}` });
    },
  };

  const canOpenCitation = (quote: CitedQuote) =>
    quote.source.session === id ? onRevealCitation !== undefined : onOpenMention !== undefined;
  /** A quote's chip leads back: to its row in this thread, or to the session it was taken from. */
  const openCitation = (quote: CitedQuote) => {
    setNotice("");
    const { session, row } = quote.source;
    if (session !== id) {
      onOpenMention?.({ kind: "thread", label: known.sessions?.get(session) || t("Thread"), value: session });
      return;
    }
    if (onRevealCitation?.(row) === false) setNotice("The quoted response is no longer shown in this thread.");
  };

  // The queue goes one message at a time while the agent is idle and nothing holds it.
  const inFlight = useRef(false);
  const sendingNow = useRef(false);
  const deferredCommand = useRef<string | null>(null);
  const [tick, kick] = useState(0);
  const pump = useRef({ sendNow, leavesForBot, leavesAsSide, report, shell });
  pump.current = { sendNow, leavesForBot, leavesAsSide, report, shell };
  useEffect(() => {
    if (offline || preparing || cloneReason || inFlight.current || sendingNow.current) return;
    const entry = nextToSend(queue, !busy);
    if (!entry || (entry.shell && (panel || waiting || request))) return;
    inFlight.current = true;
    dispatchQueue<PromptFile>(id, { type: "take", id: entry.id });
    void (async () => {
      try {
        if (entry.shell) {
          if (!served || entry.files.length || !entry.text.startsWith("!"))
            throw new Error("Review the shell command in the original local thread.");
          const before = turnRows?.findLast((row) => row.kind === "footer")?.id ?? -1;
          await pump.current.shell.ask(entry.text);
          if (active.current && turnRows) setShellAfter(before);
          return;
        }
        // A queued message edited into work for a bot or a side question leaves as one.
        const asked = pump.current.leavesForBot(entry.text, entry.files);
        if (asked) await asked;
        else if (!(await pump.current.leavesAsSide(entry.text, entry.files)))
          await pump.current.sendNow(entry.text, entry.files);
      } catch (error) {
        // Between two server turns we can see the first end before the second start. Only an
        // explicit refusal before execution is safe to retry. Never replay a transport failure.
        if (
          served &&
          deferredCommand.current !== entry.id &&
          !entry.files.length &&
          (entry.shell || (isCommand(entry.text) && waitsForTurn(entry.text, commands))) &&
          isBusyRefusal(error)
        ) {
          deferredCommand.current = entry.id;
          dispatchQueue<PromptFile>(id, { type: "defer", entry });
          // Keep the command visible and editable while the turn-start event reaches React.
          await new Promise((resolve) => window.setTimeout(resolve, 200));
          return;
        }
        // Any other error holds the queue for the user.
        dispatchQueue<PromptFile>(id, { type: "restore", entry, error: String(error) });
        if (active.current) pump.current.report(error);
      } finally {
        inFlight.current = false;
        if (active.current) kick((count) => count + 1);
      }
    })();
  }, [id, queue, busy, tick, commands, served, offline, preparing, cloneReason, panel, waiting, request, turnRows]);

  /** thread.stop: the turn ends, and the messages that wait stay until Resume. */
  const stopTurn = () => {
    onStopping?.();
    dispatch({ type: "pause" });
    const sent = submitted.current;
    const footer = sent && unansweredTurn(turnRows, sent.text);
    if (
      sent &&
      footer?.kind === "footer" &&
      !footer.ended &&
      !queue.entries.length &&
      !queue.editing &&
      !prompt.current?.text &&
      !prompt.current?.files.length
    ) {
      sent.cancelled = footer.id;
    }
    void cancelTurn(id).catch((error) => {
      if (sent) delete sent.cancelled;
      report(error);
    });
  };
  const steerable = (entry: Entry) =>
    served && entry.files.length === 0 && !isCommand(entry.text) && !entry.text.trimStart().startsWith("!");
  const sendNowTitle = (entry: Entry) =>
    !busy
      ? msg("Start a turn with this message")
      : steerable(entry)
        ? msg("Send into the current turn")
        : msg("Stop the turn and send this message");
  const steering = useRef(new Set<string>());
  const sendEntryNow = (entry: Entry) => {
    setProblem("");
    if (offline || preparing || cloneReason || queue.editing?.id === entry.id || steering.current.has(entry.id)) return;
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
    if (busy) void cancelTurn(id, true).catch(report);
  };
  /**
   * The CLI's Ctrl+Enter: the draft and everything that waits go into the running turn at once; a command or subagent
   * goes on in the background. False for a shell or slash command, which only joins the queue, as in the CLI.
   */
  const sendAllNow = async (message: string, attached: PromptFile[]) => {
    const waiting = queueOf<PromptFile>(id).entries;
    const command = message.trimStart().startsWith("!") || (isCommand(message) && !attached.length);
    if (command) return false;
    if (sendingNow.current) throw new Error("The waiting messages are already on their way.");
    if (attached.length || !waiting.every(steerable)) {
      // Files and commands need a turn of their own: this one ends for them, and the queue goes on.
      if (message.trim() || attached.length) enqueue(message, attached);
      dispatch({ type: "resume" });
      // The message waits in the queue now, so a refused stop must not put it back in the field too.
      await cancelTurn(id, true).catch(report);
      return true;
    }
    sendingNow.current = true;
    try {
      await sendAllWaiting<PromptFile>(
        id,
        message,
        toSession,
        (entry) => steerable(entry) && !steering.current.has(entry.id),
      );
    } finally {
      sendingNow.current = false;
      // Messages written meanwhile waited for this.
      if (active.current) kick((count) => count + 1);
    }
    return true;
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
  // Server prompts are consumed atomically before a tool batch. Only restore what
  // this connection actually withdrew. Uploads stay in the window's queue.
  const recalling = useRef(false);
  const recallFollowUps = async () => {
    if (recalling.current || offline || preparing || queue.editing || request) return;
    recalling.current = true;
    try {
      const { draft } = await sessionAction(id, "recall_follow_ups", "");
      const input = prompt.current;
      const waiting = queueOf<PromptFile>(id);
      if (!input || !active.current || waiting.editing) {
        if (draft)
          dispatchQueue<PromptFile>(id, {
            type: "restore",
            entry: { id: nextQueueId(), text: draft, files: [] },
            error: t("Withdrawn messages are ready to edit."),
          });
        return;
      }
      const files = waiting.entries.flatMap((entry) => entry.files);
      const refused = checkAttachments([...input.files], files, largeAttachmentsAllowed(), t).rejected[0];
      const unavailable = files.some((file) => !file.file.size && file.size === 0);
      let next = draft ? restoreInto(input.text, draft) : input.text;
      if (refused || unavailable) {
        setNotice(
          t("Queued attachments were left in the queue. {reason}", {
            reason: refused?.reason ?? t("Open the queued message to edit it."),
          }),
        );
        if (!draft) return;
      } else {
        let offset = input.files.filter((file) => file.type.startsWith("image/")).length;
        for (const entry of waiting.entries) {
          const count = entry.files.filter((file) => file.type.startsWith("image/")).length;
          const part = entry.text.replace(/\[Image #(\d+)\]/g, (tag, n) =>
            +n >= 1 && +n <= count ? "[Image #" + (+n + offset) + "]" : tag,
          );
          if (part) next = restoreInto(next, part);
          offset += count;
        }
        if (files.length) input.addFiles(files.map((file) => file.file));
        for (const entry of waiting.entries) dispatchQueue<PromptFile>(id, { type: "take", id: entry.id });
      }
      if (next !== input.text) flushSync(() => setText(next));
      withField((field) => {
        field.focus();
        field.setSelectionRange(next.length, next.length);
      });
    } catch (error) {
      if (active.current) report(error);
    } finally {
      recalling.current = false;
    }
  };
  const saveEdit = () => {
    const editing = queue.editing;
    if (!editing) return;
    const value = expandPastes(messageField()?.value ?? text, pastes).trim();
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
    if (intent === "now" && !input.text.trim() && !input.files.length) {
      setProblem("");
      void sendAllNow("", []).catch(report);
      return;
    }
    const over = lengthProblem(expandPastes(input.text, pastes));
    if (over) {
      input.announce(over);
      return;
    }
    sendIntent.current = intent === "send" ? null : intent;
    input.submit();
    // `submit` has called `deliver` by now, or has refused an empty or unfinished message.
    sendIntent.current = null;
  };
  /** A click on the send button, before the form submits: the command key asks for the other follow-up. */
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
    if (!canRestoreStash(entry, stashEnvironment, id)) {
      setNotice(
        entry.files.length
          ? "Restore this prompt on the original host to use its attachments."
          : msg(
              "This prompt names a key saved on another computer. Secure the key again on this one, or restore the prompt on the original host.",
            ),
      );
      return;
    }
    // Its files join the ones the composer holds, in one message: when they do not fit, both stay where they are.
    const misfit = restoreProblem(
      input.files.filter((file) => file.state !== "error"),
      stash.hasFiles(entry.id) ? entry.files : [],
      t,
    );
    if (misfit) {
      setNotice(misfit);
      return;
    }
    const taken = stash.take(entry.id);
    if (!taken) return;
    setStashOpen(false);
    setNotice("");
    const next = restoreInto(input.text, foldPastes(taken.entry.text, pastes));
    flushSync(() => setText(next));
    withField((field) => {
      field.focus();
      field.setSelectionRange(next.length, next.length);
    });
    if (taken.files === null) {
      const names = taken.entry.files.map((file) => file.name).join(", ");
      setLostStash(names);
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
      text: expandPastes(input.text, pastes),
      files: input.files.map((file) => file.file),
      session: id,
      environment: stashEnvironment,
      private: privateSession || agent.includes("--no-session"),
    });
    if (refused) {
      setNotice(refused);
      return;
    }
    setNotice("");
    for (const file of input.files) input.removeFile(file.id);
    input.setText("");
    input.announce(t("Prompt stashed."));
  };

  // The host can take longer than the user takes to press Enter. Do not send
  // a bare number and accidentally add its document to the following draft.
  const pendingPulls = useRef(new Map<number, symbol>());
  useLayoutEffect(() => {
    const pending = pendingPulls.current;
    return () => pending.clear();
  }, [id]);

  const attachPullRequest = (number: number) => {
    const name = pullRequestFileName(number);
    const pending = pendingPulls.current;
    if (pending.has(number) || prompt.current?.files.some((file) => file.name === name)) return;
    const request = Symbol();
    pending.set(number, request);
    const current = () =>
      pending.get(number) === request &&
      mentionRanges(prompt.current?.text ?? "").some(
        (range) => range.kind === "pull-request" && range.value === String(number),
      );
    void forgeItem(id, "pull_requests", number)
      .then((item) => {
        const input = prompt.current;
        if (!current() || !input || input.files.some((file) => file.name === name)) return;
        const document = pullRequestDocument(pullRequestOf(number, item.item, item.patch, item.state));
        input.addFiles([new File([document], name, { type: "text/markdown" })]);
        if (!item.patch.trim())
          setNotice(
            t("No diff was returned for #{number}. The attachment contains only the pull request details.", { number }),
          );
      })
      .catch((error) => {
        if (current()) report(error);
      })
      .finally(() => {
        if (pending.get(number) === request) pending.delete(number);
      });
  };

  // The CLI's keys for a running turn: it is this session's, it takes messages and asks for nothing.
  const live = served && busy && !request && !queue.editing && !offline;
  useComposerHotkeys({
    root,
    working: busy,
    queued: queue.entries.length,
    mac,
    onStop: stopTurn,
    onSteerQueued: steerQueued,
    onSendNow: live ? () => send("now") : undefined,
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
  useSettled(root);
  useChatSize(root);
  const [tray, setTray] = useState<HTMLElement | null>(null);
  const [rack, setRack] = useState<HTMLElement | null>(null);
  const expand = () => {
    flushSync(() => setFocusedWithin(true));
    const field = messageField();
    if (!field) return;
    field.focus();
    field.setSelectionRange(field.value.length, field.value.length);
  };

  // The card of a request takes the focus with it as it closes, and VoiceOver says no status while nothing has it. On a
  // phone the field would bring up the keyboard.
  const asked = !!request;
  const hadCard = useRef(false);
  useLayoutEffect(() => {
    if (hadCard.current && document.activeElement === document.body && !matchMedia("(pointer: coarse)").matches)
      messageField()?.focus({ preventScroll: true });
    hadCard.current = asked;
  }, [asked]);

  // A question stays on screen while the session is offline: the answer being written is only here, and sending it says
  // why it did not go out.
  const question = request?.kind === "question" && !secretRequest(request.schema) ? request : null;
  const hidden = offline && !question;
  const shortcut = sendShortcutOf(sendShortcut, enterSends);
  const over = lengthProblem(expandPastes(text, pastes));
  const queued = (
    <>
      <QueueList
        state={queue}
        sendNowTitle={sendNowTitle}
        shortcut={mac ? (live ? "mod+shift+enter" : "ctrl+enter") : "ctrl+shift+enter"}
        onSendNow={sendEntryNow}
        onEdit={editEntry}
        onCancelEdit={cancelEdit}
        onRemove={removeEntry}
        onMove={(entry, by) => dispatch({ type: "move", id: entry, by })}
        onResume={() => dispatch({ type: "resume" })}
      />
      <HostQueue session={id} />
      <PeerQueue
        session={id}
        onOpen={onOpenMention && ((value) => onOpenMention({ kind: "thread", label: value, value }))}
      />
    </>
  );
  const cards = (
    <>
      <ReadAloudBar />
      {banners}
      {preparing && queue.entries.length > 0 && !queue.paused && (
        <ComposerBanner
          icon={<Icon name="clock" className="size-3" />}
          title={
            preparing === "clone"
              ? t("Your message will send when cloning finishes.")
              : t("Your message will send when the worktree is ready.")
          }
        />
      )}
      {destination && (
        <ComposerBanner
          icon={<Icon name="info" className="size-3" />}
          title={t("Thread {thread} is saved.", { thread: destination.session })}
          actions={
            <BannerButton
              disabled={waiting}
              onClick={() => void visit(destination, startCommand(), destination.fresh ?? false)}
            >
              {t("Retry opening")}
            </BannerButton>
          }
          onDismiss={() => setDestination(null)}
        />
      )}
      {lostRetry && (
        <ComposerBanner
          data-composer-retry-lost=""
          variant="error"
          icon={<Icon name="circle-alert" className="size-3" />}
          title={t(
            "The attachments of that prompt are no longer available, so it was not sent again. Your draft is unchanged.",
          )}
          actions={
            <BannerButton onClick={() => void retryPrompt(lostRetry.prompt, lostRetry.nth)}>
              {t("Send without attachments")}
            </BannerButton>
          }
          onDismiss={() => setLostRetry(null)}
        />
      )}
      {lostStash !== null && (
        <ComposerBanner
          variant="warning"
          icon={<Icon name="paperclip" className="size-3" />}
          title={t("Attachments unavailable after a restart or 24 hours: {names}", { names: lostStash })}
          actions={<BannerButton onClick={() => prompt.current?.openFileDialog()}>{t("Attach again")}</BannerButton>}
          onDismiss={() => setLostStash(null)}
          dismissLabel={t("Remove unavailable attachments")}
        />
      )}
      {saveError && (
        <ComposerBanner
          variant="error"
          icon={<Icon name="circle-alert" className="size-3" />}
          title={t(saveError)}
          actions={
            <BannerButton onClick={() => void flushDrafts().catch((error: unknown) => setSaveError(String(error)))}>
              {t("Retry saving")}
            </BannerButton>
          }
        />
      )}
      {notice && (
        <ComposerBanner
          data-composer-notice=""
          icon={<Icon name="info" className="size-3" />}
          title={t(notice)}
          onDismiss={() => setNotice("")}
        />
      )}
      {problem && !panel && (
        <ComposerBanner
          variant="error"
          icon={<Icon name="circle-alert" className="size-3" />}
          title={t(problem)}
          onDismiss={() => setProblem("")}
        />
      )}
    </>
  );

  return (
    <div
      ref={root}
      inert={hidden}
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
      onChangeCapture={(event) => {
        const input = event.target;
        if (input instanceof HTMLInputElement && input.type === "file" && input.files?.length) setLostStash(null);
      }}
      onMouseDownCapture={(event) => presses.press(event.detail, requestKey)}
      onClickCapture={(event) => {
        if (!presses.isStale(event.detail, requestKey)) return;
        event.preventDefault();
        event.stopPropagation();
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
          display: hidden ? "none" : undefined,
          "--attach-icon": 'url("' + toolbar.plus + '")',
          ...(question ? { maxHeight: "85%", overflowY: "auto", overscrollBehavior: "contain" } : {}),
        } as React.CSSProperties
      }
    >
      {dropping &&
        root.current?.closest(".chat-body") &&
        createPortal(<DropOverlay />, root.current.closest(".chat-body")!)}
      {!privateSession && !offline && (
        <ChildApprovals
          key={id}
          parent={id}
          rows={turnRows}
          open={request}
          onOpen={onOpenMention && ((value, label) => onOpenMention({ kind: "thread", label, value }))}
        />
      )}
      {sideQuestion.dialog}
      {panel && (
        <SessionReplyDialog
          key={panel.command.match(/^\/(changes|todos|tasks)\b/)?.[0] ?? panel.command}
          session={id}
          command={panel.command}
          reply={panel.reply}
          taskScope={panel.scope}
          run={(command) => void runCommand(command).catch(report)}
          close={closePanel}
          pending={waiting}
          error={t(problem)}
        />
      )}
      {shell.dialog}
      {pastedKeys.dialog}
      {secrets.dialog}
      {feedback !== null && (
        <Dialog
          open
          onOpenChange={(shown) => {
            if (!shown && !posting) setFeedback(null);
          }}
        >
          <DialogPopup>
            <DialogHeader
              title={t("Send feedback to OpenAI?")}
              description={t(
                "Codex will upload this conversation, Codex logs and your description to OpenAI. They may include private data.",
              )}
            />
            <DialogBody>
              {feedback && <p className="max-h-48 overflow-auto whitespace-pre-wrap break-words">{feedback}</p>}
              {feedbackFailure && <p role="alert">{feedbackFailure}</p>}
              <div className="flex justify-end gap-2">
                <Button variant="secondary" disabled={posting} onClick={() => setFeedback(null)}>
                  {t("Cancel")}
                </Button>
                <Button variant="primary" disabled={posting} onClick={() => void submitFeedback()}>
                  {posting ? t("Sending…") : t("Send to OpenAI")}
                </Button>
              </div>
            </DialogBody>
          </DialogPopup>
        </Dialog>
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
              title={t("Allow full access?")}
              description={t("The agent may change files and run commands without asking you first.")}
            />
            <DialogBody>
              <div className="flex justify-end gap-2">
                <Button variant="secondary" onClick={() => setDangerous(null)}>
                  {t("Cancel")}
                </Button>
                <Button variant="primary" onClick={() => void select(dangerous.option, dangerous.value, true)}>
                  {t("Allow full access")}
                </Button>
              </div>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
      <ParallelSummary selection={parallel} />
      <ReviewChips session={id} />
      {queueHost ? createPortal(queued, queueHost) : queued}
      <div ref={setRack} className="flex flex-col items-center empty:hidden" />
      {stashed.length > 0 && (
        <div data-slot="composer-dock" className="composer-dock">
          <StashBadge count={stashed.length} open={stashOpen} onToggle={() => setStashOpen((open) => !open)} />
        </div>
      )}
      {!pristine && <ComposerBanners>{cards}</ComposerBanners>}
      {fresh.banner}
      {question && (
        <Suspense fallback={<p role="status">{t("Loading the question…")}</p>}>
          <QuestionForm
            key={requestKey}
            owner={id}
            requestKey={requestKey!}
            message={question.message}
            schema={question.schema}
            onReply={(value) => answer(id, question.request, value)}
            enterSends={shortcut !== "mod-enter"}
            onStop={stopTurn}
            controlsSlot={controlsSlot}
          />
        </Suspense>
      )}
      <PromptInput
        aria-label={t("Composer")}
        data-cli-worktree={served && commands.some((c) => c.name === "worktree") ? "" : undefined}
        data-cli-turn={live ? "" : undefined}
        disabled={!!fresh.held}
        value={text}
        onValueChange={(value) => {
          // A device token belongs in the masked account dialog. Never persist it in a draft.
          if (served && /^\s*\/usagefleet\s+\S/i.test(value)) {
            setText("/usagefleet ");
            setProblem("Enter the token in the private UsageFleet dialog. Send /usagefleet to open it.");
          } else setText(value);
        }}
        onPasteCapture={pastedKeys.paste}
        onSubmit={deliver}
        onClickCapture={(event) => {
          if (event.isTrusted && event.target instanceof Element && event.target.closest('button[type="submit"]'))
            armShell();
        }}
        // The composer queues and steers itself, by adapter: the form always delivers at once.
        status="ready"
        submitOn={requiresModifier(shortcut, text) ? "mod+enter" : "enter"}
        maxFiles={MAX_ATTACHMENTS}
        // A large paste becomes an attachment by the rule of `composer-limits.ts`, in the field.
        pasteLimit={false}
        upload={uploadWithinLimits}
        onReject={(_, reason) => setProblem(reason)}
        // DropOverlay marks the whole conversation.
        dragging={false}
        onKeyDownCapture={(event) => {
          const key = event.nativeEvent;
          if (
            !served ||
            key.isComposing ||
            key.keyCode === 229 ||
            key.defaultPrevented ||
            !(event.target instanceof HTMLTextAreaElement) ||
            // React also hands over the keys of a popover's field, such as a citation's comment.
            !event.currentTarget.contains(event.target)
          )
            return;
          if (key.isTrusted && key.key === "Enter" && !key.repeat) armShell();
          // On macOS the regular paste command is Cmd+V. Keep Ctrl+V native elsewhere for text.
          if (mac && event.target.name === "message" && matchesKeyboardEvent(key, "Control+V")) {
            event.preventDefault();
            event.stopPropagation();
            if (!key.repeat) void pasteImage(event.target);
            return;
          }
          if (busy && !queue.editing && !request && matchesKeyboardEvent(key, "Alt+ArrowUp")) {
            event.preventDefault();
            event.stopPropagation();
            if (!event.repeat) void recallFollowUps();
            return;
          }
          if (live && matchesKeyboardEvent(key, "Control+B")) {
            event.preventDefault();
            event.stopPropagation();
            if (key.repeat) return;
            setProblem("");
            void sessionAction(id, "background", "")
              .then((reply) => setNotice(reply.text))
              .catch((error: unknown) => setNotice(error instanceof Error ? error.message : String(error)));
            return;
          }
          if (isOptionKey(key, "P", "π", mac)) {
            event.preventDefault();
            event.stopPropagation();
            if (!key.repeat) runModelCommand("ade::PickModel", id);
            return;
          }
          const action =
            key.key === "?" && !key.ctrlKey && !key.metaKey && !key.altKey && !event.target.value
              ? "hotkeys"
              : matchesKeyboardEvent(key, "Mod+Shift+B")
                ? "worktree"
                : isOptionKey(key, "Shift+P", "∏", mac)
                  ? "model"
                  : isOptionKey(key, "O", "ø", mac)
                    ? "fast"
                    : isOptionKey(key, "T", "†", mac) ||
                        (matchesKeyboardEvent(key, "Shift+Tab") &&
                          !(
                            richText &&
                            indentLines(
                              event.target.value,
                              event.target.selectionStart,
                              event.target.selectionEnd,
                              true,
                            )
                          ))
                      ? "effort"
                      : null;
          if (!action || !commands.some((c) => c.name === action)) return;
          event.preventDefault();
          event.stopPropagation();
          if (event.repeat) return;
          if (action === "worktree" || action === "hotkeys") {
            void runCommand("/" + action).catch(report);
            return;
          }
          void sessionAction(id, "command", "/" + action + (action === "fast" ? "" : " --cycle"))
            .then((reply) => {
              if (reply.text) prompt.current?.announce(reply.text);
            })
            .catch(report);
        }}
        onSubmitCapture={(event) => {
          if (
            pendingPulls.current.size &&
            mentionRanges(text).some(
              (range) => range.kind === "pull-request" && pendingPulls.current.has(Number(range.value)),
            )
          ) {
            event.preventDefault();
            event.stopPropagation();
            prompt.current?.announce(t("Still attaching the pull request. Send again when it is ready."));
            return;
          }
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
            stopSession={onStopSession}
            sending={sending}
            commands={commands}
            busy={waiting}
            run={(command) => runCommand(canonicalCommand(expandPastes(command, pastes)))}
            wait={(command) => waitForTurn(expandPastes(command, pastes))}
            report={report}
            working={working}
            occupied={busy}
            queued={queue.entries.length}
          />
        )}
        <ComposerMenu
          remote={stashEnvironment !== "local"}
          config={served ? config : undefined}
          session={id}
          commands={menuCommands}
          showSkills={showSkillsInSlashMenu}
          hiddenSkills={hiddenSkills}
          expandSkill={expandSkill}
          sources={menuSources}
          // `/workspace add` and `/workspace remove` complete folders with a menu of their own.
          suspended={served && /^\/workspace (?:add|remove) /u.test(text)}
          onPullRequest={attachPullRequest}
          onSecret={addSecret}
          onWrapped={windowAction && (() => void runCommand("/wrapped").catch(report))}
          report={report}
        />
        <Surface
          parallel={parallel}
          handle={prompt}
          scope={root}
          dictation={dictation}
          acceptsAudio={
            !privateSession &&
            !served &&
            config.some(
              (o) => o.category === "model" && o.choices?.some((c) => c.value === o.current && c.audio_input === true),
            )
          }
          id={id}
          served={served}
          pastes={pastes}
          working={working}
          busy={busy}
          cloneReason={cloneReason}
          missingAgent={missingAgent}
          providers={providers}
          declines={declinePlaceholder}
          addProvider={served && windowAction ? () => void runCommand("/login") : providers}
          retry={retry}
          // The window says "no request" with undefined (`openRequest`), not with null.
          request={!!request}
          rich={richText}
          known={known}
          shortcut={shortcut}
          steers={steers}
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
          suggestion={suggestion ?? prediction.offer}
          onSuggestion={(outcome) => {
            prediction.clear();
            onSuggestionDismiss?.(outcome);
          }}
          history={promptHistory}
          onBackground={served ? showBackground : undefined}
          agents={agents.data ?? []}
          agent={agent}
          config={config}
          usage={usage}
          cost={cost}
          onAgent={(value) => {
            parallel.clear();
            void pickAgent(value).catch(report);
          }}
          onOption={(option, value) => {
            if (requiresConfirmation(option.category, value)) setDangerous({ option, value });
            else void select(option, value);
          }}
          onOpenMention={onOpenMention}
          onAddSecret={addSecret}
          onChangeSecret={addSecret && secrets.change}
          onRemoveSecret={secrets.remove}
          canOpenCitation={canOpenCitation}
          onOpenCitation={openCitation}
          comment={comment}
          onComment={setComment}
          onCommentEnd={endComment}
          onSend={send}
          onArm={armIntent}
          onStop={stopTurn}
          vim={served && hostPreferences?.vim}
          onResume={() => dispatch({ type: "resume" })}
          onUpdate={saveEdit}
          onSteerQueued={steerQueued}
          onEditQueued={() => {
            const last = queue.entries.at(-1);
            if (last) editEntry(last);
          }}
          remote={stashEnvironment !== "local"}
          onStash={stashKey}
          onCloseStash={() => setStashOpen(false)}
          onRestoreStash={restoreStash}
          onExpand={expand}
          report={report}
          tray={tray}
          rack={rack}
        />
      </PromptInput>
      <div className="composer-tray">
        {showsContextRow({
          content: !!workspaceControls || (missingAgent && !!providers),
          pristine,
          persist: persistContextRow,
        }) && (
          <div className="composer-meta">
            {workspaceControls}
            {missingAgent && providers && (
              <button type="button" onClick={providers} title={t("Configure an agent before selecting permissions")}>
                <ToolbarGlyph name="shield" className="size-3" />
                {t("Permissions")}
              </button>
            )}
          </div>
        )}
        <div ref={setTray} className="composer-pickers" />
      </div>
      {/* A new thread's composer keeps its place: what is said to it stands under it. */}
      {pristine && <ComposerBanners detached>{cards}</ComposerBanners>}
      {!!background.length && (
        <ComposerBackground
          rows={background}
          close={closeBackground}
          open={(target) => {
            closeBackground(true);
            setPanel(target);
          }}
          stop={(command) => {
            closeBackground(true);
            void runCommand(command).catch(report);
          }}
        />
      )}
    </div>
  );
}

type SurfaceProps = {
  /** Where the pickers show: the tray under the field, outside the form. */
  tray: HTMLElement | null;
  /** Where voice input says what went wrong, over the field. */
  rack: HTMLElement | null;
  /** The agent a message can steer during its turn, by name. A served one has its own way. */
  steers: string | null;
  /** Where the composer reads the form's shared state from, outside the form. */
  handle: RefObject<Prompt | null>;
  /** The composer: the stash drawer takes its keys from it. */
  scope: RefObject<HTMLDivElement | null>;
  dictation: RefObject<DictationHandle | null>;
  acceptsAudio: boolean;
  id: string;
  served: boolean;
  pastes: Pastes;
  /** A turn runs. */
  working: boolean;
  /** A turn runs, or a message is on its way. */
  busy: boolean;
  cloneReason: string | null;
  missingAgent: boolean;
  providers?: () => void;
  /** The placeholder while what is sent declines a permission request, else null. */
  declines: string | null;
  /** Adds an account beside the thread; another agent's thread goes to the settings instead. */
  addProvider?: () => void;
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
  /** Where an open question shows voice input. */
  slot: AnswerSlot;
  narrow: boolean;
  forcedCollapse: boolean;
  focusedWithin: boolean;
  /** Why the prompt is too long to send, or null. */
  over: string | null;
  suggestion: string | null;
  onSuggestion?: (outcome: "accepted" | "dismissed") => void;
  history?: () => PromptHistory;
  onBackground?: () => void;
  agents: readonly { name: string; command: readonly string[] }[];
  agent: readonly string[];
  config: readonly ConfigOption[];
  usage: { used: number; size: number } | null;
  cost: number | null;
  onAgent: (command: string) => void;
  parallel: Parallel;
  onOption: (option: ConfigOption, value: string) => void;
  onOpenMention?: (chip: Chip) => void;
  /** Left out with the next one where a secret saved here would not reach the agent. */
  onAddSecret?: () => void;
  onChangeSecret?: (chip: Chip) => void;
  onRemoveSecret: (chip: Chip) => void;
  /** Whether the window can show where a quote of the draft came from. */
  canOpenCitation: (quote: CitedQuote) => boolean;
  onOpenCitation: (quote: CitedQuote) => void;
  comment: OpenComment | null;
  onComment: (comment: OpenComment) => void;
  onCommentEnd: (how: CommentEnd, text: string | null) => void;
  onSend: (intent: SendIntent) => void;
  onArm: (alternate: boolean) => void;
  onStop: () => void;
  vim?: boolean;
  onResume: () => void;
  onUpdate: () => void;
  onSteerQueued: () => void;
  onEditQueued: () => void;
  remote: boolean;
  onStash: () => void;
  onCloseStash: () => void;
  onRestoreStash: (entry: StashEntry) => void;
  onExpand: () => void;
  report: (error: unknown) => void;
};

/** What the form shows: the field with its chips, the footer with the pickers and the buttons, or the folded row. */
function Surface({
  tray,
  rack,
  handle,
  scope,
  dictation,
  acceptsAudio,
  id,
  served,
  pastes,
  working,
  busy,
  cloneReason,
  missingAgent,
  providers,
  declines,
  addProvider,
  retry,
  request,
  rich,
  known,
  shortcut,
  steers,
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
  onBackground,
  agents,
  agent,
  config,
  usage,
  cost,
  onAgent,
  onOption,
  parallel,
  onOpenMention,
  onAddSecret,
  onChangeSecret,
  onRemoveSecret,
  canOpenCitation,
  onOpenCitation,
  comment,
  onComment,
  onCommentEnd,
  onSend,
  onArm,
  onStop,
  vim,
  onResume,
  onUpdate,
  onSteerQueued,
  onEditQueued,
  remote,
  onStash,
  onCloseStash,
  onRestoreStash,
  onExpand,
  report,
}: SurfaceProps) {
  const t = useTranslation();
  const prompt = usePromptInput("Composer");
  handle.current = prompt;
  const { text, files, textareaRef } = prompt;
  const previous = useRef({ text, linked: new Set<string>() });
  useLayoutEffect(() => {
    const linked = linkedAttachments(text, files);
    const before = previous.current;
    previous.current = { text, linked };
    if (text === before.text || !before.linked.size) return;
    for (const file of mentionableAttachments(files)) {
      if (before.linked.has(file.id) && !linked.has(file.id)) prompt.removeFile(file.id);
    }
  }, [text, files, prompt.removeFile]);
  const editing = queue.editing !== null;
  const queued = queue.entries.length;
  const command = isCommand(text) || (served && text.startsWith("!"));
  const trySteer = !!steers && !text.trimStart().startsWith("/") && !queued && !request;
  const action = primaryAction({
    cloneReason,
    missingAgent,
    command,
    served: served || trySteer,
    content: text.trim() !== "" || files.length > 0,
    files: files.length,
    editing,
    working: busy,
    paused: queue.paused,
    queued,
    followUp: followUpSetting,
  });
  useFieldHeight(textareaRef, text);
  // The kit remembers an expanded layout until the field is emptied. A draft can fit again
  // after a deletion, a font change or a resize, so measure its current lines before folding.
  const [wrapped, setWrapped] = useState(false);
  useLayoutEffect(() => {
    const field = textareaRef.current;
    if (!narrow || !field || !text) {
      setWrapped(false);
      return;
    }
    const measure = () => {
      if (!field.clientHeight) return;
      const style = getComputedStyle(field);
      const padding = parseFloat(style.paddingTop) + parseFloat(style.paddingBottom);
      setWrapped(field.scrollHeight - padding > parseFloat(style.lineHeight) * 1.5);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(field);
    return () => observer.disconnect();
  }, [narrow, textareaRef, text, focusedWithin]);
  const collapsed = collapsesComposer({
    narrow,
    forced: forcedCollapse,
    focused: focusedWithin,
    text,
    wrapped: narrow ? wrapped : prompt.expanded,
    files: files.length,
    request,
    dictating: dictation.current?.recording() ?? false,
    editing,
  });
  usePillMotion(scope, collapsed);
  const placeholder = missingAgent ? t("Enable a provider in Settings to send a message") : t(declines ?? PLACEHOLDER);
  const modifier = mac ? "⌘" : "Ctrl";
  const bothWays = (served || trySteer) && files.length === 0;
  const label =
    trySteer && action.kind === "steer" ? t("Steer {agent} or queue message", { agent: steers }) : t(action.label);
  const hint =
    action.kind === "steer"
      ? t("Click to steer, {modifier}-click to queue", { modifier })
      : action.kind === "queue" && bothWays
        ? t("Click to queue, {modifier}-click to steer", { modifier })
        : undefined;
  const sendKey = requiresModifier(shortcut, text) ? (mac ? "mod+enter" : "ctrl+enter") : "enter";
  const primary = (
    <PrimaryAction
      action={{ ...action, label }}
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
  // While a question is answered in writing, voice input is in its form.
  const answering = slot.host !== null;
  const chatgpt = useChatGptPlan(id, agent);
  const pickers = (
    <ComposerControls
      session={id}
      parallel={parallel}
      compact={compact}
      agents={agents}
      agent={agent}
      config={config}
      chatgpt={chatgpt}
      onAgent={onAgent}
      onOption={onOption}
      onProviders={addProvider}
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
    if (chip.kind === "secret") onRemoveSecret(chip);
  };
  /** The field, while it still holds the quote a chip was drawn from: a draft that changed since has none there. */
  const fieldWith = (quote: QuoteBlock) => {
    const field = textareaRef.current;
    return field && field.value.slice(quote.start, quote.end) === quote.markdown ? field : null;
  };
  const removeCitation = (quote: QuoteBlock) => {
    const field = fieldWith(quote);
    if (!field) return;
    const next = removeQuote(field.value, quote);
    applyEdit(field, { text: next.text, start: next.caret, end: next.caret });
  };
  const commentCitation = (quote: CitedQuote, rect: DOMRect) => {
    const place = commentPlace(text, quote);
    onComment({ quote, was: place.text.slice(place.start, place.end), rect });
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
      {comment && (
        <CitationComment
          key={`${comment.quote.start} ${comment.quote.markdown}`}
          comment={comment}
          onEnd={onCommentEnd}
        />
      )}
      <PromptInputAttachments />
      <FilePreviews />
      <PromptInputBody hidden={collapsed}>
        <TerminalContextInlineChip text={text} remove={removeCitation} />
        <CitationsRow
          text={text}
          sourceOf={citations.sourceOf}
          canOpen={canOpenCitation}
          onOpen={onOpenCitation}
          onComment={commentCitation}
          onRemove={removeCitation}
        />
        <ChipsRow text={text} known={known} onOpen={onOpenMention} onSecret={onChangeSecret} onRemove={removeChip} />
        <ComposerField
          served={served}
          rich={rich}
          known={known}
          placeholder={placeholder}
          shortcut={shortcut}
          mac={mac}
          working={busy}
          pristine={pristine}
          queued={queued}
          pastes={pastes}
          editing={editing}
          request={request}
          suggestion={suggestion}
          onSuggestion={onSuggestion}
          history={history}
          onBackground={onBackground}
          onSend={onSend}
          onSteerQueued={onSteerQueued}
          onEditQueued={onEditQueued}
          onStash={onStash}
          onStop={onStop}
          report={report}
          vim={vim}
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
      <PromptInputFooter hidden={collapsed}>
        <PromptInputTools>
          <ComposerAddMenu sessionId={id} remote={remote}>
            {onAddSecret && <MenuItem onSelect={onAddSecret}>{t("Add secret")}</MenuItem>}
            {mentionableAttachments(files).map((file) => (
              <MenuItem
                key={file.id}
                onSelect={() => {
                  const field = textareaRef.current;
                  if (!field) return;
                  const prefix =
                    field.selectionStart && !/\s$/.test(field.value.slice(0, field.selectionStart)) ? " " : "";
                  insertText(
                    field,
                    prefix + "@" + attachmentMention(file.name) + " ",
                    field.selectionStart,
                    field.selectionEnd,
                  );
                }}
              >
                {t("Mention {file}", { file: file.name })}
              </MenuItem>
            ))}
          </ComposerAddMenu>
        </PromptInputTools>
        <PromptInputActions>
          {working && served && <MidTurn id={id} report={report} />}
          {missingAgent && providers && (
            <button className="provider-settings press" type="button" onClick={providers}>
              <ToolbarGlyph name="circle-alert" className="size-4" />
              {t("Open provider settings")}
            </button>
          )}
          <div className="composer-send-group">
            {!answering && <DictationControls ref={dictation} acceptsAudio={acceptsAudio} rack={rack} />}
            {!collapsed && primary}
          </div>
        </PromptInputActions>
      </PromptInputFooter>
      {tray &&
        createPortal(
          <span
            hidden={collapsed}
            className="contents"
            onClick={answerFocus}
            onKeyDown={(event) => {
              if (event.key === "Escape" || event.key === "Enter" || event.key === " ") answerFocus();
            }}
          >
            {pickers}
            {usage && usage.size > 0 && (
              <PromptInputContextUsage used={usage.used} limit={usage.size} cost={cost ?? undefined} />
            )}
          </span>,
          tray,
        )}
      {/* Moved, not drawn twice: the recording has one owner. It belongs to one placement, so the next question's field
          never gets its words. */}
      {slot.host &&
        createPortal(<DictationControls key={slot.placement} ref={dictation} target={slot.field} />, slot.host)}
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

// A slash command is a private control, even when a model is streaming. Do not put
// it into the prompt queue or turn it into steering text for the model.
function CommandInput({
  stopSession,
  sending,
  commands,
  run,
  wait,
  report,
  working,
  occupied,
  busy,
  queued,
}: {
  stopSession?: () => Promise<void>;
  sending: boolean;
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
  const t = useTranslation();
  const prompt = usePromptInput();
  const handling = useRef(false);
  const [exitHint, setExitHint] = useState(false);
  // Ctrl+R is the CLI's key for `/history`. Only a server that offers the command has it.
  const searchable = commands.some((command) => command.name === "history");
  const latest = useRef({
    commands,
    prompt,
    run,
    wait,
    report,
    working,
    occupied,
    busy,
    queued,
    searchable,
    stopSession,
    sending,
  });
  latest.current = {
    commands,
    prompt,
    run,
    wait,
    report,
    working,
    occupied,
    busy,
    queued,
    searchable,
    stopSession,
    sending,
  };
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
    let armedUntil = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const disarm = () => {
      clearTimeout(timer);
      armedUntil = 0;
      setExitHint(false);
    };
    const deliver = (event: Event) => {
      const { commands, prompt, working, occupied, busy, run, wait, report, queued, searchable, stopSession, sending } =
        latest.current;
      // The form's dictation handler gets first refusal. Preserve native copy for selections.
      if (
        event instanceof KeyboardEvent &&
        !event.defaultPrevented &&
        !event.isComposing &&
        event.keyCode !== 229 &&
        !prompt.disabled &&
        !field.readOnly &&
        (matchesKeyboardEvent(event, "Control+C") || matchesKeyboardEvent(event, "Control+D"))
      ) {
        const copy = matchesKeyboardEvent(event, "Control+C");
        if (copy && (field.selectionStart !== field.selectionEnd || getSelection()?.toString())) {
          disarm();
          return;
        }
        event.preventDefault();
        event.stopPropagation();
        if (event.repeat) return;
        if (field.value) {
          disarm();
          if (copy) prompt.setText("");
          return;
        }
        if (!stopSession || prompt.files.length || handling.current || busy || sending) {
          disarm();
          return;
        }
        if (queued) {
          disarm();
          report(msg("Send or remove queued messages before closing the thread."));
          return;
        }
        if (copy && performance.now() >= armedUntil) {
          armedUntil = performance.now() + 1500;
          setExitHint(true);
          clearTimeout(timer);
          timer = setTimeout(disarm, 1500);
          return;
        }
        disarm();
        handling.current = true;
        void stopSession()
          .catch(report)
          .finally(() => {
            handling.current = false;
          });
        return;
      }
      if (event instanceof KeyboardEvent && event.key !== "Control") disarm();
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
        // The focus can come back here while Enter is still held from the answer to a request.
        if (event.isComposing || event.repeat || event.key !== "Enter" || event.shiftKey || event.altKey) return;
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
        report(msg("There are messages still queued in this window. Send or remove them before detaching."));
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
    field.addEventListener("blur", disarm);
    field.addEventListener("keydown", deliver, true);
    form.addEventListener("submit", deliver, true);
    return () => {
      clearTimeout(timer);
      field.removeEventListener("blur", disarm);
      field.removeEventListener("keydown", deliver, true);
      form.removeEventListener("submit", deliver, true);
    };
  }, [prompt.textareaRef]);
  // Text ends the hint here. A state set in a native `input` listener has React draw before its own `onChange`, over the
  // text that has just come in.
  return exitHint && !prompt.text ? (
    <p role="status" className="text-sm text-secondary">
      {t("Press Ctrl+C again to exit")}
    </p>
  ) : null;
}
