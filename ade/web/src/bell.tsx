// The bell in the sidebar footer: how many sessions wait on the user, and a list of them, each one click from its
// session, with Mark all read and the way to the activity page. Needs you comes first.
import { Button, buttonClass } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useEffect, useRef, useState } from "react";
import { entryLabel } from "./activity-labels";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { activity, setUnread } from "./ipc";
import { ease, play } from "./motion";
import { Count, StatusGlyph } from "./sidebar-row";

const SWING = ["0deg", "-12deg", "9deg", "-5deg", "0deg"].map((rotate) => ({ rotate }));
const SWING_TIME = { duration: 420, ease: ease.panel };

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
  const bell = useRef<HTMLSpanElement>(null);
  const known = useRef<Set<string> | null>(null);
  useEffect(() => {
    if (!feed.data) return;
    const before = known.current;
    known.current = new Set(feed.data.filter((entry) => entry.unread).map((entry) => `${entry.id} ${entry.kind}`));
    // The first answer is what was there already.
    if (before && [...known.current].some((each) => !before.has(each))) play(bell.current!, SWING, SWING_TIME);
  }, [feed.data]);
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
        <Icon ref={bell} name="bell" className="origin-top" />
        {count > 0 && (
          <Count value={Math.min(count, 10)} className="">
            {count > 9 ? "9+" : count}
          </Count>
        )}
      </PopoverTrigger>
      <PopoverContent>
        <div className="flex w-70 flex-col gap-1">
          {count === 0 && <p className="p-2 text-sm text-secondary">{t("Nothing waits on you.")}</p>}
          <ul aria-label={t("Waiting threads")} className="flex max-h-90 flex-col gap-0.5 overflow-y-auto">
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
                    {t(entryLabel(entry))}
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
