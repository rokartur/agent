import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { Plugin } from "vite";

// PDF.js resolves these two JavaScript decoders by literal filename relative to its
// local decoder directory. Keep the names stable and ship the resource licenses.
const files = [
  "LICENSE",
  "cmaps/LICENSE",
  "standard_fonts/LICENSE_FOXIT",
  "standard_fonts/LICENSE_LIBERATION",
  "wasm/LICENSE_JBIG2",
  "wasm/LICENSE_OPENJPEG",
  "wasm/LICENSE_PDFJS_JBIG2",
  "wasm/LICENSE_PDFJS_OPENJPEG",
  "wasm/jbig2_nowasm_fallback.js",
  "wasm/openjpeg_nowasm_fallback.js",
];

export function pdfAssets(): Plugin {
  return {
    name: "ade-pdf-assets",
    apply: "build",
    buildStart() {
      const root = dirname(createRequire(import.meta.url).resolve("pdfjs-dist/package.json"));
      for (const file of files) {
        this.emitFile({ type: "asset", fileName: "pdf/" + file, source: readFileSync(join(root, file)) });
      }
      const resolve = createRequire(import.meta.url).resolve;
      const licenses = {
        "heic-to": join(dirname(resolve("heic-to")), "../LICENSE"),
        "sql.js": join(dirname(resolve("sql.js/dist/sql-asm.js")), "../LICENSE"),
        "lucide-static": join(dirname(resolve("lucide-static/package.json")), "LICENSE"),
        pele: join(dirname(resolve("pele")), "../LICENSE"),
        dompurify: join(dirname(resolve("dompurify")), "../LICENSE"),
        "zip.js": join(dirname(resolve("@zip.js/zip.js")), "LICENSE"),
        "@noble/ciphers": join(dirname(resolve("@noble/ciphers/aes.js")), "LICENSE"),
        "@noble/hashes": join(dirname(resolve("@noble/hashes/sha2.js")), "LICENSE"),
        // The saxes 6.0.0 npm tarball omits its upstream LICENSE.
        saxes: fileURLToPath(new URL("./licenses/saxes-LICENSE", import.meta.url)),
        xmlchars: join(dirname(createRequire(resolve("saxes")).resolve("xmlchars")), "LICENSE"),
      };
      for (const [name, path] of Object.entries(licenses)) {
        this.emitFile({ type: "asset", fileName: "licenses/" + name + "/LICENSE", source: readFileSync(path) });
      }
    },
  };
}
