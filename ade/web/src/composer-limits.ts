// The limits of one message, after T3 Code at 3f4e5a2: `PROVIDER_SEND_TURN_MAX_INPUT_CHARS`,
// `PROVIDER_SEND_TURN_MAX_ATTACHMENTS`, `composerSubmission.ts` and `packages/client-runtime/src/textPaste.ts`.
import { msg, translate } from "./internationalization";
import { ATTACHMENT_LIMITS } from "./media";

export const MAX_PROMPT_CHARS = 120_000;
/** The files of one message, by the same rule as every other way a file joins it (`media.ts`). */
export const MAX_ATTACHMENTS = ATTACHMENT_LIMITS.files;
/** A paste this large, in characters or in UTF-8 bytes, is attached as a file instead of filling the field. */
export const PASTE_ATTACHMENT_BYTES = 32 * 1024;

/** Why the prompt cannot be sent as long as it is, or null. Counted as it is sent: without the space around it. */
export function lengthProblem(text: string): string | null {
  const excess = text.trim().length - MAX_PROMPT_CHARS;
  if (excess <= 0) return null;
  const limit = MAX_PROMPT_CHARS.toLocaleString("en-US");
  return excess === 1
    ? translate("Prompt is 1 character over the {limit}-character limit. Shorten or split it before sending.", {
        limit,
      })
    : translate("Prompt is {count} characters over the {limit}-character limit. Shorten or split it before sending.", {
        count: excess.toLocaleString("en-US"),
        limit,
      });
}

export const PASTE_REJECTED = {
  title: msg("Pasted text is too large for this message"),
  description: msg("Remove some text or an attachment, then paste again."),
};

/**
 * Where pasted text goes: into the field, into a text attachment (32 KiB or more, or a paste that would push the
 * prompt over its limit), or nowhere when it would not fit either way. `inline` is Paste as Text, which never attaches.
 */
export function pasteDisposition(input: {
  text: string;
  /** The field's text before the paste, and the selection the paste replaces. */
  valueLength: number;
  selection: { start: number; end: number };
  /** The files the message already holds. */
  attachments: number;
  inline?: boolean;
}): "inline" | "attachment" | "reject" {
  if (input.inline || input.text.length === 0) return "inline";
  const start = Math.max(0, Math.min(input.valueLength, input.selection.start));
  const end = Math.max(start, Math.min(input.valueLength, input.selection.end));
  const overLimit = input.valueLength - (end - start) + input.text.length > MAX_PROMPT_CHARS;
  const bytes = new TextEncoder().encode(input.text).byteLength;
  const large = input.text.length >= PASTE_ATTACHMENT_BYTES || bytes >= PASTE_ATTACHMENT_BYTES;
  if (!overLimit && !large) return "inline";
  // Larger than a file of a message may be: it fits neither as text nor as an attachment.
  if (bytes > ATTACHMENT_LIMITS.other) return "reject";
  if (input.attachments < MAX_ATTACHMENTS) return "attachment";
  return overLimit ? "reject" : "inline";
}

/** `pasted-text.txt`, then `pasted-text-2.txt`: a name no file of the message has yet. */
export function pastedFileName(existing: readonly string[]) {
  const names = new Set(existing.map((name) => name.toLowerCase()));
  if (!names.has("pasted-text.txt")) return "pasted-text.txt";
  for (let sequence = 2; ; sequence++) {
    const candidate = `pasted-text-${sequence}.txt`;
    if (!names.has(candidate)) return candidate;
  }
}
