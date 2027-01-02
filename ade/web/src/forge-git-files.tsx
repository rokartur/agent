// The files a commit takes: T3 Code's part of the commit dialog (GitActionsControl.tsx at 146d4b69). Copyright (c)
// 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { ScrollArea } from "@rokartur/ui/scroll-area";
import { cn } from "cn";
import { useState } from "react";
import type { ForgeGitStatus } from "./forge-ipc";
import { useTranslation } from "./internationalization";
import { useLineCounts } from "./thread-changes";

export function CommitFiles({
  session,
  folder,
  status,
  chosen,
  pick,
  disabled,
}: {
  session: string;
  folder: string;
  status: ForgeGitStatus;
  chosen: string[];
  pick: (paths: string[]) => void;
  disabled: boolean;
}) {
  const t = useTranslation();
  const [editing, setEditing] = useState(false);
  const counted = useLineCounts(session);
  // Counts against a base branch are not the lines this commit takes.
  const counts = new Map(counted?.base === null ? counted.files.map((file) => [file.path, file]) : []);
  const files = status.files.toSorted((a, b) => a.path.localeCompare(b.path));
  const all = chosen.length === files.length;
  const taken = chosen.flatMap((path) => counts.get(path) ?? []);
  const sum = (kind: "additions" | "deletions") => taken.reduce((total, file) => total + file[kind], 0);
  return (
    <div className="flex flex-col gap-3 rounded-panel border border-border bg-surface p-3">
      <div className="grid grid-cols-[auto_1fr] items-center gap-x-2 gap-y-1">
        <span className="text-muted">{t("Folder")}</span>
        <span className="min-w-0 truncate font-medium">{folder}</span>
        <span className="text-muted">{t("Branch")}</span>
        <span className="flex min-w-0 items-center justify-between gap-2">
          <span className="min-w-0 font-medium wrap-anywhere">{status.branch || t("(detached HEAD)")}</span>
          {status.on_default && <span className="text-warning">{t("Default branch")}</span>}
        </span>
      </div>
      <div className="flex flex-col gap-1">
        <div className="flex items-center justify-between">
          <span className="flex items-center gap-2 text-muted">
            {editing && (
              <input
                type="checkbox"
                aria-label={t("Include all files")}
                disabled={disabled}
                checked={all}
                ref={(box) => {
                  if (box) box.indeterminate = !all && chosen.length > 0;
                }}
                onChange={() => pick(all ? [] : files.map((file) => file.path))}
              />
            )}
            {t("Files")}
            {!all && !editing && (
              <span>{t("({selected} of {total})", { selected: chosen.length, total: files.length })}</span>
            )}
          </span>
          <Button variant="ghost" size="sm" className="h-6 px-2 text-xs" onClick={() => setEditing(!editing)}>
            {editing ? t("Done") : t("Edit")}
          </Button>
        </div>
        <div className="h-44 rounded-control bg-surface-muted">
          <ScrollArea className="h-full">
            <ul aria-label={t("Files to commit")} className="flex flex-col gap-1 p-1">
              {files.map((file) => {
                const taking = chosen.includes(file.path);
                const count = counts.get(file.path);
                return (
                  <li key={file.path}>
                    <label className="flex items-center gap-2 rounded-md px-2 py-1 font-mono hover:bg-foreground/5">
                      {editing && (
                        <input
                          type="checkbox"
                          disabled={disabled}
                          checked={taking}
                          onChange={() =>
                            pick(taking ? chosen.filter((path) => path !== file.path) : [...chosen, file.path])
                          }
                        />
                      )}
                      <span className={cn("min-w-0 flex-1 truncate", !taking && "text-muted")}>{file.path}</span>
                      {!taking ? (
                        <span className="text-muted">{t("Excluded")}</span>
                      ) : count ? (
                        <Counts additions={count.additions} deletions={count.deletions} />
                      ) : (
                        <span className="text-muted">{file.status.trim()}</span>
                      )}
                    </label>
                  </li>
                );
              })}
            </ul>
          </ScrollArea>
        </div>
        {taken.length > 0 && (
          <span className="mt-1 self-end">
            <Counts additions={sum("additions")} deletions={sum("deletions")} />
          </span>
        )}
      </div>
    </div>
  );
}

function Counts({ additions, deletions }: { additions: number; deletions: number }) {
  return (
    <span className="shrink-0 font-mono">
      <span className="text-success">+{additions}</span>
      <span className="text-muted"> / </span>
      <span className="text-danger">-{deletions}</span>
    </span>
  );
}
