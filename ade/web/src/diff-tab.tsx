import {
  DiffReviewBody,
  DiffReviewCounts,
  DiffReviewRoot,
  DiffReviewTitle,
  DiffReviewToolbar,
  DiffReviewViewOptions,
  DiffReviewViewToggle,
  parsePatch,
  type DiffComment,
} from "@rokartur/ui/diff-review";
import { Button } from "@rokartur/ui/button";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import { reviewPrompt, sendPrompt, sessionChanges, type SessionInfo } from "./ipc";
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
  const [comments, setComments] = useState<DiffComment[]>([]);
  const [sendError, setSendError] = useState<string | null>(null);
  const send = async () => {
    const prompt = await reviewPrompt(
      comments.map(({ path, lines, side, text }) => ({
        path,
        start: lines.start,
        end: lines.end,
        removed: side === "old",
        text,
      })),
    );
    setSendError(null);
    // A turn already running refuses the prompt; the comments stay to send after it.
    await sendPrompt(session.id, prompt).then(
      () => setComments([]),
      (error: unknown) => setSendError(String(error)),
    );
  };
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
      <DiffReviewRoot
        files={files}
        readOnly
        comments={comments}
        onCommentsChange={setComments}
        author={{ name: "You" }}
        className="min-h-0 flex-1"
      >
        <DiffReviewToolbar>
          <DiffReviewTitle />
          <DiffReviewCounts />
          <DiffReviewViewToggle />
          <DiffReviewViewOptions />
        </DiffReviewToolbar>
        <DiffReviewBody />
      </DiffReviewRoot>
      {comments.length > 0 && (
        <div className="flex flex-none items-center gap-2 border-t border-border-subtle px-3 py-2 text-sm">
          <span className="flex-1 text-secondary">{sendError ?? "The agent gets every comment in one prompt."}</span>
          <Button size="sm" onClick={() => void send()}>
            {comments.length === 1 ? "Send 1 comment" : `Send ${comments.length} comments`}
          </Button>
        </div>
      )}
    </div>
  );
}
