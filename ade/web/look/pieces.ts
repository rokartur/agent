// The pieces in gpui, `ADE_PIECE=<name>` of the debug build with the `driver` feature, then what differs.
import { spawn } from "node:child_process";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { newHome, sandboxEnv } from "../e2e/app";
import { compare } from "./compare";
import { PIECES, steps } from "./steps";

const out = process.env.LOOK_OUT!;
mkdirSync(out, { recursive: true });
for (const name of PIECES) {
  const { size = [640, 480], then = {}, seed } = await steps(name);
  for (const theme of ["light", "dark"]) {
    const shot = (step: string) => `screenshot ${join(out, `piece-${name}-${theme}${step}.gpui.png`)}`;
    const lines = ["wait 500", `appearance ${theme}`, `move ${size[0] - 1} ${size[1] - 1}`, "wait 400", shot("")];
    for (const [step, { gpui }] of Object.entries(then)) lines.push(...gpui.filter((line) => !line.startsWith("lift ")).map((line) => (line.startsWith("press ") ? `key ${line.slice(6).toLowerCase()}` : line)), "wait 300", shot(`-${step}`));
    const home = newHome();
    seed?.(home);
    const env = { ...sandboxEnv(home, {}), GPUI_KIT_DRIVER: "stdin", GPUI_KIT_DRIVER_SIZE: size.join("x"), ADE_REDUCED_MOTION: "1", ADE_PIECE: name };
    const app = spawn(process.env.ADE_GPUI!, ["--harness"], { env, stdio: ["pipe", "inherit", "inherit"] });
    app.stdin.end(lines.join("\n") + "\n");
    const code = await new Promise((resolve) => app.once("exit", resolve));
    if (code !== 0) console.log(`${name}: the app ended with ${code}`);
    for (const step of ["", ...Object.keys(then).map((step) => `-${step}`)]) compare(`piece-${name}-${theme}${step}`);
  }
}
process.exit(0);
