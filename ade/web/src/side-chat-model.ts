// The rules of forks and side chats that need no window: where one opens, what `/btw` and `/side` ask, what a fork
// keeps, how a side chat is named in its source's next message. T3 Code's `sideThread.ts` and `useSideChat.ts`, and
// 0.1.138's `side_question`; `ade/host/src/branches.rs` decides everything that is written.
import type { Command } from "./ipc";
import type { BranchKind, Related, Relations } from "./side-chat-bindings";

/** Where a click opens a subagent, a side chat or a fork: T3 Code's `SideThreadOpenTarget`. */
export type SideThreadOpenTarget = "panel" | "main";
export const SIDE_THREAD_OPEN_TARGETS: readonly SideThreadOpenTarget[] = ["panel", "main"];
export const DEFAULT_SIDE_THREAD_OPEN_TARGET: SideThreadOpenTarget = "panel";

/** A plain click, or one that asks for the other place: Cmd or Ctrl with the click, or the middle button. */
export type OpenIntent = "primary" | "alternate";

/** T3 Code's `resolveSideThreadOpenTarget`: without a side panel everything opens in the main view. */
export function resolveOpenTarget({
  preference,
  intent,
  panelAvailable,
}: {
  preference: SideThreadOpenTarget;
  intent: OpenIntent;
  panelAvailable: boolean;
}): SideThreadOpenTarget {
  if (!panelAvailable) return "main";
  if (intent === "primary") return preference;
  return preference === "panel" ? "main" : "panel";
}

/** T3 Code's `sideThreadOpenIntentOf`: the middle button, or the platform's modifier for "open elsewhere". */
export function openIntentOf(
  event: { button?: number; metaKey?: boolean; ctrlKey?: boolean } | undefined,
  mac: boolean,
): OpenIntent {
  if (!event) return "primary";
  return event.button === 1 || (mac ? event.metaKey === true : event.ctrlKey === true) ? "alternate" : "primary";
}

/**
 * The question of a `/btw` or `/side` prompt, as 0.1.138 reads it: the command is the
 * whole first word. Empty for the bare command, which opens a side chat without asking; null for any other text.
 */
export function sideQuestion(text: string): string | null {
  const found = /^\/(?:btw|side)(?:\s+([\s\S]*))?$/u.exec(text);
  return found ? (found[1] ?? "").trim() : null;
}

/** Which of the two a prompt used, so a session server's `/btw` can stay with the server. */
export function sideCommand(text: string): "btw" | "side" | null {
  if (sideQuestion(text) === null) return null;
  return text.startsWith("/btw") ? "btw" : "side";
}

const BRANCH_COMMANDS: Command[] = [
  {
    name: "btw",
    description: "Ask in a side chat, in place of the agent's own /btw",
    hint: "question",
    wait_for_turn: false,
  },
  {
    name: "side",
    description: "Ask in a side chat while this thread keeps working",
    hint: "question",
    wait_for_turn: false,
  },
  { name: "fork", description: "Fork this thread from its last reply", hint: "", wait_for_turn: true },
];

/** The `/` menu of a thread that can branch: the window's own commands replace the agent's of the same name. */
export function branchMenu(commands: readonly Command[], served: boolean): Command[] {
  // A session server answers /btw itself, see `sideAsk`.
  const own = BRANCH_COMMANDS.filter(({ name }) => !served || name !== "btw");
  return [...commands.filter((command) => !own.some(({ name }) => name === command.name)), ...own];
}

/** T3 Code's limit for a quote, `ASSISTANT_CITATION_MAX_TEXT_LENGTH`. */
export const QUOTE_MAX = 8_000;

/**
 * The draft "Ask in side chat" opens with: the selection as a Markdown quote and a blank line to write under. A
 * selection of whitespace is no quote. `quote` is the text, or a citation that already carries its `> ` lines.
 */
export function quoteDraft(quote: string | { markdown: string } | undefined): string | null {
  if (quote === undefined) return null;
  const markdown =
    typeof quote === "string"
      ? quote.trim()
        ? quote
            .trim()
            .split("\n")
            .map((line) => (line ? `> ${line}` : ">"))
            .join("\n")
        : ""
      : quote.markdown;
  return markdown.trim() ? `${markdown.trimEnd()}\n\n` : null;
}

type PromptRow = { kind: string; id: number; text?: string };

/** The rows that are prompts of the session's own history. Rows kept above a `/clear` have negative ids. */
function prompts(rows: readonly PromptRow[]) {
  return rows.filter((row) => row.kind === "user" && row.id >= 0);
}

/** Whether the session shows a prompt: before the first, there is nothing to fork and no side chat to open. */
export function hasPrompt(rows: readonly PromptRow[]) {
  return prompts(rows).length > 0;
}

/** The last prompt a fork of `turns` prompts keeps, as the page shows it: what the store checks the position by. */
export function expectedPrompt(rows: readonly PromptRow[], turns: number): string | null {
  if (!Number.isInteger(turns) || turns < 1) return null;
  return prompts(rows)[turns - 1]?.text ?? null;
}

/** How many prompts a fork from the last reply keeps: 0 before the first reply. */
export function turnsToLastReply(rows: readonly PromptRow[]) {
  const reply = rows.findLastIndex((row) => row.kind === "text" && row.id >= 0);
  return prompts(rows.slice(0, reply + 1)).length;
}

/** `u32::MAX`: a fork of the whole conversation, from the sidebar, with no position to check. */
export const WHOLE = 4_294_967_295;

/** A session id the store accepts: letters, digits, `-` and `_`, at most 64. */
export function newBranchId(random: () => string = () => crypto.randomUUID()) {
  return `b-${random()
    .replace(/[^A-Za-z0-9_-]/gu, "")
    .slice(0, 48)}`;
}

/** How a prompt names another session; the thread view draws it as a chip and `mention_blocks` attaches it. */
export const MENTION = "ade://session/";

/** `draft` with the session named once, on a line of its own after what is written, ready to type after. */
export function withMention(draft: string, link: string): string {
  if (draft.split(/\s+/u).includes(link)) return draft;
  const before = draft.trimEnd();
  return before ? `${before}\n${link} ` : `${link} `;
}

export const SIDE_CHAT_TITLE = "Side chat";

/** What to call a session in a list or a link when it has no title yet. */
export function titleOf(related: Pick<Related, "title" | "kind" | "missing">, source = false) {
  if (related.title.trim()) return related.title.trim();
  if (related.missing) return "Deleted session";
  if (source) return "Untitled";
  return related.kind === "side" ? SIDE_CHAT_TITLE : "Fork";
}

/** The side chats a session's `@` menu offers: each that has a message of its own, by its title. */
export function mentionChoices(relations: Relations | undefined) {
  return (relations?.side_chats ?? [])
    .filter((side) => side.prompted && !side.archived)
    .map((side) => ({ id: side.id, label: titleOf(side), insert: `${MENTION}${side.id} ` }));
}

/** A side chat shows beside its source and in its details, not among the sessions of the sidebar. */
export function isListed(session: { side?: boolean; forked_from?: string }) {
  return !(session.side === true && !!session.forked_from);
}

/** The words of the feature, as T3 Code 0.1.18 shows them. */
export const TEXT = {
  fork: "Fork from this response",
  forkSummary: "Fork from this response with a summary",
  forkThread: "Fork thread",
  askInSideChat: "Ask in side chat",
  sideChat: "Side chat",
  contextFrom: "Context from",
  forkedFrom: "Forked from",
  sideChats: "Side chats",
  forks: "Forks",
  addToChat: "Add to chat",
  addToChatHint: "Adds this side chat to the main thread's next message.",
  addToChatEarly: "Available after the first message.",
  deleteSideChat: "Delete side chat",
  closeSideChat: "Close side chat",
  openInMain: "Open in main view",
  deleted: "This side chat was deleted.",
  startFailed: "Could not start a side chat.",
  sendFailed: "Could not send the side chat message.",
  modeFailed: "Could not set the side chat's permission mode.",
  deleteFailed: "Could not delete the side chat",
  forkFailed: "Could not fork the thread.",
  nothingToFork: "There is no reply to fork from yet.",
  earlierLoading: "Earlier messages are still loading.",
  forkAlone: "/fork takes no attachments. Remove them and send it again.",
  deleteDescription: "This permanently clears its conversation history.",
} as const;

export const deleteTitle = (title: string) => `Delete side chat "${title}"?`;

/** What a made fork or side chat tells the user, when it has something to say. */
export function branchNotice(kind: BranchKind, note: string, left: readonly string[] = []) {
  const parts = [note.trim()];
  if (left.length > 0)
    parts.push(
      `${kind === "side" ? "The side chat" : "The fork"} kept its own ${left.join(", ")}: the agent did not offer the original's.`,
    );
  return parts.filter(Boolean).join(" ");
}

/** Settings → Chat: T3 Code's "Subagents and side chats" row. */
export const OPEN_TARGET = {
  id: "side-thread-open-target",
  title: "Open subagents and side chats in",
  options: [
    { value: "panel", label: "Side panel" },
    { value: "main", label: "Main view" },
  ] as { value: SideThreadOpenTarget; label: string }[],
  reset: "Reset where subagents and side chats open to default",
  description(target: SideThreadOpenTarget, mac: boolean) {
    const other = target === "panel" ? "main view" : "side panel";
    return `Where a click opens a subagent, a side chat, or a thread on a linked environment. ${mac ? "⌘" : "Ctrl"}-click or middle-click opens it in the ${other} instead.`;
  },
} as const;
