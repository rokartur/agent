import { expect, test } from "vitest";
import { listDiskImage } from "./file-disk-image";
import { diskSource } from "./file-disk-source";

test("unknown and protected disk images fail closed using only the trailer and header", async () => {
  for (const [magic, code] of [
    ["encrcdsa", "disk-image-encrypted"],
    ["not-valid", "disk-image-unsupported"],
  ] as const) {
    const bytes = new Uint8Array(1024);
    bytes.set(new TextEncoder().encode(magic));
    const calls: [number, number][] = [];
    const source = diskSource(bytes.length, async (offset, length) => {
      calls.push([offset, length]);
      return bytes.slice(offset, offset + length);
    });
    await expect(listDiskImage(source)).rejects.toMatchObject({ code });
    expect(calls).toEqual([
      [512, 512],
      [0, 8],
    ]);
  }
});
