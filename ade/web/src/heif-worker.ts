// The CSP-compatible libheif distribution bundled with heic-to. Decode only the primary image, which can
// follow tiles and thumbnails. A separate worker per conversion releases the decoder heap on termination.
import build from "ade-heif-decoder";

async function convert(file: File, maxEdge: number) {
  const codec = build();
  const decoder = new codec.HeifDecoder();
  const frames = decoder.decode(await file.arrayBuffer());
  try {
    const frame = frames.find((f) => f.is_primary()) ?? frames[0];
    if (!frame) throw new Error("Missing image");
    const width = frame.get_width(),
      height = frame.get_height();
    if (width <= 0 || height <= 0 || width * height > 64_000_000) throw new Error("Invalid dimensions");
    const pixels = new ImageData(width, height);
    for (let i = 3; i < pixels.data.length; i += 4) pixels.data[i] = 255;
    const image = await new Promise<ImageData>((resolve, reject) =>
      frame.display(pixels, (data) => (data ? resolve(data) : reject(new Error("Cannot decode image")))),
    );
    const bitmap = await createImageBitmap(image);
    const scale = maxEdge ? Math.min(1, maxEdge / Math.max(width, height)) : 1;
    const canvas = new OffscreenCanvas(Math.max(1, Math.round(width * scale)), Math.max(1, Math.round(height * scale)));
    const context = canvas.getContext("2d", { alpha: false });
    if (!context) throw new Error("Cannot draw image");
    context.fillStyle = "white";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    bitmap.close();
    return await canvas.convertToBlob({ type: "image/jpeg", quality: 0.92 });
  } finally {
    for (const frame of frames) frame.free();
    if (decoder.decoder) codec.heif_context_free(decoder.decoder);
  }
}
self.onmessage = ({ data }: { data: { file: File; maxEdge: number } }) => {
  void convert(data.file, data.maxEdge).then(
    (blob) => self.postMessage(blob),
    () => self.postMessage(null),
  );
};
