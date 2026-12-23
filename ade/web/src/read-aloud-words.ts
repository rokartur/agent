// Which word sounds when, in a sound the app made. The word timing model (ade/tauri/src/speech/reading.rs) finds the
// words written in the Latin alphabet; every other word, and every word without that model, is placed by an estimate
// between the ones it found. How a word is spelled for the model follows T3 Code's apps/server/src/speech/
// SpeechAligner.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc (Copyright 2026 T3 Tools Inc., MIT).

/** A word of a text; `start` is where it would be as a part of the whole sound. */
export type SpokenWord = { index: number; length: number; start: number };
/** Where a word starts and ends in a sound, in seconds. */
export type WordTime = readonly [number, number];

/** The words of `text`, and where each starts as a part of the whole sound: a voice takes longer over a longer word
 * and rests after a comma or a sentence. */
export function spokenWords(text: string) {
  const words: SpokenWord[] = [];
  if (typeof Intl.Segmenter !== "function") return words;
  let weight = 0;
  for (const { index, segment, isWordLike } of new Intl.Segmenter(undefined, { granularity: "word" }).segment(text)) {
    if (isWordLike) {
      words.push({ index, length: segment.length, start: weight });
      weight += [...segment].length + 1;
    } else if (/[.!?…。！？\n]/.test(segment)) weight += 6;
    else if (/[,;:，；：—–]/.test(segment)) weight += 3;
  }
  // The rest after the last word is not part of the sound.
  const spoken = words.length ? words.at(-1)!.start + words.at(-1)!.length + 1 : 1;
  return words.map((word) => ({ ...word, start: word.start / Math.max(spoken, 1) }));
}

/** Latin letters the model's alphabet writes as others; the rest only lose their marks. */
const SPELLINGS: Record<string, string> = {
  ß: "ss",
  æ: "ae",
  œ: "oe",
  ø: "o",
  đ: "d",
  ð: "d",
  þ: "th",
  ł: "l",
  ı: "i",
  ŋ: "ng",
  ħ: "h",
};

/** `word` in the model's alphabet, lowercase ASCII letters and apostrophes; empty for one it cannot find: a number, or
 * a word with a letter outside the Latin alphabet. */
export function spelling(word: string) {
  let spelled = "";
  for (const letter of word.toLowerCase().normalize("NFKD")) {
    if (/[a-z']/.test(letter)) spelled += letter;
    else if (SPELLINGS[letter]) spelled += SPELLINGS[letter];
    else if (/\p{L}/u.test(letter)) return "";
  }
  return /[a-z]/.test(spelled) ? spelled : "";
}

/** When each of `words` starts in a sound of `duration` seconds: at the time found for it, or spread between the
 * nearest ones that have a time. */
export function wordStarts(words: readonly SpokenWord[], duration: number, times?: readonly (WordTime | null)[]) {
  const starts: number[] = [];
  /** The first word still without a start, and when the word before it ended. */
  let first = 0;
  let after = 0;
  const spread = (end: number, until: number) => {
    const from = words[first]?.start ?? 1;
    const part = (words[end]?.start ?? 1) - from || 1;
    for (; first < end; first++)
      starts[first] = after + ((words[first]!.start - from) / part) * Math.max(until - after, 0);
  };
  words.forEach((_, at) => {
    const time = times?.[at];
    if (!time) return;
    spread(at, time[0]);
    starts[at] = time[0];
    after = time[1];
    first = at + 1;
  });
  spread(words.length, duration);
  return starts;
}
