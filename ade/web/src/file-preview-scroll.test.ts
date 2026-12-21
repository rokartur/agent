import { expect, test } from "vitest";
import { previewRows, centeredTop } from "./file-preview-scroll";
test.each([18, 29])("a five-million-row document keeps the first and last row and a centered match at %ipx", (size) => {
  const count = 5_000_000;
  const height = 612;
  const first = previewRows(count, size, 0, height);
  expect(first.size).toBeLessThan(30_000_000);
  expect(first.items.at(0)).toMatchObject({ index: 0, start: 0 });
  const last = previewRows(count, size, first.size - height, height);
  expect(last.items.at(-1)).toMatchObject({ index: count - 1, start: first.size - size });
  for (const index of [1, 300, 1_799_999, count - 2]) {
    const top = Math.round(centeredTop(count, size, index, height));
    const range = previewRows(count, size, top, height);
    const item = range.items.find((row) => row.index === index)!;
    expect(item.start).toBeGreaterThanOrEqual(top - 1);
    expect(item.start + size).toBeLessThanOrEqual(top + height + 1);
    expect(range.items.length).toBeLessThan(150);
    for (const [i, row] of range.items.entries()) {
      if (i > 0) expect(row.start - range.items[i - 1]!.start).toBe(size);
      expect(row.start + size).toBeLessThanOrEqual(range.size);
    }
  }
});

test("normal files keep unscaled rows and clamp overscroll on both ends", () => {
  expect(previewRows(0, 18, 0, 500)).toEqual({ size: 0, items: [] });
  expect(previewRows(1, 18, 50, 500).items).toEqual([{ index: 0, start: 0 }]);
  expect(previewRows(2, 18, -100, 500).items).toEqual([
    { index: 0, start: 0 },
    { index: 1, start: 18 },
  ]);
  const ordinary = previewRows(1000, 18, 510, 500);
  expect(ordinary.size).toBe(18000);
  expect(ordinary.items.find((row) => row.index === 30)?.start).toBe(540);
});
