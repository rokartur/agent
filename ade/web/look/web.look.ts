// `LOOK_SCENES` (names, comma-separated; all by default) in both themes: <scene>-<theme>.web.png, and the boxes and type
// of every element that shows in <scene>-<theme>.web.txt.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, test } from "../e2e/app";
import { SCENES } from "./scenes";

const out = process.env.LOOK_OUT!;
mkdirSync(out, { recursive: true });
const only = process.env.LOOK_SCENES?.split(",");

for (const [name, scene] of Object.entries(SCENES)) {
  if (only && !only.includes(name)) continue;
  test(name, async ({ launch }) => {
    const home = newHome();
    scene.seed(home);
    const app = await launch(home);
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
      const boxes = await app.page.evaluate(() => {
        const rows: string[] = [];
        const walk = (element: Element, depth: number) => {
          const style = getComputedStyle(element);
          const box = element.getBoundingClientRect();
          if (style.display === "none" || style.visibility === "hidden") return;
          const own = [...element.childNodes]
            .filter((node) => node.nodeType === Node.TEXT_NODE)
            .map((node) => node.nodeValue!.trim())
            .join(" ")
            .trim();
          const name = element.getAttribute("data-testid") ?? element.getAttribute("data-slot") ?? element.getAttribute("aria-label");
          const say = (label: string, value: string, none: string[]) => (none.includes(value) ? "" : ` ${label}=${value}`);
          if (box.width || box.height)
            rows.push(
              `${" ".repeat(depth)}${element.tagName.toLowerCase()}${name ? `[${name}]` : ""} ${[box.x, box.y, box.width, box.height].map((n) => +n.toFixed(2)).join(" ")}` +
                (own ? ` "${own.slice(0, 60)}" font=${style.fontWeight} ${style.fontSize}/${style.lineHeight} ${style.fontFamily.split(",")[0]} ls=${style.letterSpacing} color=${style.color}` : "") +
                say("bg", style.backgroundColor, ["rgba(0, 0, 0, 0)"]) +
                say("border", style.borderWidth === "0px" ? "0px" : `${style.borderWidth} ${style.borderColor}`, ["0px"]) +
                say("radius", style.borderRadius, ["0px"]) +
                say("shadow", style.boxShadow, ["none"]) +
                say("opacity", style.opacity, ["1"]),
            );
          for (const child of element.children) walk(child, depth + 1);
        };
        walk(document.body, 0);
        return rows.join("\n");
      });
      writeFileSync(join(out, `${name}-${colorScheme}.web.txt`), boxes);
    }
    await app.quit();
  });
}
