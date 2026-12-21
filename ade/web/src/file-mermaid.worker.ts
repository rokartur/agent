import { renderAsync } from "pele/lazy";

// Keep synchronous parsing and layout off the renderer. The owner enforces a
// wall-clock limit, including diagrams with short input but expensive layout.
self.onmessage = async ({ data }: MessageEvent<string>) => {
  try {
    const diagram = await renderAsync(data, {
      links: false,
      images: false,
      linkSchemes: [],
      imageSchemes: [],
      autoDirection: false,
      limit: 65536,
      outputLimit: 2 << 20,
      maxEdges: 2048,
    });
    if (diagram.width > 16384 || diagram.height > 16384 || diagram.width * diagram.height > 32 * 1024 * 1024)
      throw new Error("Diagram too large");
    self.postMessage(diagram.svg);
  } catch {
    self.postMessage(null);
  }
};
