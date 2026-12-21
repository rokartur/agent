import { expect, test } from "vitest";
import {
  forgetFreshSession,
  hasPreviousSession,
  matchesFreshPrompt,
  previousRows,
  rememberFreshSession,
  withPreviousSession,
} from "./fresh-session";
import type { Row } from "./thread";

test("a prompt received from a second attached client cannot confirm the first send", () => {
  const draft = { text: "My draft", paths: ["/tmp/test/pear.txt"] };
  const event = { type: "user" as const, text: "My draft", attachments: ["pear.txt"] };
  expect(matchesFreshPrompt(draft, event)).toBe(true);
  expect(matchesFreshPrompt(draft, { ...event, text: "Another client" })).toBe(false);
  expect(matchesFreshPrompt(draft, { ...event, attachments: [] })).toBe(false);
  expect(matchesFreshPrompt(draft, { ...event, attachments: ["other.txt"] })).toBe(false);
  expect(matchesFreshPrompt({ ...draft, paths: ["C:\\test\\pear.txt#note"] }, event)).toBe(true);
  expect(matchesFreshPrompt(draft, { type: "turn_start" })).toBe(false);
});

test("a restored clear boundary contains only text and never adopts file or action metadata", () => {
  expect(previousRows()).toEqual([{ kind: "divider", text: "New session", id: -1 }]);
  const row = { role: "user" as const, text: "Turn before clear", id: 8, attachments: ["old.png"] };
  expect(
    previousRows({ rows: [row, { role: "assistant", text: "Prior answer" }], truncated: true, changes: null }),
  ).toEqual([
    { kind: "divider", text: "Earlier messages are available in the previous session.", id: -4 },
    { kind: "user", text: "Turn before clear", id: -3, attachments: [] },
    { kind: "text", text: "Prior answer", id: -2 },
    { kind: "divider", text: "New session", id: -1 },
  ]);
});

test("clear shows only earlier text above a boundary without copying a file, frame or tool action", () => {
  const source: Row[] = [
    { kind: "user", text: "first", id: 0, attachments: ["private.md"] },
    { kind: "html", html: "<b>frame</b>", id: 1 },
    { kind: "tools", calls: [], id: 2 },
    { kind: "text", text: "answer", id: 3 },
    { kind: "image", mime: "image/png", data: "data", id: 4 },
  ];
  const current: Row[] = [{ kind: "user", text: "next", attachments: [], id: 0 }];
  rememberFreshSession("source", "next", source);
  expect(hasPreviousSession("source")).toBe(false);
  expect(hasPreviousSession("next")).toBe(true);
  source.splice(0, source.length);
  expect(withPreviousSession("next", current)).toEqual([
    { kind: "user", text: "first", attachments: [], id: -3 },
    { kind: "text", text: "answer", id: -2 },
    { kind: "divider", text: "New session", id: -1 },
    ...current,
  ]);
  expect(current).toHaveLength(1);
  rememberFreshSession("next", "third", current);
  expect(withPreviousSession("third", []).map((row) => row.kind)).toEqual([
    "user",
    "text",
    "divider",
    "user",
    "divider",
  ]);
  forgetFreshSession("next");
  expect(withPreviousSession("next", current)).toBe(current);
  forgetFreshSession("third");
  expect(hasPreviousSession("third")).toBe(false);
});

test("bounded history keeps recent complete messages and cannot replace a session in place", () => {
  const large: Row[] = [
    { kind: "text", text: "a".repeat(300_000), id: 1 },
    { kind: "text", text: "newest", id: 2 },
  ];
  rememberFreshSession("old", "old", large);
  expect(hasPreviousSession("old")).toBe(false);
  rememberFreshSession("old", "bounded", large);
  expect(withPreviousSession("bounded", [])).toEqual([
    { kind: "divider", text: "Earlier messages are available in the previous session.", id: -3 },
    { kind: "text", text: "newest", id: -2 },
    { kind: "divider", text: "New session", id: -1 },
  ]);
  forgetFreshSession("bounded");
});
