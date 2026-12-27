// `LOOK_SCENES` (names, comma-separated; all by default) in both themes: <scene>-<theme>.web.png, and the boxes and type
// of every element that shows in <scene>-<theme>.web.txt.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, test } from "../e2e/app";
import { boxes } from "./boxes";
import { environment, SCENES } from "./scenes";

const out = process.env.LOOK_OUT!;
mkdirSync(out, { recursive: true });
const only = process.env.LOOK_SCENES?.split(",");

for (const [name, scene] of Object.entries(SCENES)) {
  if (only && !only.includes(name)) continue;
  test(name, async ({ launch }) => {
    const home = newHome();
    await scene.seed(home);
    const app = await launch(home, environment(scene, home));
    const [width, height] = scene.size ?? [1100, 780];
    const cdp = await app.page.context().newCDPSession(app.page);
    await cdp.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
    if (scene.storage) {
      await app.page.evaluate((storage) => {
        for (const [key, value] of Object.entries(storage)) localStorage.setItem(key, value);
      }, scene.storage);
      await app.page.reload();
    }
    for (const colorScheme of ["light", "dark"] as const) {
      await app.page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await expect(app.page.locator("html")).toHaveAttribute("data-theme", colorScheme);
      if (colorScheme === "light") await scene.web?.(app.page);
      await app.page.mouse.move(1, height - 1);
      await app.page.waitForTimeout(1_000);
      await app.page.screenshot({ path: join(out, `${name}-${colorScheme}.web.png`), scale: "device" });
      writeFileSync(join(out, `${name}-${colorScheme}.web.txt`), await app.page.evaluate(boxes));
    }
    await app.quit();
  });
}
