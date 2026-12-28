// The same movements in the gpui app, then how each frame differs, as in motion.ts.
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { sandboxEnv } from "../e2e/app";
import { App as NativeApp } from "../e2e/gpui/app";
import { Page as NativePage } from "../e2e/gpui/page";
import { chosenFilms, type Film } from "./films";
import { compareFrames } from "./frames";
import { by } from "./by";
import { environment, homeOf } from "./scenes";
import { FRAME, FRAMES } from "./web-clock";

const out = process.env.LOOK_OUT!;
mkdirSync(out, { recursive: true });
const pause = (time: number) => new Promise((resolve) => setTimeout(resolve, time));
const BEHIND = process.env.ADE_TEST_BEHIND ? { DYLD_INSERT_LIBRARIES: process.env.ADE_TEST_BEHIND, ADE_TEST_FRONT: "1" } : {};

async function shoot(name: string, { scene, ready, steps, still }: Film, port: number) {
  const home = homeOf(name);
  await scene.seed(home);
  if (scene.storage) {
    mkdirSync(join(home, ".agents", "app"), { recursive: true });
    writeFileSync(join(home, ".agents", "app", "window.json"), JSON.stringify(scene.storage));
  }
  const env = { ...sandboxEnv(home, environment(scene, home)), ADE_E2E_LISTEN: String(port), ...BEHIND };
  const app = spawn(process.env.ADE_GPUI!, ["--harness"], { env, stdio: ["ignore", "inherit", "inherit"] });
  const ended = new Promise((resolve) => app.once("exit", resolve));
  try {
    const page = new NativePage(await NativeApp.connect(port, () => app.exitCode === null));
    await pause(300);
    if (app.exitCode !== null) throw new Error("the app ended: another one holds its port");
    const [width, height] = scene.size!;
    await page.setViewportSize({ width, height });
    await page.emulateMedia({ colorScheme: "light", reducedMotion: "no-preference" });
    await pause(1500);
    const web = page as unknown as Page;
    if (ready) await ready(web);
    else await page.mouse.move(1, height - 1);
    await pause(1000);
    await page.request("clock", { held: true });
    await by(page, 320);
    for (const [step, act] of Object.entries(steps)) {
      await act(web).catch((error: unknown) => console.log(`${name} ${step}: ${String(error).slice(0, 300)}`));
      await pause(80);
      await page.request("clock", { frame: true });
      if (still) await by(page, 480);
      for (let frame = 0; frame < (still ? 1 : FRAMES); frame++) {
        if (frame) await by(page, FRAME);
        if (still) {
          const at = [...(await page.tree()).within()].findLast((node) => node.raw.focused);
          const box = at?.raw.box?.map(Math.round);
          console.log(`FOCUS gpui ${name} ${step} ${box ? `${box[0]},${box[1]} ${box[2]}x${box[3]}` : ""} ${at?.role ?? "nothing"} "${(at?.raw.label ?? at?.raw.text ?? "").slice(0, 40)}"`);
        }
        await page.screenshot({ path: join(out, `motion-${name}-${step}-${frame}.gpui.png`) });
      }
      await by(page, still ? 100 : 1200);
    }
  } finally {
    app.kill();
    await ended;
  }
  for (const step of Object.keys(steps)) compareFrames(`motion-${name}-${step}`, still ? 1 : FRAMES);
}

// One at a time: only one window has the keyboard.
for (const [name, film] of chosenFilms(process.env.LOOK_SCENES))
  await shoot(name, film, Number(process.env.ADE_E2E_PORT!)).catch((error: unknown) => console.log(`${name}: ${String(error).slice(0, 300)}`));
process.exit(0);
