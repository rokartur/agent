import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { join } from "node:path";
import { defineConfig } from "vite";
import { icons } from "../icons.ts";

/** The accent the app asks macOS for: a page alone in a browser would keep to the one of a Linux desktop. */
const accent = {
  name: "accent",
  enforce: "pre" as const,
  transform: (code: string, id: string) =>
    id.endsWith("/src/theme.ts") ? code.replace('let accent = "#3584e4"', 'let accent = matchMedia("(prefers-color-scheme: dark)").matches ? "#0a84ff" : "#007aff"') : null,
};

export default defineConfig({
  root: import.meta.dirname,
  cacheDir: join(import.meta.dirname, "../node_modules/.vite-look"),
  plugins: [accent, react(), tailwindcss(), icons()],
  define: { __ADE_GALLERY__: "false" },
  optimizeDeps: { rolldownOptions: { plugins: [icons()] } },
  server: { port: Number(process.env.LOOK_PORT), strictPort: true, fs: { allow: [join(import.meta.dirname, "../..")] } },
});
