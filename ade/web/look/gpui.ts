// The same scenes in the gpui interface, then what differs: <scene>-<theme>.gpui.png, .diff.png, and one line a picture
// with the share of pixels that differ. `ADE_GPUI` is the debug build with the `driver` feature.
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { newHome, sandboxEnv } from "../e2e/app";
import { compare } from "./compare";
import { environment, SCENES } from "./scenes";

const out = process.env.LOOK_OUT!;
const only = process.env.LOOK_SCENES?.split(",");
mkdirSync(out, { recursive: true });

for (const [name, scene] of Object.entries(SCENES)) {
  if (only && !only.includes(name)) continue;
  const home = newHome();
  await scene.seed(home);
  if (scene.storage) {
    mkdirSync(join(home, ".agents", "app"), { recursive: true });
    writeFileSync(join(home, ".agents", "app", "window.json"), JSON.stringify(scene.storage));
  }
  const [width, height] = scene.size ?? [1100, 780];
  const shot = (theme: string) => join(out, `${name}-${theme}.gpui.png`);
  const lines = ["wait 1500", "appearance light", ...(scene.gpui ?? []), `move 1 ${height - 1}`, "wait 1000", `screenshot ${shot("light")}`, "appearance dark", "wait 1000", `screenshot ${shot("dark")}`];
  const env = { ...sandboxEnv(home, environment(scene, home)), GPUI_KIT_DRIVER: "stdin", GPUI_KIT_DRIVER_SIZE: `${width}x${height}`, ADE_REDUCED_MOTION: "1" };
  const app = spawn(process.env.ADE_GPUI!, ["--harness"], { env, stdio: ["pipe", "inherit", "inherit"] });
  app.stdin.end(lines.join("\n") + "\n");
  const code = await new Promise((resolve) => app.once("exit", resolve));
  if (code !== 0) console.log(`${name}: the app ended with ${code}`);
  for (const theme of ["light", "dark"]) compare(`${name}-${theme}`);
}

process.exit(0);
