// `LOOK_SCENES` (names, comma-separated; all by default) in both themes: <scene>-<theme>.web.png, and the boxes and type
// of every element that shows in <scene>-<theme>.web.txt.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "./reference-app";
import { boxes } from "./boxes";
import { focusedInPage, walk } from "./tabs";
import { chosen, environment, homeOf } from "./scenes";

const out = process.env.LOOK_OUT!;
mkdirSync(out, { recursive: true });

for (const [name, scene] of chosen(process.env.LOOK_SCENES)) {
  test(name, async ({ launch }) => {
    const home = homeOf(name);
    await scene.seed(home);
    const app = await launch(home, environment(scene, home));
    // LOOK_MODAL: as wide as gives the page the room it has in the dialog of the app, for a picture of its own.
    const modal = process.env.LOOK_MODAL ? "modal." : "";
    const [width, height] = modal ? [scene.size![0] + 175, 1010] : (scene.size ?? [1100, 780]);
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
      await app.page.screenshot({ path: join(out, `${name}-${colorScheme}.${modal}web.png`), scale: "device" });
      writeFileSync(join(out, `${name}-${colorScheme}.${modal}web.txt`), await app.page.evaluate(boxes));
    }
    if (process.env.LOOK_TABS)
      writeFileSync(join(out, `${name}.web.tabs`), await walk(() => app.page.keyboard.press("Tab"), () => app.page.evaluate(focusedInPage), "web", (path) => app.page.screenshot({ path, scale: "device" })));
    await app.quit();
  });
}
