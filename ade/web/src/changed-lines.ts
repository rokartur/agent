/** Past this many pairs of lines, about 40 ms of work, the changed middle counts as replaced whole. */
const MOST_PAIRS = 4_000_000;

/** How many lines `next` added to `old` and removed from it, in its shortest edit. */
export function changedLines(old: string, next: string) {
  const before = linesOf(old);
  const after = linesOf(next);
  while (before.length > 0 && before[0] === after[0]) {
    before.shift();
    after.shift();
  }
  while (before.length > 0 && before.at(-1) === after.at(-1)) {
    before.pop();
    after.pop();
  }
  const kept = before.length * after.length > MOST_PAIRS ? 0 : keptLines(before, after);
  return { additions: after.length - kept, deletions: before.length - kept };
}

function linesOf(text: string) {
  const lines = text.split("\n");
  if (lines.at(-1) === "") lines.pop();
  return lines;
}

/** The length of the longest common subsequence. */
function keptLines(before: readonly string[], after: readonly string[]) {
  const longest = new Uint32Array(after.length + 1);
  for (const line of before) {
    let diagonal = 0;
    for (let ix = 0; ix < after.length; ix++) {
      const above = longest[ix + 1]!;
      longest[ix + 1] = line === after[ix] ? diagonal + 1 : Math.max(above, longest[ix]!);
      diagonal = above;
    }
  }
  return longest[after.length]!;
}
