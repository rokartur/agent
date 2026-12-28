// The same movements in the gpui interface, then how each frame differs: motion-<name>-<step>-<frame>.gpui.png, and
// motion-<name>-<step>.png with the frames of the page over the app's and over what differs, cut to what moves.
import { spawn } from "node:child_process";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { newHome, sandboxEnv } from "../e2e/app";
import { App as NativeApp } from "../e2e/gpui/app";
import { Page as NativePage } from "../e2e/gpui/page";
import { compareFrames } from "./frames";
import { PIECES, steps } from "./steps";
import { FRAME, FRAMES } from "./web-clock";

const out = process.env.LOOK_OUT!;
mkdirSync(out, { recursive: true });
const pause = (time: number) => new Promise((resolve) => setTimeout(resolve, time));

/** Lets whole frames of the app pass, which draws them only when it is told to. */
export async function by(page: NativePage, time: number) {
  for (let gone = 0; gone < time; gone += FRAME) {
    for (let left = FRAME; left > 0; await pause(2)) left = await page.request<number>("clock", { by: left });
    await page.request("clock", { frame: true });
  }
}

/** Films one piece in an app of its own, which listens on `port`. */
async function shoot(name: string, port: number) {
  const { size = [640, 480], seed, ...rest } = await steps(name);
  const then = rest.moves ?? rest.then ?? {};
  const home = newHome();
  seed?.(home);
  const env = { ...sandboxEnv(home, {}), ADE_E2E_LISTEN: String(port), ADE_PIECE: name };
  const app = spawn(process.env.ADE_GPUI!, ["--harness"], { env, stdio: ["ignore", "inherit", "inherit"] });
  const ended = new Promise((resolve) => app.once("exit", resolve));
  try {
    const page = new NativePage(await NativeApp.connect(port, () => app.exitCode === null));
    await page.setViewportSize({ width: size[0], height: size[1] });
    await page.emulateMedia({ colorScheme: "light", reducedMotion: "no-preference" });
    await page.input(`move ${size[0] - 1} ${size[1] - 1}`);
    await pause(500);
    await page.request("clock", { held: true });
    await by(page, 320);
    const film = async (step: string) => {
      for (let frame = 0; frame < FRAMES; frame++) {
        if (frame) await by(page, FRAME);
        await page.screenshot({ path: join(out, `motion-${name}-${step}-${frame}.gpui.png`) });
      }
      await by(page, 1200);
    };
    await film("rest");
    for (const [step, { gpui }] of Object.entries(then)) {
      for (const line of gpui) {
        const key = /^(press|lift) (\w+)$/.exec(line);
        const wait = /^wait (\d+)$/.exec(line);
        if (wait) await by(page, Number(wait[1]));
        else if (key) await page.keyboard[key[1] === "press" ? "down" : "up"](key[2]!);
        else await page.input(line).catch((error: unknown) => console.log(`${name} ${step}: ${String(error)}`));
      }
      await pause(20);
      await page.request("clock", { frame: true });
      await film(step);
    }
  } finally {
    app.kill();
    await ended;
  }
  await pause(0);
  for (const step of ["rest", ...Object.keys(then)]) compareFrames(`motion-${name}-${step}`, FRAMES);
}

const waiting = [...PIECES];
await Promise.all(
  Array.from({ length: 6 }, async (_, worker) => {
    for (let name = waiting.shift(); name; name = waiting.shift())
      await shoot(name, Number(process.env.ADE_E2E_PORT!) + 100 * (worker + 1)).catch((error: unknown) => console.log(`${name}: ${String(error).slice(0, 300)}`));
  }),
);
process.exit(0);
