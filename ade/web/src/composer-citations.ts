// A reply quoted in the draft, after T3 Code's citations at 3f4e5a2 (`AssistantCitationChip.tsx`,
// `packages/shared/src/assistantCitations.ts`, `lib/assistantTextSelection.ts`) in the form ADE's side chats already
// use (`quoteDraft` of `side-chat-model.ts`): the quote is a Markdown block quote. It is plain text the agent reads,
// so the draft, the stash, the queue and a copy and paste all keep it, and it counts toward the length of the
// message. The window remembers where a quote came from and draws it as a chip that leads back there; the comment on
// a quote is what is typed under it.
import { fences, linesOf } from "./composer-tokens";

/** Where a quote was taken from: the `Citation` of `transcript-model.ts` without its text. */
export type QuoteSource = {
  session: string;
  /** The id of the quoted row, for the thread's `reveal`. */
  row: number;
  /** The prompts up to and including the quoted turn. */
  turns: number;
  /** The quote is how a response starts, and the message replies to that response. */
  reply?: boolean;
};

/** A quote of the draft: its lines, from the first `>` to the end of the last one. */
export type QuoteBlock = { start: number; end: number; markdown: string };

/** A comment being written: on which quote, what it said when its panel opened, and where the panel opens. */
export type OpenComment = {
  quote: QuoteBlock;
  /** Null under a quote that was just made. */
  was: string | null;
  rect: DOMRect;
  /** The cited text in the thread, marked while the panel is open. */
  cited?: Range;
};

/** A quote the window knows the source of: what its chip shows. */
export type CitedQuote = QuoteBlock & {
  source: QuoteSource;
  label: string;
  /** Something is typed under the quote. */
  commented: boolean;
};

/** As much as the thread lets a selection cite (`CITATION_MAX` of `transcript-model.ts`), as in T3 Code. */
export const CITATION_MAX_CHARS = 8_000;
/** T3 Code's `assistantCitationLabel`: a chip shows this much of a quote. */
export const CITATION_LABEL_CHARS = 64;
/** T3 Code's `RESPONSE_OPENING_LENGTH`: how much of a response a reply carries, enough to recognise it. */
export const REPLY_OPENING_CHARS = 300;
/** A draft longer than this shows no chips, as it shows no styles. */
const QUOTES_LIMIT = 20_000;

const splitsPair = (text: string, at: number) => {
  const before = text.charCodeAt(at - 1);
  const after = text.charCodeAt(at);
  return before >= 0xd800 && before <= 0xdbff && after >= 0xdc00 && after <= 0xdfff;
};

/** The first `max` characters of `text`, never half of one, with `…` when something was cut. */
function cut(text: string, max: number) {
  if (text.length <= max) return text;
  return `${text.slice(0, splitsPair(text, max) ? max - 1 : max).trimEnd()}…`;
}

/** `text` as block-quote lines, as `citationOf` of `transcript-model.ts` writes a citation's `markdown`. */
export function quoteMarkdown(text: string) {
  return text
    .split("\n")
    .map((line) => (line ? `> ${line}` : ">"))
    .join("\n");
}

/** The text a quote's lines quote. */
export function textOfQuote(markdown: string) {
  return markdown
    .split("\n")
    .map((line) => line.replace(/^> ?/u, ""))
    .join("\n");
}

/** What a chip says of a quote: its text on one line, cut at 64 characters. */
export function citationLabel(text: string) {
  return cut(text.trim().replace(/\s+/gu, " "), CITATION_LABEL_CHARS);
}

/** How a response starts: what a reply to it quotes. */
export function replyOpening(text: string) {
  return cut(text.trim(), REPLY_OPENING_CHARS);
}

/**
 * The draft with the quote in it as a block of its own, and where the caret goes: under the quote, where its comment
 * is typed. A citation goes where the caret is; a reply's quote goes before the whole draft, the caret after it.
 */
export function insertQuote(draft: string, caret: number, markdown: string, where: "caret" | "start" = "caret") {
  if (where === "start") {
    const text = `${markdown}\n\n${draft.replace(/^\n+/u, "")}`;
    return { text, caret: text.length };
  }
  const at = Math.max(0, Math.min(draft.length, caret));
  const before = draft.slice(0, at).replace(/[ \t]*\n*$/u, "");
  const after = draft.slice(at).replace(/^\n+/u, "");
  const head = `${before ? `${before}\n\n` : ""}${markdown}\n\n`;
  return { text: head + after, caret: head.length };
}

/** Every block quote of the text. Lines of a code block are code. */
export function quoteBlocks(text: string): QuoteBlock[] {
  const code = fences(text);
  const blocks: QuoteBlock[] = [];
  // The quote being read: where it starts and where its last line ends. `start` is -1 outside a quote.
  let start = -1;
  let end = -1;
  const close = () => {
    if (start >= 0) blocks.push({ start, end, markdown: text.slice(start, end) });
    start = -1;
  };
  for (const line of linesOf(text)) {
    const quoted =
      line.text.startsWith(">") && !code.some((fence) => line.start >= fence.start && line.start <= fence.end);
    if (!quoted) {
      close();
      continue;
    }
    if (start < 0) start = line.start;
    end = line.end;
  }
  close();
  return blocks;
}

/**
 * Where the comment of a quote is: the paragraph under it. A quote with nothing under it, or with another quote
 * there, gets a line for it: `text` is then the draft with that line, and the place is empty.
 */
export function commentPlace(draft: string, block: { end: number }) {
  const from = block.end + /^\n*/u.exec(draft.slice(block.end))![0].length;
  const next = draft.slice(from);
  if (next === "" || next.startsWith(">")) {
    const head = `${draft.slice(0, block.end)}\n\n`;
    return { text: next === "" ? head : `${head}\n\n${next}`, start: head.length, end: head.length, empty: true };
  }
  const stop = next.search(/\n[ \t]*\n/u);
  return { text: draft, start: from, end: stop < 0 ? draft.length : from + stop, empty: false };
}

/**
 * The draft with `comment` as the paragraph under a quote, and where the caret goes. A comment is one paragraph, so its
 * empty lines go. Without `replaces`, what stands under the quote was typed for something else and stays.
 */
export function withComment(draft: string, block: { end: number }, comment: string, replaces: boolean) {
  const paragraph = comment
    .trim()
    .split("\n")
    .filter((line) => line.trim())
    .join("\n");
  const place = commentPlace(draft, block);
  const rest = place.text.slice(replaces ? place.end : place.start).replace(/^\n+/u, "");
  const head = place.text.slice(0, place.start) + paragraph;
  return { text: head + (rest && paragraph ? "\n\n" : "") + rest, caret: head.length };
}

/** The draft without the quote and the blank line that set it apart, and where the caret goes. What was typed stays. */
export function removeQuote(draft: string, block: { start: number; end: number }) {
  const after = draft.slice(block.end).replace(/^\n{1,2}/u, "");
  const before = after === "" ? draft.slice(0, block.start).replace(/\n+$/u, "") : draft.slice(0, block.start);
  return { text: before + after, caret: before.length };
}

/** The quotes of a draft the window knows the source of, in the order they are written. */
export function quotesOf(text: string, sourceOf: (markdown: string) => QuoteSource | null): CitedQuote[] {
  if (text.length > QUOTES_LIMIT || !text.includes(">")) return [];
  return quoteBlocks(text).flatMap((block) => {
    const source = sourceOf(block.markdown);
    if (!source) return [];
    return [
      {
        ...block,
        source,
        label: citationLabel(textOfQuote(block.markdown)),
        commented: !commentPlace(text, block).empty,
      },
    ];
  });
}

/**
 * The key a quote is remembered by: 53 bits of its lines as 14 hex digits (cyrb53). It stands for the text without
 * holding any of it, so the list of sources can be stored where a draft of a session could not.
 */
export function citationKey(markdown: string) {
  let high = 0xdeadbeef;
  let low = 0x41c6ce57;
  for (let at = 0; at < markdown.length; at++) {
    const code = markdown.charCodeAt(at);
    high = Math.imul(high ^ code, 2654435761);
    low = Math.imul(low ^ code, 1597334677);
  }
  high = Math.imul(high ^ (high >>> 16), 2246822507) ^ Math.imul(low ^ (low >>> 13), 3266489909);
  low = Math.imul(low ^ (low >>> 16), 2246822507) ^ Math.imul(high ^ (high >>> 13), 3266489909);
  return (4294967296 * (2097151 & low) + (high >>> 0)).toString(16).padStart(14, "0");
}
