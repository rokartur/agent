import { expect, test } from "vitest";
import { webmBytes, webmCluster, webmHead } from "./browser-webm";

test("the finished head takes the place of the first one and says how long the file is", async () => {
  const picture = webmCluster({
    type: "key",
    timestamp: 1_500_000,
    byteLength: 3,
    copyTo: (to) => (to as Uint8Array).set([7, 8, 9]),
  });
  const first = webmHead(640, 480);
  const bytes = webmBytes([first, picture]);
  const last = webmHead(640, 480, { lasts: 2000, bytes });
  expect(last.size).toBe(first.size);

  const head = new Uint8Array(await last.arrayBuffer());
  const segment = head.findIndex((_, at) => [0x18, 0x53, 0x80, 0x67].every((byte, by) => head[at + by] === byte));
  const inside = head.subarray(segment + 5, segment + 12).reduce((sum, byte) => sum * 256 + byte, 0);
  expect(segment + 12 + inside).toBe(bytes);
  expect(new Uint8Array(await picture.arrayBuffer())).toEqual(
    Uint8Array.from([
      0x1f, 0x43, 0xb6, 0x75, 0x10, 0, 0, 21, 0xe7, 0x10, 0, 0, 4, 0, 0, 5, 220, 0xa3, 0x10, 0, 0, 7, 0x81, 0, 0, 0x80,
      7, 8, 9,
    ]),
  );
});
