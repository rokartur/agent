import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Locator } from "@playwright/test";

/** Writes `text` to the clipboard and pastes it into `field`. */
export async function pasteText(field: Locator, text: string) {
  await field.page().evaluate((text) => navigator.clipboard.writeText(text), text);
  await field.press("ControlOrMeta+v");
}

/** Copies a file as Finder does and pastes it into `field`. */
export async function pasteFile(field: Locator, name: string, bytes: Buffer) {
  const path = join(mkdtempSync(join(tmpdir(), "ade-paste-")), name);
  writeFileSync(path, bytes);
  execFileSync("osascript", ["-e", `set the clipboard to (POSIX file ${JSON.stringify(path)})`]);
  await field.press("ControlOrMeta+v");
}
