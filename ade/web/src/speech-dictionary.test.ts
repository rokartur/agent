import { expect, test, vi } from "vitest";
import { correctSpeech, parseDictionary, speechHints, vocabulary, dictionaryKey } from "./speech-dictionary";
const words = Array.from({ length: 100 }, (_, i) => ({ term: "word " + i, aliases: [] }));
test("the 101st entry, ninth alias, duplicate or invalid term is rejected before saving", () => {
  expect(parseDictionary(words)).toEqual(words);
  expect(parseDictionary([...words, { term: "last", aliases: [] }])).toBeNull();
  expect(parseDictionary([{ term: "a", aliases: words.slice(0, 9).map((x) => x.term) }])).toBeNull();
  for (const term of [" ", 42, null, "ó", " x ".repeat(100)])
    expect(parseDictionary([{ term, aliases: ["o\u0301"] }])).toBeNull();
  expect(
    parseDictionary([
      { term: "Pi", aliases: [] },
      { term: "PI ", aliases: [] },
    ]),
  ).toBeNull();
});
test("project spellings win, self-contained words only and no cascades or regex interpolation", () => {
  const project = [
    { term: "Agent", aliases: ["agent app", "personal"] },
    { term: "C++", aliases: ["cee plus"] },
  ];
  const personal = [
    { term: "Personal", aliases: ["app"] },
    { term: "ART", aliases: ["agent app", "painter"] },
  ];
  expect(correctSpeech("Agent APP cee plus app painter artwork. 画agent画", personal, project)).toBe(
    "Agent C++ app ART artwork. 画Agent画",
  );
  expect(correctSpeech("C+++ $$$", [], [{ term: "$&", aliases: ["$$$"] }])).toBe("C+++ $&");
  expect(dictionaryKey("one")).not.toBe(dictionaryKey("two"));
  expect(dictionaryKey()).not.toBe(dictionaryKey("one"));
  expect(vocabulary(words, project).has("word 98")).toBe(false);
  expect(vocabulary(words, project).has("word 97")).toBe(true);
});

test("a cloud provider hears the project's name and each term once, not the aliases", () => {
  const kept = new Map([
    [dictionaryKey(), JSON.stringify([{ term: "Pi", aliases: ["pie"] }])],
    [dictionaryKey("/work/agent"), JSON.stringify([{ term: "Świerk", aliases: ["shweerk"] }])],
  ]);
  vi.stubGlobal("localStorage", { getItem: (key: string) => kept.get(key) ?? null });
  expect(speechHints("/work/agent")).toEqual(["agent", "Świerk", "Pi"]);
  expect(speechHints("C:\\work\\agent\\")).toEqual(["agent", "Pi"]);
  expect(speechHints()).toEqual(["Pi"]);
  vi.unstubAllGlobals();
});
