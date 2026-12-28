import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { SAME, strange } from "./frames";
// Playwright brings a PNG reader; its types do not name it.
// @ts-expect-error -- no types
import { PNG } from "playwright-core/lib/utilsBundle";

/** Writes <name>.diff.png and says how much of the picture differs, of `area` in pixels of the page when it is given. */
export function compare(name: string, area?: readonly [x: number, y: number, width: number, height: number]) {
  const out = process.env.LOOK_OUT!;
  const [web, gpui] = ["web", "gpui"].map((side) => join(out, `${name}.${side}.png`));
  if (!existsSync(web!) || !existsSync(gpui!)) return console.log(`${name}: a picture is missing`);
  const [a, b] = [PNG.sync.read(readFileSync(web!)), PNG.sync.read(readFileSync(gpui!))];
  const [width, height] = [Math.min(a.width, b.width), Math.min(a.height, b.height)];
  const diff = new PNG({ width, height });
  let [far, near, odd] = [0, 0, 0];
  const [left, top, wide, high] = area ? area.map((side) => side * 2) : [0, 0, width, height];
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const [i, j, k] = [(y * a.width + x) * 4, (y * b.width + x) * 4, (y * width + x) * 4];
      const gap = Math.max(...[0, 1, 2].map((c) => Math.abs(a.data[i + c]! - b.data[j + c]!)));
      if (x >= left! && x < left! + wide! && y >= top! && y < top! + high!) {
        if (gap > 0) near++;
        if (gap > 48) far++;
      }
      // What no edge half a point away explains, marked black.
      const seen = gap > SAME && (strange(a, b, x, y) || strange(b, a, x, y));
      if (seen && x >= left! && x < left! + wide! && y >= top! && y < top! + high!) odd++;
      diff.data.set(gap === 0 ? [255, 255, 255, 255] : seen ? [0, 0, 0, 255] : gap > 48 ? [230, 0, 0, 255] : [255, 200 - gap * 2, 120, 255], k);
    }
  writeFileSync(join(out, `${name}.diff.png`), PNG.sync.write(diff));
  const share = (count: number) => `${((count / (wide! * high!)) * 100).toFixed(2)}%`;
  console.log(`${name}: ${share(far)} differ, ${odd} px odd, ${share(near)} not equal (web ${a.width}×${a.height}, gpui ${b.width}×${b.height})`);
}
