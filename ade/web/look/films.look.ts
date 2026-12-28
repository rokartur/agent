// What moves in the reference app, frame by frame: motion-<film>-<step>-<frame>.web.png.
import { mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "./reference-app";
import { chosenFilms } from "./films";
import { environment, homeOf } from "./scenes";
import { FRAME, FRAMES, WebClock } from "./web-clock";

const out = process.env.LOOK_OUT!;
mkdirSync(out, { recursive: true });

for (const [name, { scene, ready, steps, still }] of chosenFilms(process.env.LOOK_SCENES))
  test(name, async ({ launch }) => {
    test.setTimeout(900_000);
    const home = homeOf(name);
    await scene.seed(home);
    const { page, quit } = await launch(home, environment(scene, home));
    const [width, height] = scene.size!;
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
    await page.emulateMedia({ colorScheme: "light", reducedMotion: "no-preference" });
    const clock = await WebClock.install(page);
    if (scene.storage)
      await page.evaluate((storage) => {
        for (const [key, value] of Object.entries(storage)) localStorage.setItem(key, value);
      }, scene.storage);
    await page.reload();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    page.setDefaultTimeout(8000);
    await page.waitForTimeout(1500);
    await ready?.(page);
    if (!ready) await page.mouse.move(1, height - 1);
    await page.waitForTimeout(1000);
    await clock.hold();
    const rest = page.waitForTimeout.bind(page);
    page.waitForTimeout = (time) => clock.by(time);
    for (const [step, act] of Object.entries(steps)) {
      await clock.before();
      await act(page).catch((error: unknown) => console.log(`${name} ${step}: ${String(error).slice(0, 300)}`));
      // The host answers in its own time.
      await rest(80);
      await clock.frame();
      if (still) await clock.by(480);
      for (let frame = 0; frame < (still ? 1 : FRAMES); frame++) {
        if (frame) await clock.by(FRAME);
        if (process.env.LOOK_ASK) console.log(`ASK ${step} ${frame} ${JSON.stringify(await page.evaluate(readFileSync("/tmp/ade-gpui-ask.js", "utf8")))}`);
        if (still)
          console.log(
            `FOCUS web ${name} ${step} ${await page.evaluate(() => {
              let at = document.activeElement as HTMLElement | null;
              while (at?.shadowRoot?.activeElement) at = at.shadowRoot.activeElement as HTMLElement;
              if (!at) return "nothing";
              const box = at.getBoundingClientRect();
              const says = at.getAttribute("aria-label") ?? at.getAttribute("title") ?? at.textContent ?? "";
              return `${Math.round(box.x)},${Math.round(box.y)} ${Math.round(box.width)}x${Math.round(box.height)} ${at.getAttribute("role") ?? at.tagName.toLowerCase()} "${says.slice(0, 40)}"`;
            })}`,
          );
        await clock.picture(join(out, `motion-${name}-${step}-${frame}.web.png`));
      }
      await clock.by(still ? 100 : 1200);
    }
    await quit();
  });
