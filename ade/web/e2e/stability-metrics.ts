import { execFileSync, spawnSync } from "node:child_process";
import { setTimeout as delay } from "node:timers/promises";
import type { CDPSession, Page } from "@playwright/test";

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

function processes(root: number) {
  const ids = tree(root);
  const rows = execFileSync("/bin/ps", ["-p", ids.join(","), "-o", "pid=,rss=,time="], { encoding: "utf8" });
  const result = new Map<number, { rssKiB: number; cpuSeconds: number }>();
  for (const line of rows.trim().split("\n")) {
    const [pid, rss, time] = line.trim().split(/\s+/);
    const cpuSeconds = time!.split(":").reduce((seconds, part) => seconds * 60 + Number(part), 0);
    if (!Number.isFinite(cpuSeconds) || !Number.isFinite(Number(rss))) throw new Error("Cannot read process counters.");
    result.set(Number(pid), { rssKiB: Number(rss), cpuSeconds });
  }
  if (!result.has(root)) throw new Error("The test app exited while sampling.");
  return result;
}

function descriptors(root: number, ids: number[]) {
  // lsof's numeric descriptors exclude cwd, mapped libraries and executable references.
  const result = spawnSync("/usr/sbin/lsof", ["-nP", "-a", "-p", ids.join(","), "-Fpf"], { encoding: "utf8" });
  // macOS lsof returns 1 with partial output when a short-lived child has already
  // exited since ps. Never mix that incomplete descriptor count with the old PID list.
  if (result.status === 1 && !result.stderr && ids.some((id) => id !== root && !running(id))) return null;
  if (result.status !== 0) throw new Error("Cannot read descriptors of the test app.");
  let main = false;
  let mainFds = 0;
  let treeFds = 0;
  for (const line of result.stdout.split("\n")) {
    if (line.startsWith("p")) main = Number(line.slice(1)) === root;
    else if (/^f\d+$/.test(line)) {
      if (main) mainFds++;
      treeFds++;
    }
  }
  if (!mainFds) throw new Error("No descriptors were reported for the test app.");
  return { mainFds, treeFds };
}

function processSnapshot(root: number) {
  for (let exitedDuringRead = 0; exitedDuringRead < 3; exitedDuringRead++) {
    const counters = processes(root);
    const counts = descriptors(root, [...counters.keys()]);
    if (counts) return { counters, counts, exitedDuringRead };
  }
  throw new Error("Children of the test app kept exiting during the descriptor measurement.");
}

/** Optional on macOS where the developer tools may inspect this test process. Keep only the numeric totals. */
function footprint(root: number) {
  if (process.env.ADE_TEST_VMMAP !== "1") return {};
  const maps = spawnSync("/usr/bin/vmmap", ["-summary", String(root)], { encoding: "utf8", timeout: 10_000 });
  if (maps.status !== 0) throw new Error("Cannot inspect the memory of the test application.");
  const physical = /^Physical footprint:\s+([\d.]+[KMG])/m.exec(maps.stdout)?.[1];
  const zones = maps.stdout.split(/^MALLOC ZONE\s/m)[1];
  const allocations = zones?.match(/^TOTAL\s+\S+\s+\S+\s+\S+\s+\S+\s+(\d+)\s/m)?.[1];
  if (!physical || !allocations) throw new Error("Missing physical or allocation totals in vmmap.");
  // CEF can use an allocator whose zone vmmap cannot inspect. The footprint is
  // reported for the process, but the object count then covers fewer zones.
  return {
    mainFootprint: physical,
    mainAllocations: Number(allocations),
    incompleteZones: /(?:can't|cannot) examine .*malloc zone|memory analysis will be incomplete/i.test(maps.stderr),
  };
}

const callbackIds = (page: Page) =>
  page.evaluate(() => {
    const bridge = (window as unknown as { __TAURI_INTERNALS__: { callbacks: Map<number, unknown> } })
      .__TAURI_INTERNALS__;
    return [...bridge.callbacks.keys()];
  });

export const subscriptions = async (page: Page) => (await callbackIds(page)).length;

async function resizeListeners(cdp: CDPSession) {
  const { result } = await cdp.send("Runtime.evaluate", { expression: "window" });
  const objectId = result.objectId!;
  try {
    const { listeners } = await cdp.send("DOMDebugger.getEventListeners", { objectId });
    return listeners.filter(({ type }) => type === "resize").length;
  } finally {
    await cdp.send("Runtime.releaseObject", { objectId });
  }
}

/** Idle CPU is measured over a wall-clock interval, normalized to one CPU. RSS includes shared pages.
 * Run garbage collection before sampling so detached nodes left in the live heap remain visible. */
export async function idle(page: Page, cdp: CDPSession, root: number, cycles: number) {
  await cdp.send("HeapProfiler.collectGarbage");
  await delay(350);
  await cdp.send("HeapProfiler.collectGarbage");
  const dom = await cdp.send("Memory.getDOMCounters");
  const heap = await cdp.send("Runtime.getHeapUsage");
  // Each in-flight invoke registers a temporary success/error pair. Count the
  // callbacks that survive the entire idle period separately from those pairs.
  const initialIds = new Set(await callbackIds(page));
  const first = processes(root);
  const start = performance.now();
  await delay(2_000);
  const { counters: last, counts, exitedDuringRead } = processSnapshot(root);
  const ms = performance.now() - start;
  const finalIds = await callbackIds(page);
  let treeRssKiB = 0;
  let cpu = 0;
  for (const [pid, counter] of last) {
    treeRssKiB += counter.rssKiB;
    const before = first.get(pid);
    if (before) cpu += counter.cpuSeconds - before.cpuSeconds;
  }
  return {
    cycles,
    children: last.size - 1,
    mainRssKiB: last.get(root)!.rssKiB,
    treeRssKiB,
    cpuPercent: Math.round((cpu * 100_000 * 10) / ms) / 10,
    idleMs: Math.round(ms),
    ...counts,
    exitedDuringRead,
    ...footprint(root),
    callbacks: finalIds.length,
    persistentCallbacks: finalIds.filter((id) => initialIds.has(id)).length,
    resizeListeners: await resizeListeners(cdp),
    heapKiB: Math.round(heap.usedSize / 1024),
    ...dom,
  };
}
