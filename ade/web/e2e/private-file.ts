// Whether a file or folder is its owner's alone: by its mode on macOS and Linux, and on Windows, which has none, by its
// access list. Administrators and the system open everything there, as root does elsewhere.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect } from "./app";

let me: string | undefined;

/** Windows' own tool: a shell of Git for Windows has another `whoami` first on PATH. */
const system = (name: string) => join(process.env.SystemRoot!, "System32", `${name}.exe`);

/** The SIDs, or their short names in SDDL, of those whom Windows lets do anything with `path`. */
function allowed(path: string) {
  const folder = mkdtempSync(join(tmpdir(), "ade-acl-"));
  try {
    const saved = join(folder, "acl");
    // `/L` asks about a socket file itself, which cannot be opened as a file.
    execFileSync(system("icacls"), [path, "/save", saved, "/L", "/Q"], { stdio: "pipe" });
    const [, list = ""] = readFileSync(saved, "utf16le").split(/\r?\n/);
    // No list at all would let everyone in.
    expect(list, `the access list of ${path}`).toMatch(/^D:\w*\(/);
    return [...list.matchAll(/\((\w+);[^)]*;([^;)]+)\)/g)].filter(([, kind]) => kind !== "D").map(([, , who]) => who!);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

/** Asserts that no other user of this computer may read `path`. */
export function expectPrivate(path: string, message = `${path} is the owner's alone`) {
  if (process.platform !== "win32") {
    const found = statSync(path);
    expect(found.mode & 0o777, message).toBe(found.isDirectory() ? 0o700 : 0o600);
    return;
  }
  me ??= /S-1-[\d-]+/.exec(execFileSync(system("whoami"), ["/user", "/fo", "csv", "/nh"], { encoding: "utf8" }))![0];
  // The computer's first account goes by LA, and OW is the file's owner, whoever that is.
  const mine = [me, "OW", ...(me.endsWith("-500") ? ["LA"] : [])];
  const others = allowed(path).filter((who) => !["SY", "BA", ...mine].includes(who));
  expect(others, message).toEqual([]);
}
