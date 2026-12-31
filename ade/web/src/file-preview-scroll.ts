// A native scroll track can be much shorter than the logical document. As in
// T3's VirtualTablePreview, cap the track and translate only the mounted rows.
// Allocate no per-row metadata for an unvisited multi-million-line document.
const MAX_TRACK = 8_000_000;
const OVERSCAN = 24;
const clamp = (n: number, max: number) => Math.min(Math.max(0, n), Math.max(0, max));

function track(count: number, row: number, height: number) {
  const content = count * row;
  const size = Math.min(content, MAX_TRACK);
  const end = Math.max(0, size - height);
  return { size, end, scale: end === 0 ? 1 : (content - height) / end };
}

/** The rows in and around the view, with the `pinned` ones wherever they are, in order. */
export function previewRows(count: number, row: number, scrollTop: number, height: number, pinned: number[] = []) {
  const { size, end, scale } = track(count, row, height);
  const top = clamp(scrollTop, end);
  const logical = Math.round(top * scale);
  const offset = logical - top;
  const first = Math.max(0, Math.floor(logical / row) - OVERSCAN);
  // An absolutely positioned overscan row must not extend the track itself.
  const limit = Math.min(count, Math.floor((size + offset) / row), Math.ceil((logical + height) / row) + OVERSCAN);
  const place = (index: number) => ({ index, start: Math.min(index * row - offset, size - row) });
  const apart = [...new Set(pinned)].sort((a, b) => a - b);
  const items = apart.filter((index) => index < first).map(place);
  for (let index = first; index < limit; index++) items.push(place(index));
  items.push(...apart.filter((index) => index >= Math.max(first, limit) && index < count).map(place));
  return { size, items };
}

export function centeredTop(count: number, row: number, index: number, height: number) {
  const { end, scale } = track(count, row, height);
  return clamp(((index + 0.5) * row - height / 2) / scale, end);
}
