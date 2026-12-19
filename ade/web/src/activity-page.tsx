// The activity page (#511): each session's latest finished turn, request waiting on the user or new worktree, newest
// first, with the reply it left, as ade-core's activity module lists them.
import { Button } from "@rokartur/ui/button";
import { Markdown } from "@rokartur/ui/markdown";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { selectRows } from "./selection";
import { activity, fileSessions, setUnread } from "./ipc";

const KIND_LABELS = { needs_you: "Needs you", finished: "Finished", failed: "Failed", new_worktree: "New worktree" };
const KIND_COLORS = {
  needs_you: "text-warning",
  finished: "text-secondary",
  failed: "text-danger",
  new_worktree: "text-secondary",
};

export function ActivityPage({ open, close }: { open: (id: string) => void; close: () => void }) {
  const feed = useQuery({ queryKey: ["activity"], queryFn: activity });
  const [picked, setPicked] = useState<string>();
  const [selected, setSelected] = useState<string[]>([]);
  const client = useQueryClient();
  const entries = feed.data ?? [];
  const shown = entries.find((entry) => entry.id === picked) ?? entries[0];
  // A session that needs an answer stays unread until it gets one.
  const unread = entries.filter((entry) => entry.unread && entry.kind !== "needs_you").map((entry) => entry.id);
  const selectedIds = selected.filter((id) => entries.some((entry) => entry.id === id));
  const readIds = selectedIds.length ? unread.filter((id) => selectedIds.includes(id)) : unread;
  const update = async (archive: boolean) => {
    if (archive) await fileSessions(selectedIds, null, true);
    else await setUnread(readIds, false);
    setSelected([]);
    await Promise.all([
      client.invalidateQueries({ queryKey: ["activity"] }),
      client.invalidateQueries({ queryKey: ["sidebar"] }),
      client.invalidateQueries({ queryKey: ["sessions"] }),
    ]);
  };
  return (
    <section aria-label="Activity" className="flex min-h-0 flex-1 flex-col gap-4 p-4">
      <header className="flex items-center gap-2">
        <h1 className="flex-1 text-lg font-medium">Activity</h1>
        <Button variant="secondary" disabled={readIds.length === 0} onClick={() => void update(false)}>
          {selectedIds.length ? "Mark read" : "Mark all read"}
        </Button>
        {selectedIds.length > 0 && (
          <>
            <span className="text-xs text-secondary">{selectedIds.length} selected</span>
            <Button variant="secondary" onClick={() => void update(true)}>
              Archive
            </Button>
            <Button variant="ghost" onClick={() => setSelected([])}>
              Clear selection
            </Button>
          </>
        )}
        <Button variant="ghost" onClick={close}>
          Done
        </Button>
      </header>
      {feed.isSuccess && entries.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-1 text-center">
          <p className="font-medium">No activity yet</p>
          <p className="text-sm text-secondary">Finished turns, agents waiting on you and new worktrees show here.</p>
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 items-start gap-4">
          <ul aria-label="Activity list" className="flex max-h-full w-80 flex-none flex-col gap-0.5 overflow-y-auto">
            {entries.map((entry) => (
              <li key={entry.id}>
                <button
                  aria-current={entry.id === shown?.id ? "true" : undefined}
                  aria-label={`${entry.title}, ${KIND_LABELS[entry.kind]}${entry.unread ? ", unread" : ""}`}
                  aria-pressed={selectedIds.includes(entry.id)}
                  onClick={(event) => {
                    if (event.shiftKey || (navigator.userAgent.includes("Mac") ? event.metaKey : event.ctrlKey)) {
                      setSelected(
                        selectRows(
                          selectedIds,
                          shown?.id,
                          entries.map((item) => item.id),
                          entry.id,
                          event.shiftKey,
                        ),
                      );
                    } else {
                      setSelected([]);
                      setPicked(entry.id);
                    }
                  }}
                  className="flex w-full items-start gap-2 rounded-md px-2 py-1 text-left aria-current:bg-surface-muted aria-pressed:bg-surface-muted"
                >
                  <span className={`mt-1.5 size-2 flex-none rounded-full ${entry.unread ? "bg-accent" : ""}`} />
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="flex gap-2">
                      <span className={`min-w-0 flex-1 truncate text-sm ${entry.unread ? "font-semibold" : ""}`}>
                        {entry.title}
                      </span>
                      <span className="flex-none text-xs text-secondary">{entry.ago}</span>
                    </span>
                    <span className="flex gap-1 text-xs">
                      <span className={`flex-none ${KIND_COLORS[entry.kind]}`}>{KIND_LABELS[entry.kind]}</span>
                      <span className="min-w-0 truncate text-secondary">in {entry.project}</span>
                    </span>
                    {entry.reply && (
                      <span className="truncate text-xs text-secondary">
                        {entry.reply.split("\n").find((line) => line.trim())}
                      </span>
                    )}
                  </span>
                </button>
              </li>
            ))}
          </ul>
          {shown && (
            <article aria-label={shown.title} className="flex max-h-full min-w-0 flex-1 flex-col gap-3 overflow-y-auto">
              <div className="flex items-center gap-2">
                <div className="flex min-w-0 flex-1 flex-col">
                  <h2 className="truncate text-lg font-semibold">{shown.title}</h2>
                  <p className="text-xs text-secondary">{`${KIND_LABELS[shown.kind]} in ${shown.project}, ${shown.ago}`}</p>
                </div>
                <Button variant="secondary" onClick={() => open(shown.id)}>
                  Open session
                </Button>
              </div>
              {shown.reply ? (
                <Markdown text={shown.reply} smooth={false} />
              ) : (
                <p className="text-sm text-secondary">No reply yet.</p>
              )}
            </article>
          )}
        </div>
      )}
    </section>
  );
}
