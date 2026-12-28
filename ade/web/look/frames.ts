import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
// Playwright brings a PNG reader; its types do not name it.
// @ts-expect-error -- no types
import { PNG } from "playwright-core/lib/utilsBundle";

type Picture = { width: number; height: number; data: Buffer };
type Area = [left: number, top: number, right: number, bottom: number];

/** The largest step between two colors of a pixel that nobody sees. */
export const SAME = 12;

/** Whether a pixel of `a` has a color that none around its place in `b` has, half a point away at most. */
export function strange(a: Picture, b: Picture, x: number, y: number) {
  const i = (y * a.width + x) * 4;
  for (let c = 0; c < 3; c++) {
    let [least, most] = [255, 0];
    for (let v = Math.max(0, y - 1); v <= Math.min(b.height - 1, y + 1); v++)
      for (let u = Math.max(0, x - 1); u <= Math.min(b.width - 1, x + 1); u++) {
        const value = b.data[(v * b.width + u) * 4 + c]!;
        least = Math.min(least, value);
        most = Math.max(most, value);
      }
    const value = a.data[i + c]!;
    if (value < least - SAME || value > most + SAME) return true;
  }
  return false;
}

/** How much of `area` differs by more than an edge that lies half a point away, and by how much on average. */
function apart(a: Picture, b: Picture, [left, top, right, bottom]: Area) {
  let [count, sum] = [0, 0];
  for (let y = top; y < Math.min(bottom, a.height, b.height); y++)
    for (let x = left; x < Math.min(right, a.width, b.width); x++) {
      const [i, j] = [(y * a.width + x) * 4, (y * b.width + x) * 4];
      const gap = Math.max(...[0, 1, 2].map((c) => Math.abs(a.data[i + c]! - b.data[j + c]!)));
      if (gap > SAME && (strange(a, b, x, y) || strange(b, a, x, y))) count++;
      sum += gap;
    }
  const all = Math.max(1, (right - left) * (bottom - top));
  return { share: (count / all) * 100, mean: sum / all };
}

/** Where any of the pictures differs from the first. */
function moved(pictures: Picture[]): Area | null {
  const first = pictures[0]!;
  const area: Area = [first.width, first.height, 0, 0];
  for (const picture of pictures.slice(1))
    for (let y = 0; y < first.height; y++)
      for (let x = 0; x < first.width; x++) {
        const i = (y * first.width + x) * 4;
        if ([0, 1, 2].every((c) => Math.abs(first.data[i + c]! - picture.data[i + c]!) <= 2)) continue;
        area[0] = Math.min(area[0], x);
        area[1] = Math.min(area[1], y);
        area[2] = Math.max(area[2], x + 1);
        area[3] = Math.max(area[3], y + 1);
      }
  return area[2] > area[0] ? area : null;
}

/** Says how the frames of a movement differ, also when the app's come a frame earlier or later, and draws them. */
export function compareFrames(name: string, count: number) {
  const out = process.env.LOOK_OUT!;
  const read = (side: string) =>
    Array.from({ length: count }, (_, frame) => join(out, `${name}-${frame}.${side}.png`))
      .filter((path) => existsSync(path))
      .map((path) => PNG.sync.read(readFileSync(path)) as Picture);
  const [web, gpui] = [read("web"), read("gpui")];
  if (web.length < count || gpui.length < count) return console.log(`${name}: a frame is missing`);
  // What the rest looks like, wherever it is: what never moves too.
  const [last, own] = [web[count - 1]!, gpui[count - 1]!];
  const box: Area = [last.width, last.height, 0, 0];
  let seen = 0;
  for (let y = 0; y < Math.min(last.height, own.height); y++)
    for (let x = 0; x < Math.min(last.width, own.width); x++) {
      const i = (y * last.width + x) * 4;
      const j = (y * own.width + x) * 4;
      if ([0, 1, 2].every((c) => Math.abs(last.data[i + c]! - own.data[j + c]!) <= SAME)) continue;
      if (!strange(last, own, x, y) && !strange(own, last, x, y)) continue;
      seen++;
      [box[0], box[1], box[2], box[3]] = [Math.min(box[0], x), Math.min(box[1], y), Math.max(box[2], x + 1), Math.max(box[3], y + 1)];
    }
  if (seen > 40) console.log(`REST ${name}: ${seen} pixels within ${(box[2] - box[0]) / 2}×${(box[3] - box[1]) / 2} at ${box[0] / 2},${box[1] / 2}`);
  if (count === 1) return;
  const areas = [moved(web), moved(gpui)].filter((area) => area !== null);
  if (!areas.length) return console.log(`${name}: nothing moves`);
  const area = [0, 1, 2, 3].map((side) => (side < 2 ? Math.min : Math.max)(...areas.map((area) => area[side]!))) as Area;
  if (!areas[1] || areas.length < 2 || !moved(web) || !moved(gpui)) console.log(`${name}: moves only in ${moved(web) ? "the page" : "the app"}`);
  const lags = [-1, 0, 1].map((lag) => {
    const frames = web.map((picture, frame) => {
      const other = gpui[frame + lag];
      return other ? apart(picture, other, area) : null;
    });
    const known = frames.filter((frame) => frame !== null);
    return { lag, frames, sum: known.reduce((sum, frame) => sum + frame.mean, 0) / known.length };
  });
  const best = lags.reduce((best, lag) => (lag.sum < best.sum ? lag : best));
  const now = lags[1]!;
  // A movement as a whole may begin a frame apart: the page draws the start of some once more before it moves them.
  const worst = Math.max(...best.frames.map((frame) => frame?.share ?? 0));
  const mark = worst < 0.3 ? "ok " : "OFF";
  console.log(
    `${mark} ${name}: worst ${worst.toFixed(1)}% of ${(area[2] - area[0]) / 2}×${(area[3] - area[1]) / 2} at ${area[0] / 2},${area[1] / 2}` +
      (best.lag ? `, best a frame ${best.lag > 0 ? "later" : "earlier"} (${best.sum.toFixed(2)} for ${now.sum.toFixed(2)})` : "") +
      `; ${best.frames.map((frame) => frame?.share.toFixed(1) ?? "-").join(" ")}`,
  );
  // Every other frame, up to where nothing moves any more.
  const shown = [0, 1, 2, 3, 4, 5, 6, 8, 10, 12, 16, 20, 25].filter((frame) => frame < count);
  const [wide, high] = [area[2] - area[0], area[3] - area[1]];
  const sheet = new PNG({ width: shown.length * (wide + 8), height: 3 * (high + 8) }) as Picture;
  sheet.data.fill(200);
  shown.forEach((frame, column) => {
    for (let y = 0; y < high; y++)
      for (let x = 0; x < wide; x++) {
        const at = (picture: Picture) => ((area[1] + y) * picture.width + area[0] + x) * 4;
        const [a, b] = [web[frame]!, gpui[frame]!];
        const put = (row: number, color: number[]) =>
          sheet.data.set([...color, 255], ((row * (high + 8) + y) * sheet.width + column * (wide + 8) + x) * 4);
        const [one, two] = [a, b].map((picture) => [...picture.data.subarray(at(picture), at(picture) + 3)]);
        put(0, one!);
        put(1, two!);
        put(2, one!.map((value, c) => 255 - Math.min(255, Math.abs(value - two![c]!) * 4)));
      }
  });
  writeFileSync(join(out, `${name}.png`), PNG.sync.write(sheet));
}
