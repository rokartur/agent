// TeX in a reply (CHAT-48): which dollars are math, and how a formula survives the markdown parser.
import { describe, expect, test } from "vitest";
import { displayMathAt, markInlineMath, markedMath, MATH_MARK } from "./transcript-math";

const formulas = (markdown: string) =>
  [...markInlineMath(markdown).matchAll(/`([^`]*)`/g)].map((match) => markedMath(match[1])).filter(Boolean);

describe("inline math", () => {
  test("$…$, \\(…\\) and $$…$$ within a line are formulas", () => {
    expect(formulas("Area $\\pi r^2$ and \\(e^{i\\pi}\\) or $$\\sum_i x_i$$.")).toEqual([
      { tex: "\\pi r^2", display: false },
      { tex: "e^{i\\pi}", display: false },
      { tex: "\\sum_i x_i", display: true },
    ]);
  });

  test("amounts stay text: a closing dollar needs a non-space before it and no digit after it", () => {
    for (const text of ["It costs $5 i $10.", "Between $5 and $10 a month", "$20,000 and $30,000", "$ x $"])
      expect(markInlineMath(text)).toBe(text);
  });

  test("a formula after two prices starts at its own dollar", () => {
    expect(formulas("Costs $5 and $10. Area $\\pi r^2$ or $x+1$.")).toEqual([
      { tex: "\\pi r^2", display: false },
      { tex: "x+1", display: false },
    ]);
  });

  test("an escaped dollar and a code span stay as written", () => {
    expect(markInlineMath("Pay \\$5 or `$x$` here")).toBe("Pay \\$5 or `$x$` here");
    expect(markInlineMath("``a ` $x$ ``")).toBe("``a ` $x$ ``");
  });

  test("a formula with backticks or a line break comes back whole", () => {
    const marked = markInlineMath("Then $a`b\nc$ holds");
    expect(marked).not.toContain("\n");
    expect(marked.startsWith(`Then \`${MATH_MARK}`)).toBe(true);
    expect(formulas("Then $a`b\nc$ holds")).toEqual([{ tex: "a`b\nc", display: false }]);
  });

  test("a code span that is not a formula reads as none", () => {
    expect(markedMath("plain code")).toBeNull();
  });
});

describe("display math on its own lines", () => {
  test("$$ and \\[ open a block that ends at its close", () => {
    expect(displayMathAt(["$$", "x^2", "$$", "after"], 0)).toEqual({ tex: "x^2", end: 3 });
    expect(displayMathAt(["$$ a + b $$"], 0)).toEqual({ tex: "a + b", end: 1 });
    expect(displayMathAt(["\\[", "\\int f", "\\]"], 0)).toEqual({ tex: "\\int f", end: 3 });
  });

  test("an unclosed block, an empty one or text after the close is no block", () => {
    expect(displayMathAt(["$$", "x^2"], 0)).toBeNull();
    expect(displayMathAt(["$$$$"], 0)).toBeNull();
    expect(displayMathAt(["$$ a $$ and more"], 0)).toBeNull();
  });
});
