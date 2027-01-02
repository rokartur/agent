import { fileLink } from "./file-link";

/** The recorded edit stays usable even if Git can no longer show the file. */
export type RecordedDiff = { type: "diff"; path?: string; oldText?: string | null; newText?: string };
export type DiffRequest = { owner: string; path: string; change: RecordedDiff };

/** A tool path can be relative to the agent's working directory, a Git
 * path, or a file URL. Only select a file actually present in this review. */
export function reviewPath(path: string, cwd: string, root: string, files: readonly string[]): string | undefined {
  const windows = /^[a-z]:[/\\]/i.test(root);
  const url = /^file:\/\//i.test(path);
  const relative = !url && !/^(?:[/\\]|[a-z]:[/\\])/i.test(path);
  const candidates = relative && cwd ? [cwd.replace(/[/\\]$/, "") + "/" + path, path] : [path];
  for (const candidate of candidates) {
    // #, ? and % in a raw filename are literal, not URL delimiters.
    const link = url ? candidate : candidate.replace(/[%#?]/g, encodeURIComponent);
    const target = fileLink(root, link);
    if (!target || "outside" in target || target.line !== undefined) continue;
    if (files.includes(target.path)) return target.path;
    if (windows) {
      const match = files.filter((name) => name.toLowerCase() === target.path.toLowerCase());
      if (match.length === 1) return match[0];
    }
  }
}

/** A Git path as one in the checkout's own folder, which lies at `prefix` of its repository; undefined outside it. */
export function pathInFolder(path: string, prefix: string) {
  return path.startsWith(prefix) ? path.slice(prefix.length) : undefined;
}

/** IPC reads can't be cancelled midway. Preserve the trailing update even
 * when several tool completions and the turn end arrive during one read. */
export function coalesceRefresh(read: () => Promise<unknown>) {
  let reading = false;
  let queued = false;
  let disposed = false;
  const settled = () => {
    reading = false;
    if (queued) request();
  };
  function request() {
    if (disposed) return;
    if (reading) {
      queued = true;
      return;
    }
    reading = true;
    queued = false;
    // The query owns the error and displays the retry action.
    void read().then(settled, settled);
  }
  return {
    request,
    dispose: () => {
      disposed = true;
    },
  };
}
