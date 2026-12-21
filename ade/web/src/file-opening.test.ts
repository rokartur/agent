import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { makeDocument } from "../e2e/document-fixture";
import { openDocumentPackage } from "./file-package";
import { readDocument } from "./file-documents";
import { listDiskImage } from "./file-disk-image";
import { diskSource } from "./file-disk-source";

test("range reads stop at image bounds and enforce a cumulative transfer budget", async () => {
  const calls: number[] = [];
  const source = diskSource(
    2048,
    async (offset, length) => {
      calls.push(offset);
      return new Uint8Array(length);
    },
    1024,
  );
  for (const [offset, length] of [
    [-1, 4],
    [2047, 2],
    [0, 2.4],
    [Infinity, 0],
    [1, NaN],
  ]) {
    await expect(source.read(offset!, length!)).rejects.toMatchObject({ code: "disk-image-damaged" });
  }
  expect(calls).toEqual([]);
  await expect(source.read(0, 512)).resolves.toHaveLength(512);
  await expect(source.read(512, 512)).resolves.toHaveLength(512);
  await expect(source.read(1024, 1)).rejects.toMatchObject({ code: "disk-image-too-large" });
  expect(calls).toEqual([0, 512]);
  await expect(diskSource(10, async () => new Uint8Array(1)).read(0, 10)).rejects.toMatchObject({
    code: "file-unavailable",
  });
});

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

test("unsupported OpenDocument encryption fails without rendering cleartext fragments", async () => {
  const bytes = await makeDocument({
    "META-INF/manifest.xml": '<manifest><file-entry full-path="content.xml"><encryption-data/></file-entry></manifest>',
    "content.xml": "<document><p>Partial cleartext</p></document>",
  });
  const result = await openDocumentPackage("odt", bytes);
  expect(result).toMatchObject({ state: "error" });
  expect(JSON.stringify(result)).not.toContain("Partial cleartext");
});

const fixtures = process.env.ADE_TEST_DOCUMENTS;
const fixture = (...path: string[]) => new Uint8Array(readFileSync(join(fixtures!, ...path)));

test.skipIf(!fixtures)("an HFS+ image lists folders, links and bounded contents without mounting", async () => {
  const bytes = fixture("disk-images", "demo.dmg");
  const source = diskSource(bytes.length, async (offset, length) => bytes.slice(offset, offset + length));
  const result = await listDiskImage(source);
  expect(result.volume).toBe("Demo 1.0");
  expect(result.entries.find((entry) => entry.path === "Applications")?.link).toBe("/Applications");
  const path = "Demo.app/Contents/MacOS/Demo";
  await expect(result.readFile(path, 2)).rejects.toMatchObject({ code: "archive-entry-too-large" });
  expect(new TextDecoder().decode(await result.readFile(path, 1024))).toBe("#!/bin/sh\necho demo\n");
});

test.skipIf(!fixtures)("protected Office documents require explicit input for every independent open", async () => {
  for (const [path, kind] of [
    ["locked.docx", "docx"],
    ["standard.docx", "docx"],
    ["locked.odt", "odt"],
  ] as const) {
    const bytes = fixture("file-passwords", path);
    expect(await openDocumentPackage(kind, bytes)).toEqual({ state: "locked", incorrect: false });
  }
  const bytes = fixture("file-passwords", "locked.docx");
  expect(await openDocumentPackage("docx", bytes, "incorrect")).toEqual({ state: "locked", incorrect: true });
  // Public synthetic Word fixture and its documented opening password in T3 Nightly 6517.
  const result = await openDocumentPackage("docx", bytes, "open me");
  expect(result.state).toBe("ready");
  if (result.state === "ready") expect(JSON.stringify(readDocument("docx", result.files))).toContain("Unlocked Word");
  expect(await openDocumentPackage("docx", bytes)).toEqual({ state: "locked", incorrect: false });
});
