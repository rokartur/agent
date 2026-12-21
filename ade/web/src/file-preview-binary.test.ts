import { expect, test } from "vitest";
import { archiveFolder, hexRow, previewSize, readZipEntries } from "./file-preview-binary";

test("a hex row shows the offset, sixteen bytes and their printable text", () => {
  const data = new TextEncoder().encode("Hello, world!\n\0\x7f!");
  expect(hexRow(data, 0)).toBe("00000000  48 65 6c 6c 6f 2c 20 77  6f 72 6c 64 21 0a 00 7f  |Hello, world!...|");
  expect(hexRow(data, 1)).toBe(`00000010  21${" ".repeat(46)}  |!|`);
});

/** A ZIP with stored (uncompressed) entries, as a writer without compression makes it. */
function zip(entries: { name: string; data: string; encrypted?: boolean }[]) {
  const enc = new TextEncoder();
  const parts: Uint8Array[] = [];
  const central: Uint8Array[] = [];
  let offset = 0;
  for (const entry of entries) {
    const name = enc.encode(entry.name);
    const data = enc.encode(entry.data);
    const local = new DataView(new ArrayBuffer(30));
    local.setUint32(0, 0x04034b50, true);
    local.setUint16(6, entry.encrypted ? 1 : 0, true);
    local.setUint32(18, data.length, true);
    local.setUint32(22, data.length, true);
    local.setUint16(26, name.length, true);
    parts.push(new Uint8Array(local.buffer), name, data);
    const dir = new DataView(new ArrayBuffer(46));
    dir.setUint32(0, 0x02014b50, true);
    dir.setUint16(8, entry.encrypted ? 1 : 0, true);
    dir.setUint32(20, data.length, true);
    dir.setUint32(24, data.length, true);
    dir.setUint16(28, name.length, true);
    dir.setUint32(42, offset, true);
    central.push(new Uint8Array(dir.buffer), name);
    offset += 30 + name.length + data.length;
  }
  const size = central.reduce((n, part) => n + part.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, entries.length, true);
  end.setUint16(10, entries.length, true);
  end.setUint32(12, size, true);
  end.setUint32(16, offset, true);
  const all = [...parts, ...central, new Uint8Array(end.buffer)];
  const out = new Uint8Array(all.reduce((n, part) => n + part.length, 0));
  let at = 0;
  for (const part of all) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}

test("a ZIP lists its entries from the central directory, folders and encryption marked", () => {
  const listing = readZipEntries(
    zip([
      { name: "docs/", data: "" },
      { name: "docs/a.txt", data: "hello" },
      { name: "secret.bin", data: "xx", encrypted: true },
    ]),
  );
  expect(listing!.entries.map((entry) => [entry.name, entry.size, entry.folder, entry.encrypted])).toEqual([
    ["docs/", 0, true, false],
    ["docs/a.txt", 5, false, false],
    ["secret.bin", 2, false, true],
  ]);
  expect(listing!.encrypted).toBe(true);
});

test("bytes that are not a ZIP give no listing", () => {
  expect(readZipEntries(new TextEncoder().encode("not a zip at all"))).toBeNull();
});

test("viewer status rounds a partial kilobyte up and changes units before displaying 1024 KB", () => {
  expect([0, 1, 1024, 1025, 1047552, 1047553, 1572864].map(previewSize)).toEqual([
    "0 bytes",
    "1 KB",
    "1 KB",
    "2 KB",
    "1023 KB",
    "1.0 MB",
    "1.5 MB",
  ]);
});

test("the archive browser lists only direct children, including implicit and empty directories", () => {
  const entries = [
    { name: "hello.txt", folder: false, size: 7 },
    { name: "notes/10.txt", folder: false, size: 12 },
    { name: "notes/test/subdir/a.txt", folder: false, size: 22 },
    { name: "notes/2.txt", folder: false, size: 7 },
    { name: "notes/", folder: true, size: 0, modified: "2026-01-02T03:04:05Z" },
    { name: "empty/", folder: true, size: 0 },
    { name: "Applications", folder: false, size: 10, link: "/Applications" },
  ];
  const root = archiveFolder(entries, "");
  expect(root.map((entry) => entry.label)).toEqual(["empty", "notes", "Applications", "hello.txt"]);
  expect(root[1]?.modified).toBe("2026-01-02T03:04:05Z");
  expect(root[2]?.link).toBe("/Applications");
  expect(archiveFolder(entries, "notes").map((entry) => entry.name)).toEqual([
    "notes/test",
    "notes/2.txt",
    "notes/10.txt",
  ]);
  expect(archiveFolder(entries, "empty")).toEqual([]);
});
