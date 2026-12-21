import type { ByteSource } from "./file-disk-image";
import { PreviewError } from "./file-opening-error";

export const DISK_IMAGE_MAX_FETCH_BYTES = 128 << 20;
export const DISK_IMAGE_REQUEST_LIMIT = 16 << 20;

/** A read is tied to one already-open file. Neither workers nor image entries
 * can supply a path, trigger a mount or read beyond the original file. */
export function diskSource(
  size: number,
  readChunk: (offset: number, length: number) => Promise<Uint8Array<ArrayBuffer>>,
  budget = DISK_IMAGE_MAX_FETCH_BYTES,
): ByteSource {
  let requests = 0;
  return {
    size,
    async read(offset, length, signal) {
      signal?.throwIfAborted();
      if (
        !Number.isSafeInteger(size) ||
        !Number.isSafeInteger(offset) ||
        !Number.isSafeInteger(length) ||
        offset < 0 ||
        length < 0 ||
        offset > size - length
      )
        throw new PreviewError({ code: "disk-image-damaged" });
      if (length > budget || length > 64 << 20) throw new PreviewError({ code: "disk-image-too-large" });
      budget -= length;
      const out = length > DISK_IMAGE_REQUEST_LIMIT ? new Uint8Array(length) : undefined;
      for (let i = 0; i < length; i += DISK_IMAGE_REQUEST_LIMIT) {
        if (++requests > 8192) throw new PreviewError({ code: "disk-image-too-large" });
        const take = Math.min(DISK_IMAGE_REQUEST_LIMIT, length - i);
        const bytes = await readChunk(offset + i, take);
        signal?.throwIfAborted();
        if (bytes.byteLength !== take) throw new PreviewError({ code: "file-unavailable" });
        if (!out) return bytes;
        out.set(bytes, i);
      }
      return out ?? new Uint8Array(0);
    },
  };
}
