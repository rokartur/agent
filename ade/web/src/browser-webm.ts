const text = (value: string) => new TextEncoder().encode(value);
const number = (value: number, length: number) =>
  Uint8Array.from({ length }, (_, at) => Math.floor(value / 256 ** (length - 1 - at)) % 256);

/** An element of Matroska: its id, its size in four bytes marked as such, and what is in it. */
function element(id: number, ...parts: BlobPart[]) {
  const body = new Blob(parts);
  return new Blob([number(id, Math.ceil(id.toString(16).length / 2)), number(0x10000000 + body.size, 4), body]);
}

/** What a video begins with. `film` is known at its end: how many milliseconds it lasts, and its size in bytes. */
export function webmHead(width: number, height: number, film?: { lasts: number; bytes: number }) {
  const head = element(
    0x1a45dfa3,
    element(0x4286, number(1, 1)),
    element(0x42f7, number(1, 1)),
    element(0x42f2, number(4, 1)),
    element(0x42f3, number(8, 1)),
    element(0x4282, text("webm")),
    element(0x4287, number(4, 1)),
    element(0x4285, number(2, 1)),
  );
  const lasts = new DataView(new ArrayBuffer(8));
  lasts.setFloat64(0, film?.lasts ?? 0);
  const info = element(
    0x1549a966,
    element(0x2ad7b1, number(1_000_000, 4)),
    element(0x4489, lasts),
    element(0x4d80, text("Agent")),
    element(0x5741, text("Agent")),
  );
  const track = element(
    0xae,
    element(0xd7, number(1, 1)),
    element(0x73c5, number(1, 1)),
    element(0x83, number(1, 1)),
    element(0x86, text("V_VP8")),
    element(0xe0, element(0xb0, number(width, 2)), element(0xba, number(height, 2))),
  );
  // Until the segment's size is known, ones say so.
  const inside = film ? number(film.bytes - head.size - 12, 7) : new Uint8Array(7).fill(255);
  return new Blob([head, number(0x18538067, 4), Uint8Array.of(1), inside, info, element(0x1654ae6b, track)]);
}

/** One picture in a cluster of its own. */
export function webmCluster(chunk: Pick<EncodedVideoChunk, "byteLength" | "copyTo" | "type" | "timestamp">) {
  const data = new Uint8Array(chunk.byteLength);
  chunk.copyTo(data);
  const block = element(0xa3, Uint8Array.of(0x81, 0, 0, chunk.type === "key" ? 0x80 : 0), data);
  return element(0x1f43b675, element(0xe7, number(Math.round(chunk.timestamp / 1000), 4)), block);
}

export const webmBytes = (chunks: Blob[]) => chunks.reduce((sum, chunk) => sum + chunk.size, 0);
