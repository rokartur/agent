import { applyAll, newJob, type JobEvent, type WorktreeEvent } from "../../src/worktrees";
import { JobView } from "../../src/worktrees.tsx";
import data from "./projects.json";

const none = () => {};

export default () => (
  <div style={{ padding: 24 }} className="flex flex-col gap-6">
    {(data.jobs as unknown as WorktreeEvent[][]).map((events, at) => {
      const job = `job-${at}`;
      const state = applyAll(
        newJob(job),
        events.map((event, seq): JobEvent => ({ job, seq, event })),
      );
      return <JobView key={job} state={state} onCancel={none} onRetry={none} />;
    })}
  </div>
);
