import { cn } from "cn";
import { diffLines } from "./thread";
import type { RecordedDiff as Diff } from "./diff-request";

/** A file a call changed; "Open diff" shows it in the diff panel (CHAT-52). The diff is in the record, so a file
 * removed since still shows its last known change. */
export function DiffPreview({ diff, onOpen }: { diff: Diff; onOpen?: () => void }) {
  return (
    <div className="overflow-x-auto rounded-md bg-surface-muted font-mono text-xs">
      <div className="flex items-center gap-2 px-2 py-1">
        <p className="min-w-0 flex-1 truncate text-secondary">{diff.path}</p>
        {onOpen && (
          <button
            type="button"
            onClick={onOpen}
            className="shrink-0 rounded px-1.5 py-0.5 font-sans text-xs text-foreground hover:bg-surface"
          >
            Open diff
          </button>
        )}
      </div>
      {diffLines(diff.oldText ?? "", diff.newText ?? "").map(([mark, line], ix) => (
        <p
          key={ix}
          className={cn(
            "px-2 whitespace-pre",
            mark === "-" ? "bg-danger/15 text-danger" : mark === "+" ? "bg-success/15 text-success" : "text-secondary",
          )}
        >
          {mark} {line}
        </p>
      ))}
    </div>
  );
}
