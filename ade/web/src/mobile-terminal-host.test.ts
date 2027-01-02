// The paired device's side of the terminal contract (MOB-05, plans/ade-t3-evidence/mobile-terminal.md): the six
// calls, the output stream with its ways of ending and coming back, the order of what is typed, and what a refusal
// reads as. The computer here is a `fetch` the test answers.
import { describe, expect, test } from "vitest";
import { createEventParser, problemOf } from "./mobile-terminal-host";
import { TransportError } from "./mobile-transport";

describe("the event parser", () => {
  const parsed = (chunks: string[]) => {
    const events: [string, string][] = [];
    let comments = 0;
    const parser = createEventParser(
      (name, data) => events.push([name, data]),
      () => comments++,
    );
    for (const chunk of chunks) parser(chunk);
    return { events, comments };
  };

  test("reads events whole, however the network cuts them", () => {
    const text = 'event: hello\ndata: {"seq":0}\n\nevent: output\ndata: {"seq":2}\n\n';
    for (let cut = 1; cut < text.length; cut++) {
      expect(parsed([text.slice(0, cut), text.slice(cut)]).events, `cut at ${cut}`).toEqual([
        ["hello", '{"seq":0}'],
        ["output", '{"seq":2}'],
      ]);
    }
  });
});

test.each(["no thread 0a1b", "no session 0a1b"])("%j, from a computer of either age, never shows the id", (said) => {
  const { detail } = problemOf(new TransportError("not_found", said, 404), "Studio");
  expect(detail).toBe("This thread is not on Studio any more, or it is private there.");
});
