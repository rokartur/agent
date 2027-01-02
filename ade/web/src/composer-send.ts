// What a key in the composer sends, after T3 Code at 3f4e5a2: `settings.ts` (`sendShortcut`, `followUpBehavior`),
// `composerSubmission.ts`, `composerShortcuts.ts` and the composer's rows of `packages/shared/src/keybindings.ts`.
import { msg } from "./internationalization";

export type SendShortcut = "enter" | "mod-enter-multiline" | "mod-enter";
export type FollowUp = "steer" | "queue";
/** Whose queue or turn takes a follow-up. */
export type FollowUpPlace = "server" | "window";

/** The send key in effect: the setting, or what `Settings.enter_sends` says for a window that has no such setting. */
export function sendShortcutOf(setting: SendShortcut | undefined, enterSends: boolean): SendShortcut {
  return setting ?? (enterSends ? "enter" : "mod-enter");
}

/** Whether Enter alone writes a new line, so sending takes the modifier. */
export function requiresModifier(shortcut: SendShortcut, prompt: string) {
  return shortcut === "mod-enter" || (shortcut === "mod-enter-multiline" && prompt.includes("\n"));
}

type Key = {
  key: string;
  code?: string;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  ctrlKey: boolean;
  isComposing?: boolean;
  keyCode?: number;
  repeat?: boolean;
};

/**
 * What Enter does with these modifiers:
 * - `send`: the prompt goes, or follows up on the running turn in the configured way;
 * - `alternate`: the other follow-up (queue instead of steer, or the reverse);
 * - `background`: sent from a new session, which stays in the background while another draft opens;
 * - `new`: sent, then a new session opens; `next`: sent, then the next session of the list opens;
 * - `steer-queued`: the oldest queued message goes now;
 * - `now`: the draft and everything that waits go into the running turn at once, the CLI's Ctrl+Enter;
 * - `newline`: a line break; `swallow`: nothing, for a held sending chord;
 * - null: not the composer's key, the field does what it does.
 */
export type EnterIntent =
  | "send"
  | "alternate"
  | "background"
  | "new"
  | "next"
  | "steer-queued"
  | "now"
  | "newline"
  | "swallow"
  | null;

export function enterIntent(
  key: Key,
  state: {
    shortcut: SendShortcut;
    prompt: string;
    /** A turn is running. */
    working: boolean;
    /** The session has no history yet: T3 Code's draft thread. */
    pristine: boolean;
    /** A touch keyboard, whose Enter is its only way to a new line. */
    coarse: boolean;
    mac: boolean;
    /** Messages waiting in the window's queue. */
    queued: number;
    /** A served session's turn runs and asks nothing: messages can be sent into it at once. */
    live?: boolean;
  },
): EnterIntent {
  if (key.isComposing || key.keyCode === 229) return null;
  if (key.ctrlKey && !key.metaKey && !key.altKey && !key.shiftKey && key.key.toLowerCase() === "j") return "newline";
  if (key.key !== "Enter") return null;
  const intent = pressed(key, state);
  const sends = intent !== null && intent !== "newline";
  return sends && key.repeat ? "swallow" : intent;
}

function pressed(key: Key, state: Parameters<typeof enterIntent>[1]): EnterIntent {
  const mod = state.mac ? key.metaKey : key.ctrlKey;
  // On macOS ctrl is a key of its own: thread.steerQueuedMessage. With nothing queued it sends as mod does, as before.
  const macCtrl = state.mac && key.ctrlKey && !key.metaKey;
  const empty = state.prompt.trim() === "";
  if (!mod && !macCtrl) {
    if (key.altKey) return key.shiftKey ? null : state.working ? "alternate" : "newline";
    if (key.shiftKey) return "newline";
    return requiresModifier(state.shortcut, state.prompt) || state.coarse ? "newline" : "send";
  }
  if (macCtrl && !key.altKey && !key.shiftKey && state.live) return "now";
  if (macCtrl && !key.altKey && !key.shiftKey && state.queued > 0) return "steer-queued";
  // Off macOS ctrl+Enter is the composer's own chord, so it sends the queued message only from an empty composer.
  if (!state.mac && !key.altKey && !key.shiftKey && state.queued > 0 && empty) return "steer-queued";
  if (key.altKey) return key.shiftKey ? null : state.pristine ? "background" : "new";

  const needs = requiresModifier(state.shortcut, state.prompt);
  const other: EnterIntent = state.pristine ? "background" : state.working ? "alternate" : "next";
  if (key.shiftKey) {
    // mod+shift+Enter: thread.steerQueuedMessage, and the home of the other actions when mod+Enter itself sends.
    if (state.queued > 0 && (!needs || empty)) return "steer-queued";
    return needs ? other : null;
  }
  return needs ? "send" : other;
}

/**
 * How a message sent during a turn follows up. A served session steers and queues on its server. Every other adapter
 * has no way into a running turn, so the message waits in the window's queue; so does one with attachments, whose
 * files are in this window.
 */
export function followUp(input: { setting: FollowUp; alternate: boolean; served: boolean; files: number }): {
  action: FollowUp;
  where: FollowUpPlace;
  notice: string | null;
} {
  const wanted: FollowUp = input.alternate ? (input.setting === "steer" ? "queue" : "steer") : input.setting;
  if (input.served && input.files === 0) return { action: wanted, where: "server", notice: null };
  if (wanted === "queue") return { action: "queue", where: "window", notice: null };
  return {
    action: "queue",
    where: "window",
    notice: input.served
      ? msg("Attachments cannot join a running turn. The message was queued.")
      : msg("This agent cannot be steered during a turn. The message was queued."),
  };
}

/** The server ran nothing because a turn holds the thread, in the words of `BUSY` in the CLI. Older servers say the same. */
export const isBusyRefusal = (error: unknown) =>
  (error instanceof Error ? error.message : String(error)) ===
  "The session is busy. Wait for the turn to finish, steer it or queue your message.";

/**
 * Where a message goes that the session's server refused before anything read it: the server's queue behind a message
 * that waits there, or the window's queue when the turn ended while the message was on its way or a command runs
 * instead of one. Null for every other error: the message may have arrived, so it is never sent again by itself.
 */
export function afterRefusal(
  reason: string,
  action: FollowUp | "follow_up" | "alternate_follow_up",
): FollowUpPlace | null {
  if (reason === "The turn already ended. Send the message as a new prompt.") return "window";
  if (reason === "A command is running, not a turn. Send the message when it ends.") return "window";
  const steers = action === "steer" || action === "follow_up";
  return steers && reason === "A message is already waiting. Queue this one to keep them in order." ? "server" : null;
}

/**
 * Sends a follow-up to the session's server. One that the server takes calls `taken`, which opens the next session if
 * the key asked for that. One that waits in the window's queue calls `wait` alone: this window still has to send it.
 */
export async function sendFollowUp(
  action: FollowUp | "follow_up" | "alternate_follow_up",
  to: {
    server: (action: FollowUp | "follow_up" | "alternate_follow_up") => Promise<unknown>;
    wait: () => void;
    taken: () => void;
  },
) {
  try {
    await to.server(action);
  } catch (error) {
    const next = afterRefusal(error instanceof Error ? error.message : String(error), action);
    if (!next) throw error;
    if (next === "window") return to.wait();
    await to.server("queue");
  }
  to.taken();
}

/** The name of an agent that takes a message into its running turn without a server of its own; null for any other. */
export function steeredAgent(command: readonly string[]) {
  if (command[0] === "ade-grok") return "Grok";
  if (command[0] === "opencode") return "OpenCode";
  if (command[0] === "kiro-cli") return "Kiro";
  if (command.includes("--headless")) return "Copilot";
  return command.some((arg) => /(?:^|[\\/])claude-(?:agent|code)-acp(?:\.exe)?$/i.test(arg)) ? "Claude" : null;
}

export type PrimaryKind = "unavailable" | "retry" | "update" | "stop" | "resume" | "run" | "steer" | "queue" | "send";

/**
 * What the round button of the composer does, and its name, after T3 Code's `ComposerPrimaryActions.tsx`: Stop for an
 * empty composer during a turn, Resume for one whose queue is held, and for a message the way it would go now.
 */
export function primaryAction(state: {
  /** Why the project cannot take a prompt yet. */
  cloneReason: string | null;
  missingAgent: boolean;
  /** The draft is a command (`/name`). */
  command: boolean;
  served: boolean;
  /** There is text or a file to send. */
  content: boolean;
  files: number;
  /** A queued message is open in the composer. */
  editing: boolean;
  /** A turn runs, or a message is on its way. */
  working: boolean;
  paused: boolean;
  queued: number;
  followUp: FollowUp;
}): { kind: PrimaryKind; label: string } {
  if (state.cloneReason) return { kind: "unavailable", label: state.cloneReason };
  const runs = state.served && state.command && state.files === 0;
  // A command of the window needs no agent.
  if (state.missingAgent && !state.command) return { kind: "retry", label: msg("Retry connecting to Agent") };
  if (state.editing) return { kind: "update", label: msg("Update queued message") };
  if (!state.content) {
    if (state.working) return { kind: "stop", label: msg("Stop") };
    if (state.paused && state.queued > 0) return { kind: "resume", label: msg("Resume thread") };
    return { kind: "send", label: msg("Send message") };
  }
  if (runs) return { kind: "run", label: msg("Run command") };
  if (state.working) {
    const plan = followUp({ setting: state.followUp, alternate: false, served: state.served, files: state.files });
    return plan.where === "server" && plan.action === "steer"
      ? { kind: "steer", label: msg("Steer message") }
      : { kind: "queue", label: msg("Queue message") };
  }
  return { kind: "send", label: msg("Send message") };
}

/**
 * Whether a send was refused because a file that went with the message is gone: the app's `validate_attachments`
 * ("An attachment is missing or outside Agent storage…") and a private draft's uploads ("…is no longer…").
 */
export function isLostAttachment(error: unknown) {
  const message = String(error);
  return /attachment/iu.test(message) && /missing|no longer|not found|outside/iu.test(message);
}

const plain = (key: Key) => !key.isComposing && key.keyCode !== 229 && !key.repeat;

/** thread.editQueuedMessage: alt+ArrowUp opens the last queued message in the composer. */
export function isEditQueuedKey(key: Key) {
  return key.key === "ArrowUp" && key.altKey && !key.shiftKey && !key.metaKey && !key.ctrlKey && plain(key);
}

/** composer.stash: mod+S and the CLI's Ctrl+S, by the physical key where the layout types another letter. */
export function isStashKey(key: Key, mac: boolean) {
  const letter = /^[a-z]$/iu.test(key.key) ? key.key.toLowerCase() === "s" : key.code === "KeyS";
  const mod = mac ? key.metaKey !== key.ctrlKey : key.ctrlKey && !key.metaKey;
  return letter && mod && !key.altKey && !key.shiftKey && plain(key);
}
