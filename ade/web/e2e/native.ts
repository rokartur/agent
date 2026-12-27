// What the tests of files ask of the native app beyond a page's elements: the system web views it shows a preview in,
// its picture, a pinch, and whether anything was fetched.
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { inflateSync } from "node:zlib";
import type { Page } from "@playwright/test";
import type { Page as NativePage } from "./gpui/page";

const native = (page: Page) => page as unknown as NativePage;

/** The files whose previews are in a system web view now. */
export const previews = (page: Page) => native(page).request<string[]>("previews");

/** The value of `script` in the web view that shows `name`. */
export async function inPreview<T>(page: Page, name: string, script: string) {
  const value = await native(page).request<string>("preview", { name, script });
  return (value ? JSON.parse(value) : null) as T;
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
    const { width, height, channels, bytes } = decode(readFileSync(path));
    const size = (await native(page).tree()).shown.size;
    return (x: number, y: number) => {
      const column = Math.min(width - 1, Math.max(0, Math.round((x * width) / size[0])));
      const row = Math.min(height - 1, Math.max(0, Math.round((y * height) / size[1])));
      const at = (row * width + column) * channels;
      return [bytes[at], bytes[at + 1], bytes[at + 2]] as const;
    };
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

/** A PNG of 8 bits a channel, with or without transparency, as the app writes its picture. */
function decode(file: Buffer) {
  let [width, height, channels] = [0, 0, 0];
  const parts: Buffer[] = [];
  for (let at = 8; at < file.length;) {
    const length = file.readUInt32BE(at);
    const kind = file.toString("latin1", at + 4, at + 8);
    const data = file.subarray(at + 8, at + 8 + length);
    if (kind === "IHDR") {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      channels = { 2: 3, 6: 4 }[data[9]] ?? 0;
      if (data[8] !== 8 || !channels || data[12]) throw new Error("a picture in another form");
    } else if (kind === "IDAT") parts.push(data);
    at += length + 12;
  }
  const lines = inflateSync(Buffer.concat(parts));
  const stride = width * channels;
  const bytes = Buffer.alloc(stride * height);
  for (let row = 0; row < height; row++) {
    const filter = lines[row * (stride + 1)];
    for (let at = 0; at < stride; at++) {
      const left = at < channels ? 0 : bytes[row * stride + at - channels];
      const up = row ? bytes[(row - 1) * stride + at] : 0;
      const corner = row && at >= channels ? bytes[(row - 1) * stride + at - channels] : 0;
      const guess = left + up - corner;
      const [a, b, c] = [Math.abs(guess - left), Math.abs(guess - up), Math.abs(guess - corner)];
      const near = a <= b && a <= c ? left : b <= c ? up : corner;
      const before = [0, left, up, (left + up) >> 1, near][filter];
      bytes[row * stride + at] = lines[row * (stride + 1) + 1 + at] + before;
    }
  }
  return { width, height, channels, bytes };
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
