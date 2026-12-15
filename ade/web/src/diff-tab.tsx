import {
  DiffReviewBody,
  DiffReviewCounts,
  DiffReviewRoot,
  DiffReviewTitle,
  DiffReviewToolbar,
  DiffReviewViewOptions,
  DiffReviewViewToggle,
  parsePatch,
} from "@rokartur/ui/diff-review";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo } from "react";
import { sessionChanges, type SessionInfo } from "./ipc";
import { onRecords } from "./live";

/** The diff tab: session `session`'s changes since its start commit, every file, read only. */
export function DiffTab({ session }: { session: SessionInfo }) {
  const changes = useQuery({ queryKey: ["changes", session.id], queryFn: () => sessionChanges(session.id) });
  const client = useQueryClient();
  // An agent writes files during its turn; the diff reads them again when the turn ends.
  useEffect(
    () =>
      onRecords(session.id, (batch) => {
        if (batch.some(({ event }) => event.type === "turn_end"))
          void client.invalidateQueries({ queryKey: ["changes", session.id] });
      }),
    [session.id, client],
  );
  const files = useMemo(() => parsePatch(changes.data?.patch ?? ""), [changes.data?.patch]);
  if (changes.isError) return <p className="p-4 text-sm text-danger">{String(changes.error)}</p>;
  if (changes.data === null) return <p className="p-4 text-sm text-secondary">Not in a git repository.</p>;
  if (!changes.data) return null;
  const { branch, start_from, truncated, omitted } = changes.data;
  return (
    <div className="flex h-full flex-col">
      <p className="flex-none px-3 py-1 text-xs text-secondary">
        {branch ? branch : <span className="rounded bg-surface-muted px-1">detached HEAD</span>}
        {start_from && ` from ${start_from}`}
        {truncated && " · cut at 3 MiB"}
        {omitted > 0 && ` · ${omitted} untracked files not shown`}
      </p>
      <DiffReviewRoot files={files} readOnly className="min-h-0 flex-1">
        <DiffReviewToolbar>
          <DiffReviewTitle />
          <DiffReviewCounts />
          <DiffReviewViewToggle />
          <DiffReviewViewOptions />
        </DiffReviewToolbar>
        <DiffReviewBody />
      </DiffReviewRoot>
    </div>
  );
}
