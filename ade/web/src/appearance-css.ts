// Custom CSS for a theme (T3-145): what of it is kept, and the form it is applied in. A theme file comes from a
// stranger, so nothing in it may fetch, take over window dragging, loop the parser, or stand between the user and
// something the app asks them: an approval, a question, a dialog.
//
// Two forms come out of here.
//   `sanitizeCss`    what is saved, shown in the editor and exported. The text is read into tokens the way a browser
//                    reads it (CSS Syntax Level 3), parsed into rules and declarations, judged token by token, and
//                    written back from the tokens that passed, never from the text. So the browser reads exactly what
//                    was judged: there are no comments, escapes are written in one way, a url is `url(#id)` or
//                    `url("data:image/...")`, and what was written is read back and compared before it is returned.
//                    What the judge does not know is dropped: a function, an at-rule, a pseudo-class with arguments.
//   `applicableCss`  what the document adopts. The same rules, inside a container query on a property only this file
//                    sets on the root element. While something asks the user (CONSENT_ZONE) the property says so and
//                    every rule of the theme stops applying in the same style pass, so no selector, no inherited
//                    value and no overlay of a theme can reach a question. The cascade of the app decides that, not a
//                    script, so there is no frame in between.
//
// The window's CSP (`img-src 'self' data: blob:`, no remote `style-src`) stays the last line against a fetch.

import { msg, translate } from "./internationalization";

export const CSS_LIMITS = { bytes: 64 * 1024, depth: 8, rules: 2000 } as const;

export type RemovedReason =
  | "too-large"
  | "too-deep"
  | "too-many-rules"
  | "forbidden-at-rule"
  | "unknown-at-rule"
  | "fetches"
  | "unknown-function"
  | "forbidden-property"
  | "protected-selector"
  | "bad-syntax";

export type Removed = { reason: RemovedReason; text: string };
export type Cleaned = { css: string; removed: Removed[] };

// ---- tokens ----------------------------------------------------------------------------------------------------

type Kind =
  | "ws"
  | "ident"
  | "function"
  | "at"
  | "hash"
  | "string"
  | "bad-string"
  | "url"
  | "bad-url"
  | "number"
  | "percentage"
  | "dimension"
  | "delim"
  | "cdo"
  | "cdc"
  | ":"
  | ";"
  | ","
  | "["
  | "]"
  | "("
  | ")"
  | "{"
  | "}"
  // Text of this file's own, written as it is. Never made from a theme's text.
  | "raw";

/** `v` is the value with escapes resolved; a number keeps the digits it was written with. */
type Token = { t: Kind; v: string; unit?: string; id?: boolean };

const NEWLINE = 0x0a;
const isSpace = (c: number) => c === 0x20 || c === 0x09 || c === NEWLINE;
const isDigit = (c: number) => c >= 0x30 && c <= 0x39;
const isHex = (c: number) => isDigit(c) || (c >= 0x41 && c <= 0x46) || (c >= 0x61 && c <= 0x66);
const isLetter = (c: number) => (c >= 0x41 && c <= 0x5a) || (c >= 0x61 && c <= 0x7a);
const isNameStart = (c: number) => isLetter(c) || c === 0x5f || c >= 0x80;
const isName = (c: number) => isNameStart(c) || isDigit(c) || c === 0x2d;

/** The input as the tokenizer wants it: one kind of newline, no NUL, no half of a surrogate pair. */
function preprocess(input: string): string {
  return input
    .replace(/\r\n?|\f/g, "\n")
    .replace(/\0/g, "\uFFFD")
    .replace(/[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/g, "\uFFFD");
}

/** CSS Syntax Level 3, section 4: the tokens of `input`, comments left out. */
function tokenize(input: string): Token[] {
  const text = preprocess(input);
  const length = text.length;
  const out: Token[] = [];
  let i = 0;
  const at = (index: number) => (index < length ? text.charCodeAt(index) : -1);
  const validEscape = (index: number) => at(index) === 0x5c && at(index + 1) !== NEWLINE;
  const startsIdent = (index: number) => {
    const first = at(index);
    if (first === 0x2d) return isNameStart(at(index + 1)) || at(index + 1) === 0x2d || validEscape(index + 1);
    return isNameStart(first) || (first === 0x5c && validEscape(index));
  };
  const startsNumber = (index: number) => {
    const first = at(index);
    if (first === 0x2b || first === 0x2d)
      return isDigit(at(index + 1)) || (at(index + 1) === 0x2e && isDigit(at(index + 2)));
    if (first === 0x2e) return isDigit(at(index + 1));
    return isDigit(first);
  };
  /** The code point of the escape whose backslash is behind `i`. */
  const escape = () => {
    if (i >= length) return "\uFFFD";
    if (!isHex(at(i))) {
      const point = text.codePointAt(i)!;
      i += point > 0xffff ? 2 : 1;
      return String.fromCodePoint(point);
    }
    let hex = "";
    while (hex.length < 6 && isHex(at(i))) hex += text[i++];
    if (isSpace(at(i))) i++;
    const point = Number.parseInt(hex, 16);
    return point === 0 || point > 0x10ffff || (point >= 0xd800 && point <= 0xdfff)
      ? "\uFFFD"
      : String.fromCodePoint(point);
  };
  const name = () => {
    let value = "";
    for (;;) {
      if (isName(at(i))) value += text[i++];
      else if (validEscape(i)) {
        i++;
        value += escape();
      } else return value;
    }
  };
  const numeric = (): Token => {
    const start = i;
    if (at(i) === 0x2b || at(i) === 0x2d) i++;
    while (isDigit(at(i))) i++;
    if (at(i) === 0x2e && isDigit(at(i + 1))) {
      i += 2;
      while (isDigit(at(i))) i++;
    }
    if (at(i) === 0x45 || at(i) === 0x65) {
      const sign = at(i + 1) === 0x2b || at(i + 1) === 0x2d ? 1 : 0;
      if (isDigit(at(i + 1 + sign))) {
        i += 2 + sign;
        while (isDigit(at(i))) i++;
      }
    }
    const v = text.slice(start, i);
    if (startsIdent(i)) return { t: "dimension", v, unit: name() };
    if (at(i) === 0x25) {
      i++;
      return { t: "percentage", v };
    }
    return { t: "number", v };
  };
  const string = (quote: number): Token => {
    let v = "";
    for (;;) {
      const c = at(i);
      // The end of the text inside a string: a browser closes it there. Here it is not kept.
      if (c === -1) return { t: "bad-string", v: "" };
      if (c === quote) {
        i++;
        return { t: "string", v };
      }
      if (c === NEWLINE) return { t: "bad-string", v: "" };
      if (c === 0x5c) {
        i++;
        if (i >= length) continue;
        if (at(i) === NEWLINE) i++;
        else v += escape();
        continue;
      }
      v += text[i++];
    }
  };
  const badUrl = (): Token => {
    for (;;) {
      const c = at(i);
      if (c === -1) break;
      i++;
      if (c === 0x29) break;
      if (c === 0x5c && i < length && at(i) !== NEWLINE) escape();
    }
    return { t: "bad-url", v: "" };
  };
  /** The rest of an unquoted `url(`. */
  const url = (): Token => {
    let v = "";
    while (isSpace(at(i))) i++;
    for (;;) {
      const c = at(i);
      if (c === 0x29) {
        i++;
        return { t: "url", v };
      }
      // A url the text ends in is closed there by a browser; here it is not kept.
      if (c === -1) return { t: "bad-url", v: "" };
      if (isSpace(c)) {
        while (isSpace(at(i))) i++;
        if (at(i) === 0x29) {
          i++;
          return { t: "url", v };
        }
        return badUrl();
      }
      if (c === 0x22 || c === 0x27 || c === 0x28 || c <= 0x08 || c === 0x0b || (c >= 0x0e && c <= 0x1f) || c === 0x7f)
        return badUrl();
      if (c === 0x5c) {
        if (!validEscape(i)) return badUrl();
        i++;
        v += escape();
        continue;
      }
      v += text[i++];
    }
  };
  const identLike = (): Token => {
    const v = name();
    if (at(i) !== 0x28) return { t: "ident", v };
    i++;
    if (v.toLowerCase() !== "url") return { t: "function", v };
    while (isSpace(at(i)) && isSpace(at(i + 1))) i++;
    const next = isSpace(at(i)) ? at(i + 1) : at(i);
    return next === 0x22 || next === 0x27 ? { t: "function", v } : url();
  };

  while (i < length) {
    const c = at(i);
    if (c === 0x2f && at(i + 1) === 0x2a) {
      const close = text.indexOf("*/", i + 2);
      i = close < 0 ? length : close + 2;
    } else if (isSpace(c)) {
      while (isSpace(at(i))) i++;
      // Space, a comment, space: one space, as it is written back.
      if (out[out.length - 1]?.t !== "ws") out.push({ t: "ws", v: " " });
    } else if (c === 0x22 || c === 0x27) {
      i++;
      out.push(string(c));
    } else if (c === 0x23) {
      i++;
      if (isName(at(i)) || validEscape(i)) {
        const id = startsIdent(i);
        out.push({ t: "hash", v: name(), id });
      } else out.push({ t: "delim", v: "#" });
    } else if (c === 0x2b || c === 0x2e) {
      if (startsNumber(i)) out.push(numeric());
      else out.push({ t: "delim", v: text[i++]! });
    } else if (c === 0x2d) {
      if (startsNumber(i)) out.push(numeric());
      else if (at(i + 1) === 0x2d && at(i + 2) === 0x3e) {
        i += 3;
        out.push({ t: "cdc", v: "-->" });
      } else if (startsIdent(i)) out.push(identLike());
      else out.push({ t: "delim", v: text[i++]! });
    } else if (c === 0x3c) {
      if (text.startsWith("!--", i + 1)) {
        i += 4;
        out.push({ t: "cdo", v: "<!--" });
      } else out.push({ t: "delim", v: text[i++]! });
    } else if (c === 0x40) {
      i++;
      if (startsIdent(i)) out.push({ t: "at", v: name() });
      else out.push({ t: "delim", v: "@" });
    } else if (c === 0x5c) {
      if (validEscape(i)) out.push(identLike());
      else out.push({ t: "delim", v: text[i++]! });
    } else if (isDigit(c)) out.push(numeric());
    else if (isNameStart(c)) out.push(identLike());
    else if ("()[]{},:;".includes(text[i]!)) {
      const mark = text[i++] as Kind;
      out.push({ t: mark, v: mark });
    } else {
      const point = text.codePointAt(i)!;
      i += point > 0xffff ? 2 : 1;
      out.push({ t: "delim", v: String.fromCodePoint(point) });
    }
  }
  return out;
}

// ---- writing tokens --------------------------------------------------------------------------------------------

const hexEscape = (point: number) => `\\${point.toString(16)} `;

/** An identifier in the one way this file writes it: ASCII only, everything else as a hex escape. */
function writeIdent(value: string): string {
  let out = "";
  let index = 0;
  for (const char of value) {
    const c = char.codePointAt(0)!;
    if (c <= 0x1f || c >= 0x7f) out += hexEscape(c);
    else if (isDigit(c) && (index === 0 || (index === 1 && value[0] === "-"))) out += hexEscape(c);
    else if (c === 0x2d && index === 0 && value.length === 1) out += "\\-";
    else if (isLetter(c) || isDigit(c) || c === 0x2d || c === 0x5f) out += char;
    else out += `\\${char}`;
    index++;
  }
  return out;
}

function writeString(value: string): string {
  let out = '"';
  for (const char of value) {
    const c = char.codePointAt(0)!;
    if (c <= 0x1f || c === 0x7f) out += hexEscape(c);
    else if (char === '"' || char === "\\") out += `\\${char}`;
    else out += char;
  }
  return `${out}"`;
}

const FRAGMENT = /^#[A-Za-z0-9_-]+$/;

function writeToken(token: Token): string {
  switch (token.t) {
    case "ident":
      return writeIdent(token.v);
    case "function":
      return `${writeIdent(token.v)}(`;
    case "at":
      return `@${writeIdent(token.v)}`;
    case "hash": {
      if (token.id) return `#${writeIdent(token.v)}`;
      let out = "#";
      for (const char of token.v) {
        const c = char.codePointAt(0)!;
        out +=
          isLetter(c) || isDigit(c) || c === 0x2d || c === 0x5f
            ? char
            : c <= 0x1f || c >= 0x7f
              ? hexEscape(c)
              : `\\${char}`;
      }
      return out;
    }
    case "string":
      return writeString(token.v);
    case "url":
      return FRAGMENT.test(token.v) ? `url(${token.v})` : `url(${writeString(token.v)})`;
    case "percentage":
      return `${token.v}%`;
    case "dimension":
      return token.v + writeIdent(token.unit ?? "");
    default:
      return token.v;
  }
}

const writeTokens = (tokens: readonly Token[]) => tokens.map(writeToken).join("");

/** `tokens` without space at either end. */
function trim(tokens: readonly Token[]): Token[] {
  let from = 0;
  let to = tokens.length;
  while (from < to && tokens[from]!.t === "ws") from++;
  while (to > from && tokens[to - 1]!.t === "ws") to--;
  return tokens.slice(from, to);
}

/** `url("x")` as the one url token it means; null when a `url(` holds anything else. */
function foldUrls(tokens: readonly Token[]): Token[] | null {
  const out: Token[] = [];
  for (let i = 0; i < tokens.length; i++) {
    const token = tokens[i]!;
    if (token.t !== "function" || token.v.toLowerCase() !== "url") {
      out.push(token);
      continue;
    }
    let at = i + 1;
    if (tokens[at]?.t === "ws") at++;
    const target = tokens[at];
    if (target?.t !== "string") return null;
    at++;
    if (tokens[at]?.t === "ws") at++;
    if (tokens[at]?.t !== ")") return null;
    out.push({ t: "url", v: target.v });
    i = at;
  }
  return out;
}

const sameToken = (a: Token, b: Token) =>
  a.t === b.t && a.v === b.v && (a.unit ?? "") === (b.unit ?? "") && !!a.id === !!b.id;

/** Whether `tokens`, written out, are read back as the same tokens: nothing merges, nothing splits. */
function readsBack(tokens: readonly Token[]): boolean {
  const again = foldUrls(tokenize(writeTokens(tokens)));
  return !!again && again.length === tokens.length && again.every((token, index) => sameToken(token, tokens[index]!));
}

/** The text of `tokens` for a message to the user. */
const show = (tokens: readonly Token[]) => writeTokens(trim(tokens)).slice(0, 120);

/** The words of `tokens` with escapes resolved, for a rule that goes by names. */
const words = (tokens: readonly Token[]) =>
  tokens.map((token) => (token.unit ? token.v + token.unit : token.v)).join("");

// ---- parsing ---------------------------------------------------------------------------------------------------

type Decl = { kind: "decl"; name: string; value: Token[]; important: boolean; open: boolean };
type Rule = { kind: "rule"; prelude: Token[]; body: Node[] };
type At = { kind: "at"; name: string; prelude: Token[]; body: Node[] | null };
type Node = Decl | Rule | At;

const CLOSER: Partial<Record<Kind, Kind>> = { "(": ")", function: ")", "[": "]", "{": "}" };

/** CSS Syntax Level 3, section 5, with nested rules: a block holds declarations and rules. */
class Parser {
  removed: Removed[] = [];
  rules = 0;
  stopped = false;
  private pos = 0;
  constructor(private tokens: Token[]) {}

  fail(reason: RemovedReason, text: string) {
    this.removed.push({ reason, text });
  }

  private peek() {
    return this.tokens[this.pos];
  }

  /** Moves one component value, a token or a whole bracketed block, to `out`. False when the text ended inside it. */
  private component(out: Token[]): boolean {
    const first = this.tokens[this.pos++]!;
    out.push(first);
    const close = CLOSER[first.t];
    if (!close) return true;
    const stack = [close];
    while (stack.length && this.pos < this.tokens.length) {
      const token = this.tokens[this.pos++]!;
      out.push(token);
      const inner = CLOSER[token.t];
      if (inner) stack.push(inner);
      else if (token.t === stack[stack.length - 1]) stack.pop();
    }
    return stack.length === 0;
  }

  private space() {
    while (this.peek()?.t === "ws") this.pos++;
  }

  stylesheet(): Node[] {
    const nodes: Node[] = [];
    while (this.pos < this.tokens.length && !this.stopped) {
      const token = this.peek()!;
      if (token.t === "ws" || token.t === "cdo" || token.t === "cdc") this.pos++;
      else {
        const node = token.t === "at" ? this.atRule(0, false) : this.qualifiedRule(0, false);
        if (node) nodes.push(node);
      }
    }
    return nodes;
  }

  /** The block whose `{` is next: its contents, or null when it is one too many or one too deep. */
  private block(depth: number, label: Token[]): Node[] | null {
    if (++this.rules > CSS_LIMITS.rules) {
      this.fail("too-many-rules", show(label));
      this.stopped = true;
      return null;
    }
    if (depth >= CSS_LIMITS.depth) {
      this.component([]);
      this.fail("too-deep", show(label));
      return null;
    }
    this.pos++;
    return this.contents(depth + 1);
  }

  private atRule(depth: number, nested: boolean): At | null {
    const name = this.tokens[this.pos++]!;
    const prelude: Token[] = [];
    for (;;) {
      const token = this.peek();
      if (!token || (token.t === "}" && nested)) return { kind: "at", name: name.v, prelude, body: null };
      if (token.t === ";") {
        this.pos++;
        return { kind: "at", name: name.v, prelude, body: null };
      }
      if (token.t === "{") {
        const body = this.block(depth, [name, ...prelude]);
        return body && { kind: "at", name: name.v, prelude, body };
      }
      this.component(prelude);
    }
  }

  private qualifiedRule(depth: number, nested: boolean): Rule | null {
    const prelude: Token[] = [];
    for (;;) {
      const token = this.peek();
      if (!token || (token.t === "}" && nested) || (token.t === ";" && nested)) {
        if (trim(prelude).length) this.fail("bad-syntax", show(prelude));
        return null;
      }
      if (token.t === "{") {
        const head = trim(prelude);
        // `--x: {...}` is a custom property that lost its way, never a rule.
        if (
          head[0]?.t === "ident" &&
          head[0].v.startsWith("--") &&
          head.find((item) => item.t !== "ws" && item !== head[0])?.t === ":"
        ) {
          this.component([]);
          this.fail("bad-syntax", show(prelude));
          return null;
        }
        const body = this.block(depth, prelude);
        return body && { kind: "rule", prelude, body };
      }
      this.component(prelude);
    }
  }

  /** The contents of a block, up to and with its `}`. */
  private contents(depth: number): Node[] {
    const nodes: Node[] = [];
    while (this.pos < this.tokens.length && !this.stopped) {
      const token = this.peek()!;
      if (token.t === "}") {
        this.pos++;
        return nodes;
      }
      if (token.t === "ws" || token.t === ";") {
        this.pos++;
        continue;
      }
      if (token.t === "at") {
        const rule = this.atRule(depth, true);
        if (rule) nodes.push(rule);
        continue;
      }
      const mark = this.pos;
      const declaration = this.declaration();
      if (declaration) {
        nodes.push(declaration);
        continue;
      }
      this.pos = mark;
      const rule = this.qualifiedRule(depth, true);
      if (rule) nodes.push(rule);
    }
    return nodes;
  }

  /** The declaration that starts here, or null when what starts here is a rule (or nothing): the caller reads it again. */
  private declaration(): Decl | null {
    const name = this.peek();
    if (name?.t !== "ident") return null;
    this.pos++;
    this.space();
    if (this.peek()?.t !== ":") return null;
    this.pos++;
    this.space();
    const custom = name.v.startsWith("--");
    const value: Token[] = [];
    let open = false;
    let braces = false;
    let others = false;
    for (;;) {
      const token = this.peek();
      if (!token || token.t === ";" || token.t === "}") break;
      if (token.t === "{") {
        // `a:hover {` is a rule: a block is the whole value of a property or no part of it.
        if (!custom && others) return null;
        braces = true;
      } else if (token.t !== "ws") {
        if (!custom && braces) return null;
        others = true;
      }
      if (!this.component(value)) open = true;
    }
    let end = value.length;
    while (end > 0 && value[end - 1]!.t === "ws") end--;
    let important = false;
    if (end >= 2 && value[end - 1]!.t === "ident" && value[end - 1]!.v.toLowerCase() === "important") {
      let bang = end - 2;
      while (bang >= 0 && value[bang]!.t === "ws") bang--;
      if (bang >= 0 && value[bang]!.t === "delim" && value[bang]!.v === "!") {
        important = true;
        end = bang;
      }
    }
    return { kind: "decl", name: name.v, value: trim(value.slice(0, end)), important, open };
  }
}

// ---- the rules of the house ------------------------------------------------------------------------------------

/** The property that says whether a theme's CSS applies: `on`, or `paused` while something asks the user. */
export const CUSTOM_CSS_STATE = "--appearance-custom-css";

/** What a theme's keyframes are called in the document, so none of them can stand in for one of the app's. */
export const KEYFRAMES_PREFIX = "agent-theme-";

/**
 * What asks the user something, as the app draws it. While one of these is in the document, no theme's CSS applies.
 * `appearance-css.test.ts` checks each against the component that draws it; a new kind of prompt is marked
 * `data-consent` and needs nothing else.
 */
export const CONSENT_ZONE = [
  // A dialog of the kit, of the platform or of the app's own: confirmations, "Allow full access?", quitting.
  "dialog[open]",
  '[role="dialog"]:not([hidden], .page-modal)',
  '[role="alertdialog"]:not([hidden])',
  '[aria-modal="true"]:not([hidden])',
  // A question of the agent, with its secret fields (question-form.tsx).
  "[data-question-form]",
  // A permission request over the composer (composer.tsx).
  '.composer-wrap > [role="group"]',
  // A question of a running workflow, answered on the Automations page (automations-workflows.tsx).
  ".automations-question",
  // A field for a secret, wherever one is typed.
  'input[type="password"]',
  "[data-consent]",
] as const;

const FORBIDDEN_PROPERTIES = new Set([
  "-webkit-app-region",
  "app-region",
  "behavior",
  "-ms-behavior",
  "-moz-binding",
  // These make the app's own text editable.
  "-webkit-user-modify",
  "user-modify",
]);
// A selector that names what the user is asked is left out and listed, so the author learns it at once. It is not
// what protects a prompt: CONSENT_ZONE is.
const PROTECTED_SELECTOR = /approval|permission|alertdialog|question|consent|secret/i;

const set = (names: string) => new Set(names.split(/\s+/).filter(Boolean));

const FETCHING_FUNCTIONS = set(
  "image-set -webkit-image-set image cross-fade -webkit-cross-fade element -moz-element paint expression src",
);
const VALUE_FUNCTIONS = set(`
  var env attr type
  calc min max clamp round mod rem sin cos tan asin acos atan atan2 pow sqrt hypot log exp abs sign calc-size progress
  sibling-index sibling-count
  rgb rgba hsl hsla hwb lab lch oklab oklch color color-mix light-dark contrast-color
  linear-gradient radial-gradient conic-gradient
  repeating-linear-gradient repeating-radial-gradient repeating-conic-gradient
  translate translatex translatey translatez translate3d scale scalex scaley scalez scale3d
  rotate rotatex rotatey rotatez rotate3d skew skewx skewy matrix matrix3d perspective
  blur brightness contrast drop-shadow grayscale hue-rotate invert opacity saturate sepia
  cubic-bezier steps linear
  inset circle ellipse polygon path rect xywh shape
  repeat minmax fit-content
  counter counters symbols
  anchor anchor-size scroll view
`);
const SELECTOR_FUNCTIONS = set(`
  is where not has matches -webkit-any
  nth-child nth-last-child nth-of-type nth-last-of-type
  lang dir state host host-context slotted part highlight cue picker
  view-transition-group view-transition-image-pair view-transition-old view-transition-new
  active-view-transition-type
`);
const CONDITION_FUNCTIONS = new Set([...VALUE_FUNCTIONS, ...SELECTOR_FUNCTIONS, "selector", "style", "scroll-state"]);

const GROUP_AT_RULES = new Set(["media", "supports", "container", "layer", "scope", "starting-style"]);
const KEYFRAMES_AT_RULES = new Set(["keyframes", "-webkit-keyframes"]);
// The at-rules a keyframes rule may sit in: the ones whose condition holds for the whole document.
const KEYFRAMES_PARENTS = new Set(["media", "supports"]);
const FETCHING_AT_RULES = new Set(["import", "namespace", "charset"]);
// A keyframes rule may not be called what `animation` reads as something else.
const ANIMATION_WORDS = set(`
  none initial inherit unset revert revert-layer default auto
  ease ease-in ease-out ease-in-out linear step-start step-end
  infinite normal reverse alternate alternate-reverse forwards backwards both running paused
  replace add accumulate
`);
const ANIMATION_NAME_PROPERTIES = new Set([
  "animation",
  "animation-name",
  "-webkit-animation",
  "-webkit-animation-name",
]);

const DATA_IMAGE = /^data:image\/(?:png|jpe?g|gif|webp|avif|bmp|x-icon|svg\+xml)[;,]/i;
const PROPERTY_NAME = /^-?[A-Za-z][A-Za-z0-9-]*$/;
const MAX_BRACKETS = 32;

type Verdict = { tokens: Token[] } | { reason: RemovedReason };

/**
 * `tokens` as they are kept, or why they are not. `value` is the value of a declaration, where a url may stand;
 * otherwise a selector or the condition of an at-rule, where a `;` would end it once the rule sits inside another.
 */
function judge(input: readonly Token[], functions: ReadonlySet<string>, value: boolean): Verdict {
  const stack: Kind[] = [];
  for (const token of input) {
    switch (token.t) {
      case "bad-string":
      case "bad-url":
      case "cdo":
      case "cdc":
      case "{":
      case "}":
      case "raw":
        return { reason: "bad-syntax" };
      case ";":
        if (!value) return { reason: "bad-syntax" };
        break;
      case "ident":
        // The switch is this file's alone, to set and to ask about.
        if (token.v === CUSTOM_CSS_STATE) return { reason: "forbidden-property" };
        break;
      case "delim": {
        const c = token.v.charCodeAt(0);
        if (token.v === "\\" || token.v === "!" || c < 0x20 || c === 0x7f) return { reason: "bad-syntax" };
        break;
      }
      case "function": {
        const name = token.v.toLowerCase();
        if (FETCHING_FUNCTIONS.has(name)) return { reason: "fetches" };
        if (name !== "url" && !functions.has(name)) return { reason: "unknown-function" };
        stack.push(")");
        break;
      }
      case "(":
        stack.push(")");
        break;
      case "[":
        stack.push("]");
        break;
      case ")":
      case "]":
        if (stack.pop() !== token.t) return { reason: "bad-syntax" };
        break;
      default:
    }
    if (stack.length > MAX_BRACKETS) return { reason: "bad-syntax" };
  }
  if (stack.length) return { reason: "bad-syntax" };
  const tokens = foldUrls(input);
  if (!tokens) return { reason: "fetches" };
  for (const token of tokens) {
    if (token.t !== "url") continue;
    if (!value) return { reason: "bad-syntax" };
    // Only a part of this document or an image carried in the text itself.
    token.v = token.v.trim();
    if (!FRAGMENT.test(token.v) && !DATA_IMAGE.test(token.v)) return { reason: "fetches" };
  }
  return readsBack(tokens) ? { tokens } : { reason: "bad-syntax" };
}

type Place = {
  /** Whether declarations belong here: inside a style rule, a keyframe or `@scope`. */
  declarations: boolean;
  /** Whether a keyframes rule may sit here. */
  keyframes: boolean;
  /** Inside a keyframe: declarations only, none of them important. */
  frame: boolean;
};

const TOP: Place = { declarations: false, keyframes: true, frame: false };

function keep(nodes: readonly Node[], removed: Removed[], place: Place): Node[] {
  const kept: Node[] = [];
  const drop = (reason: RemovedReason, text: string) => removed.push({ reason, text: text.slice(0, 120) });
  for (const node of nodes) {
    if (node.kind === "decl") {
      const text = `${node.name}: ${show(node.value)}`;
      const custom = node.name.startsWith("--");
      const name = custom ? node.name : node.name.toLowerCase();
      if (!place.declarations || node.open || (place.frame && node.important)) drop("bad-syntax", text);
      else if (custom ? !readsBack([{ t: "ident", v: name }]) : !PROPERTY_NAME.test(name)) drop("bad-syntax", text);
      else if (FORBIDDEN_PROPERTIES.has(name) || name === CUSTOM_CSS_STATE) drop("forbidden-property", node.name);
      else if (!custom && node.value.length === 0) drop("bad-syntax", text);
      else {
        const verdict = judge(node.value, VALUE_FUNCTIONS, true);
        if ("reason" in verdict) drop(verdict.reason, text);
        else kept.push({ kind: "decl", name, value: verdict.tokens, important: node.important, open: false });
      }
      continue;
    }
    if (node.kind === "rule") {
      const prelude = trim(node.prelude);
      if (place.frame) {
        drop("bad-syntax", show(prelude));
        continue;
      }
      if (PROTECTED_SELECTOR.test(words(prelude))) {
        drop("protected-selector", show(prelude));
        continue;
      }
      const verdict = prelude.length ? judge(prelude, SELECTOR_FUNCTIONS, false) : { reason: "bad-syntax" as const };
      if ("reason" in verdict) {
        drop(verdict.reason, show(prelude));
        continue;
      }
      const body = keep(node.body, removed, { declarations: true, keyframes: false, frame: false });
      if (body.length) kept.push({ kind: "rule", prelude: verdict.tokens, body });
      continue;
    }
    const name = node.name.toLowerCase();
    const prelude = trim(node.prelude);
    const text = `@${node.name} ${show(prelude)}`.trim();
    if (FETCHING_AT_RULES.has(name)) {
      drop("forbidden-at-rule", text);
      continue;
    }
    if (place.frame) {
      drop("bad-syntax", text);
      continue;
    }
    if (KEYFRAMES_AT_RULES.has(name)) {
      const called =
        prelude.length === 1 && (prelude[0]!.t === "ident" || prelude[0]!.t === "string") ? prelude[0]! : null;
      if (!place.keyframes || !node.body) drop("unknown-at-rule", text);
      else if (!called || !called.v || ANIMATION_WORDS.has(called.v.toLowerCase()) || !readsBack([called]))
        drop("bad-syntax", text);
      else {
        const frames: Node[] = [];
        for (const frame of node.body) {
          const selector = frame.kind === "rule" ? trim(frame.prelude) : [];
          const plain =
            selector.length > 0 && selector.every((token) => ["ident", "percentage", ",", "ws"].includes(token.t));
          if (frame.kind !== "rule" || !plain || !readsBack(selector)) {
            drop("bad-syntax", frame.kind === "decl" ? frame.name : show(frame.prelude));
            continue;
          }
          const body = keep(frame.body, removed, { declarations: true, keyframes: false, frame: true });
          if (body.length) frames.push({ kind: "rule", prelude: selector, body });
        }
        if (frames.length) kept.push({ kind: "at", name, prelude: [called], body: frames });
      }
      continue;
    }
    if (!GROUP_AT_RULES.has(name) || (!node.body && name !== "layer")) {
      drop("unknown-at-rule", text);
      continue;
    }
    if (PROTECTED_SELECTOR.test(words(prelude))) {
      drop("protected-selector", text);
      continue;
    }
    const verdict = judge(prelude, CONDITION_FUNCTIONS, false);
    if ("reason" in verdict) {
      drop(verdict.reason, text);
      continue;
    }
    if (!node.body) {
      if (verdict.tokens.length) kept.push({ kind: "at", name, prelude: verdict.tokens, body: null });
      else drop("bad-syntax", text);
      continue;
    }
    const body = keep(node.body, removed, {
      declarations: place.declarations || name === "scope",
      keyframes: place.keyframes && KEYFRAMES_PARENTS.has(name),
      frame: false,
    });
    if (body.length) kept.push({ kind: "at", name, prelude: verdict.tokens, body });
  }
  return kept;
}

function write(nodes: readonly Node[], indent: string): string {
  let out = "";
  for (const node of nodes) {
    if (node.kind === "decl") {
      out += `${indent}${writeIdent(node.name)}: ${writeTokens(node.value)}${node.important ? " !important" : ""};\n`;
      continue;
    }
    const head =
      node.kind === "rule"
        ? writeTokens(node.prelude)
        : `@${writeIdent(node.name)}${node.prelude.length ? ` ${writeTokens(node.prelude)}` : ""}`;
    out += node.body ? `${indent}${head} {\n${write(node.body, `${indent}  `)}${indent}}\n` : `${indent}${head};\n`;
  }
  return out;
}

type Read = { nodes: Node[]; css: string; removed: Removed[] };

function read(input: string): Read {
  const parser = new Parser(tokenize(input));
  const parsed = parser.stylesheet();
  const removed = parser.removed;
  const nodes = keep(parsed, removed, TOP);
  return { nodes, css: write(nodes, ""), removed };
}

/** What of `input` is kept, the text of it, and what was left out and why. Never throws. */
function clean(input: string): Read {
  // A character is at least a byte, so the long ones are refused before they are measured.
  const bytes = input.length > CSS_LIMITS.bytes ? input.length : new TextEncoder().encode(input).length;
  if (bytes > CSS_LIMITS.bytes)
    return {
      nodes: [],
      css: "",
      removed: [{ reason: "too-large", text: translate("{count} bytes", { count: bytes }) }],
    };
  try {
    const first = read(input);
    // The proof: what was written is read again, and must be the same rules with nothing left out of them.
    const again = read(first.css);
    if (again.css !== first.css || again.removed.length)
      return {
        nodes: [],
        css: "",
        removed: [...first.removed, { reason: "bad-syntax", text: translate("the result could not be checked") }],
      };
    return first;
  } catch {
    return { nodes: [], css: "", removed: [{ reason: "bad-syntax", text: translate("the parser gave up") }] };
  }
}

/** The CSS that may be saved, and what was left out of `input` and why. Never throws. */
export function sanitizeCss(input: string): Cleaned {
  const { css, removed } = clean(input);
  return { css, removed };
}

// ---- the form the document adopts ------------------------------------------------------------------------------

const raw = (v: string): Token => ({ t: "raw", v });

/** The selector of the root element while nothing asks the user; it adds no specificity. */
const QUIET_ROOT = `:where(:root:not(:has(${CONSENT_ZONE.join(", ")})))`;

/** Everything a transition can run on: none runs while a theme's CSS is paused. */
const STILL = [
  "*",
  "*::before",
  "*::after",
  "*::marker",
  "*::backdrop",
  "*::placeholder",
  "*::file-selector-button",
  "*::details-content",
  "*::checkmark",
  "*::picker-icon",
  "*::scroll-marker",
  "*::scroll-marker-group",
] as const;

/** The parts of `tokens` between commas outside brackets. */
function split(tokens: readonly Token[]): Token[][] {
  const parts: Token[][] = [[]];
  let depth = 0;
  for (const token of tokens) {
    if (token.t === "(" || token.t === "function" || token.t === "[") depth++;
    else if (token.t === ")" || token.t === "]") depth--;
    if (token.t === "," && depth === 0) parts.push([]);
    else parts[parts.length - 1]!.push(token);
  }
  return parts.map(trim);
}

/** The tokens of `selector` outside brackets, with where they are. */
function* outer(selector: readonly Token[]): Generator<[Token, number]> {
  let depth = 0;
  for (let i = 0; i < selector.length; i++) {
    const token = selector[i]!;
    if (token.t === ")" || token.t === "]") depth--;
    if (depth === 0) yield [token, i];
    if (token.t === "(" || token.t === "function" || token.t === "[") depth++;
  }
}

/** Whether `selector` is one compound: no combinator, so it can be about the root element. */
function isCompound(selector: readonly Token[]): boolean {
  if (!selector.length) return false;
  for (const [token] of outer(selector))
    if (token.t === "ws" || (token.t === "delim" && ">+~|".includes(token.v))) return false;
  return true;
}

/** Whether `selector`, one compound, can be about the root element: not when it names another kind of element. */
const canBeRoot = (selector: readonly Token[]) => selector[0]!.t !== "ident" || selector[0]!.v.toLowerCase() === "html";

const LEGACY_PSEUDO_ELEMENTS = new Set(["before", "after", "first-line", "first-letter"]);

/** `selector`, one compound, limited to the root element while nothing asks: `html::before` is `html<quiet>::before`. */
function onQuietRoot(selector: readonly Token[]): Token[] {
  let at = selector.length;
  for (const [token, index] of outer(selector)) {
    if (token.t !== ":") continue;
    const next = selector[index + 1];
    if (next?.t === ":" || (next?.t === "ident" && LEGACY_PSEUDO_ELEMENTS.has(next.v.toLowerCase()))) {
      at = index;
      break;
    }
  }
  return [...selector.slice(0, at), raw(QUIET_ROOT), ...selector.slice(at)];
}

const join = (selectors: Token[][]) =>
  selectors.flatMap((selector, index) => (index ? [raw(", "), ...selector] : selector));

/** `declaration` with the theme's keyframes called what the document calls them. A name inside `var()` is not one. */
function renamed(declaration: Decl, names: ReadonlySet<string>): Decl {
  if (!names.size || !ANIMATION_NAME_PROPERTIES.has(declaration.name)) return declaration;
  const value = [...declaration.value];
  for (const [token, index] of outer(value))
    if ((token.t === "ident" || token.t === "string") && names.has(token.v))
      value[index] = { t: "ident", v: KEYFRAMES_PREFIX + token.v };
  return { ...declaration, value };
}

/**
 * The CSS the document adopts for a theme's `css`, or "" when there is nothing to apply. `css` is cleaned here again,
 * whatever it is, so what comes out is safe for any text.
 *
 * The result has three parts.
 *   1. The switch: CUSTOM_CSS_STATE on the root element, `paused` unless nothing asks the user, and no transition
 *      anywhere while it is paused, so one started by the theme cannot run on over a prompt.
 *   2. The theme's keyframes under names of their own, and its rules inside `@container style(<state>: on)`: the
 *      state is asked of an element's parent, so the rules reach everything below the root element.
 *   3. The rules about the root element itself, which has no parent to ask, each limited to the root while nothing
 *      asks. Only a selector without a combinator, and not one that names another element than `html`, can be about
 *      the root, so these are the only ones written twice.
 */
export function applicableCss(css: string): string {
  const { nodes } = clean(css);
  if (!nodes.length) return "";

  const names = new Set<string>();
  const collect = (list: readonly Node[]) => {
    for (const node of list) {
      if (node.kind !== "at" || !node.body) continue;
      if (KEYFRAMES_AT_RULES.has(node.name)) names.add(node.prelude[0]!.v);
      else if (KEYFRAMES_PARENTS.has(node.name)) collect(node.body);
    }
  };
  collect(nodes);

  /** The keyframes in `list`, renamed, inside the conditions they were written in. */
  const keyframes = (list: readonly Node[]): Node[] =>
    list.flatMap((node): Node[] => {
      if (node.kind !== "at" || !node.body) return [];
      if (KEYFRAMES_AT_RULES.has(node.name))
        return [{ ...node, prelude: [{ t: "ident", v: KEYFRAMES_PREFIX + node.prelude[0]!.v }] }];
      if (!KEYFRAMES_PARENTS.has(node.name)) return [];
      const body = keyframes(node.body);
      return body.length ? [{ ...node, body }] : [];
    });

  /** The rules in `list` for everything below the root element. */
  const below = (list: readonly Node[]): Node[] =>
    list.flatMap((node): Node[] => {
      if (node.kind === "decl") return [renamed(node, names)];
      if (node.kind === "at" && KEYFRAMES_AT_RULES.has(node.name)) return [];
      if (!node.body) return [node];
      const body = below(node.body);
      return body.length ? [{ ...node, body }] : [];
    });

  /**
   * The rules in `list` about the root element. Inside one of them (`inside`), only a selector that says `&` outside
   * brackets: that one is the root element again, so it holds only while nothing asks. `:not(&)` would be everything
   * else, exactly while something does.
   */
  const root = (list: readonly Node[], inside: boolean): Node[] =>
    list.flatMap((node): Node[] => {
      if (node.kind === "decl") return inside ? [renamed(node, names)] : [];
      if (node.kind === "rule") {
        const selectors = split(node.prelude).filter(
          (selector) =>
            isCompound(selector) &&
            canBeRoot(selector) &&
            (!inside || [...outer(selector)].some(([token]) => token.t === "delim" && token.v === "&")),
        );
        if (!selectors.length) return [];
        const body = root(node.body, true);
        if (!body.length) return [];
        return [{ kind: "rule", prelude: join(inside ? selectors : selectors.map(onQuietRoot)), body }];
      }
      // The root element has no container, and a scope is about what is inside it.
      if (!node.body || node.name === "container" || node.name === "scope" || KEYFRAMES_AT_RULES.has(node.name))
        return [];
      const body = root(node.body, inside);
      return body.length ? [{ ...node, body }] : [];
    });

  const still = "transition: none !important;";
  return [
    `:where(:root) { ${CUSTOM_CSS_STATE}: paused !important; }`,
    `:root:not(:has(${CONSENT_ZONE.join(", ")})) { ${CUSTOM_CSS_STATE}: on !important; }`,
    `:root:has(${CONSENT_ZONE.join(", ")}) { ${still} }`,
    `@container style(${CUSTOM_CSS_STATE}: paused) {`,
    // One rule each: a pseudo-element this browser does not know takes only its own rule with it.
    ...STILL.map((selector) => `  ${selector} { ${still} }`),
    "}",
    write(keyframes(nodes), "").trimEnd(),
    // When the root itself was display:none, WebView2 can retain the previous container
    // style for body. End the scope at the same time so the prompt can be laid out.
    `@scope (:root:not(:has(${CONSENT_ZONE.join(", ")}))) {`,
    `@container style(${CUSTOM_CSS_STATE}: on) {`,
    write(below(nodes), "  ").trimEnd(),
    "}",
    "}",
    write(root(nodes, false), "").trimEnd(),
  ]
    .filter(Boolean)
    .join("\n")
    .concat("\n");
}

export const REMOVED_LABEL: Record<RemovedReason, string> = {
  "too-large": msg("The CSS is larger than 64 KiB"),
  "too-deep": msg("Nested more than 8 levels"),
  "too-many-rules": msg("More than 2000 rules"),
  "forbidden-at-rule": msg("At-rule that loads other files"),
  "unknown-at-rule": msg("At-rule Agent does not apply"),
  fetches: msg("Would load something from outside the app"),
  "unknown-function": msg("Function Agent does not apply"),
  "forbidden-property": msg("Property that changes how the window behaves"),
  "protected-selector": msg("Targets approvals, questions, consent or secrets"),
  "bad-syntax": msg("Not valid CSS"),
};
