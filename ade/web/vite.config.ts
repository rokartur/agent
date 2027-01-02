import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { bundleCheck, chunkGroups, galleryFlag } from "./bundling.ts";
import { kitIcons } from "./kit-icons.ts";
import { npmLicenses } from "./npm-licenses.ts";
import { pdfAssets } from "./pdf-assets.ts";

// Tauri loads the dev server at this fixed port (`devUrl` in ade/tauri.conf.json).
export default defineConfig(({ command }) => {
  // NAV-20: the @rokartur/ui gallery is a test page. `ADE_GALLERY=1 bun run build` (or `bun run tauri build`) builds
  // it in; a production build leaves out its route's demos and styles.
  const gallery = galleryFlag(process.env.ADE_GALLERY) ?? command === "serve";
  return {
    // heic-to/csp normally creates a blob worker. Load its decoder in a same-origin Vite worker instead.
    resolve: {
      alias: {
        "ade-heif-decoder": join(
          dirname(createRequire(import.meta.url).resolve("heic-to")),
          "../src/lib/libheif-without-unsafe-eval.js",
        ),
      },
    },
    plugins: [react(), tailwindcss(), kitIcons(), pdfAssets(), npmLicenses(), bundleCheck({ gallery })],
    define: { __ADE_GALLERY__: JSON.stringify(gallery) },
    // The dev server bundles @rokartur/ui ahead, without the plugins above: its icons need this one there too.
    optimizeDeps: { rolldownOptions: { plugins: [kitIcons()] } },
    build: {
      rolldownOptions: {
        input: { main: "index.html", mobile: "mobile.html" },
        output: { codeSplitting: { groups: chunkGroups } },
      },
    },
    clearScreen: false,
    server: { port: 5173, strictPort: true },
  };
});
