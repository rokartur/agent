"use strict";
// Pairs ADE's transcript shots with the T3 Code 6517 reference shots of the same name, which it only reads:
//   node ade-transcript.compare.cjs RUN_DIR REFERENCE_SHOTS WEB_DIR
// Writes RUN_DIR/comparison: the whole window side by side, blended and differenced, the same for the transcript lane
// (the chat column with the minimap margin, from the top of the thread to the composer), the lane's lines of ink
// matched one by one, and the controls both windows name alike. Prints a summary; exits 1 when a pair is missing or
// the size, scale or theme of a pair differ.
const fs = require("node:fs");
const path = require("node:path");

const [run, reference, web] = process.argv.slice(2);
if (!run || !reference || !web) throw new Error("usage: ade-transcript.compare.cjs RUN_DIR REFERENCE_SHOTS WEB_DIR");
const { PNG } = require(path.join(web, "node_modules/playwright-core/lib/utilsBundle.js"));
const out = path.join(run, "comparison");
fs.mkdirSync(out, { recursive: true });
const ade = path.join(run, "adeshots");
const names = fs.readdirSync(ade).filter((file) => file.endsWith(".png")).sort();
const problems = [];
const measures = [];

const read = (dir, file) => fs.readFileSync(path.join(dir, file));
const json = (dir, file) => JSON.parse(read(dir, file.replace(/\.png$/, ".json")));

function crop(image, x, y, width, height) {
  const part = new PNG({ width, height });
  PNG.bitblt(image, part, x, y, width, height, 0, 0);
  return part;
}

/** Side by side, the 50% blend, and the difference: changed pixels red over a faded copy of the reference. */
function compare(A, B, prefix, name) {
  const width = Math.min(A.width, B.width);
  const height = Math.min(A.height, B.height);
  const blend = new PNG({ width, height });
  const diff = new PNG({ width, height });
  const side = new PNG({ width: A.width + B.width + 8, height: Math.max(A.height, B.height) });
  side.data.fill(128);
  let changed = 0;
  let absolute = 0;
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const a = (y * A.width + x) * 4;
      const b = (y * B.width + x) * 4;
      const o = (y * width + x) * 4;
      let delta = 0;
      for (let c = 0; c < 3; c++) {
        const d = Math.abs(A.data[a + c] - B.data[b + c]);
        delta += d;
        blend.data[o + c] = Math.round((A.data[a + c] + B.data[b + c]) / 2);
      }
      absolute += delta;
      const grey = Math.round((A.data[a] + A.data[a + 1] + A.data[a + 2]) / 3);
      const faded = Math.round(255 - (255 - grey) * 0.25);
      diff.data[o] = delta > 24 ? 230 : faded;
      diff.data[o + 1] = delta > 24 ? 30 : faded;
      diff.data[o + 2] = delta > 24 ? 30 : faded;
      blend.data[o + 3] = diff.data[o + 3] = 255;
      if (delta > 24) changed++;
    }
  PNG.bitblt(A, side, 0, 0, A.width, A.height, 0, 0);
  PNG.bitblt(B, side, 0, 0, B.width, B.height, A.width + 8, 0);
  fs.writeFileSync(path.join(out, `${prefix}pair-${name}`), PNG.sync.write(side));
  fs.writeFileSync(path.join(out, `${prefix}overlay-${name}`), PNG.sync.write(blend));
  fs.writeFileSync(path.join(out, `${prefix}diff-${name}`), PNG.sync.write(diff));
  const pixels = width * height;
  return { width, height, changedPercent: +((100 * changed) / pixels).toFixed(2), mae: +(absolute / (3 * pixels)).toFixed(3) };
}

/** The lines of ink in a lane: runs of rows with a pixel off the lane's commonest colour, and their left and right. */
function bands(image) {
  const counts = new Map();
  for (let i = 0; i < image.data.length; i += 4 * 7) {
    const key = (image.data[i] << 16) | (image.data[i + 1] << 8) | image.data[i + 2];
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const background = [...counts].sort((a, b) => b[1] - a[1])[0][0];
  const bg = [background >> 16, (background >> 8) & 255, background & 255];
  const found = [];
  let open = null;
  for (let y = 0; y < image.height; y++) {
    let left = -1;
    let right = -1;
    for (let x = 0; x < image.width; x++) {
      const i = (y * image.width + x) * 4;
      const delta = Math.abs(image.data[i] - bg[0]) + Math.abs(image.data[i + 1] - bg[1]) + Math.abs(image.data[i + 2] - bg[2]);
      if (delta > 30) {
        if (left < 0) left = x;
        right = x;
      }
    }
    if (left >= 0) {
      if (!open) open = { y0: y, y1: y, x0: left, x1: right };
      else Object.assign(open, { y1: y, x0: Math.min(open.x0, left), x1: Math.max(open.x1, right) });
    } else if (open) {
      found.push(open);
      open = null;
    }
  }
  if (open) found.push(open);
  return found.map((band) => ({ ...band, h: band.y1 - band.y0 + 1 }));
}

/** The lane of each window: the chat column with 48 px each side for the minimap, from the thread's top to the
 * composer. T3 Code's comes from its composer and Conversation region, ADE's from the rows it measured. */
function laneOf(shot, image, kind) {
  if (kind === "t3") {
    const form = shot.geometry.find((g) => g.tag === "form");
    const region = shot.geometry.find((g) => g.role === "region" && g.name.startsWith("Conversation"));
    if (!form || !region) return null;
    return { x: form.x, w: form.w, top: region.y, bottom: form.y };
  }
  const t = shot.transcript;
  if (!t?.lane || !t.log) return null;
  return { x: t.lane.x, w: t.lane.w, top: t.log.y, bottom: t.composer ? t.composer.y : t.log.y + t.log.h };
}

function laneCrop(image, lane) {
  const x = Math.max(0, Math.round(lane.x - 48));
  const right = Math.min(image.width, Math.round(lane.x + lane.w + 48));
  const top = Math.max(0, Math.round(lane.top));
  const bottom = Math.min(image.height, Math.round(lane.bottom));
  return { image: crop(image, x, top, right - x, bottom - top), x, top };
}

/** Controls both windows name alike, by their position in the lane. */
const NAMES = [/^Worked for/, /^Working for/, /^Previous turn$/, /^Next turn$/, /^Copy code$/, /^Copy message$/, /^Copy prompt link$/, /^Fork from this response$/, /^Reply to this response$/, /^Dismiss error$/, /^Turn 14: notes on the palette module$/];
function controls(shot, lane) {
  return shot.geometry
    .filter((g) => NAMES.some((re) => re.test(g.name)) && g.y >= lane.top - 1 && g.y < lane.bottom)
    .map((g) => ({ name: g.name, tag: g.tag, dx: +(g.x - lane.x).toFixed(2), dy: +(g.y - lane.top).toFixed(2), w: g.w, h: g.h, font: `${g.fontSize}/${g.lineHeight} ${g.fontWeight}`, color: g.color }));
}

for (const name of names) {
  if (!fs.existsSync(path.join(reference, name))) {
    problems.push(`${name}: no reference shot`);
    continue;
  }
  const A = PNG.sync.read(read(reference, name));
  const B = PNG.sync.read(read(ade, name));
  const ref = json(reference, name);
  const app = json(ade, name);
  if (A.width !== B.width || A.height !== B.height || ref.dpr !== 2 || app.dpr !== 2 || ref.scheme !== app.actualTheme) {
    problems.push(`${name}: size, scale or theme ${JSON.stringify([A.width, A.height, ref.dpr, ref.scheme, B.width, B.height, app.dpr, app.actualTheme])}`);
    continue;
  }
  const [, state, width, height, theme] = name.match(/^(.*)-(\d+)x(\d+)-(light|dark)\.png$/);
  const whole = compare(A, B, "", name);
  const refLane = laneOf(ref, A, "t3");
  const adeLane = laneOf(app, B, "ade");
  let lane = null;
  const lines = [];
  if (refLane && adeLane) {
    const a = laneCrop(A, refLane);
    const b = laneCrop(B, adeLane);
    // A thread scrolled to its end lines up at the composer, one that grows from its prompt at the thread's top.
    const bottom = state === "long";
    const height = Math.min(a.image.height, b.image.height);
    const width = Math.min(a.image.width, b.image.width);
    const pa = crop(a.image, 0, bottom ? a.image.height - height : 0, width, height);
    const pb = crop(b.image, 0, bottom ? b.image.height - height : 0, width, height);
    lane = { align: bottom ? "bottom" : "top", t3: refLane, ade: adeLane, ...compare(pa, pb, "lane-", name) };
    const ba = bands(pa);
    const bb = bands(pb);
    lines.push(`# ${name}: lane lines of ink, y from the ${lane.align === "top" ? "thread's top" : "crop's top"} (T3 | ADE | delta)`);
    lines.push(`# lane T3 x=${refLane.x} w=${refLane.w} top=${refLane.top} bottom=${refLane.bottom}; ADE x=${adeLane.x} w=${adeLane.w} top=${adeLane.top} bottom=${adeLane.bottom}`);
    for (let i = 0; i < Math.max(ba.length, bb.length); i++) {
      const r = ba[i];
      const d = bb[i];
      const fmt = (band) => (band ? `y ${String(band.y0).padStart(4)} h ${String(band.h).padStart(3)} x ${String(band.x0).padStart(4)}..${String(band.x1).padEnd(4)}` : "-".padEnd(29));
      const delta = r && d ? `dy ${d.y0 - r.y0} dh ${d.h - r.h} dx0 ${d.x0 - r.x0} dx1 ${d.x1 - r.x1}` : "";
      lines.push(`${String(i).padStart(3)} ${fmt(r)} | ${fmt(d)} | ${delta}`);
    }
    lines.push("", "# controls named alike (position in the lane)");
    lines.push(`T3  ${JSON.stringify(controls(ref, refLane))}`);
    lines.push(`ADE ${JSON.stringify(controls(app, adeLane))}`);
    fs.writeFileSync(path.join(out, `lines-${name.replace(/\.png$/, ".txt")}`), lines.join("\n") + "\n");
    lane.lines = { t3: ba.length, ade: bb.length };
  } else problems.push(`${name}: no lane ${JSON.stringify({ t3: !!refLane, ade: !!adeLane })}`);
  measures.push({ name, state, width: +width, height: +height, theme, whole, lane });
}

fs.writeFileSync(path.join(out, "measures.json"), JSON.stringify(measures, null, 1));
for (const m of measures)
  console.log(
    `${m.name.padEnd(36)} whole ${String(m.whole.changedPercent).padStart(6)}% mae ${String(m.whole.mae).padStart(7)}` +
      (m.lane ? ` | lane(${m.lane.align}) ${String(m.lane.changedPercent).padStart(6)}% mae ${String(m.lane.mae).padStart(7)} lines T3 ${m.lane.lines.t3} ADE ${m.lane.lines.ade}` : ""),
  );
for (const problem of problems) console.error(`PROBLEM ${problem}`);
if (problems.length) process.exitCode = 1;
