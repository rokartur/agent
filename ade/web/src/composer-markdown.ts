// Markdown in the composer, after T3 Code's `ComposerPromptEditorTiptap.tsx`, `composer-code-languages.ts` and
// `docs/user/composer.md` at 3f4e5a2. The field holds the Markdown itself, so the agent gets exactly what was typed:
// these functions only say how a key edits that text, and how the text is styled behind the field.
import { fences, linesOf, mentionRanges, scanMentions, type Fence, type MentionKind } from "./composer-tokens";

/** A new value for the field with its selection. */
export type Edit = { text: string; start: number; end: number };

function lineAt(text: string, position: number) {
  const start = text.lastIndexOf("\n", position - 1) + 1;
  const next = text.indexOf("\n", position);
  const end = next < 0 ? text.length : next;
  return { start, end, text: text.slice(start, end) };
}

/** The fenced block the caret is in, its fences included. */
export function fenceAt(text: string, caret: number): Fence | null {
  return fences(text).find((fence) => caret >= fence.start && caret <= fence.end) ?? null;
}

const TASK = /^(\s*)([-*+]) \[[ xX]\] /u;
const BULLET = /^(\s*)([-*+]) /u;
const ORDERED = /^(\s*)(\d{1,9})([.)]) /u;
const QUOTE = /^ {0,3}(?:> ?)+/u;

/** The marker of a list item or quote line, and the marker its next line starts with. */
function blockMarker(line: string) {
  const task = TASK.exec(line);
  if (task) return { marker: task[0], next: `${task[1]}${task[2]} [ ] `, indent: task[1]! };
  const bullet = BULLET.exec(line);
  if (bullet) return { marker: bullet[0], next: bullet[0], indent: bullet[1]! };
  const ordered = ORDERED.exec(line);
  if (ordered)
    return { marker: ordered[0], next: `${ordered[1]}${Number(ordered[2]) + 1}${ordered[3]} `, indent: ordered[1]! };
  const quote = QUOTE.exec(line);
  if (quote) return { marker: quote[0], next: quote[0], indent: "" };
  return null;
}

/**
 * A new line typed in a list item or a quote: the next item with its marker (the next number, an unchecked task), the
 * rest of the line moved into it. From an empty item it leaves the list, a nested one moving out a level first.
 * Null where a plain new line is right: outside a list, in the marker itself, in a code block.
 */
export function continueBlock(text: string, start: number, end: number): Edit | null {
  if (fenceAt(text, start)) return null;
  const line = lineAt(text, start);
  const block = blockMarker(line.text);
  if (!block || start - line.start < block.marker.length) return null;
  if (line.text.slice(block.marker.length).trim() === "") {
    if (block.indent) {
      const cut = block.indent.startsWith("\t") ? 1 : Math.min(2, block.indent.length);
      return { text: text.slice(0, line.start) + text.slice(line.start + cut), start: start - cut, end: start - cut };
    }
    return { text: text.slice(0, line.start) + text.slice(line.end), start: line.start, end: line.start };
  }
  const before = text.slice(0, start);
  const caret = before.length + 1 + block.next.length;
  return { text: `${before}\n${block.next}${text.slice(end).replace(/^[ \t]+/u, "")}`, start: caret, end: caret };
}

const LIST_LINE = /^\s*(?:[-*+]|\d{1,9}[.)]) /u;
const INDENT = "  ";

/**
 * Tab and Shift+Tab over the selected lines: in a code block they indent by two spaces and always stay in the field;
 * in a list they nest the items, and return null when there is nothing to move, so Tab can leave the field.
 */
export function indentLines(text: string, start: number, end: number, outdent: boolean): Edit | null {
  const first = lineAt(text, start).start;
  // A selection that ends at the start of a line does not take that line.
  const last = lineAt(text, end > start && text[end - 1] === "\n" ? end - 1 : end).end;
  const lines = linesOf(text.slice(first, last)).map((line) => ({ ...line, start: line.start + first }));
  const fence = fenceAt(text, start);
  const inCode = !!fence && first >= fence.bodyStart && last <= fence.bodyEnd && fence.openEnd < first;
  if (!inCode && (fence || !lines.every((line) => LIST_LINE.test(line.text)))) return null;

  const changes: { at: number; delta: number }[] = [];
  for (const line of lines) {
    if (!outdent) {
      // Blank lines of a wider selection stay blank.
      if (line.text.trim() !== "" || lines.length === 1) changes.push({ at: line.start, delta: INDENT.length });
      continue;
    }
    const removed = line.text.startsWith("\t") ? 1 : /^ {0,2}/u.exec(line.text)![0].length;
    if (removed) changes.push({ at: line.start, delta: -removed });
  }
  if (!changes.length) return inCode ? { text, start, end } : null;

  let next = "";
  let at = 0;
  for (const change of changes) {
    next += text.slice(at, change.at);
    if (change.delta > 0) next += INDENT;
    at = change.delta > 0 ? change.at : change.at - change.delta;
  }
  next += text.slice(at);

  const moved = (position: number, sticks: boolean) => {
    let result = position;
    for (const change of changes) {
      if (change.delta > 0) {
        if (position > change.at || (position === change.at && !sticks)) result += change.delta;
      } else if (position >= change.at - change.delta) result += change.delta;
      else if (position > change.at) result -= position - change.at;
    }
    return result;
  };
  // The start of a selection that begins a line stays there, so the selection still covers the whole line.
  return { text: next, start: moved(start, start !== end), end: moved(end, false) };
}

/** T3 Code's `SURROUND_CLOSE`: the characters that wrap a selection instead of replacing it. */
const SURROUND: Record<string, string> = {
  "(": ")",
  "[": "]",
  "{": "}",
  "'": "'",
  '"': '"',
  "“": "”",
  "`": "`",
  "<": ">",
  "«": "»",
  "*": "*",
  _: "_",
};

/** A typed opening character around the selection, which stays selected. Null across a mention, as in T3 Code. */
export function surround(text: string, start: number, end: number, typed: string): Edit | null {
  const closer = Object.hasOwn(SURROUND, typed) ? SURROUND[typed] : undefined;
  if (closer === undefined || start === end) return null;
  if (mentionRanges(text).some((mention) => mention.start < end && mention.end > start)) return null;
  return {
    text: text.slice(0, start) + typed + text.slice(start, end) + closer + text.slice(end),
    start: start + typed.length,
    end: end + typed.length,
  };
}

/**
 * Enter at a fenced block, none of which sends the prompt: after an opening fence it opens the block and adds the
 * closing fence; inside it keeps the line's indentation; after two blank lines at the end of the block, or after a
 * closing fence, it leaves the block. Null outside a block and with a selection.
 */
export function enterAtFence(text: string, start: number, end: number): Edit | null {
  if (start !== end) return null;
  const all = fences(text);
  const index = all.findIndex((fence) => start >= fence.start && start <= fence.end);
  const fence = all[index];
  if (!fence) return null;
  const line = lineAt(text, start);
  const at = (caret: number, next: string): Edit => ({ text: next, start: caret, end: caret });
  const atLineEnd = text.slice(start, line.end).trim() === "";

  if (line.start === fence.start) {
    if (!atLineEnd || start < fence.infoStart) return null;
    const opened = `${text.slice(0, line.end)}\n${fence.indent}`;
    // A fence typed above other text closes at once, so that text stays outside the block.
    const closing = fence.closed ? "" : `\n${fence.indent}${fence.marker}`;
    return at(opened.length, opened + closing + text.slice(line.end));
  }

  if (fence.close && line.start === fence.close.start) {
    if (!atLineEnd) return null;
    // The editor added a closing fence when the block opened. One typed by hand above it closes the block first and
    // leaves the added one opening a block of its own: that one goes.
    const added = all[index + 1];
    const dangling =
      added &&
      !added.closed &&
      added.start === fence.end + 1 &&
      added.info === "" &&
      added.marker[0] === fence.marker[0];
    return at(line.end + 1, `${text.slice(0, line.end)}\n${text.slice(dangling ? added.openEnd : line.end)}`);
  }

  const blank = line.text.trim() === "";
  const previous = line.start > fence.bodyStart ? lineAt(text, line.start - 1) : null;
  if (blank && previous?.text.trim() === "" && text.slice(line.end, fence.bodyEnd).trim() === "") {
    const kept = text.slice(0, Math.max(fence.openEnd, previous.start - 1));
    const closed = `${kept}\n${fence.indent}${fence.marker}\n`;
    return at(closed.length, closed + (fence.close ? text.slice(fence.close.end).replace(/^\n/u, "") : ""));
  }
  const indent = /^[ \t]*/u.exec(line.text)![0];
  return at(start + 1 + indent.length, `${text.slice(0, start)}\n${indent}${text.slice(start)}`);
}

/**
 * The smallest replacement that turns `before` into `after`, so the field's undo history takes an edit as one typed
 * change. It never cuts a character in two: half of an emoji is not something a field can be given.
 */
export function diffEdit(before: string, after: string): { from: number; to: number; insert: string } | null {
  if (before === after) return null;
  const max = Math.min(before.length, after.length);
  let prefix = 0;
  while (prefix < max && before[prefix] === after[prefix]) prefix++;
  let suffix = 0;
  while (suffix < max - prefix && before[before.length - 1 - suffix] === after[after.length - 1 - suffix]) suffix++;
  const code = (at: number) => before.charCodeAt(at);
  if (prefix > 0 && code(prefix - 1) >= 0xd800 && code(prefix - 1) <= 0xdbff) prefix--;
  if (suffix > 0 && code(before.length - suffix) >= 0xdc00 && code(before.length - suffix) <= 0xdfff) suffix--;
  return { from: prefix, to: before.length - suffix, insert: after.slice(prefix, after.length - suffix) };
}

/** T3 Code's `CODE_BLOCK_LANGUAGES`. */
export const CODE_LANGUAGES: readonly { id: string; label: string }[] = [
  { id: "", label: "Plain text" },
  { id: "asm", label: "Assembly" },
  { id: "bash", label: "Bash" },
  { id: "c", label: "C" },
  { id: "cpp", label: "C++" },
  { id: "csharp", label: "C#" },
  { id: "css", label: "CSS" },
  { id: "dart", label: "Dart" },
  { id: "diff", label: "Diff" },
  { id: "dockerfile", label: "Dockerfile" },
  { id: "elixir", label: "Elixir" },
  { id: "go", label: "Go" },
  { id: "graphql", label: "GraphQL" },
  { id: "haskell", label: "Haskell" },
  { id: "html", label: "HTML" },
  { id: "java", label: "Java" },
  { id: "javascript", label: "JavaScript" },
  { id: "json", label: "JSON" },
  { id: "jsx", label: "JSX" },
  { id: "kotlin", label: "Kotlin" },
  { id: "lua", label: "Lua" },
  { id: "markdown", label: "Markdown" },
  { id: "php", label: "PHP" },
  { id: "powershell", label: "PowerShell" },
  { id: "python", label: "Python" },
  { id: "r", label: "R" },
  { id: "ruby", label: "Ruby" },
  { id: "rust", label: "Rust" },
  { id: "scala", label: "Scala" },
  { id: "scss", label: "SCSS" },
  { id: "sql", label: "SQL" },
  { id: "svelte", label: "Svelte" },
  { id: "swift", label: "Swift" },
  { id: "systemverilog", label: "SystemVerilog" },
  { id: "toml", label: "TOML" },
  { id: "tsx", label: "TSX" },
  { id: "typescript", label: "TypeScript" },
  { id: "verilog", label: "Verilog" },
  { id: "vhdl", label: "VHDL" },
  { id: "vue", label: "Vue" },
  { id: "xml", label: "XML" },
  { id: "yaml", label: "YAML" },
  { id: "zig", label: "Zig" },
];

const LANGUAGE_ALIASES: Record<string, string> = {
  assembly: "asm",
  cs: "csharp",
  "c#": "csharp",
  "c++": "cpp",
  js: "javascript",
  md: "markdown",
  plaintext: "",
  py: "python",
  rb: "ruby",
  rs: "rust",
  s: "asm",
  sh: "bash",
  shell: "bash",
  sv: "systemverilog",
  "system-verilog": "systemverilog",
  text: "",
  ts: "typescript",
  txt: "",
  yml: "yaml",
};

/** The language an info string names: its first word. */
export function languageOfInfo(info: string) {
  return info.trim().split(/\s+/u, 1)[0] ?? "";
}

export function codeLanguageEntry(language: string) {
  const key = language.toLowerCase();
  const id = Object.hasOwn(LANGUAGE_ALIASES, key) ? LANGUAGE_ALIASES[key]! : key;
  return CODE_LANGUAGES.find((entry) => entry.id === id) ?? null;
}

/** The language as the picker names it; one it does not know stays as typed. */
export function codeLanguageLabel(language: string) {
  return codeLanguageEntry(language)?.label ?? language;
}

/** The languages whose name or id holds `query`, the one an alias (`ts`, `yml`) names first. */
export function filterCodeLanguages(query: string) {
  const needle = query.trim().toLowerCase();
  if (!needle) return CODE_LANGUAGES;
  const aliased = codeLanguageEntry(needle);
  const matches = CODE_LANGUAGES.filter(
    (entry) => entry !== aliased && (entry.label.toLowerCase().includes(needle) || entry.id.includes(needle)),
  );
  return aliased ? [aliased, ...matches] : matches;
}

/**
 * The block's opening fence with `language` in place of its first word, the rest of the info string kept. Plain text
 * (`""`) clears the language, unless more follows that would then be read as one.
 */
export function setFenceLanguage(text: string, caret: number, language: string): Edit | null {
  const fence = fenceAt(text, caret);
  if (!fence) return null;
  const rest = fence.info.slice(languageOfInfo(fence.info).length);
  const info = language ? language + rest : rest.trim() ? `text${rest}` : "";
  const delta = info.length - fence.info.length;
  const moved = caret >= fence.infoEnd ? caret + delta : Math.min(caret, fence.infoStart + info.length);
  return { text: text.slice(0, fence.infoStart) + info + text.slice(fence.infoEnd), start: moved, end: moved };
}

export type TokenKind =
  | "text"
  | "heading"
  | "quote"
  | "marker"
  | "task"
  | "task-done"
  | "rule"
  | "fence"
  | "code-block"
  | "code"
  | "strong"
  | "em"
  | "strike"
  | "link"
  | "url"
  | MentionKind;

export type MarkdownToken = { kind: TokenKind; text: string };

const RULE = /^ {0,3}([-*_])[ \t]*(?:\1[ \t]*){2,}$/u;
const HEADING = /^ {0,3}#{1,6}[ \t]+\S/u;
const QUOTE_MARK = /^ {0,3}(?:>[ \t]?)+/u;
const LIST_MARK = /^(\s*)((?:[-*+]|\d{1,9}[.)])[ \t])/u;
const TASK_MARK = /^\[([ xX])\][ \t]/u;
// One alternative per inline style, the leftmost match wins; emphasis opens before and closes after a non-space.
const INLINE =
  /(`+)(?!`)[^\n]*?[^`\n]\1(?!`)|\*\*(?=\S)[^\n]*?\S\*\*|__(?=\S)[^\n]*?\S__(?![\p{L}\p{N}])|~~(?=\S)[^\n]*?\S~~|\*(?=[^\s*])[^\n*]*?[^\s*]\*(?!\*)|_(?=[^\s_])[^\n_]*?[^\s_]_(?![\p{L}\p{N}_])|\[[^\]\n]+\]\([^)\s]+\)|https?:\/\/[^\s<>]+/gu;
const WORD = /[\p{L}\p{N}]/u;
const URL_TAIL = /[.,;:!?)\]}'"]+$/u;

function inlineKind(match: string): TokenKind {
  if (match.startsWith("`")) return "code";
  if (match.startsWith("**") || match.startsWith("__")) return "strong";
  if (match.startsWith("~~")) return "strike";
  if (match.startsWith("[")) return "link";
  if (match.startsWith("http")) return "url";
  return "em";
}

/**
 * The text as styled pieces, in order and without losing a character: the layer behind the field draws them with the
 * field's own metrics, so every piece keeps its characters and only gains colour.
 */
export function tokenize(text: string): MarkdownToken[] {
  const tokens: MarkdownToken[] = [];
  const push = (kind: TokenKind, piece: string) => {
    if (!piece) return;
    const last = tokens.at(-1);
    if (kind === "text" && last?.kind === "text") last.text += piece;
    else tokens.push({ kind, text: piece });
  };
  // Mentions of a stretch with no Markdown in it; `before` is the character the stretch follows.
  const plain = (piece: string, before: string) => {
    let from = 0;
    for (const mention of scanMentions(piece)) {
      if (mention.start === 0 && before && !/[\s([{"']/u.test(before)) continue;
      push("text", piece.slice(from, mention.start));
      push(mention.kind, piece.slice(mention.start, mention.end));
      from = mention.end;
    }
    push("text", piece.slice(from));
  };
  const inline = (piece: string) => {
    let from = 0;
    INLINE.lastIndex = 0;
    for (let match = INLINE.exec(piece); match; match = INLINE.exec(piece)) {
      let found = match[0];
      const kind = inlineKind(found);
      // An underscore inside a word (`snake_case`) is not emphasis.
      if (found.startsWith("_") && match.index > 0 && WORD.test(piece[match.index - 1]!)) {
        INLINE.lastIndex = match.index + 1;
        continue;
      }
      if (kind === "url") found = found.replace(URL_TAIL, "");
      plain(piece.slice(from, match.index), piece[from - 1] ?? "");
      push(kind, found);
      from = match.index + found.length;
      INLINE.lastIndex = from;
    }
    plain(piece.slice(from), piece[from - 1] ?? "");
  };
  const proseLine = (line: string) => {
    if (RULE.test(line)) return push("rule", line);
    if (HEADING.test(line)) return push("heading", line);
    let rest = line;
    const quote = QUOTE_MARK.exec(rest);
    if (quote) {
      push("quote", quote[0]);
      rest = rest.slice(quote[0].length);
    }
    const list = LIST_MARK.exec(rest);
    if (list) {
      push("text", list[1]!);
      push("marker", list[2]!);
      rest = rest.slice(list[0].length);
      const task = TASK_MARK.exec(rest);
      if (task) {
        push(task[1] === " " ? "task" : "task-done", task[0]);
        rest = rest.slice(task[0].length);
      }
    }
    inline(rest);
  };
  const prose = (from: number, to: number) => {
    for (const piece of text.slice(from, to).split(/(\n)/u)) {
      if (piece === "\n") push("text", piece);
      else proseLine(piece);
    }
  };

  let at = 0;
  for (const fence of fences(text)) {
    prose(at, fence.start);
    push("fence", text.slice(fence.start, fence.openEnd));
    for (const piece of text.slice(fence.openEnd, fence.close ? fence.close.start : text.length).split(/(\n)/u))
      push(piece === "\n" ? "text" : "code-block", piece);
    if (fence.close) push("fence", text.slice(fence.close.start, fence.close.end));
    at = fence.end;
  }
  prose(at, text.length);
  return tokens;
}
