import { describe, expect, test } from "vitest";
import {
  codeLanguageLabel,
  continueBlock,
  diffEdit,
  enterAtFence,
  fenceAt,
  filterCodeLanguages,
  indentLines,
  setFenceLanguage,
  surround,
  tokenize,
  CODE_LANGUAGES,
} from "./composer-markdown";

const end = (text: string) => [text, text.length, text.length] as const;

describe("continueBlock", () => {
  test("a new line in a list starts the next item", () => {
    expect(continueBlock(...end("- one"))).toEqual({ text: "- one\n- ", start: 8, end: 8 });
    expect(continueBlock(...end("* one"))).toEqual({ text: "* one\n* ", start: 8, end: 8 });
    expect(continueBlock(...end("1. one"))).toEqual({ text: "1. one\n2. ", start: 10, end: 10 });
    expect(continueBlock(...end("9) nine"))).toEqual({ text: "9) nine\n10) ", start: 12, end: 12 });
    expect(continueBlock(...end("  - a"))).toEqual({ text: "  - a\n  - ", start: 10, end: 10 });
  });

  test("a task continues unchecked and a quote stays a quote", () => {
    expect(continueBlock(...end("- [x] done"))).toEqual({ text: "- [x] done\n- [ ] ", start: 17, end: 17 });
    expect(continueBlock(...end("> quote"))).toEqual({ text: "> quote\n> ", start: 10, end: 10 });
  });

  test("splitting an item moves the rest of the line to the new one", () => {
    expect(continueBlock("- one two", 5, 5)).toEqual({ text: "- one\n- two", start: 8, end: 8 });
    expect(continueBlock("- one two", 5, 9)).toEqual({ text: "- one\n- ", start: 8, end: 8 });
  });

  test("an empty item ends the list, and a nested one moves out a level first", () => {
    expect(continueBlock(...end("- one\n- "))).toEqual({ text: "- one\n", start: 6, end: 6 });
    expect(continueBlock(...end("- a\n  - "))).toEqual({ text: "- a\n- ", start: 6, end: 6 });
    expect(continueBlock(...end("> "))).toEqual({ text: "", start: 0, end: 0 });
    expect(continueBlock(...end("- [ ] "))).toEqual({ text: "", start: 0, end: 0 });
  });

  test("leaves everything else to the field", () => {
    expect(continueBlock(...end("plain"))).toBeNull();
    expect(continueBlock("- one", 1, 1)).toBeNull();
    expect(continueBlock(...end("-not a list"))).toBeNull();
    expect(continueBlock(...end("```\n- in code"))).toBeNull();
  });
});

describe("indentLines", () => {
  test("Tab nests a list item and Shift+Tab moves it back", () => {
    expect(indentLines("- a\n- b", 7, 7, false)).toEqual({ text: "- a\n  - b", start: 9, end: 9 });
    expect(indentLines("- a\n  - b", 9, 9, true)).toEqual({ text: "- a\n- b", start: 7, end: 7 });
    expect(indentLines("- a\n\t- b", 8, 8, true)).toEqual({ text: "- a\n- b", start: 7, end: 7 });
  });

  test("every selected item moves", () => {
    expect(indentLines("- a\n- b\n- c", 5, 11, false)).toEqual({ text: "- a\n  - b\n  - c", start: 7, end: 15 });
  });

  test("an item at the first level and a plain line keep Tab for the window", () => {
    expect(indentLines("- a", 3, 3, true)).toBeNull();
    expect(indentLines("plain", 5, 5, false)).toBeNull();
    expect(indentLines("- a\nplain", 2, 9, false)).toBeNull();
  });

  test("in a code block Tab indents the selected lines and never leaves the field", () => {
    const code = "```\nfoo\nbar\n```";
    expect(indentLines(code, 4, 11, false)).toEqual({ text: "```\n  foo\n  bar\n```", start: 4, end: 15 });
    expect(indentLines("```\n  foo\n  bar\n```", 6, 15, true)).toEqual({ text: code, start: 4, end: 11 });
    expect(indentLines(code, 5, 5, true)).toEqual({ text: code, start: 5, end: 5 });
    expect(indentLines(code, 5, 5, false)).toEqual({ text: "```\n  foo\nbar\n```", start: 7, end: 7 });
  });
});

describe("surround", () => {
  test("a typed opening character wraps the selection and keeps it selected", () => {
    expect(surround("say hello", 4, 9, "*")).toEqual({ text: "say *hello*", start: 5, end: 10 });
    expect(surround("say hello", 4, 9, "(")).toEqual({ text: "say (hello)", start: 5, end: 10 });
    expect(surround("say hello", 4, 9, "`")).toEqual({ text: "say `hello`", start: 5, end: 10 });
    expect(surround("say hello", 4, 9, "<")).toEqual({ text: "say <hello>", start: 5, end: 10 });
  });

  test("nothing is wrapped without a selection, for another key, or across a mention", () => {
    expect(surround("say hello", 4, 4, "*")).toBeNull();
    expect(surround("say hello", 4, 9, "a")).toBeNull();
    expect(surround("see @src/a.ts now", 4, 13, "*")).toBeNull();
    expect(surround("see @src/a.ts now", 0, 6, "(")).toBeNull();
  });
});

describe("fenceAt", () => {
  test("finds the block around the caret with its language", () => {
    const text = "a\n```ts\nx\n```\nb";
    expect(fenceAt(text, 8)).toMatchObject({ info: "ts", infoStart: 5, infoEnd: 7, closed: true });
    expect(fenceAt(text, 3)).toMatchObject({ info: "ts" });
    expect(fenceAt(text, 0)).toBeNull();
    expect(fenceAt(text, text.length)).toBeNull();
  });

  test("a block that never closes runs to the end", () => {
    expect(fenceAt("~~~\nx", 4)).toMatchObject({ info: "", closed: false });
    expect(fenceAt("```js title=a\nx", 15)).toMatchObject({ info: "js title=a", closed: false });
  });

  test("a shorter or different fence does not close a block", () => {
    expect(fenceAt("````\n```\nx", 9)).toMatchObject({ closed: false });
    expect(fenceAt("```\n~~~\nx", 8)).toMatchObject({ closed: false });
  });
});

describe("enterAtFence", () => {
  test("Enter after an opening fence opens a block with its closing fence", () => {
    expect(enterAtFence(...end("```ts"))).toEqual({ text: "```ts\n\n```", start: 6, end: 6 });
    expect(enterAtFence("```\nafter", 3, 3)).toEqual({ text: "```\n\n```\nafter", start: 4, end: 4 });
    expect(enterAtFence("  ```", 5, 5)).toEqual({ text: "  ```\n  \n  ```", start: 8, end: 8 });
  });

  test("Enter inside a block keeps the line's indentation", () => {
    expect(enterAtFence("```\n  foo\n```", 9, 9)).toEqual({ text: "```\n  foo\n  \n```", start: 12, end: 12 });
    expect(enterAtFence(...end("```\ncode"))).toEqual({ text: "```\ncode\n", start: 9, end: 9 });
    expect(enterAtFence("```\na\n\n\nb\n```", 6, 6)).toEqual({ text: "```\na\n\n\n\nb\n```", start: 7, end: 7 });
  });

  test("Enter after a closing fence leaves the block", () => {
    expect(enterAtFence(...end("```\ncode\n```"))).toEqual({ text: "```\ncode\n```\n", start: 13, end: 13 });
  });

  test("a closing fence typed above the one the editor added replaces it", () => {
    expect(enterAtFence("```\ncode\n```\n```", 12, 12)).toEqual({ text: "```\ncode\n```\n", start: 13, end: 13 });
    expect(enterAtFence("```\ncode\n```\n```\nafter", 12, 12)).toEqual({
      text: "```\ncode\n```\n\nafter",
      start: 13,
      end: 13,
    });
  });

  test("Enter after two blank lines at the end of a block leaves it", () => {
    expect(enterAtFence("```\ncode\n\n\n```", 10, 10)).toEqual({ text: "```\ncode\n```\n", start: 13, end: 13 });
    expect(enterAtFence(...end("```\ncode\n\n"))).toEqual({ text: "```\ncode\n```\n", start: 13, end: 13 });
    expect(enterAtFence("```\ncode\n\n\n```\nafter", 10, 10)).toEqual({
      text: "```\ncode\n```\nafter",
      start: 13,
      end: 13,
    });
  });

  test("outside a block and with a selection the field decides", () => {
    expect(enterAtFence(...end("plain"))).toBeNull();
    expect(enterAtFence("```\ncode\n```", 4, 8)).toBeNull();
    expect(enterAtFence(...end("```\ncode\n```\nafter"))).toBeNull();
  });
});

describe("setFenceLanguage", () => {
  test("rewrites only the language of the opening fence", () => {
    expect(setFenceLanguage("```ts\nx\n```", 7, "python")).toEqual({ text: "```python\nx\n```", start: 11, end: 11 });
    expect(setFenceLanguage("```\nx\n```", 4, "rust")).toEqual({ text: "```rust\nx\n```", start: 8, end: 8 });
  });

  test("plain text clears the language unless more follows it", () => {
    expect(setFenceLanguage("```ts\nx\n```", 7, "")).toEqual({ text: "```\nx\n```", start: 5, end: 5 });
    expect(setFenceLanguage('```ts title="a"\nx', 17, "python")?.text).toBe('```python title="a"\nx');
    expect(setFenceLanguage('```ts title="a"\nx', 17, "")?.text).toBe('```text title="a"\nx');
  });

  test("does nothing outside a block", () => {
    expect(setFenceLanguage("plain", 2, "rust")).toBeNull();
  });
});

describe("code languages", () => {
  test("has T3 Code's list, plain text first", () => {
    expect(CODE_LANGUAGES).toHaveLength(43);
    expect(CODE_LANGUAGES[0]).toEqual({ id: "", label: "Plain text" });
    expect(CODE_LANGUAGES.at(-1)).toEqual({ id: "zig", label: "Zig" });
  });

  test("names a language by its alias and keeps an unknown one as typed", () => {
    expect(codeLanguageLabel("ts")).toBe("TypeScript");
    expect(codeLanguageLabel("PY")).toBe("Python");
    expect(codeLanguageLabel("")).toBe("Plain text");
    expect(codeLanguageLabel("nim")).toBe("nim");
  });

  test("search puts the language an alias names first", () => {
    expect(filterCodeLanguages("ts").map((entry) => entry.id)).toEqual(["typescript", "tsx"]);
    expect(filterCodeLanguages("  ").length).toBe(43);
    expect(filterCodeLanguages("zzz")).toEqual([]);
  });
});

describe("tokenize", () => {
  const styled = (text: string) =>
    tokenize(text)
      .filter((token) => token.kind !== "text")
      .map((token) => `${token.kind}:${token.text}`);

  test("covers the text exactly, whatever it holds", () => {
    const samples = [
      "",
      "plain",
      "# Title\n\n- [ ] a **b** `c`\n> q\n---\n```ts\nlet a = 1;\n```\nend",
      "**open\n`open\n[link](",
      "```\nnever closed",
      "a  \n\n\n b\t",
      "~~x~~ *y* _z_ __w__ [t](u) https://a.b/c?d=1 @src/a.ts #12 /skill:x $y @thread:z",
    ];
    for (const sample of samples)
      expect(
        tokenize(sample)
          .map((token) => token.text)
          .join(""),
      ).toBe(sample);
  });

  test("styles block markers", () => {
    expect(styled("# Title")).toEqual(["heading:# Title"]);
    expect(styled("- item")).toEqual(["marker:- "]);
    expect(styled("12. item")).toEqual(["marker:12. "]);
    expect(styled("- [ ] todo")).toEqual(["marker:- ", "task:[ ] "]);
    expect(styled("- [x] done")).toEqual(["marker:- ", "task-done:[x] "]);
    expect(styled("> quoted")).toEqual(["quote:> "]);
    expect(styled("---")).toEqual(["rule:---"]);
    expect(styled("#nospace")).toEqual([]);
  });

  test("styles a code block and leaves its content alone", () => {
    expect(styled("```ts\n**a** @b\n```")).toEqual(["fence:```ts", "code-block:**a** @b", "fence:```"]);
    expect(styled("```\nopen")).toEqual(["fence:```", "code-block:open"]);
  });

  test("styles inline Markdown", () => {
    expect(styled("a **b** c")).toEqual(["strong:**b**"]);
    expect(styled("a __b__ c")).toEqual(["strong:__b__"]);
    expect(styled("a *b* _c_")).toEqual(["em:*b*", "em:_c_"]);
    expect(styled("a ~~b~~")).toEqual(["strike:~~b~~"]);
    expect(styled("a `**b**` c")).toEqual(["code:`**b**`"]);
    expect(styled("[text](https://a.b)")).toEqual(["link:[text](https://a.b)"]);
    expect(styled("see https://a.b/c.")).toEqual(["url:https://a.b/c"]);
  });

  test("leaves unfinished and in-word markers as text", () => {
    expect(styled("**open")).toEqual([]);
    expect(styled("snake_case_name")).toEqual([]);
    expect(styled("2 * 3 * 4")).toEqual([]);
    expect(styled("`open")).toEqual([]);
  });

  test("marks mentions", () => {
    expect(styled("see @src/a.ts and #12 /skill:review $fix @thread:s-1")).toEqual([
      "file:@src/a.ts",
      "pull-request:#12",
      "skill:/skill:review",
      "skill:$fix",
      "thread:@thread:s-1",
    ]);
    expect(styled("- @a.ts")).toEqual(["marker:- ", "file:@a.ts"]);
  });
});

describe("diffEdit", () => {
  test("is the smallest replacement between two texts", () => {
    expect(diffEdit("same", "same")).toBeNull();
    expect(diffEdit("- one", "- one\n- ")).toEqual({ from: 5, to: 5, insert: "\n- " });
    expect(diffEdit("say word now", "say *word* now")).toEqual({ from: 4, to: 8, insert: "*word*" });
    expect(diffEdit("- a\n- ", "- a\n")).toEqual({ from: 4, to: 6, insert: "" });
    expect(diffEdit("aaa", "aa")).toEqual({ from: 2, to: 3, insert: "" });
    expect(diffEdit("", "x")).toEqual({ from: 0, to: 0, insert: "x" });
  });

  test("applying it gives the new text", () => {
    for (const [before, after] of [
      ["```\ncode", "```\ncode\n```"],
      ["  - a\n  - b", "- a\n- b"],
      ["abcabc", "abc"],
      ["x", ""],
    ] as const) {
      const edit = diffEdit(before, after)!;
      expect(before.slice(0, edit.from) + edit.insert + before.slice(edit.to)).toBe(after);
    }
  });

  test("never cuts an emoji in two", () => {
    // Both share the first half of their surrogate pair.
    expect(diffEdit("a😀b", "a😁b")).toEqual({ from: 1, to: 3, insert: "😁" });
    expect(diffEdit("😀", "😀😀")).toEqual({ from: 2, to: 2, insert: "😀" });
  });
});
