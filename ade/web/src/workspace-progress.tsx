import { useQuery } from "@tanstack/react-query";
import { worktreeJobs } from "./worktrees-ipc";
import { WorktreeJobPanel } from "./worktrees.tsx";

export function WorktreeProgress({ session }: { session: string }) {
  const jobs = useQuery({
    queryKey: ["worktree-jobs", session],
    queryFn: worktreeJobs,
    refetchInterval: (query) => (query.state.data?.some((job) => job.job.startsWith(session + "-")) ? false : 500),
  });
  const job = jobs.data?.findLast((job) => job.job.startsWith(session + "-"));
  if (!job) return <p role="status">Preparing worktree…</p>;
  return <WorktreeJobPanel job={job.job} />;
}
