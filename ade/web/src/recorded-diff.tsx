import { cn } from "cn";
import { Fragment, useMemo } from "react";
import { changedLines } from "./changed-lines";
import { DiffStat } from "./diff-stat";
import { diffLines } from "./thread";
import type { RecordedDiff as Diff } from "./diff-request";
import { useTranslation } from "./internationalization";
import { wordMarks, type Marks } from "./word-marks";
import { MoreChevron } from "./work-row";
import "./work-row.css";

/** A file a call changed; "Open diff" shows it in the diff panel (CHAT-52). The diff is in the record, so a file
 * removed since still shows its last known change. */
export function DiffPreview({
  diff,
  lines: given,
  onOpen,
  limit = Infinity,
  onMore,
}: {
  diff: Diff;
  /** The rows a call's own output gives, where the diff has more than one place. */
  lines?: [string, string][];
  onOpen?: () => void;
  /** The lines to show before "+N lines", which `onMore` opens. */
  limit?: number;
  onMore?: () => void;
}) {
  const t = useTranslation();
  const { oldText, newText } = diff;
  const lines = useMemo(() => given ?? diffLines(oldText ?? "", newText ?? ""), [given, oldText, newText]);
  const marks = useMemo(() => wordMarks(lines), [lines]);
  const rest = lines.length - limit;
  return (
    <div className="work-code overflow-x-auto rounded-control border border-border bg-(--transcript-code-surface) pb-1.5 select-text">
      <div className="mb-1.5 flex items-center gap-2 bg-foreground/5 px-3 py-1.5">
        <p className="min-w-0 flex-1 truncate text-foreground/85">{diff.path}</p>
        <DiffCounts diff={diff} />
        {onOpen && <OpenDiff onOpen={onOpen} />}
      </div>
      {lines.slice(0, limit).map(([mark, line], ix) => (
        <p
          key={ix}
          className={cn(
            "px-3 whitespace-pre",
            mark === "-" ? "bg-danger/15 text-danger" : mark === "+" ? "bg-success/15 text-success" : "text-muted",
          )}
        >
          {mark} <Words line={line} marks={marks.get(ix)} />
        </p>
      ))}
      {rest > 0 && (
        <button
          type="button"
          onClick={onMore}
          className="flex items-center gap-1 px-3 py-0.5 font-sans text-xs text-muted hover:text-foreground"
        >
          {t(rest === 1 ? "+{count} line" : "+{count} lines", { count: rest })}
          <MoreChevron open={false} />
        </button>
      )}
    </div>
  );
}

/** A changed line with its changed words in a stronger tint of its color. */
function Words({ line, marks = [] }: { line: string; marks?: Marks }) {
  let at = 0;
  return (
    <>
      {marks.map(([start, end]) => {
        const before = line.slice(at, start);
        at = end;
        return (
          <Fragment key={start}>
            {before}
            <span data-mark="" className="rounded-[2px] bg-current/20">
              {line.slice(start, end)}
            </span>
          </Fragment>
        );
      })}
      {line.slice(at)}
    </>
  );
}

/** "+3 -1": the lines an edit added and removed. */
export function DiffCounts({ diff: { oldText, newText } }: { diff: Diff }) {
  const counts = useMemo(() => changedLines(oldText ?? "", newText ?? ""), [oldText, newText]);
  return <DiffStat added={counts.additions} removed={counts.deletions} />;
}

export function OpenDiff({ onOpen }: { onOpen: () => void }) {
  const t = useTranslation();
  return (
    <button
      type="button"
      onClick={onOpen}
      className="h-6 shrink-0 cursor-pointer rounded-md border border-border bg-surface px-2 font-sans text-xs font-medium text-foreground hover:bg-surface-muted"
    >
      {t("Open diff")}
    </button>
  );
}
