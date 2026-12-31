// The modern build needs a newer WebKit than macOS 15 has.
import { getDocument, PDFWorker, VerbosityLevel } from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";

// Resolve PDF.js's built-in fonts and character maps from a finite bundle manifest.
// No name or URL supplied by a document is ever fetched.
const bundled = import.meta.glob<string>(
  [
    "../node_modules/pdfjs-dist/cmaps/*.bcmap",
    "../node_modules/pdfjs-dist/standard_fonts/*.pfb",
    "../node_modules/pdfjs-dist/standard_fonts/*.ttf",
  ],
  { query: "?url&inline", import: "default" },
);

class LocalResources {
  async fetch({ kind, filename }: { kind: string; filename: string }) {
    const folder = kind === "cMapUrl" ? "cmaps" : "standard_fonts";
    const load = bundled["../node_modules/pdfjs-dist/" + folder + "/" + filename];
    if (!load) throw new Error("Missing built-in PDF resource.");
    const encoded = await load();
    if (!encoded.startsWith("data:") || !encoded.includes(";base64,")) throw new Error("Invalid PDF resource.");
    return Uint8Array.from(atob(encoded.split(",")[1]!), (byte) => byte.charCodeAt(0));
  }
}

/** A dedicated local worker owns the document. No scripting manager, XFA form, or browser plugin. */
export function openPdf(bytes: Uint8Array) {
  const port = new Worker(workerUrl, { type: "module", name: "PDF preview" });
  try {
    return attach(port, bytes);
  } catch (error) {
    port.terminate();
    throw error;
  }
}

function attach(port: Worker, bytes: Uint8Array) {
  const worker = PDFWorker.create({ port, verbosity: VerbosityLevel.ERRORS });
  const decoder = import.meta.env.DEV ? "/node_modules/pdfjs-dist/wasm/" : "/pdf/wasm/";
  const task = getDocument({
    worker,
    data: bytes.slice(),
    enableXfa: false,
    useWasm: false,
    useWorkerFetch: false,
    useSystemFonts: true,
    BinaryDataFactory: LocalResources,
    wasmUrl: new URL(decoder, location.href).href,
    canvasMaxAreaInBytes: 32 * 1024 * 1024,
    maxImageSize: 8 * 1024 * 1024,
    verbosity: VerbosityLevel.ERRORS,
  });
  const failed = new Promise<never>((_, reject) => {
    port.onerror = () => reject(new Error("Cannot start the PDF reader."));
  });
  const close = () => {
    let released = false;
    const release = () => {
      if (released) return;
      released = true;
      clearTimeout(limit);
      port.onerror = null;
      try {
        worker.destroy();
      } finally {
        port.terminate();
      }
    };
    // A worker still decoding malformed input must not hold an unmounted tab indefinitely.
    const limit = setTimeout(release, 1000);
    void task.destroy().then(release, release);
  };
  return { task, ready: Promise.race([task.promise, failed]), close };
}
