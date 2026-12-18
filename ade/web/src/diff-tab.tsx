import { DiffFilePreviewContext, DiffReviewRoot, type DiffComment, type ReviewFile } from "@rokartur/ui/diff-review";
import { DiffImages } from "./diff-images";
import { SearchableDiff } from "./diff-find";
import { Icon } from "./icon";
import { Button } from "@rokartur/ui/button";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import { reviewPrompt, sendPrompt, sessionChanges, type SessionInfo } from "./ipc";
import { parseGitPatch } from "./git-patch";
import { onRecords } from "./live";

/** The diff tab: session `session`'s changes since its start commit, every file, read only. */
export function DiffTab({ session }: { session: SessionInfo }) {
  const [against, setAgainst] = useState<string | null>(null);
  const changes = useQuery({
    queryKey: ["changes", session.id, against],
    queryFn: () => sessionChanges(session.id, against),
  });
  const client = useQueryClient();
  // A rewind retires earlier writes, including their gutter markers.
  useEffect(
    () =>
      onRecords(session.id, (batch) => {
        if (batch.some(({ event }) => event.type === "turn_end" || event.type === "wrote" || event.type === "rewind"))
          void client.invalidateQueries({ queryKey: ["changes", session.id] });
      }),
    [session.id, client],
  );
  const files = useMemo(() => parseGitPatch(changes.data?.patch ?? ""), [changes.data?.patch]);
  const [byBase, setByBase] = useState<Record<string, DiffComment[]>>({});
  const baseKey = against ?? "";
  const comments = Object.hasOwn(byBase, baseKey) ? byBase[baseKey] : [];
  const setComments = (next: DiffComment[]) => setByBase((old) => ({ ...old, [baseKey]: next }));
  const imagePreview = useMemo(
    () => (file: ReviewFile) => {
      if (!file.binary && (file.status !== "renamed" || file.hunks.length)) return null;
      const image = /\.(png|jpe?g|gif|webp)$/i;
      if (!image.test(file.path) && !image.test(file.oldPath ?? "")) return null;
      return <DiffImages id={session.id} against={against} path={file.path} oldPath={file.oldPath} />;
    },
    [session.id, against],
  );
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
  if (changes.isError)
    return (
      <div role="alert" className="p-4 text-sm text-danger">
        {String(changes.error)}
        {against && <Button onClick={() => setAgainst(null)}>Compare with start commit</Button>}
      </div>
    );
  if (changes.data === null)
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 p-6 text-center text-sm">
        <Icon name="git-branch" className="mb-1 size-6 text-muted" />
        <p className="font-medium">No repository</p>
        <p className="max-w-52 text-xs leading-5 text-secondary">Open a Git project to review changes here.</p>
      </div>
    );
  if (!changes.data) return null;
  const { branch, start_from, truncated, omitted } = changes.data;
  return (
    <div className="flex h-full flex-col">
      <div className="flex flex-none items-center gap-1 px-3 py-1 text-xs text-secondary">
        <select
          aria-label="Diff base"
          value={against ?? ""}
          onChange={(event) => setAgainst(event.target.value || null)}
        >
          <option value="">Start commit</option>
          {changes.data.refs.map((reference) => (
            <option key={reference}>{reference}</option>
          ))}
        </select>
        <span aria-hidden="true">→</span>
        <span>
          {branch ? branch : <span className="rounded bg-surface-muted px-1">detached HEAD</span>}
          {start_from && ` from ${start_from}`}
        </span>
        {truncated && " · cut at 3 MiB"}
        {omitted > 0 && ` · ${omitted} untracked files not shown`}
      </div>
      <DiffReviewRoot
        key={baseKey}
        files={files}
        readOnly
        comments={comments}
        onCommentsChange={setComments}
        author={{ name: "You" }}
        className="min-h-0 flex-1"
      >
        <DiffFilePreviewContext.Provider value={imagePreview}>
          <SearchableDiff agentLines={changes.data.agent_lines} />
        </DiffFilePreviewContext.Provider>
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
