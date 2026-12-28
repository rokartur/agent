// The same scenes in the gpui interface, then what differs: <scene>-<theme>.gpui.png, .diff.png, and one line a picture
// with the share of pixels that differ. `ADE_GPUI` is the debug build with the `driver` feature.
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { sandboxEnv } from "../e2e/app";
import { App as NativeApp } from "../e2e/gpui/app";
import { Page as NativePage } from "../e2e/gpui/page";
import { compare } from "./compare";
import { walk } from "./tabs";
import { chosen, environment, homeOf, type Scene } from "./scenes";

const out = process.env.LOOK_OUT!;
mkdirSync(out, { recursive: true });
// Keeps the Studio's own pointer out of the windows: it took the hover from what a picture shows.
const BEHIND = process.env.ADE_TEST_BEHIND ? { DYLD_INSERT_LIBRARIES: process.env.ADE_TEST_BEHIND, ADE_TEST_FRONT: "1" } : {};

for (const [name, scene] of chosen(process.env.LOOK_SCENES)) {
  const home = homeOf(name);
  await scene.seed(home);
  if (scene.storage) {
    mkdirSync(join(home, ".agents", "app"), { recursive: true });
    writeFileSync(join(home, ".agents", "app", "window.json"), JSON.stringify(scene.storage));
  }
  const [width, height] = scene.size ?? [1100, 780];
  const shot = (theme: string) => join(out, `${name}-${theme}.gpui.png`);
  const lines = ["wait 1500", "appearance light", ...(scene.gpui ?? []), `move 1 ${Math.ceil(((height - 1) * 16) / Number(name.split("@")[1] ?? 16)) - 1}`, "wait 1000", `screenshot ${shot("light")}`, "appearance dark", "wait 1000", `screenshot ${shot("dark")}`];
  const env = { ...sandboxEnv(home, environment(scene, home)), GPUI_KIT_DRIVER: "stdin", GPUI_KIT_DRIVER_SIZE: `${width}x${height}`, ADE_REDUCED_MOTION: "1", ...BEHIND };
  // LOOK_BOXES writes where every text stands, for `boxes.py` beside the page's own.
  if (process.env.LOOK_BOXES || process.env.LOOK_TABS || (!scene.gpui && scene.web)) {
    await press(name, scene, home, [width, height], shot);
    for (const theme of ["light", "dark"]) compare(`${name}-${theme}`, scene.area);
    continue;
  }
  const app = spawn(process.env.ADE_GPUI!, ["--harness"], { env, stdio: ["pipe", "inherit", "inherit"] });
  app.stdin.end(lines.join("\n") + "\n");
  const code = await new Promise((resolve) => app.once("exit", resolve));
  if (code !== 0) console.log(`${name}: the app ended with ${code}`);
  for (const theme of ["light", "dark"]) compare(`${name}-${theme}`, scene.area);
}

/** Every text the window shows with its box. */
async function texts(page: NativePage) {
  const nodes = [...(await page.tree()).within()].map((node) => node.raw);
  return nodes
    .filter((node) => node.text?.trim())
    .map((node) => `${node.box.map((side) => Math.round(side * 100) / 100).join(" ")} ${JSON.stringify(node.text)}`)
    .join("\n");
}

/** The box, role and name of what has the focus. */
async function focused(page: NativePage) {
  const at = [...(await page.tree()).within()].findLast((node) => node.raw.focused);
  if (!at) return "0 0 0 0 body";
  const says = at.name || at.texts.join(" ");
  return `${at.raw.box.map((side) => Math.round(side)).join(" ")} ${at.role ?? "?"} ${says.replace(/\s+/g, " ").trim().slice(0, 60)}`;
}

/** The steps of the web page, done in the app through the stand-ins of the end to end tests. */
async function press(
  name: string,
  scene: Scene,
  home: string,
  [width, height]: [number, number],
  shot: (theme: string) => string,
) {
  const port = process.env.ADE_E2E_PORT!;
  const env = { ...sandboxEnv(home, environment(scene, home)), ADE_E2E_LISTEN: port, ADE_REDUCED_MOTION: "1", ...BEHIND };
  const app = spawn(process.env.ADE_GPUI!, ["--harness"], { env, stdio: ["ignore", "inherit", "inherit"] });
  const ended = new Promise((resolve) => app.once("exit", resolve));
  try {
    const page = new NativePage(await NativeApp.connect(Number(port), () => app.exitCode === null));
    await page.setViewportSize({ width, height });
    await page.emulateMedia({ colorScheme: "light" });
    await page.waitForTimeout(1500);
    if (scene.gpui) for (const line of scene.gpui) await page.input(line);
    else await scene.web?.(page as unknown as Page).catch((error: unknown) => console.log(`${name}: ${String(error).slice(0, 2000)}`));
    await page.mouse.move(1, height - 1);
    for (const theme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForTimeout(1000);
      await page.screenshot({ path: shot(theme) });
      if (process.env.LOOK_BOXES) writeFileSync(join(out, `${name}-${theme}.gpui.txt`), await texts(page));
    }
    if (process.env.LOOK_TABS) writeFileSync(join(out, `${name}.gpui.tabs`), await walk(() => page.keyboard.press("Tab"), () => focused(page), "gpui", (path) => page.screenshot({ path })));
  } finally {
    app.kill();
    await ended;
  }
}

process.exit(0);
