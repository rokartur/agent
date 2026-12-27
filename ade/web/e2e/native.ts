// What the tests of files ask of the native app beyond a page's elements: the system web views it shows a preview in,
// its picture, a pinch, and whether anything was fetched.
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import type { Page } from "@playwright/test";
// Playwright brings a PNG reader; its types do not name it.
// @ts-expect-error -- no types
import { PNG } from "playwright-core/lib/utilsBundle";
import type { Page as NativePage } from "./gpui/page";

export { PNG };

const native = (page: Page) => page as unknown as NativePage;

/** The files whose previews are in a system web view now. */
export const previews = (page: Page) => native(page).request<string[]>("previews");

/** The value of `script` in the web view that shows `name`. */
export async function inPreview<T>(page: Page, name: string, script: string) {
  // The page writes its own answer: the system's writer ends the app at a NaN. A page not ready yet answers null.
  const asked = `(() => { try { return JSON.stringify(${script}) ?? "null" } catch { return "null" } })()`;
  const value = await native(page)
    .request<string>("preview", { name, script: asked })
    // A test waits for a web view that is still being made, or for the next one after a change of the file.
    .catch((error: Error) => {
      if (/no such preview|the preview is gone/.test(error.message)) return null;
      throw error;
    });
  return (value ? JSON.parse(JSON.parse(value) as string) : null) as T;
}

/** Two fingers on the trackpad at a point: 0.25 is a quarter larger. */
export const pinch = (page: Page, x: number, y: number, by: number) =>
  native(page).request("pinch", { at: [x, y, by] });

/** For a poll that looks at the window's picture: one look takes seconds while the computer builds. */
export const LOOKING = { timeout: 20_000 };

/** The colors the window draws: red, green and blue at a point of it. */
export async function painted(page: Page) {
  const picture = await native(page).picture();
  return (x: number, y: number) => picture.at(x, y);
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
