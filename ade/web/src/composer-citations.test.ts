import { describe, expect, test } from "vitest";
import {
  CITATION_LABEL_CHARS,
  CITATION_MAX_CHARS,
  REPLY_OPENING_CHARS,
  citationKey,
  citationLabel,
  commentPlace,
  insertQuote,
  quoteBlocks,
  quoteMarkdown,
  quotesOf,
  removeQuote,
  replyOpening,
  textOfQuote,
  type QuoteSource,
} from "./composer-citations";

describe("a quote as the draft holds it (CHAT-65)", () => {
  test("every line of the quoted text is a block-quote line, as the thread's citation writes it", () => {
    expect(quoteMarkdown("one\n\ntwo")).toBe("> one\n>\n> two");
    expect(quoteMarkdown("a line")).toBe("> a line");
  });

  test("the quoted text reads back from its lines", () => {
    expect(textOfQuote("> one\n>\n> two")).toBe("one\n\ntwo");
    expect(textOfQuote(">no space")).toBe("no space");
    expect(textOfQuote(quoteMarkdown("  indented\n> nested"))).toBe("  indented\n> nested");
  });

  test("a chip's label is the quote on one line, cut at 64 characters and never inside a character", () => {
    expect(citationLabel("  The build\n\n passes.  ")).toBe("The build passes.");
    const long = "a".repeat(CITATION_LABEL_CHARS + 10);
    expect(citationLabel(long)).toBe(`${"a".repeat(CITATION_LABEL_CHARS)}…`);
    expect(citationLabel("a".repeat(CITATION_LABEL_CHARS))).toBe("a".repeat(CITATION_LABEL_CHARS));
    // A surrogate pair across the cut stays whole: the cut moves before it.
    const emoji = `${"a".repeat(CITATION_LABEL_CHARS - 1)}\u{1F680}tail`;
    expect(citationLabel(emoji)).toBe(`${"a".repeat(CITATION_LABEL_CHARS - 1)}…`);
  });

  test("a citation holds as much as the thread lets a selection cite", () => {
    // `CITATION_MAX` of `transcript-model.ts`, T3 Code's ASSISTANT_CITATION_MAX_TEXT_LENGTH.
    expect(CITATION_MAX_CHARS).toBe(8_000);
  });

  test("a reply carries how the response starts: its first 300 characters", () => {
    expect(replyOpening("  Short answer.\n")).toBe("Short answer.");
    const long = "b".repeat(REPLY_OPENING_CHARS + 50);
    expect(replyOpening(long)).toBe(`${"b".repeat(REPLY_OPENING_CHARS)}…`);
    const emoji = `${"b".repeat(REPLY_OPENING_CHARS - 1)}\u{1F680}tail`;
    expect(replyOpening(emoji)).toBe(`${"b".repeat(REPLY_OPENING_CHARS - 1)}…`);
    expect(replyOpening(" \n ")).toBe("");
  });
});

describe("where a quote goes in the draft", () => {
  test("an empty draft becomes the quote and the line its comment is typed on", () => {
    expect(insertQuote("", 0, "> a\n> b")).toEqual({ text: "> a\n> b\n\n", caret: 9 });
  });

  test("after what is written, a blank line apart, whatever space the draft ended in", () => {
    expect(insertQuote("Why does this", 13, "> q")).toEqual({ text: "Why does this\n\n> q\n\n", caret: 20 });
    expect(insertQuote("Why does this \n\n\n", 17, "> q")).toEqual({ text: "Why does this\n\n> q\n\n", caret: 20 });
  });

  test("at a caret inside the draft the quote is a block of its own, and the caret stays before what followed", () => {
    const next = insertQuote("before\nafter", 6, "> q");
    expect(next.text).toBe("before\n\n> q\n\nafter");
    expect(next.text.slice(next.caret)).toBe("after");
    // The line breaks at the caret are not doubled.
    expect(insertQuote("before\n\nafter", 7, "> q").text).toBe("before\n\n> q\n\nafter");
  });

  test("a reply's quote goes before the whole draft, the caret after it", () => {
    const next = insertQuote("my answer", 0, "> opening", "start");
    expect(next).toEqual({ text: "> opening\n\nmy answer", caret: "> opening\n\nmy answer".length });
    expect(insertQuote("", 0, "> opening", "start")).toEqual({ text: "> opening\n\n", caret: 11 });
  });
});

describe("the quotes of a draft", () => {
  test("each run of block-quote lines is one quote, with its place", () => {
    const text = "intro\n\n> one\n> two\n\ncomment\n\n> three\n";
    expect(quoteBlocks(text)).toEqual([
      { start: 7, end: 18, markdown: "> one\n> two" },
      { start: 29, end: 36, markdown: "> three" },
    ]);
    expect(text.slice(7, 18)).toBe("> one\n> two");
  });

  test("a quote ends where its lines end: at a blank line, at other text, at the end", () => {
    expect(quoteBlocks("> a\ntext\n> b").map((block) => block.markdown)).toEqual(["> a", "> b"]);
    expect(quoteBlocks("> only").map((block) => block.markdown)).toEqual(["> only"]);
    expect(quoteBlocks("no quote > here")).toEqual([]);
  });

  test("lines of a code block are code, not a quote", () => {
    const text = "```\n> not a quote\n```\n\n> a quote";
    expect(quoteBlocks(text).map((block) => block.markdown)).toEqual(["> a quote"]);
  });

  const known = new Map<string, QuoteSource>([
    [citationKey("> one\n> two"), { session: "s", row: 7, turns: 2 }],
    [citationKey("> opening"), { session: "s", row: 9, turns: 3, reply: true }],
  ]);
  const sourceOf = (markdown: string) => known.get(citationKey(markdown)) ?? null;

  test("the quotes the window knows the source of are the chips, in the order they are written", () => {
    const text = "> opening\n\nreply\n\n> one\n> two\n\n> typed by hand\n";
    const quotes = quotesOf(text, sourceOf);
    expect(quotes.map((quote) => [quote.label, quote.source.row, quote.commented])).toEqual([
      ["opening", 9, true],
      ["one two", 7, false],
    ]);
    expect(text.slice(quotes[1]!.start, quotes[1]!.end)).toBe("> one\n> two");
  });

  test("an edited quote is the user's own text: no chip", () => {
    expect(quotesOf("> one\n> two and more\n", sourceOf)).toEqual([]);
  });

  test("a draft too long to style has no chips either", () => {
    const text = `> one\n> two\n\n${"x".repeat(20_001)}`;
    expect(quotesOf(text, sourceOf)).toEqual([]);
  });
});

describe("taking a quote out, and the comment under it", () => {
  test("the quote leaves with the blank line that set it apart; what was typed stays", () => {
    const text = "intro\n\n> q\n\ncomment";
    const [block] = quoteBlocks(text);
    expect(removeQuote(text, block!)).toEqual({ text: "intro\n\ncomment", caret: 7 });
  });

  test("a draft that was only the quote is empty again, and one that ended in it ends in its text", () => {
    const only = "> q\n\n";
    expect(removeQuote(only, quoteBlocks(only)[0]!)).toEqual({ text: "", caret: 0 });
    const last = "intro\n\n> q\n\n";
    expect(removeQuote(last, quoteBlocks(last)[0]!)).toEqual({ text: "intro", caret: 5 });
  });

  test("the comment of a quote is the paragraph under it", () => {
    const text = "> q\n\nfirst line\nsecond line\n\nanother paragraph";
    const place = commentPlace(text, quoteBlocks(text)[0]!);
    expect(place.text).toBe(text);
    expect(text.slice(place.start, place.end)).toBe("first line\nsecond line");
    expect(place.empty).toBe(false);
  });

  test("a quote with nothing under it gets the line its comment is typed on", () => {
    const bare = "> q";
    expect(commentPlace(bare, quoteBlocks(bare)[0]!)).toEqual({ text: "> q\n\n", start: 5, end: 5, empty: true });
    const ready = "> q\n\n";
    expect(commentPlace(ready, quoteBlocks(ready)[0]!)).toEqual({ text: "> q\n\n", start: 5, end: 5, empty: true });
  });

  test("between two quotes the comment gets room of its own", () => {
    const text = "> first\n\n> second\n\n";
    const place = commentPlace(text, quoteBlocks(text)[0]!);
    expect(place).toEqual({ text: "> first\n\n\n\n> second\n\n", start: 9, end: 9, empty: true });
    // The second quote is still a quote of its own.
    expect(quoteBlocks(place.text).map((block) => block.markdown)).toEqual(["> first", "> second"]);
  });
});

describe("the key a quote is remembered by", () => {
  test("the same lines give the same key, and other lines another", () => {
    expect(citationKey("> one")).toBe(citationKey("> one"));
    expect(citationKey("> one")).not.toBe(citationKey("> one "));
    expect(citationKey("> one")).toMatch(/^[0-9a-f]{14}$/u);
  });

  test("the key says nothing of the text", () => {
    const key = citationKey("> the secret plan");
    expect(key).not.toContain("secret");
    expect(key.length).toBe(14);
  });
});
