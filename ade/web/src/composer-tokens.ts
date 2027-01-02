// The mentions of a prompt: what the composer highlights in a draft, lists as chips above it, and what a sent prompt
// draws in the thread. A mention is plain text the agent reads (`@src/main.rs`, `@thread:<id>`, `#12`,
// `/skill:review`), so the draft, the stored prompt and the chips never disagree.

export type MentionKind = "file" | "thread" | "pull-request" | "skill" | "secret";
export type PromptPart = { kind: "text"; text: string } | { kind: MentionKind; text: string; value: string };
export type MentionRange = { kind: MentionKind; value: string; start: number; end: number };

/** A fenced code block of the text, by its lines. Offsets never include a line's newline. */
export type Fence = {
  /** The opening fence line. */
  start: number;
  openEnd: number;
  /** The spaces before the fence, and the fence itself (three or more backticks or tildes). */
  indent: string;
  marker: string;
  /** What follows the opening fence, trimmed: the language and its metadata. */
  info: string;
  infoStart: number;
  infoEnd: number;
  /** The lines between the fences; `bodyStart === bodyEnd` for none. An unclosed block runs to the end of the text. */
  bodyStart: number;
  bodyEnd: number;
  /** The closing fence line, when the block has one. */
  close: { start: number; end: number } | null;
  closed: boolean;
  /** The end of the block: of its closing fence, or of the text. */
  end: number;
};

const FENCE_LINE = /^( {0,3})(`{3,}|~{3,})(.*)$/u;

/** The text's lines with the offset of each. */
export function linesOf(text: string) {
  const lines: { start: number; end: number; text: string }[] = [];
  let start = 0;
  for (;;) {
    const next = text.indexOf("\n", start);
    const end = next < 0 ? text.length : next;
    lines.push({ start, end, text: text.slice(start, end) });
    if (next < 0) return lines;
    start = next + 1;
  }
}

/** Every fenced block, as CommonMark closes them: by a fence of the same character, at least as long, with nothing after it. */
export function fences(text: string): Fence[] {
  const blocks: Fence[] = [];
  let open: Fence | null = null;
  for (const line of linesOf(text)) {
    const match = FENCE_LINE.exec(line.text);
    if (open) {
      const closes =
        match && match[2]![0] === open.marker[0] && match[2]!.length >= open.marker.length && match[3]!.trim() === "";
      if (!closes) continue;
      open.bodyEnd = Math.max(open.bodyStart, line.start - 1);
      open.close = { start: line.start, end: line.end };
      open.closed = true;
      open.end = line.end;
      blocks.push(open);
      open = null;
      continue;
    }
    // A backtick fence cannot have a backtick in its info string: that line is inline code.
    if (!match || (match[2]![0] === "`" && match[3]!.includes("`"))) continue;
    const afterMarker = line.start + match[1]!.length + match[2]!.length;
    const info = match[3]!.trim();
    const infoStart = afterMarker + (match[3]!.length - match[3]!.trimStart().length);
    open = {
      start: line.start,
      openEnd: line.end,
      indent: match[1]!,
      marker: match[2]!,
      info,
      infoStart,
      infoEnd: infoStart + info.length,
      bodyStart: Math.min(text.length, line.end + 1),
      bodyEnd: text.length,
      close: null,
      closed: false,
      end: text.length,
    };
  }
  if (open) blocks.push(open);
  return blocks;
}

const TRAILING = /[.,;:!?)\]}'"]+$/u;
// A mention starts a word: at the start of the text, after white space or after an opening bracket or quote.
const MENTION =
  /(^|[\s([{"'])((?:agent:\/\/threads\/|ade:\/\/session\/)[^\s<>"')\]]+|@thread:[A-Za-z0-9_.-]+|@#\d+(?![\p{L}\p{N}_])|@[^\s@]+|#\d+(?![\p{L}\p{N}_-])|\/skill:[\w.-]+|\$[A-Za-z][\w.-]*)/gu;

function classify(token: string): { kind: MentionKind; text: string; value: string } | null {
  const link = /^(?:agent:\/\/threads\/|ade:\/\/session\/)(.+)$/u.exec(token);
  if (link) {
    const text = token.replace(/[.,;:!?]+$/u, "");
    const id = text.slice(text.indexOf("/", text.indexOf("://") + 3) + 1).split(/[?#]/u, 1)[0]!;
    if (!id) return null;
    try {
      return { kind: "thread", text, value: decodeURIComponent(id) };
    } catch {
      return { kind: "thread", text, value: id };
    }
  }
  if (token.startsWith("@thread:")) {
    const text = token.replace(/[.-]+$/u, "");
    const value = text.slice("@thread:".length);
    return value ? { kind: "thread", text, value } : null;
  }
  if (/^@#\d+$/u.test(token)) return { kind: "pull-request", text: token, value: token.slice(2) };
  if (token.startsWith("@")) {
    const text = token.replace(TRAILING, "");
    return text.length > 1 ? { kind: "file", text, value: text.slice(1) } : null;
  }
  if (token.startsWith("#")) return { kind: "pull-request", text: token, value: token.slice(1) };
  const text = token.replace(/[.-]+$/u, "");
  if (text.startsWith("/skill:")) {
    const value = text.slice("/skill:".length);
    return value ? { kind: "skill", text, value } : null;
  }
  return text.length > 1 ? { kind: "skill", text, value: text.slice(1) } : null;
}

/** The mentions of `text`, which holds no code; `base` is where `text` starts in the whole prompt. */
export function scanMentions(text: string, base = 0): MentionRange[] {
  const found: MentionRange[] = [];
  MENTION.lastIndex = 0;
  for (let match = MENTION.exec(text); match; match = MENTION.exec(text)) {
    const start = match.index + match[1]!.length;
    const mention = classify(match[2]!);
    if (mention)
      found.push({
        kind: mention.kind,
        value: mention.value,
        start: base + start,
        end: base + start + mention.text.length,
      });
    // The character before the next mention may be the one that ended this token.
    MENTION.lastIndex = start + (mention?.text.length ?? match[2]!.length);
  }
  return found;
}

const INLINE_CODE = /(`+)(?!`)[^\n]*?[^`\n]\1(?!`)/gu;

/** The stretches of `text` outside fenced blocks and inline code. */
export function proseRanges(text: string): { start: number; end: number }[] {
  const prose: { start: number; end: number }[] = [];
  const outside = (start: number, end: number) => {
    const part = text.slice(start, end);
    let from = 0;
    INLINE_CODE.lastIndex = 0;
    for (let match = INLINE_CODE.exec(part); match; match = INLINE_CODE.exec(part)) {
      if (match.index > from) prose.push({ start: start + from, end: start + match.index });
      from = match.index + match[0].length;
    }
    if (from < part.length) prose.push({ start: start + from, end });
  };
  let at = 0;
  for (const fence of fences(text)) {
    if (fence.start > at) outside(at, fence.start);
    at = Math.min(text.length, fence.end + 1);
  }
  if (at < text.length) outside(at, text.length);
  return prose;
}

const SAVED_SECRET =
  /\b([A-Za-z_]\w{0,63}) \(saved in `([^`\r\n]+[\\/]secrets[\\/]files[\\/][a-f0-9]{32})`; read it inside commands and never print it\)/gu;

/** The secrets a prompt carries as `savedKey` writes them: the name, the private file, and where it says so. */
export function savedSecrets(text: string): { name: string; path: string; start: number; end: number }[] {
  const found = [...text.matchAll(SAVED_SECRET)];
  if (!found.length) return [];
  const blocks = fences(text);
  return found
    .filter((match) => !blocks.some((block) => block.start <= match.index && match.index < block.end))
    .map((match) => ({
      name: match[1]!,
      path: match[2]!,
      start: match.index,
      end: match.index + match[0].length,
    }));
}

/** Every mention of a prompt with its place; code is never a mention. */
export function mentionRanges(text: string, projects?: ReadonlyMap<string, string>): MentionRange[] {
  const secrets = savedSecrets(text).map(({ path, start, end }): MentionRange => ({
    kind: "secret",
    value: path,
    start,
    end,
  }));
  const mentions = proseMentions(text, projects);
  return secrets.length ? [...mentions, ...secrets].sort((a, b) => a.start - b.start) : mentions;
}

function proseMentions(text: string, projects?: ReadonlyMap<string, string>): MentionRange[] {
  const paths = projects ? [...projects.keys()].filter(Boolean).sort((a, b) => b.length - a.length) : [];
  return proseRanges(text).flatMap((range) => {
    // A mention may start right after the code that ends just before this stretch only if a space follows the code.
    const mentions = scanMentions(text.slice(range.start, range.end), range.start).filter(
      (mention) => mention.start > range.start || range.start === 0 || /[\s([{"']/u.test(text[range.start - 1]!),
    );
    if (!paths.length) return mentions;
    // The project menu inserts the full path, including any spaces. Match only a complete known path.
    const folders: MentionRange[] = [];
    for (let i = range.start; i < range.end; i++) {
      if (i > 0 && !/\s/u.test(text[i - 1]!)) continue;
      if (!/[\\/]/u.test(text[i]!) && text[i + 1] !== ":") continue;
      const path = paths.find((value) => text.startsWith(value, i) && i + value.length <= range.end);
      if (!path || (i + path.length !== text.length && !/\s/u.test(text[i + path.length]!))) continue;
      folders.push({ kind: "file", start: i, end: i + path.length, value: path });
      i += path.length - 1;
    }
    return [
      ...folders,
      ...mentions.filter((item) => !folders.some((folder) => folder.start <= item.start && item.start < folder.end)),
    ].sort((a, b) => a.start - b.start);
  });
}

/** A prompt as text and chips, in order; the parts' texts join back into the prompt. */
export function promptParts(text: string, projects?: ReadonlyMap<string, string>): PromptPart[] {
  const parts: PromptPart[] = [];
  let at = 0;
  for (const mention of mentionRanges(text, projects)) {
    if (mention.start > at) parts.push({ kind: "text", text: text.slice(at, mention.start) });
    parts.push({ kind: mention.kind, text: text.slice(mention.start, mention.end), value: mention.value });
    at = mention.end;
  }
  if (at < text.length) parts.push({ kind: "text", text: text.slice(at) });
  return parts;
}

/** The text without the mention at `range`, and without one of the spaces that set it apart. */
export function removeMention(text: string, range: { start: number; end: number }) {
  const before = text.slice(0, range.start);
  const after = text.slice(range.end);
  if (after.startsWith(" ")) return before + after.slice(1);
  if (before.endsWith(" ")) return before.slice(0, -1) + after;
  return before + after;
}
