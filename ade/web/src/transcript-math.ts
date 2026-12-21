// TeX in a reply (CHAT-48): `$…$` and `\(…\)` inline, `$$…$$`, `\[…\]` and a `math` fence as display math, the way
// T3 Code's `mathRenderingEnabled` reads them. A dollar pair is math only by Pandoc's rule: the opening `$` has a
// non-space after it, the closing one a non-space before it and no digit after it, so "$5 and $10" stays text.

/** Marks an inline code span that holds TeX: the markdown parser keeps a code span's text as it is. */
export const MATH_MARK = "\uE000";
/** Marks display math written inside a line, `$$…$$` mid-paragraph. */
export const DISPLAY_MARK = "\uE001";

export type MathSpan = { tex: string; display: boolean };

/** `markdown` with each inline formula as a marked code span, outside code spans and with `\$` left alone. */
export function markInlineMath(markdown: string) {
  if (!/[$\\]/.test(markdown)) return markdown;
  let out = "";
  let at = 0;
  while (at < markdown.length) {
    const char = markdown[at];
    if (char === "`") {
      // A code span keeps its text: skip to the run of backticks that closes it.
      const run = /^`+/.exec(markdown.slice(at))![0];
      const close = markdown.indexOf(run, at + run.length);
      const end = close < 0 ? at + run.length : close + run.length;
      out += markdown.slice(at, end);
      at = end;
      continue;
    }
    const span = mathAt(markdown, at);
    if (span) {
      out += codeSpan(span.math);
      at = span.end;
      continue;
    }
    if (char === "\\" && at + 1 < markdown.length) {
      out += markdown.slice(at, at + 2);
      at += 2;
      continue;
    }
    out += char;
    at++;
  }
  return out;
}

/** The formula that starts at `at`, and where it ends, or null. */
function mathAt(text: string, at: number): { math: MathSpan; end: number } | null {
  if (text.startsWith("\\(", at)) return closed(text, at, "\\(", "\\)", false);
  if (text.startsWith("\\[", at)) return closed(text, at, "\\[", "\\]", true);
  if (text[at] !== "$" || (at > 0 && text[at - 1] === "\\")) return null;
  if (text[at + 1] === "$") return closed(text, at, "$$", "$$", true);
  // Pandoc's rule for one dollar on each side.
  const first = text[at + 1];
  if (first === undefined || /\s/.test(first)) return null;
  for (let end = at + 2; end < text.length; end++) {
    const char = text[end];
    if (char === "\n" && text[end + 1] === "\n") return null;
    if (char !== "$" || text[end - 1] === "\\") continue;
    // An unescaped dollar that cannot close this span may open the next
    // formula. Never swallow a price and the following formula together.
    if (/\s/.test(text[end - 1]) || /\d/.test(text[end + 1] ?? "")) return null;
    return { math: { tex: text.slice(at + 1, end), display: false }, end: end + 1 };
  }
  return null;
}

function closed(text: string, at: number, open: string, close: string, display: boolean) {
  const end = text.indexOf(close, at + open.length);
  if (end < 0) return null;
  const tex = text.slice(at + open.length, end);
  if (tex.trim() === "" || tex.includes("\n\n")) return null;
  return { math: { tex: tex.trim(), display }, end: end + close.length };
}

/** A code span the parser keeps whole: the TeX is percent-encoded, so no backtick or line break can end it. */
function codeSpan(math: MathSpan) {
  return `\`${MATH_MARK}${math.display ? DISPLAY_MARK : ""}${encodeURIComponent(math.tex)}\``;
}

/** The formula a marked code span holds, or null for any other code span. */
export function markedMath(code: string): MathSpan | null {
  if (!code.startsWith(MATH_MARK)) return null;
  const display = code[1] === DISPLAY_MARK;
  try {
    return { tex: decodeURIComponent(code.slice(display ? 2 : 1)), display };
  } catch {
    return null;
  }
}

/** A line that opens display math on its own lines: `$$` or `\[`, with the formula maybe on the same line. */
export function displayMathAt(lines: readonly string[], at: number): { tex: string; end: number } | null {
  const line = lines[at].trim();
  const [open, close] = line.startsWith("$$") ? ["$$", "$$"] : line.startsWith("\\[") ? ["\\[", "\\]"] : [];
  if (!open || !close) return null;
  const rest = line.slice(open.length);
  // One line: `$$ x^2 $$`, when nothing follows the close.
  const sameLine = rest.indexOf(close);
  if (sameLine >= 0) {
    if (rest.slice(sameLine + close.length).trim() !== "") return null;
    const tex = rest.slice(0, sameLine).trim();
    return tex ? { tex, end: at + 1 } : null;
  }
  const body = [rest];
  for (let ix = at + 1; ix < lines.length; ix++) {
    const current = lines[ix].trim();
    const end = current.indexOf(close);
    if (end >= 0) {
      if (current.slice(end + close.length).trim() !== "") return null;
      body.push(current.slice(0, end));
      const tex = body.join("\n").trim();
      return tex ? { tex, end: ix + 1 } : null;
    }
    body.push(lines[ix]);
  }
  return null;
}
