import { mentionRanges, proseRanges, type MentionRange } from "./composer-tokens";

/** Marks a code span that holds the spaces a line of a prompt starts with. */
const SPACES_MARK = "\uE002";
/** The scheme a mention of a prompt reaches the Markdown component `a` with. */
const MENTION_SCHEME = "ade-mention:";

export type PromptMention = { kind: "file" | "skill" | "session" | "secret"; value: string; label: string };

const LIST_ITEM = /^\s*(?:[-*+]|\d{1,9}[.)])(?:\s|$)/;
const BLOCK_START = /^\s*(?:#{1,6}\s|>|\||`{3}|~{3}|(?:[-*_][ \t]*){3,}$)/;

/** A prompt as the Markdown a bubble draws: a line ends where the user ended it, the spaces a line starts with stay,
 * and each mention is a link that `promptMention` reads. Code keeps its text. */
export function promptMarkdown(text: string) {
  const edits: { start: number; end: number; text: string }[] = [];
  for (const range of mentionRanges(text)) {
    const mention = shownMention(range, text);
    // A link cannot stand in another link's label.
    if (!mention || text[range.start - 1] === "[") continue;
    const href = MENTION_SCHEME + encode(JSON.stringify(mention));
    edits.push({ start: range.start, end: range.end, text: `[${mention.kind}](${href})` });
  }
  const prose = proseRanges(text);
  const isProse = (at: number) => prose.some((range) => range.start <= at && at < range.end);
  const lines = text.split("\n");
  let at = 0;
  let inList = false;
  for (let ix = 0; ix < lines.length; ix++) {
    const line = lines[ix];
    const indent = line.length - line.trimStart().length;
    const end = at + line.length;
    if (line.trim() !== "") {
      if (LIST_ITEM.test(line)) inList = true;
      else if (indent === 0 && !lines[ix - 1]?.trim()) inList = false;
      if (indent > 0 && !inList && !BLOCK_START.test(line) && isProse(at))
        edits.push({ start: at, end: at + indent, text: `\`${SPACES_MARK}${line.slice(0, indent)}\`` });
      // Two spaces before a line break are Markdown's hard break.
      if (lines[ix + 1]?.trim() && isProse(end)) edits.push({ start: end, end, text: "  " });
    }
    at = end + 1;
  }
  return apply(text, edits);
}

/** The spaces a marked code span stands for, or null for any other code span. */
export function markedSpaces(code: string) {
  return code.startsWith(SPACES_MARK) ? code.slice(SPACES_MARK.length) : null;
}

/** The mention a link of `promptMarkdown` stands for, or null for any other link. */
export function promptMention(href: string): PromptMention | null {
  if (!href.startsWith(MENTION_SCHEME)) return null;
  try {
    const { kind, value, label } = JSON.parse(decodeURIComponent(href.slice(MENTION_SCHEME.length)));
    if (
      !["file", "skill", "session", "secret"].includes(kind) ||
      typeof value !== "string" ||
      typeof label !== "string"
    )
      return null;
    return { kind, value, label };
  } catch {
    return null;
  }
}

function shownMention({ kind, value, start, end }: MentionRange, text: string): PromptMention | null {
  switch (kind) {
    case "file":
      // "@someone" is a name, not a path.
      if (!/[\\/.]/u.test(value)) return null;
      return { kind, value, label: value.split(/[\\/]/).findLast((part) => part !== "") ?? value };
    case "skill": {
      const token = text.slice(start, end);
      // "$HOME" may as well be a shell variable, so a "$" stays in sight and only a skill's spelling is a chip.
      if (token.startsWith("$")) return /^[a-z][a-z0-9-]*$/.test(value) ? { kind, value, label: token } : null;
      return { kind, value, label: value };
    }
    case "secret":
      return { kind, value, label: text.slice(start, text.indexOf(" ", start)) };
    case "thread":
      return { kind: "session", value, label: "" };
    default:
      return null;
  }
}

/** A URL part without the parentheses that would end a Markdown link. */
function encode(value: string) {
  return encodeURIComponent(value).replaceAll("(", "%28").replaceAll(")", "%29");
}

function apply(text: string, edits: { start: number; end: number; text: string }[]) {
  edits.sort((a, b) => a.start - b.start || a.end - b.end);
  let out = "";
  let at = 0;
  for (const edit of edits) {
    if (edit.start < at) continue;
    out += text.slice(at, edit.start) + edit.text;
    at = edit.end;
  }
  return out + text.slice(at);
}
