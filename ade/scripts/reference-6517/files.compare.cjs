const fs = require("node:fs");
const path = require("node:path");
const root = process.env.FILES_RUN;
const { PNG } = require(
  path.join(process.env.REF_WEB, "node_modules/playwright-core/lib/utilsBundle.js"),
);
const pairs = fs.readdirSync(path.join(root, "t3shots")).filter((f) => f.endsWith(".png"));
const expectedStates = process.env.FILES_DOCUMENTS ? 14 : 12;
if (pairs.length !== 6 * expectedStates) throw new Error("Missing file preview states");
const out = path.join(root, "comparison"),
  ade = "adeshots";
fs.mkdirSync(out, { recursive: true });
const rows = [];
// Report the complete frame first. Also count every pixel in the union of
// the corresponding file panels, including displacement, borders and chrome.
function geometry(snapshot) {
  const panel = snapshot.geometry.find(
    (item) =>
      item.y === 0 &&
      item.h === snapshot.height &&
      item.x + item.w === snapshot.width &&
      (item.name === "Files" || item.name.startsWith("Workspace panel:")),
  );
  if (!panel) throw new Error("No file panel in " + snapshot.name);
  const divider = snapshot.geometry.find((item) => item.name === "Resize file explorer");
  return { x: panel.x, width: panel.w, divider: divider?.x, top: divider?.y };
}
function measurement(left, top, right, bottom) {
  return {
    left: Math.floor(left),
    top: Math.floor(top),
    right: Math.ceil(right),
    bottom: Math.ceil(bottom),
    changed: 0,
    absolute: 0,
  };
}
function summary(region) {
  const { left, top, right, bottom, changed, absolute } = region;
  const pixels = (right - left) * (bottom - top);
  if (pixels <= 0) throw new Error("Empty comparison");
  return {
    left,
    top,
    right,
    bottom,
    changed,
    pixels,
    changedPercent: +((100 * changed) / pixels).toFixed(2),
    mae: +(absolute / (3 * pixels)).toFixed(3),
  };
}
for (const name of pairs) {
  const read = (group, file) => fs.readFileSync(path.join(root, group, file));
  const A = PNG.sync.read(read("t3shots", name)),
    B = PNG.sync.read(read(ade, name)),
    width = A.width,
    height = A.height;
  const ref = JSON.parse(read("t3shots", name.replace(".png", ".json"))),
    app = JSON.parse(read(ade, name.replace(".png", ".json")));
  if (
    width !== B.width ||
    height !== B.height ||
    ref.dpr !== 2 ||
    app.dpr !== 2 ||
    ref.scheme !== app.actualTheme
  )
    throw new Error(name + " geometry or theme " + JSON.stringify([ref.scheme, app.actualTheme]));
  const t3Panel = geometry(ref),
    adePanel = geometry(app);
  const frame = measurement(0, 0, width, height);
  const panel = measurement(Math.min(t3Panel.x, adePanel.x), 0, width, height);
  const document =
    t3Panel.divider != null && adePanel.divider != null
      ? measurement(
          panel.left,
          Math.min(t3Panel.top, adePanel.top),
          Math.max(t3Panel.divider, adePanel.divider),
          height,
        )
      : null;
  const regions = document ? [frame, panel, document] : [frame, panel];
  const blend = new PNG({ width, height }),
    side = new PNG({ width: width * 2, height });
  for (let i = 0; i < A.data.length; i += 4) {
    let delta = 0;
    for (let j = 0; j < 3; j++) {
      const d = Math.abs(A.data[i + j] - B.data[i + j]);
      delta += d;
      blend.data[i + j] = Math.round((A.data[i + j] + B.data[i + j]) / 2);
    }
    blend.data[i + 3] = 255;
    if (delta) {
      const x = (i / 4) % width,
        y = Math.floor(i / (4 * width));
      for (const region of regions) {
        if (x < region.left || x >= region.right || y < region.top || y >= region.bottom) continue;
        region.changed++;
        region.absolute += delta;
      }
    }
  }
  PNG.bitblt(A, side, 0, 0, width, height, 0, 0);
  PNG.bitblt(B, side, 0, 0, width, height, width, 0);
  fs.writeFileSync(path.join(out, "overlay-" + name), PNG.sync.write(blend));
  fs.writeFileSync(path.join(out, "pair-" + name), PNG.sync.write(side));
  const [state, , , theme] = name.match(/^(.*)-(\d+)x(\d+)-(light|dark)\.png$/).slice(1);
  rows.push({
    state,
    width,
    height,
    theme,
    ...summary(frame),
    t3Panel,
    adePanel,
    referenceLoadFailed: ref.geometry.some((item) => item.name === "Failed to fetch"),
    appLoadFailed: app.geometry.some((item) => item.name === "Failed to fetch"),
    panel: summary(panel),
    document: document ? summary(document) : null,
  });
}
fs.writeFileSync(path.join(out, "measures.json"), JSON.stringify(rows, null, 1));
if (new Set(rows.map((r) => r.state)).size !== expectedStates)
  throw new Error("Unexpected preview state count");
for (const tag of new Set(rows.map((r) => r.state))) {
  const selected = rows.filter((r) => r.state === tag);
  if (selected.length !== 6) throw new Error("Incomplete matrix for " + tag);
  console.log(
    tag,
    selected.length,
    "px%",
    Math.min(...selected.map((r) => r.changedPercent)),
    Math.max(...selected.map((r) => r.changedPercent)),
    "mae",
    Math.min(...selected.map((r) => r.mae)),
    Math.max(...selected.map((r) => r.mae)),
  );
}
