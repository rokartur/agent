import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "./internationalization";
import { worktreeJobs } from "./worktrees-ipc";
import { WorktreeJobPanel } from "./worktrees.tsx";

export function WorktreeProgress({ session }: { session: string }) {
  const t = useTranslation();
  const jobs = useQuery({
    queryKey: ["worktree-jobs", session],
    queryFn: worktreeJobs,
    refetchInterval: (query) => (query.state.data?.some((job) => job.job.startsWith(session + "-")) ? false : 500),
  });
  const job = jobs.data?.findLast((job) => job.job.startsWith(session + "-"));
  if (!job) return <p role="status">{t("Preparing worktree…")}</p>;
  return <WorktreeJobPanel job={job.job} />;
}
