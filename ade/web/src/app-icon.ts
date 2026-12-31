// Gives Agent the icon chosen on the appearance page. Rust keeps the picture and shows it again at the next launch,
// before there is a page.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { readEnv } from "./appearance-apply";
import type { AppearanceStore } from "./appearance-store";
import { eyesPicture } from "./app-icon-drawing";
import { bodyPicture, OWN_ICON, partsOf, type AppIcon } from "./app-icons";

async function load(source: string) {
  const image = new Image();
  image.src = source;
  await image.decode();
  return image;
}

async function pngOf(icon: AppIcon, mac: boolean) {
  const parts = partsOf(icon);
  const [body, eyes] = await Promise.all([load(bodyPicture(parts)), load(eyesPicture(parts))]);
  // The Dock shows up to 256 pixels. A window's icon takes 16 to 48 on Windows and Linux, where GTK drops one of 512.
  const size = mac ? 512 : 64;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const context = canvas.getContext("2d")!;
  context.imageSmoothingQuality = "high";
  let edge = 0;
  if (mac) {
    // macOS draws a chosen icon as it is, so it brings what Apple's template has: 824 of 1024 pixels, and a shadow.
    edge = (size * 100) / 1024;
    context.shadowColor = "rgb(0 0 0 / 30%)";
    context.shadowBlur = size / 50;
    context.shadowOffsetY = size / 100;
  }
  context.drawImage(body, edge, edge, size - 2 * edge, size - 2 * edge);
  context.shadowColor = "transparent";
  context.drawImage(eyes, edge, edge, size - 2 * edge, size - 2 * edge);
  return canvas.toDataURL("image/png").split(",")[1]!;
}

export function startAppIcon(store: AppearanceStore): () => void {
  if (!isTauri()) return () => {};
  let shown: AppIcon | null = null;
  const show = async () => {
    const icon = store.getState().settings.appIcon;
    if (icon === shown) return;
    try {
      await invoke("set_app_icon", { png: icon === OWN_ICON ? null : await pngOf(icon, readEnv().mac) });
      shown = icon;
    } catch (error) {
      // The next change of any setting tries again, and so does the next start.
      console.warn("The app icon is not changed:", error);
    }
  };
  // One after the other, so the icon chosen last is the one that stays.
  let turn = Promise.resolve();
  const next = () => void (turn = turn.then(show));
  // The kept picture is not of this icon if Agent quit too soon, and an update may have drawn the icon anew.
  // WebKit has no requestIdleCallback.
  (window.requestIdleCallback ?? setTimeout)(next);
  return store.subscribe(next);
}
