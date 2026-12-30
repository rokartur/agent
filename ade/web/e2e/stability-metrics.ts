import { spawnSync } from "node:child_process";

/** Observe only the app this test launched and its descendants. No process names, command lines or file paths. */
export function tree(root: number) {
  if (!Number.isSafeInteger(root) || root <= 1) throw new Error("Missing test process id.");
  const ids = new Set([root]);
  for (const parent of ids) {
    const children = spawnSync("/usr/bin/pgrep", ["-P", String(parent)], { encoding: "utf8" });
    if (children.status === 1) continue;
    if (children.status !== 0) throw new Error("Cannot list children of the test app.");
    for (const word of children.stdout.trim().split(/\s+/)) {
      const pid = Number(word);
      if (!Number.isSafeInteger(pid) || pid <= 1) throw new Error("Unexpected child process id.");
      ids.add(pid);
    }
  }
  return [...ids];
}

export function running(pid: number) {
  if (!Number.isSafeInteger(pid) || pid <= 1) throw new Error("Missing test process id.");
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ESRCH") return false;
    throw error;
  }
}
