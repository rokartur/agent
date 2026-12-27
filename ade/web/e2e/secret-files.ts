import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

/** The files under `home` that hold `text`, the browser's profile and session logs included; its databases use UTF-16. */
export function holding(home: string, text: string): string[] {
  const forms = [Buffer.from(text), Buffer.from(text, "utf16le")];
  return readdirSync(home, { withFileTypes: true }).flatMap((entry) => {
    const path = join(home, entry.name);
    if (entry.isDirectory()) return holding(path, text);
    if (!entry.isFile()) return [];
    const bytes = readFileSync(path);
    return forms.some((form) => bytes.includes(form)) ? [path] : [];
  });
}

/** Windows has no mode: `pasted_keys.rs` checks the file's access list there. */
export const ownerOnly = (file: string) => process.platform === "win32" || (statSync(file).mode & 0o777) === 0o600;
