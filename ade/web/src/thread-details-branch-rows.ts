import type { ExistingWorktree, RefChoice } from "./worktrees";

export type BranchRow = {
  /** The ref's own name, as the list shows it. */
  name: string;
  /** What Git switches to: the local name of a remote branch, which then tracks it. */
  target: string;
  badge?: "current" | "worktree" | "remote" | "default";
  disabled: boolean;
};

const localName = (remote: string) => remote.slice(remote.indexOf("/") + 1);

/** The branches a thread can switch to, its own one first. A remote branch that is also local is left out. */
export function branchRows(
  refs: readonly RefChoice[],
  existing: readonly ExistingWorktree[],
  thread: { branch: string; cwd: string },
  defaultBranch: string | undefined,
  query: string,
): BranchRow[] {
  const locals = new Set(refs.filter((ref) => ref.kind === "local").map((ref) => ref.name));
  const elsewhere = new Set(
    existing.flatMap((worktree) => (worktree.branch && worktree.path !== thread.cwd ? [worktree.branch] : [])),
  );
  // `current` is the main checkout's branch, which another worktree cannot check out either.
  for (const ref of refs) if (ref.current) elsewhere.add(ref.name);
  const rows: BranchRow[] = [];
  for (const { name, kind } of refs) {
    if (kind === "tag") continue;
    if (kind === "remote") {
      const target = localName(name);
      if (target !== "HEAD" && !locals.has(target)) rows.push({ name, target, badge: "remote", disabled: false });
    } else if (name === thread.branch) rows.push({ name, target: name, badge: "current", disabled: false });
    else if (elsewhere.has(name)) rows.push({ name, target: name, badge: "worktree", disabled: true });
    else rows.push({ name, target: name, badge: name === defaultBranch ? "default" : undefined, disabled: false });
  }
  const rank = (row: BranchRow) =>
    row.badge === "current" ? 0 : row.badge === "default" ? 1 : row.badge === "remote" ? 3 : 2;
  const needle = query.trim().toLowerCase();
  return rows.filter((row) => row.name.toLowerCase().includes(needle)).sort((a, b) => rank(a) - rank(b));
}

/** The new branch the typed text names; undefined when it is empty or a branch of that name exists. */
export function newBranch(refs: readonly RefChoice[], query: string) {
  const name = query.trim();
  const taken = refs.some((ref) => ref.name === name || (ref.kind === "remote" && localName(ref.name) === name));
  return name && !taken ? name : undefined;
}
