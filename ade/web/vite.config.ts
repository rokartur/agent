import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { bundleCheck, chunkGroups, galleryFlag } from "./bundling.ts";
import { icons } from "./icons.ts";
import { pdfAssets } from "./pdf-assets.ts";

// Tauri loads the dev server at this fixed port (`devUrl` in ade/tauri/tauri.conf.json).
export default defineConfig(({ command }) => {
  // NAV-20: the @rokartur/ui gallery is a test page. `ADE_GALLERY=1 bun run build` (or `bun run tauri build`) builds
  // it in; a production build leaves out its route's demos and styles.
  const gallery = galleryFlag(process.env.ADE_GALLERY) ?? command === "serve";
  return {
    plugins: [react(), tailwindcss(), icons(), pdfAssets(), bundleCheck({ gallery })],
    define: { __ADE_GALLERY__: JSON.stringify(gallery) },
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
