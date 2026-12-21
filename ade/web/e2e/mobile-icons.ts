// Not a test: draws the paired device's PNG icons from public/mobile-icon*.svg, for the manifest (192 and 512, and a
// maskable 512 for the shapes Android cuts) and for the iOS home screen (180, full bleed: iOS rounds the corners).
// After changing an SVG: `bun e2e/mobile-icons.ts`, with MOBILE_E2E_CHROMIUM as for e2e/mobile.config.ts if needed.
import { chromium } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { join } from "node:path";

const PUBLIC = join(import.meta.dirname, "../public");
const ICONS = [
  { svg: "mobile-icon.svg", png: "mobile-icon-192.png", size: 192 },
  { svg: "mobile-icon.svg", png: "mobile-icon-512.png", size: 512 },
  { svg: "mobile-icon-maskable.svg", png: "mobile-icon-maskable-512.png", size: 512 },
  { svg: "mobile-icon-maskable.svg", png: "mobile-icon-180.png", size: 180 },
];

const browser = await chromium.launch({ executablePath: process.env.MOBILE_E2E_CHROMIUM || undefined });
try {
  for (const icon of ICONS) {
    const page = await browser.newPage({ viewport: { width: icon.size, height: icon.size }, deviceScaleFactor: 1 });
    const svg = await readFile(join(PUBLIC, icon.svg), "utf8");
    await page.setContent(
      `<style>html,body{margin:0;background:transparent}svg{display:block;width:100vw;height:100vh}</style>${svg}`,
    );
    await page.screenshot({ path: join(PUBLIC, icon.png), omitBackground: true });
    await page.close();
  }
} finally {
  await browser.close();
}
