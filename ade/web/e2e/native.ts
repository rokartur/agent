// What the tests of files ask of the native app beyond a page's elements: the system web views it shows a preview in,
// its picture, a pinch, and whether anything was fetched.
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
// Playwright brings a PNG reader; its types do not name it.
// @ts-expect-error -- no types
import { PNG } from "playwright-core/lib/utilsBundle";
import type { Page as NativePage } from "./gpui/page";

const native = (page: Page) => page as unknown as NativePage;

/** The files whose previews are in a system web view now. */
export const previews = (page: Page) => native(page).request<string[]>("previews");

/** The value of `script` in the web view that shows `name`. */
export async function inPreview<T>(page: Page, name: string, script: string) {
  // The page writes its own answer: the system's writer ends the app at a NaN. A page not ready yet answers null.
  const asked = `(() => { try { return JSON.stringify(${script}) ?? "null" } catch { return "null" } })()`;
  const value = await native(page).request<string>("preview", { name, script: asked });
  return (value ? JSON.parse(JSON.parse(value) as string) : null) as T;
}

/** Where the window draws a text that reads exactly `text`, each time it does. */
export async function drawn(page: Page, text: string) {
  const { nodes } = (await native(page).tree()).shown;
  return nodes.filter((node) => node.text === text).map(({ box }) => ({ width: box[2], height: box[3] }));
}

/** Two fingers on the trackpad at a point: 0.25 is a quarter larger. */
export const pinch = (page: Page, x: number, y: number, by: number) =>
  native(page).request("pinch", { at: [x, y, by] });

/** The colors the window draws: red, green and blue at a point of it. */
export async function painted(page: Page) {
  const folder = mkdtempSync(join(tmpdir(), "ade-painted-"));
  try {
    const path = join(folder, "window.png");
    await page.screenshot({ path });
    const { width, height, data } = PNG.sync.read(readFileSync(path)) as { width: number; height: number; data: Buffer };
    const size = (await native(page).tree()).shown.size;
    return (x: number, y: number) => {
      const column = Math.min(width - 1, Math.max(0, Math.round((x * width) / size[0])));
      const row = Math.min(height - 1, Math.max(0, Math.round((y * height) / size[1])));
      const at = (row * width + column) * 4;
      return [data[at], data[at + 1], data[at + 2]] as const;
    };
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

/** An address of this computer that a preview must never fetch, and what was fetched from it. */
export async function bait() {
  const fetched: string[] = [];
  const server = createServer((request, response) => {
    fetched.push(request.url ?? "");
    response.end();
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  server.unref();
  return { url: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, fetched, close: () => server.close() };
}
