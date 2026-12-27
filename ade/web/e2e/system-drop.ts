import type { Page } from "@playwright/test";
import type { Page as NativePage } from "./gpui/page";

/** Drops `paths` from the system at a point of the window. */
export async function systemDrop(app: { page: Page }, position: { x: number; y: number }, paths: string[]) {
  await (app.page as unknown as NativePage).dropFiles(position, paths);
}
