import { execFileSync } from "node:child_process";
import { closeSync, mkdirSync, openSync, rmSync, statSync, statfsSync, writeSync } from "node:fs";
import { join } from "node:path";

// Opt in on macOS with ADE_TEST_FULL_DISK=hfs. The image is disposable and
// bounded. No path, including the mount point, comes from the environment.
const CAPACITY = 16 * 1024 * 1024;

export async function onTestVolume(
  home: string,
  run: (root: string, fill: () => void, release: () => void) => Promise<void>,
) {
  if (process.platform !== "darwin") throw new Error("The HFS+ volume test requires macOS.");
  const root = join(home, ".agents", "app");
  const image = join(home, "storage-test.dmg");
  const reserve = join(root, "test-only.dat");
  mkdirSync(root, { recursive: true });
  const imageTool = (...args: string[]) => execFileSync("/usr/bin/hdiutil", args, { stdio: "pipe" });
  imageTool("create", "-size", "16m", "-layout", "NONE", "-fs", "HFS+", "-volname", "ADEStorageTest", image);
  imageTool("attach", "-nobrowse", "-noautoopen", "-owners", "on", "-mountpoint", root, image);
  try {
    const device = statSync(root).dev;
    const { blocks, bsize } = statfsSync(root);
    if (device === statSync(home).dev || blocks * bsize !== CAPACITY) {
      throw new Error("Expected an isolated 16 MiB test volume. Refusing to fill any other destination.");
    }
    const fill = () => {
      if (statSync(root).dev !== device) throw new Error("The test volume is no longer mounted.");
      const file = openSync(reserve, "wx", 0o600);
      try {
        const chunk = Buffer.alloc(64 * 1024);
        let written = 0;
        while (written < CAPACITY) {
          // HFS+ rejects a write larger than its free space as a whole.
          const bytes = Math.min(chunk.length, Math.max(1, statfsSync(root).bavail) * bsize, CAPACITY - written);
          const count = writeSync(file, chunk, 0, bytes);
          if (!count) throw new Error("No bytes were written to the test volume.");
          written += count;
        }
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code === "ENOSPC" && statfsSync(root).bavail === 0) return;
        throw error;
      } finally {
        closeSync(file);
      }
      throw new Error("Expected the test volume to report ENOSPC.");
    };
    const release = () => rmSync(reserve, { force: true });
    await run(root, fill, release);
  } finally {
    imageTool("detach", root);
    rmSync(image);
  }
}
