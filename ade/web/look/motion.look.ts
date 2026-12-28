// The movements of the pieces frame by frame, at 2x: motion-<name>-<step>-<frame>.web.png. A step is one of the piece's
// steps, and "rest" the piece as it stands there from its start.
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { test } from "@playwright/test";
import { PIECES, steps } from "./steps";
import { FRAME, FRAMES, WebClock } from "./web-clock";

const out = process.env.LOOK_OUT!;
mkdirSync(out, { recursive: true });

for (const name of PIECES)
  test(name, async ({ browser, baseURL }) => {
    test.setTimeout(600_000);
    const { size = [640, 480], ...rest } = await steps(name);
    const then = rest.moves ?? rest.then ?? {};
    const page = await browser.newPage({ viewport: null, colorScheme: "light", reducedMotion: "no-preference" });
    const cdp = await page.context().newCDPSession(page);
    const { windowId } = await cdp.send("Browser.getWindowForTarget");
    await cdp.send("Browser.setContentsSize", { windowId, width: size[0], height: size[1] });
    page.on("pageerror", (error) => console.log(`${name}: ${error.message}`));
    const clock = await WebClock.install(page);
    page.setDefaultTimeout(4000);
    await page.goto(`${baseURL}?piece=${name}`);
    await page.locator("html[data-ready]").waitFor();
    await page.mouse.move(size[0] - 1, size[1] - 1);
    await page.waitForTimeout(500);
    await clock.hold();
    // A step that waits lets the page's own time pass.
    page.waitForTimeout = (time) => clock.by(time);
    const film = async (step: string) => {
      for (let frame = 0; frame < FRAMES; frame++) {
        if (frame) await clock.by(FRAME);
        await clock.picture(join(out, `motion-${name}-${step}-${frame}.web.png`));
      }
      await clock.by(1200);
    };
    await film("rest");
    for (const [step, { web }] of Object.entries(then)) {
      await clock.before();
      await web(page).catch((error: unknown) => console.log(`${name} ${step}: ${String(error).slice(0, 300)}`));
      await clock.frame();
      await film(step);
    }
    await page.close();
  });
