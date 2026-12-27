import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import type { Page as NativePage } from "./gpui/page";

/** Writes `text` to the clipboard and pastes it into `field`. */
export async function pasteText(field: Locator, text: string) {
  await field.page().evaluate((text) => navigator.clipboard.writeText(text), text);
  await field.press("ControlOrMeta+v");
}

/** Copies `bytes` as the file `name`, or as a picture alone. */
export async function copy(page: Page, name: string, bytes: Buffer, as: "file" | "image" = "file") {
  const path = join(mkdtempSync(join(tmpdir(), "ade-paste-")), name);
  writeFileSync(path, bytes);
  await (page as unknown as NativePage).copyFile(path, as);
}

/** Copies a file as the system's file manager does and pastes it into `field`. */
export async function pasteFile(field: Locator, name: string, bytes: Buffer) {
  await copy(field.page(), name, bytes);
  await field.press("ControlOrMeta+v");
}
