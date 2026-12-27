// Every piece in both themes, at 2x: piece-<name>-<theme>[-<step>].web.png, and .web.txt with its boxes.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "@playwright/test";
import { boxes } from "./boxes";
import { PIECES, steps } from "./steps";

const out = process.env.LOOK_OUT!;
mkdirSync(out, { recursive: true });

for (const name of PIECES)
  for (const colorScheme of ["light", "dark"] as const)
    test(`${name} ${colorScheme}`, async ({ browser, baseURL }) => {
      const { size = [640, 480], then = {} } = await steps(name);
      const page = await browser.newPage({ viewport: null, colorScheme, reducedMotion: "reduce" });
      const cdp = await page.context().newCDPSession(page);
      const { windowId } = await cdp.send("Browser.getWindowForTarget");
      await cdp.send("Browser.setContentsSize", { windowId, width: size[0], height: size[1] });
      page.on("pageerror", (error) => console.log(`${name}: ${error.message}`));
      await page.goto(`${baseURL}?piece=${name}`);
      await page.locator("html[data-ready]").waitFor();
      const shoot = async (step: string) => {
        await page.waitForTimeout(300);
        await page.screenshot({ path: join(out, `piece-${name}-${colorScheme}${step}.web.png`), scale: "device" });
        writeFileSync(join(out, `piece-${name}-${colorScheme}${step}.web.txt`), await page.evaluate(boxes));
      };
      await page.mouse.move(size[0] - 1, size[1] - 1);
      await shoot("");
      for (const [step, { web }] of Object.entries(then)) {
        await web(page);
        await shoot(`-${step}`);
      }
      await page.close();
    });
