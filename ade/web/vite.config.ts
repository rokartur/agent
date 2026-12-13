import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { icons } from "./icons";

// Tauri loads the dev server at this fixed port (`devUrl` in ade/tauri/tauri.conf.json).
export default defineConfig({
  plugins: [react(), tailwindcss(), icons()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
});
