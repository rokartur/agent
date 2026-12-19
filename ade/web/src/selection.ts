/** Toggle one row, or extend from the last selected row in display order. */
export function selectRows(
  picked: string[],
  current: string | undefined,
  order: string[],
  id: string,
  rangeSelection: boolean,
) {
  const start = picked.length === 0 && current && order.includes(current) && current !== id ? [current] : picked;
  const from = order.indexOf(start.at(-1) ?? "");
  const to = order.indexOf(id);
  if (rangeSelection && from >= 0 && to >= 0) {
    const range = order.slice(Math.min(from, to), Math.max(from, to) + 1);
    return [...start, ...range.filter((row) => !start.includes(row))];
  }
  return start.includes(id) ? start.filter((row) => row !== id) : [...start, id];
}
