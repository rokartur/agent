import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { join } from "node:path";
import { defineConfig } from "vite";
import { icons } from "../icons.ts";

export default defineConfig({
  root: import.meta.dirname,
  cacheDir: join(import.meta.dirname, "../node_modules/.vite-look"),
  plugins: [react(), tailwindcss(), icons()],
  define: { __ADE_GALLERY__: "false" },
  optimizeDeps: { rolldownOptions: { plugins: [icons()] } },
  server: { port: Number(process.env.LOOK_PORT), strictPort: true, fs: { allow: [join(import.meta.dirname, "../..")] } },
});
