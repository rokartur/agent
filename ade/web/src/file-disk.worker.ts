import type { ListedEntry } from "./file-preview-binary";
import { listDiskImage, type DiskImageListing } from "./file-disk-image";
import { diskSource } from "./file-disk-source";
import { isPreviewError } from "./file-opening-error";

export type DiskCommand =
  | { op: "list"; size: number }
  | { op: "open"; path: string; token: number }
  | { op: "cancel" }
  | { op: "data"; id: number; bytes: Uint8Array<ArrayBuffer> };

export type DiskMessage =
  | { type: "read"; id: number; offset: number; length: number }
  | { type: "listing"; volume: string; entries: ListedEntry[] }
  | { type: "entry"; token: number; bytes: Uint8Array<ArrayBuffer> }
  | { type: "error"; token?: number; code: string };

function send(message: DiskMessage, transfer: ArrayBuffer[] = []) {
  self.postMessage(message, { transfer });
}

let next = 0;
const pending = new Map<number, (value: Uint8Array<ArrayBuffer>) => void>();
const request = (offset: number, length: number) =>
  new Promise<Uint8Array<ArrayBuffer>>((resolve) => {
    const id = ++next;
    pending.set(id, resolve);
    send({ type: "read", id, offset, length });
  });

let listing: DiskImageListing | undefined;
let active: AbortController | undefined;
self.onmessage = async ({ data }: MessageEvent<DiskCommand>) => {
  if (data.op === "data") {
    pending.get(data.id)?.(data.bytes);
    pending.delete(data.id);
    return;
  }
  active?.abort();
  const controller = (active = new AbortController());
  if (data.op === "cancel") return;
  try {
    if (data.op === "list") {
      listing = await listDiskImage(diskSource(data.size, request));
      const entries = listing.entries.map(({ path, directory, size, link, modified }) => ({
        name: path,
        folder: directory,
        size,
        link,
        modified,
      }));
      send({ type: "listing", entries, volume: listing.volume });
    } else if (listing) {
      const bytes = await listing.readFile(data.path, 16 << 20, controller.signal);
      if (!controller.signal.aborted) send({ type: "entry", token: data.token, bytes }, [bytes.buffer]);
    }
  } catch (cause) {
    if (!controller.signal.aborted)
      send({
        type: "error",
        token: data.op === "open" ? data.token : undefined,
        code: isPreviewError(cause) ? cause.code : "disk-image-damaged",
      });
  }
};
