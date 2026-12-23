// Which word sounds when (VOX-11): how a word is spelled for the word timing model, and the words it does not find.
import { describe, expect, test } from "vitest";
import { spelling, spokenWords, wordStarts, type WordTime } from "./read-aloud-words";

describe("the words of a sound", () => {
  test("are placed by their length and the rests between them", () => {
    const words = spokenWords("One, extraordinary two.");
    expect(words.map((word) => word.index)).toEqual([0, 5, 19]);
    expect(words[0]!.start).toBe(0);
    expect(words[2]!.start - words[1]!.start).toBeGreaterThan(words[1]!.start - words[0]!.start);
    expect(words[2]!.start).toBeLessThan(1);
    expect(spokenWords("")).toEqual([]);
  });

  test("are spelled in plain letters; a number or another alphabet is left to the estimate", () => {
    const spelled = { Café: "cafe", Straße: "strasse", "don't": "don't", Łódź: "lodz", "read.ts": "readts" };
    for (const [word, said] of Object.entries(spelled)) expect(spelling(word)).toBe(said);
    for (const word of ["25", "'", "設定", "привет", "مرحبا", "α1"]) expect(spelling(word), word).toBe("");
  });

  test("start where they were found, and the others spread between them", () => {
    const text = "Alpha beta 25 gamma 設定 終わり";
    const words = spokenWords(text);
    const found = new Map<string, WordTime>([
      ["Alpha", [0.3, 0.6]],
      ["beta", [0.7, 1]],
      ["gamma", [1.6, 2]],
    ]);
    const times = words.map(({ index, length }) => found.get(text.slice(index, index + length)) ?? null);
    const starts = wordStarts(words, 4, times);
    expect(starts.slice(0, 4)).toEqual([0.3, 0.7, 1, 1.6]);
    expect(starts[4]).toBe(2);
    expect(starts).toEqual(starts.toSorted((one, other) => one - other));
    expect(starts.at(-1)).toBeLessThan(4);
    // Nothing found is the estimate over the whole sound.
    const estimate = words.map((word) => word.start * 4);
    wordStarts(words, 4).forEach((start, at) => expect(start).toBeCloseTo(estimate[at]!, 6));
    expect(
      wordStarts(
        words,
        4,
        times.map(() => null),
      ),
    ).toEqual(wordStarts(words, 4));
    expect(wordStarts([], 4)).toEqual([]);
  });

  test("before the first one found have the time up to it", () => {
    const words = spokenWords("設定 delta");
    const times = words.map((_, at): WordTime | null => (at === words.length - 1 ? [0.9, 1.3] : null));
    const starts = wordStarts(words, 2, times);
    expect(starts[0]).toBe(0);
    expect(starts.at(-1)).toBe(0.9);
    for (const start of starts.slice(0, -1)) expect(start).toBeLessThan(0.9);
  });
});
