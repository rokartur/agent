// The same scenes in the gpui interface, then what differs: <scene>-<theme>.gpui.png, .diff.png, and one line a picture
// with the share of pixels that differ. `ADE_GPUI` is the debug build with the `driver` feature.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
// Playwright brings a PNG reader; its types do not name it.
// @ts-expect-error -- no types
import { PNG } from "playwright-core/lib/utilsBundle";
import { newHome, sandboxEnv } from "../e2e/app";
import { SCENES } from "./scenes";

const out = process.env.LOOK_OUT!;
const only = process.env.LOOK_SCENES?.split(",");
mkdirSync(out, { recursive: true });

for (const [name, scene] of Object.entries(SCENES)) {
  if (only && !only.includes(name)) continue;
  const home = newHome();
  scene.seed(home);
  if (scene.storage) {
    mkdirSync(join(home, ".agents", "app"), { recursive: true });
    writeFileSync(join(home, ".agents", "app", "window.json"), JSON.stringify(scene.storage));
  }
  const [width, height] = scene.size ?? [1100, 780];
  const shot = (theme: string) => join(out, `${name}-${theme}.gpui.png`);
  const lines = ["wait 1500", "appearance light", ...(scene.gpui ?? []), `move 1 ${height - 1}`, "wait 1000", `screenshot ${shot("light")}`, "appearance dark", "wait 1000", `screenshot ${shot("dark")}`];
  const env = { ...sandboxEnv(home, {}), GPUI_KIT_DRIVER: "stdin", GPUI_KIT_DRIVER_SIZE: `${width}x${height}`, ADE_REDUCED_MOTION: "1" };
  const app = spawn(process.env.ADE_GPUI!, ["--harness"], { env, stdio: ["pipe", "inherit", "inherit"] });
  app.stdin.end(lines.join("\n") + "\n");
  const code = await new Promise((resolve) => app.once("exit", resolve));
  if (code !== 0) console.log(`${name}: the app ended with ${code}`);
  for (const theme of ["light", "dark"]) compare(`${name}-${theme}`);
}

function compare(name: string) {
  const [web, gpui] = ["web", "gpui"].map((side) => join(out, `${name}.${side}.png`));
  if (!existsSync(web!) || !existsSync(gpui!)) return console.log(`${name}: a picture is missing`);
  const [a, b] = [PNG.sync.read(readFileSync(web!)), PNG.sync.read(readFileSync(gpui!))];
  const [width, height] = [Math.min(a.width, b.width), Math.min(a.height, b.height)];
  const diff = new PNG({ width, height });
  let [far, near] = [0, 0];
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const [i, j, k] = [(y * a.width + x) * 4, (y * b.width + x) * 4, (y * width + x) * 4];
      const gap = Math.max(...[0, 1, 2].map((c) => Math.abs(a.data[i + c]! - b.data[j + c]!)));
      if (gap > 0) near++;
      if (gap > 48) far++;
      diff.data.set(gap === 0 ? [255, 255, 255, 255] : gap > 48 ? [230, 0, 0, 255] : [255, 200 - gap * 2, 120, 255], k);
    }
  writeFileSync(join(out, `${name}.diff.png`), PNG.sync.write(diff));
  const share = (count: number) => `${((count / (width * height)) * 100).toFixed(2)}%`;
  console.log(`${name}: ${share(far)} differ, ${share(near)} not equal (web ${a.width}×${a.height}, gpui ${b.width}×${b.height})`);
}
process.exit(0);
