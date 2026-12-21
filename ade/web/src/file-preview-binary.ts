// A binary file as T3's BinaryViewer shows it when it knows no better: a hex dump, and for a ZIP container (ZIP,
// JAR, Office, ODF, EPUB) the list of its entries read from the central directory, without unpacking anything.

const hex = (byte: number) => byte.toString(16).padStart(2, "0");

/** Row `row` of a classic hex dump: offset, sixteen bytes in two groups of eight, and the printable ASCII. */
export function hexRow(data: Uint8Array, row: number, base = 0): string {
  const start = row * 16;
  const bytes = data.subarray(start, start + 16);
  const cells: string[] = [];
  for (let i = 0; i < 16; i++) {
    cells.push(i < bytes.length ? hex(bytes[i]!) : "  ");
    if (i === 7) cells.push("");
  }
  let text = "";
  for (const byte of bytes) text += byte >= 0x20 && byte < 0x7f ? String.fromCharCode(byte) : ".";
  const offset = (base + start).toString(16).padStart(8, "0");
  return `${offset}  ${cells.join(" ")}  |${text}|`;
}

export type ListedEntry = {
  name: string;
  size: number;
  folder: boolean;
  encrypted?: boolean;
  link?: string;
  modified?: string | null;
};
export type ZipEntry = ListedEntry & { compressed: number; encrypted: boolean };
export type ZipListing = { entries: ZipEntry[]; encrypted: boolean };

// Archive rows and size formatting follow T3 Code Nightly 6517's binaryPreviewProtocol
// and state/attachments (MIT, public/licenses/t3-code-MIT.txt).
const names = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
type ArchiveRow = ListedEntry & { label: string };

/** Never extract paths or follow links. Keep the original ZIP name as the member key. */
export function archiveFolder(entries: readonly ListedEntry[], folder: string) {
  const children = new Map<string, ArchiveRow>();
  const prefix = folder ? folder + "/" : "";
  for (const entry of entries) {
    const path = entry.name
      .split("/")
      .filter((part) => part && part !== ".")
      .join("/");
    if (!path.startsWith(prefix)) continue;
    const rest = path.slice(prefix.length);
    if (!rest) continue;
    const slash = rest.indexOf("/");
    if (!entry.folder && slash < 0) {
      children.set("file:" + entry.name, { ...entry, label: rest });
      continue;
    }
    const label = slash < 0 ? rest : rest.slice(0, slash);
    const key = "folder:" + label;
    const child = children.get(key) ?? { name: prefix + label, label, size: 0, folder: true };
    child.size += entry.size;
    if (slash < 0) child.modified = entry.modified;
    children.set(key, child);
  }
  return [...children.values()].sort((a, b) => Number(b.folder) - Number(a.folder) || names.compare(a.label, b.label));
}

export function previewSize(bytes: number) {
  if (!bytes) return "0 bytes";
  const kb = Math.ceil(bytes / 1024);
  return kb < 1024 ? kb + " KB" : (bytes / (1024 * 1024)).toFixed(1) + " MB";
}

// ZIP stores local wall-clock fields. Keep these coordinates timezone-free to
// preserve the calendar date even when it coincides with a DST transition.
function zipModified(value: number): string | null {
  const year = 1980 + (value >>> 25);
  const month = (value >>> 21) & 15;
  const day = (value >>> 16) & 31;
  const hours = (value >>> 11) & 31;
  const minutes = (value >>> 5) & 63;
  const seconds = (value & 31) * 2;
  const date = new Date(Date.UTC(year, month - 1, day, hours, minutes, seconds));
  if (date.getUTCMonth() !== month - 1 || date.getUTCDate() !== day || hours > 23 || minutes > 59 || seconds > 59)
    return null;
  return date.toISOString().slice(0, -1);
}

const EOCD = 0x06054b50;
const CENTRAL = 0x02014b50;

/** The entries of the ZIP in `data` (its tail is enough: the central directory and the end record), or null. */
export function readZipEntries(data: Uint8Array): ZipListing | null {
  if (data.length < 22) return null;
  const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
  // The end record sits in the last 64 KiB + 22 bytes (its comment is at most 65535 bytes).
  let end = -1;
  for (let at = data.length - 22; at >= Math.max(0, data.length - 22 - 0xffff); at--) {
    if (view.getUint32(at, true) === EOCD) {
      end = at;
      break;
    }
  }
  if (end < 0) return null;
  const count = view.getUint16(end + 10, true);
  const size = view.getUint32(end + 12, true);
  // The directory's offset is from the archive start; with only a tail loaded it sits just before the end record.
  let at = view.getUint32(end + 16, true);
  if (at + size > end) at = end - size;
  if (at < 0) return null;
  const decoder = new TextDecoder();
  const entries: ZipEntry[] = [];
  for (let i = 0; i < count; i++) {
    if (at + 46 > data.length || view.getUint32(at, true) !== CENTRAL)
      return entries.length ? { entries, encrypted: entries.some((e) => e.encrypted) } : null;
    const flags = view.getUint16(at + 8, true);
    const compressed = view.getUint32(at + 20, true);
    const uncompressed = view.getUint32(at + 24, true);
    const nameLength = view.getUint16(at + 28, true);
    const extra = view.getUint16(at + 30, true);
    const comment = view.getUint16(at + 32, true);
    if (at + 46 + nameLength + extra + comment > end) return null;
    const name = decoder.decode(data.subarray(at + 46, at + 46 + nameLength));
    const modified = zipModified(view.getUint32(at + 12, true));
    entries.push({
      name,
      size: uncompressed,
      compressed,
      folder: name.endsWith("/"),
      encrypted: (flags & 1) === 1,
      modified,
    });
    at += 46 + nameLength + extra + comment;
  }
  return { entries, encrypted: entries.some((entry) => entry.encrypted) };
}

export function formatBytes(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}
