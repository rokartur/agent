// A reply's Markdown rendered to a string: code blocks, tables, <details>, Mermaid and math (CHAT-46, 47, 48).
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { segments, TranscriptMarkdown, type MarkdownOptions } from "./transcript-markdown";

const wrapped: MarkdownOptions = { wordWrap: true, math: false };
const render = (text: string, options = wrapped, streaming = false) =>
  renderToStaticMarkup(<TranscriptMarkdown text={text} options={options} streaming={streaming} />);
const kinds = (text: string, math = false) => segments(text, math).map((part) => part.kind);

describe("segments", () => {
  test("a fence at the margin is a code block; one inside a list item stays in its list", () => {
    expect(kinds("Run:\n\n```bash\nls\n```\n\nDone")).toEqual(["markdown", "code", "markdown"]);
    expect(kinds("1. Run\n   ```bash\n   ls\n   ```\n2. Done")).toEqual(["markdown"]);
    expect(segments('```ts title="a.ts"\nconst a = 1;\n```', false)[0]).toEqual({
      kind: "code",
      language: "ts",
      meta: 'title="a.ts"',
      code: "const a = 1;",
      open: false,
    });
  });

  test("a fence still streaming is open to the end", () => {
    expect(segments("```py\nprint(1)", false)).toEqual([
      { kind: "code", language: "py", meta: "", code: "print(1)", open: true },
    ]);
  });

  test("mermaid is a diagram; math fences and $$ blocks are formulas only with math on", () => {
    expect(kinds("```mermaid\ngraph TD; A-->B\n```")).toEqual(["mermaid"]);
    expect(kinds("```math\nx^2\n```", true)).toEqual(["math"]);
    expect(kinds("```math\nx^2\n```", false)).toEqual(["code"]);
    expect(kinds("Sum:\n\n$$\n\\sum x\n$$\n\nend", true)).toEqual(["markdown", "math", "markdown"]);
    expect(kinds("Sum:\n\n$$\n\\sum x\n$$\n\nend", false)).toEqual(["markdown"]);
  });

  test("<details> is one section with its summary; in a fence it stays code", () => {
    const [details] = segments("<details open>\n<summary>Build **log**</summary>\n\nline 1\n\n</details>", false);
    expect(details).toEqual({ kind: "details", summary: "Build log", body: "line 1", open: true });
    expect(kinds("```html\n<details>\n<summary>x</summary>\n</details>\n```")).toEqual(["code"]);
    expect(
      kinds(
        "<details>\n<summary>A</summary>\n\n<details>\n<summary>B</summary>\nin\n</details>\n\nout\n</details>\nafter",
      ),
    ).toEqual(["details", "markdown"]);
  });
});

describe("rendered", () => {
  test("a code block copies its code and opens wrapped as wordWrap says", () => {
    const on = render("```ts\nconst a = 1;\n```");
    expect(on).toContain('aria-label="Copy code"');
    expect(on).toMatch(
      /aria-label="Wrap lines"[^>]*aria-pressed="true"|aria-pressed="true"[^>]*aria-label="Wrap lines"/,
    );
    const off = render("```ts\nconst a = 1;\n```", { wordWrap: false, math: false });
    expect(off).toMatch(
      /aria-label="Wrap lines"[^>]*aria-pressed="false"|aria-pressed="false"[^>]*aria-label="Wrap lines"/,
    );
  });

  test("with math off dollars are text; with it on a formula keeps its TeX as its text", () => {
    expect(render("Area $\\pi r^2$")).not.toContain('role="math"');
    expect(render("Area $\\pi r^2$")).toContain("$\\pi r^2$");
    const on = render("Area $\\pi r^2$ costs $5 i $10", { wordWrap: true, math: true });
    expect(on).toContain('role="math"');
    expect(on).toContain('data-tex="\\pi r^2"');
    expect(on).toContain("costs $5 i $10");
  });

  test("a table cell's formula is its TeX, which the table's export reads", () => {
    const table = render("| f | value |\n| - | - |\n| area | $\\pi r^2$ |", { wordWrap: true, math: true });
    expect(table).toContain('aria-label="Copy table"');
    expect(table).toMatch(/<td[^>]*><span[^>]*data-tex="\\pi r\^2"[^>]*>\\pi r\^2<\/span><\/td>/);
  });

  test("<details> draws as a section that opens; a diagram waits for its end, then shows its source until drawn", () => {
    expect(render("<details>\n<summary>Log</summary>\n\nhidden\n\n</details>")).toMatch(
      /<details[^>]*><summary[^>]*>Log<\/summary>/,
    );
    const diagram = "```mermaid\ngraph TD; A-->B\n```";
    expect(render(diagram, wrapped, true)).toContain('aria-label="Copy code"');
    const drawing = render(diagram);
    expect(drawing).toContain("data-mermaid");
    expect(drawing).toContain("graph TD; A--&gt;B");
  });
});

describe("assistant ui blocks", () => {
  const block = (value: unknown) => "```ui\n" + JSON.stringify(value) + "\n```";
  test("only a real closing fence replaces the source, even while the reply continues", () => {
    const source = block({ title: "Report", row: [{ text: "**Bold**" }, { stat: 42, delta: "−3" }] });
    expect(render(source.slice(0, -3), wrapped, true)).toContain('aria-label="Copy code"');
    const html = render(source, wrapped, true);
    expect(html).toContain("<strong>Report</strong>");
    expect(html).toContain("text-danger");
    expect(html).not.toContain("Copy code");
    expect(render("```ui\n{\n```")).toContain("Copy code");
  });
  test.each([
    [{ col: [{ text: "ok" }, { oops: 0 }] }, "unknown node"],
    [{ stat: true }, "`stat` takes a number or a string"],
    [{ progress: "1" }, "`progress` takes a fraction from 0 to 1"],
    [{ timeline: [["a", 2, 1]] }, "a timeline row ends before it starts"],
    [
      {
        chart: [
          ["", "a"],
          ["b", 2],
        ],
        form: "x",
      },
      "unknown chart form `x`, use `columns`, `bars`, `line` or `heatmap`",
    ],
    [
      {
        chart: [
          ["", "a"],
          ["b", false],
        ],
      },
      "chart values are numbers",
    ],
  ] as const)("keeps the complete source on error %#", (value, message) => {
    const html = render(block(value));
    expect(html).toContain("Copy code");
    expect(html).toContain("ui block: " + message);
    expect(html).not.toContain("data-ui-block");
  });
  test("clamps fractions and draws a flat sparkline and a zero duration", () => {
    const html = render(block([{ progress: 3 }, { spark: [2, 2] }, { timeline: [["build", 3, 3]] }]));
    expect(html).toContain("100%");
    expect(html).toContain("▁▁");
    expect(html).not.toMatch(/NaN|Infinity/);
  });
  test.each(["columns", "bars", "line", "heatmap"])("draws %s and exposes each data point in a table", (form) => {
    const html = render(
      block({
        chart: [
          ["Day", "A", "B"],
          ["Mon", -4, 1],
          ["Tue", 0, null],
        ],
        form,
      }),
    );
    expect(html).toContain('data-ui-chart="' + form + '"');
    expect(html).toContain(">A</th>");
    expect(html).toContain(">-4</td>");
    expect(html).not.toMatch(/NaN|Infinity/);
  });
});
