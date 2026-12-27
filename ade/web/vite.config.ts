import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { bundleCheck, chunkGroups } from "./bundling.ts";
import { icons } from "./icons.ts";
import { pdfAssets } from "./pdf-assets.ts";

// The page phones and browsers get from client access; the app itself is native.
export default defineConfig({
  // heic-to/csp normally creates a blob worker. Load its decoder in a same-origin Vite worker instead.
  resolve: {
    alias: {
      "ade-heif-decoder": join(
        dirname(createRequire(import.meta.url).resolve("heic-to")),
        "../src/lib/libheif-without-unsafe-eval.js",
      ),
    },
  },
  plugins: [react(), tailwindcss(), icons(), pdfAssets(), bundleCheck()],
  // The dev server bundles @rokartur/ui ahead, without the plugins above: its icons need this one there too.
  optimizeDeps: { rolldownOptions: { plugins: [icons()] } },
  build: {
    rolldownOptions: {
      input: { mobile: "mobile.html" },
      output: { codeSplitting: { groups: chunkGroups } },
    },
  },
  clearScreen: false,
  server: { port: 5173, strictPort: true },
});
