// What the word under the caret asks for, after T3 Code's `packages/shared/src/composerTrigger.ts` at 3f4e5a2:
// `/` commands, `$` skills, `:` a skill's text, `@` files and other context, `#` pull requests.

export type TriggerKind = "command" | "skill" | "expand" | "mention" | "pull-request";

export type ComposerTrigger = {
  kind: TriggerKind;
  /** What was typed after the trigger character. */
  query: string;
  /** The token in the text, trigger character included: what a pick replaces. */
  start: number;
  end: number;
  /** Whether only white space comes before the token: commands of the agent run only from there. */
  atStart: boolean;
};

// `$5`, `$10k`, `$5-10`, `$20/month`, `$1,000+`, with the punctuation that ends a sentence: money, not a skill.
const MONEY = /^\d[\d.,]*[kKmMbB]?(?:[-–]\d[\d.,]*[kKmMbB]?)?(?:\/\p{L}+)?\+?[.,;:!?)\]]*$/u;
// `@table.tsx:266-271`, `@terminal-1:12`: lines of something already named, not a search.
const LINE_REFERENCE = /:\d+(?:-\d+)?$/u;
const PULL_REQUEST_QUERY = /^(?:[\p{L}\p{N}][\p{L}\p{M}\p{N}_-]*)?$/u;
const EXPAND = /^:(?=[\p{L}\p{N}_-]|$)(\S*)$/u;

/** The trigger the caret is in, or null. The token runs from the last white space to the caret. */
export function detectTrigger(text: string, caret: number): ComposerTrigger | null {
  const before = text.slice(0, Math.max(0, Math.min(caret, text.length)));
  const tokenStart = before.search(/\S+$/u);
  if (tokenStart < 0) return null;
  const token = before.slice(tokenStart);
  const atStart = before.slice(0, tokenStart).trim() === "";
  const found = (kind: TriggerKind, start: number, query: string): ComposerTrigger => ({
    kind,
    query,
    start,
    end: before.length,
    atStart: kind === "command" ? atStart : before.slice(0, start).trim() === "",
  });

  if (token.startsWith("/")) {
    if (before.startsWith("!")) return null;
    const query = token.slice(1);
    // A second slash or a backslash makes it a path.
    return /[/\\]/u.test(query) ? null : found("command", tokenStart, query);
  }
  if (token.startsWith("$")) {
    const query = token.slice(1);
    return MONEY.test(query) ? null : found("skill", tokenStart, query);
  }
  if (token.startsWith("@")) {
    const query = token.slice(1);
    if (!query.startsWith("thread:") && LINE_REFERENCE.test(query)) return null;
    return found("mention", tokenStart, query);
  }
  const expand = EXPAND.exec(token);
  if (expand) return found("expand", tokenStart, expand[1]!);
  // `#12`, and `(#12` in a sentence.
  const hash = /^[([{]?#/u.exec(token);
  if (hash) {
    const query = token.slice(hash[0].length);
    return PULL_REQUEST_QUERY.test(query) ? found("pull-request", tokenStart + hash[0].length - 1, query) : null;
  }
  return null;
}

/**
 * `text` with `replacement` over the trigger's token, and where the caret goes. A replacement that ends in a space
 * takes the place of one space after the token, so picking in the middle of a sentence does not leave two.
 */
export function replaceTrigger(text: string, trigger: { start: number; end: number }, replacement: string) {
  const before = text.slice(0, trigger.start);
  let after = text.slice(trigger.end);
  if (replacement.endsWith(" ") && after.startsWith(" ")) after = after.slice(1);
  return { text: before + replacement + after, caret: before.length + replacement.length };
}

// A slash skill is executable only at the beginning. Keep the arguments and any text after the caret.
export function insertSkillCommand(text: string, trigger: ComposerTrigger, command: string) {
  const before = text.slice(0, trigger.start).trimEnd();
  const after = text.slice(trigger.end);
  return { text: command + before + after, caret: command.length + before.length };
}
