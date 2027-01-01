// The bell in the sidebar footer: how many sessions wait on the user, and a list of them, each one click from its
// session, with Mark all read and the way to the activity page. Needs you comes first.
import { Button, buttonClass } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useState } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { activity, setUnread } from "./ipc";
import { StatusGlyph } from "./sidebar-row";

export function Bell({ open, showActivity }: { open: (id: string) => void; showActivity: () => void }) {
  const t = useTranslation();
  const [shown, setShown] = useState(false);
  // At start the workspace has read the feed a moment before the sidebar shows.
  const feed = useQuery({ queryKey: ["activity"], queryFn: activity, staleTime: 5_000 });
  const client = useQueryClient();
  const unread = feed.data?.filter((entry) => entry.unread) ?? [];
  const waiting = [
    ...unread.filter((entry) => entry.kind === "needs_you"),
    ...unread.filter((entry) => entry.kind !== "needs_you"),
  ];
  const finished = unread.filter((entry) => entry.kind !== "needs_you").map((entry) => entry.id);
  const count = waiting.length;
  const markAllRead = async () => {
    setShown(false);
    await setUnread(finished, false);
    await Promise.all([
      client.invalidateQueries({ queryKey: ["activity"] }),
      client.invalidateQueries({ queryKey: ["sidebar"] }),
    ]);
  };
  return (
    <Popover open={shown} onOpenChange={setShown}>
      <PopoverTrigger
        aria-label={count === 0 ? t("Notifications") : t("Notifications, {count} waiting", { count })}
        title={t("Notifications")}
        className={cn(buttonClass({ variant: "ghost", size: "sm" }), "gap-0.5 px-1.5 text-xs tabular-nums")}
      >
        <Icon name="bell" />
        {count > 0 && <span>{count > 9 ? "9+" : count}</span>}
      </PopoverTrigger>
      <PopoverContent>
        <div className="flex w-70 flex-col gap-1">
          {count === 0 && <p className="p-2 text-sm text-secondary">{t("Nothing waits on you.")}</p>}
          <ul aria-label={t("Waiting sessions")} className="flex max-h-90 flex-col gap-0.5 overflow-y-auto">
            {waiting.map((entry) => (
              <li key={entry.id}>
                <button
                  onClick={() => {
                    setShown(false);
                    open(entry.id);
                  }}
                  className="flex w-full flex-col rounded-md px-2 py-1 text-left hover:bg-hover active:bg-surface-pressed"
                >
                  <span className="truncate text-sm">{entry.title}</span>
                  <span className="flex items-center gap-1 text-xs text-secondary">
                    {entry.kind !== "new_worktree" && (
                      <span aria-hidden="true">
                        <StatusGlyph status={entry.kind === "finished" ? "done" : entry.kind} />
                      </span>
                    )}
                    {entry.kind === "needs_you"
                      ? t("Needs you")
                      : entry.kind === "failed"
                        ? t("Failed")
                        : entry.kind === "new_worktree"
                          ? t("New worktree")
                          : t("Finished")}
                  </span>
                </button>
              </li>
            ))}
          </ul>
          <div className="flex gap-1 pt-1">
            <Button size="sm" variant="ghost" disabled={finished.length === 0} onClick={() => void markAllRead()}>
              {t("Mark all read")}
            </Button>
            <span className="flex-1" />
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                setShown(false);
                showActivity();
              }}
            >
              {t("Show activity")}
            </Button>
          </div>
        </div>
      </PopoverContent>
    </Popover>
  );
}
