import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  build: { rollupOptions: { input: { index: "index.html", term: "term.html" } } },
});
