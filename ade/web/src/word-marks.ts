/** Where the changed words of a line start and end. */
export type Marks = [start: number, end: number][];

const segmenter = new Intl.Segmenter(undefined, { granularity: "word" });
/** The table below grows by the product of the words that may have changed. */
const MAX_WORDS = 300;
/** How many of the added lines a removed one is held against. */
const NEAR = 8;

/** The words that differ between each removed line and the added line paired with it, by the row of the line, as the
 * kit's DiffReview marks them. Lines that share under half their text are another line, with no marks. */
export function wordMarks(lines: readonly (readonly [mark: string, line: string])[]) {
  const marks = new Map<number, Marks>();
  let at = 0;
  while (at < lines.length) {
    const removed = at;
    while (lines[at]?.[0] === "-") at++;
    const added = at;
    while (lines[at]?.[0] === "+") at++;
    // As many lines as before: each is the next one. Otherwise lines came or went between them, and the likest is it.
    const near = added - removed === at - added ? 1 : NEAR;
    let next = added;
    for (let ix = removed; ix < added; ix++) {
      if (near === 1) next = added + ix - removed;
      let best: (Changed & { ix: number }) | undefined;
      for (let to = next; to < Math.min(at, next + near); to++) {
        const changed = changedWords(lines[ix]![1], lines[to]![1]);
        if (changed && changed.alike > (best?.alike ?? 0)) best = { ...changed, ix: to };
      }
      if (!best) continue;
      marks.set(ix, best.before);
      marks.set(best.ix, best.after);
      next = best.ix + 1;
    }
    if (at === removed) at++;
  }
  return marks;
}

type Changed = NonNullable<ReturnType<typeof changedWords>>;

function changedWords(before: string, after: string) {
  const a = wordsOf(before);
  const b = wordsOf(after);
  const start = sharedStart(a, b);
  const ends = sharedStart(a.slice(start).reverse(), b.slice(start).reverse());
  const old = a.slice(start, a.length - ends);
  const now = b.slice(start, b.length - ends);
  if (old.length > MAX_WORDS || now.length > MAX_WORDS) return null;
  // The most text that `old` from its i-th word and `now` from its j-th share, in order.
  const shared = Array.from({ length: old.length + 1 }, () => new Uint32Array(now.length + 1));
  for (let i = old.length - 1; i >= 0; i--)
    for (let j = now.length - 1; j >= 0; j--)
      shared[i]![j] =
        old[i] === now[j] ? shared[i + 1]![j + 1]! + old[i]!.length : Math.max(shared[i + 1]![j]!, shared[i]![j + 1]!);
  const around = a.slice(0, start).join("").length + a.slice(a.length - ends).join("").length;
  const alike = (2 * (around + shared[0]![0]!)) / (before.length + after.length);
  if (alike < 0.5) return null;
  const changed = { before: [] as Marks, after: [] as Marks, alike };
  let [i, j] = [0, 0];
  let from = a.slice(0, start).join("").length;
  let to = from;
  while (i < old.length || j < now.length) {
    const [was, is] = [old[i] ?? "", now[j] ?? ""];
    if (was === is) {
      from += was.length;
      to += is.length;
      i++;
      j++;
    } else if (j === now.length || (i < old.length && shared[i + 1]![j]! >= shared[i]![j + 1]!)) {
      mark(changed.before, before, from, from + was.length);
      from += was.length;
      i++;
    } else {
      mark(changed.after, after, to, to + is.length);
      to += is.length;
      j++;
    }
  }
  return changed;
}

const wordsOf = (line: string) => Array.from(segmenter.segment(line), ({ segment }) => segment);

function sharedStart(a: readonly string[], b: readonly string[]) {
  let at = 0;
  while (at < a.length && a[at] === b[at]) at++;
  return at;
}

/** Words with only spaces between them are one mark. */
function mark(marks: Marks, line: string, start: number, end: number) {
  const last = marks.at(-1);
  if (last && !line.slice(last[1], start).trim()) last[1] = end;
  else marks.push([start, end]);
}
