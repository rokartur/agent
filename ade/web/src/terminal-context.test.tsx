import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { insertQuote, quoteBlocks, removeQuote } from "./composer-citations";
import { TerminalContextInlineChip, terminalQuote } from "./terminal-context";

test("the terminal chip quotes each line and removing it keeps the original message", () => {
  const draft = "Check this";
  const markdown = terminalQuote({ text: "/help\n\n<script>sample</script>", first: 23, last: 25 });
  expect(markdown).toBe("> Terminal output (lines 23–25):\n> /help\n>\n> <script>sample</script>");
  const { text } = insertQuote(draft, draft.length, markdown);
  const html = renderToStaticMarkup(<TerminalContextInlineChip text={text} remove={() => {}} />);
  expect(html).toContain('data-chip="terminal"');
  expect(html).toContain("Terminal output (lines 23–25)");
  expect(html).not.toContain("script");
  expect(removeQuote(text, quoteBlocks(text)[0]!).text).toBe(draft);
});

test("one selected terminal row has a single line label and a quoted example in code has no chip", () => {
  const markdown = terminalQuote({ text: "example", first: 3, last: 3 });
  expect(markdown).toBe("> Terminal output (line 3):\n> example");
  const text = "~~~\n" + markdown + "\n~~~";
  expect(renderToStaticMarkup(<TerminalContextInlineChip text={text} remove={() => {}} />)).toBe("");
});
